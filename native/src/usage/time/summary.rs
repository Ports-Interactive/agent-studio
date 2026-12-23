//! TimeReport.svelte: what a reply waited on at a glance, in the panel its time opens, with the button
//! that opens the whole report on it.
use super::{
    kinds::{Kind, Share},
    makeup::makeup_bar,
    reading::waited,
    report::Report,
    words,
};
use crate::{
    look::HasLook,
    model::{Block, Message},
    motion::fading,
    ui::{Held, Hinted, TextStyles, icon, measured, part, ringed, spoken, spoken_item},
    usage::{
        figures::{Figures, line, widest},
        pressed::pressed,
        words::reply_time,
    },
};
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement, RenderOnce, Role, SharedString, Styled,
    Window, div, prelude::*, px,
};
use std::rc::Rc;

type Opens = Rc<dyn Fn(&mut App)>;

/// Whether a reply without a recorded time tells something of it all the same: a call that took a
/// while, a sub-agent or a measurement.
fn tells(message: &Message) -> bool {
    message.blocks.iter().any(|block| match block {
        Block::Activity(activity) => activity.tool.as_ref().is_some_and(|tool| {
            tool.elapsed_ms.is_some_and(|ms| ms >= 1000) || !tool.agents.is_empty()
        }),
        _ => false,
    })
}

#[derive(IntoElement)]
pub struct Summary {
    id: ElementId,
    report: Report,
    /// It tells nothing of the reply's time.
    empty: bool,
    opens: Opens,
}

/// The time of `message`, whose button does `opens`.
pub fn summary(
    id: impl Into<ElementId>,
    message: &Message,
    opens: impl Fn(&mut App) + 'static,
) -> Summary {
    let report = waited(message);
    let recorded = report
        .parts
        .iter()
        .any(|part| part.kind != Kind::Unrecorded);
    Summary {
        id: id.into(),
        empty: !recorded && !tells(message),
        report,
        opens: Rc::new(opens),
    }
}

impl RenderOnce for Summary {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let Self {
            id,
            report,
            empty,
            opens,
        } = self;
        let mut total = reply_time(report.ms);
        if report.requests > 0 {
            total += &format!(" · {}", words::requests(&report));
        }
        let held = Held::new(part(&id, "open"), None, true, window, cx);
        let border = if held.hovered() {
            look.border_hover
        } else {
            look.border_strong
        };
        let border = fading(&held.id, "border", border, window, cx);
        let button = pressed(&held, "Open report", move |_, cx| opens(cx))
            .gap(px(6.))
            .px(px(10.))
            .py(px(4.))
            .border_1()
            .border_color(border)
            .rounded(look.radius_sm)
            .bg(look.surface_2)
            .text_color(look.text)
            .sized(look.text_xs, &look)
            .weight(500.)
            .child(icon("chart-no-axes-gantt", 13.))
            .child("Open report");
        let toolbar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(10.))
            .gap_y(px(6.))
            .pl(px(12.))
            .pr(px(8.))
            .py(px(6.))
            .border_b_1()
            .border_color(look.border)
            .child(
                spoken(part(&id, "total"), total.clone())
                    .flex_1()
                    .min_w(px(0.))
                    .sized(look.text_xs, &look)
                    .figures(&look)
                    .text_color(look.text_muted)
                    .child(total),
            )
            .child(ringed(button, &held, look.radius_sm));
        let none = empty.then(|| {
            let says = "Not recorded for this response.";
            spoken(part(&id, "none"), says)
                .text_size(look.text_xs)
                .line_height(line(look.text_xs, look.leading_normal))
                .text_color(look.text_muted)
                .child(says)
        });
        // One grid for every row, so names, bars and numbers line up.
        let size = look.text_sm;
        let names = report.parts.iter().map(|part| part.kind.name());
        let names = widest(names, size, 400., window, cx);
        let times: Vec<String> = report
            .parts
            .iter()
            .map(|part| reply_time(part.ms))
            .collect();
        let shares: Vec<String> = report
            .parts
            .iter()
            .map(|part| words::share(part.share))
            .collect();
        let time = widest(times.iter().map(String::as_str), size, 400., window, cx);
        let share = widest(shares.iter().map(String::as_str), size, 400., window, cx);
        let share = share.max(size * 2.6);
        let rows = report.parts.iter().zip(times.iter().zip(&shares));
        let rows = rows.map(|(made, (took, of))| {
            let id = part(&id, made.kind.name());
            let whole = vec![Share {
                family: made.kind.family(),
                ms: made.ms,
                share: 1.,
            }];
            let number = |width, text: &String| {
                div()
                    .flex()
                    .flex_none()
                    .justify_end()
                    .w(width)
                    .figures(&look)
                    .child(text.clone())
            };
            spoken_item(id.clone(), format!("{} {took} {of}", made.kind.name()))
                .when_some(made.kind.hint(), |this, hint| this.hint(hint))
                .flex()
                .items_center()
                .gap(px(12.))
                .child(
                    div()
                        .flex_none()
                        .w(names)
                        .whitespace_nowrap()
                        .text_color(look.text)
                        .child(made.kind.name()),
                )
                .child(div().flex_1().min_w(px(32.)).child(makeup_bar(
                    part(&id, "bar"),
                    whole,
                    made.share,
                )))
                .child(number(time, took).text_color(look.text))
                .child(number(share, of).text_color(look.text_muted))
        });
        let rows: Vec<AnyElement> = rows.map(IntoElement::into_any_element).collect();
        let rows = (!rows.is_empty()).then(|| {
            div()
                .id(part(&id, "parts"))
                .role(Role::List)
                .aria_label("Time by what the agent waited on")
                .flex()
                .flex_col()
                .gap(px(6.))
                .children(rows)
        });
        let card = div()
            .w_full()
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_lg)
            .bg(look.surface_1)
            .text_color(look.text_secondary)
            .sized(size, &look)
            .child(toolbar)
            .child(
                div()
                    .px(px(12.))
                    .pt(px(10.))
                    .pb(px(12.))
                    .children(none)
                    .children(rows),
            );
        measured(SharedString::from(id.to_string()), card)
    }
}
