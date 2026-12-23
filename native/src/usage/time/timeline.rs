//! A reply's time in the order it passed, with the steps of its plan and its sub-agents under it. The
//! pointer over it tells what the reply waited on at that moment.
use super::{
    kinds::{Family, Kind},
    report::{Report, Slice, Span, Timeline},
    words,
};
use crate::{
    look::{HasLook, Tokens},
    ui::{Hinted, TextStyles, icon, measured},
    usage::{
        cost::picked::{Picked, leaves, pick},
        figures::Figures,
        stripes::snapped,
        words::reply_time,
    },
};
use gpui_kit::{
    AnyElement, App, Bounds, ContentMask, Corners, ElementId, Entity, IntoElement, MouseButton,
    ParentElement, Pixels, Point, RenderOnce, Role, Styled, Window, canvas, div, fill, point,
    prelude::*, px, relative, size,
};
use std::rc::Rc;

/// How high the ribbon of time is.
const HIGH: Pixels = px(30.);

/// A moment of a reply, and the slice of its timeline that holds it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Moment {
    at: f64,
    slice: usize,
}

/// The moment at `x` of a ribbon of `ms` milliseconds.
fn moment_at(x: Pixels, ribbon: Bounds<Pixels>, slices: &[Slice], ms: f64) -> Option<Moment> {
    let share = f64::from((x - ribbon.left()) / ribbon.size.width.max(px(1.)));
    let at = share.clamp(0., 1.) * ms;
    let after = slices.partition_point(|slice| slice.start <= at);
    (!slices.is_empty()).then(|| Moment {
        at,
        slice: after.saturating_sub(1),
    })
}

/// Paints each slice as long as it took. Those that share one of the display's pixels show as the
/// last of them that has it.
fn paint(slices: &[Slice], ribbon: Bounds<Pixels>, look: &Tokens, window: &mut Window) {
    let radius = look.radius_sm;
    window.paint_quad(fill(ribbon, look.meter_track).corner_radii(radius));
    let whole: f64 = slices.iter().map(|slice| slice.ms).sum();
    let wide = f64::from(ribbon.size.width.as_f32());
    let mut from = 0.;
    for slice in slices {
        let to = from + slice.ms;
        let x = |ms: f64| ribbon.left() + px((ms / whole * wide) as f32);
        let part =
            Bounds::from_corners(point(x(from), ribbon.top()), point(x(to), ribbon.bottom()));
        from = to;
        let part = snapped(part, window);
        if part.size.width <= px(0.) {
            continue;
        }
        // The ribbon's round ends cut what lies there.
        let ends = [part.left() - ribbon.left(), ribbon.right() - part.right()];
        let [start, end] = ends.map(|beyond| (radius - beyond).max(px(0.)));
        let color = slice.kind.family().color(look);
        let round = Corners {
            top_left: start,
            bottom_left: start,
            top_right: end,
            bottom_right: end,
        };
        window.paint_quad(fill(part, color).corner_radii(round));
    }
}

#[derive(IntoElement)]
pub struct TimelineView {
    id: ElementId,
    report: Rc<Report>,
}

/// The timeline of `report`, which has one.
pub fn timeline(id: impl Into<ElementId>, report: Rc<Report>) -> TimelineView {
    TimelineView {
        id: id.into(),
        report,
    }
}

/// The steps or the sub-agents of a reply, each where it ran.
fn lane(name: &'static str, spans: &[Span], ms: f64, look: &Tokens) -> Option<AnyElement> {
    let agents = name == "Sub-agents";
    let high = look.text_px(20.);
    let share = |of: f64| relative((of / ms) as f32);
    let shown = spans.iter().enumerate().map(|(at, span)| {
        let title = format!("{} · {}", span.title, reply_time(span.ms));
        let edge = gpui_kit::BoxShadow {
            color: look.border_strong,
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(1.),
            inset: true,
        };
        let bot = agents.then(|| icon("bot", 11.).color(look.text_secondary));
        div()
            .id((name, at))
            .hint(title)
            .absolute()
            .top_0()
            .bottom_0()
            .left(share(span.start))
            .w(share(span.ms))
            .min_w(px(3.))
            .flex()
            .items_center()
            .gap(px(4.))
            .px(px(6.))
            .overflow_hidden()
            .rounded(look.radius_xs)
            .bg(if agents {
                look.surface_2
            } else {
                look.surface_3
            })
            .shadow(vec![edge])
            .text_color(look.text_secondary)
            .text_size(look.text_xs)
            .line_height(high)
            .whitespace_nowrap()
            .children(bot)
            .child(div().flex_none().child(span.title.clone()))
    });
    let shown: Vec<_> = shown.collect();
    (!shown.is_empty()).then(|| {
        div()
            .id(name)
            .role(Role::Group)
            .aria_label(name)
            .relative()
            .h(high)
            .children(shown)
            .into_any_element()
    })
}

/// Round moments under a timeline.
fn axis(ms: f64, look: &Tokens) -> impl IntoElement + use<> {
    let ticks = words::ticks(ms).into_iter().map(|tick| {
        div()
            .absolute()
            .top_0()
            .left(relative((tick / ms) as f32))
            .pt(px(3.))
            .pl(px(4.))
            .border_l_1()
            .border_color(look.border_strong)
            .whitespace_nowrap()
            .child(words::mark(tick))
    });
    div()
        .relative()
        .h(look.text_px(16.))
        .border_t_1()
        .border_color(look.border)
        .sized(look.text_2xs, look)
        .figures(look)
        .text_color(look.text_muted)
        .children(ticks.collect::<Vec<_>>())
}

pub fn dot(family: Family, look: &Tokens) -> impl IntoElement + use<> {
    div()
        .flex_none()
        .size(px(8.))
        .rounded_full()
        .bg(family.color(look))
}

/// What the timeline tells of the moment under the pointer, or the colors of its families.
fn readout(
    report: &Report,
    timeline: &Timeline,
    moment: Option<Moment>,
    look: &Tokens,
) -> AnyElement {
    let line = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(8.))
        .gap_y(px(4.))
        .min_h(look.text_px(20.))
        .text_size(look.text_xs)
        .leading(look.leading_normal)
        .figures(look)
        .text_color(look.text_secondary);
    let quiet = |text: String| div().text_color(look.text_muted).child(text);
    let Some(moment) = moment else {
        let keys = report.families.iter().map(|share| {
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .mr(px(6.))
                .text_color(look.text_muted)
                .child(dot(share.family, look))
                .child(share.family.name())
        });
        return line.children(keys.collect::<Vec<_>>()).into_any_element();
    };
    let slice = timeline.slices[moment.slice];
    let kind: Kind = slice.kind;
    let step = timeline
        .steps
        .iter()
        .find(|span| span.start <= moment.at && moment.at < span.start + span.ms);
    line.child(dot(kind.family(), look))
        .child(
            div()
                .weight(600.)
                .text_color(look.text)
                .child(words::mark(moment.at)),
        )
        .child(kind.name())
        .child(quiet(format!("for {}", reply_time(slice.ms))))
        .children(step.map(|step| quiet(format!("· {}", step.title))))
        .into_any_element()
}

impl RenderOnce for TimelineView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let Self { id, report } = self;
        let Some(timeline) = &report.timeline else {
            return div();
        };
        let picked = Picked::<Moment>::of(&id, false, window, cx);
        let moment = picked.read(cx).at;
        let (kept, own, colors) = (picked.clone(), report.clone(), look.clone());
        let ms = report.ms;
        let ribbon = canvas(
            move |bounds, _, cx| kept.update(cx, |picked, _| picked.place = bounds),
            move |bounds, _, window, _| {
                let slices = own.timeline.as_ref().map(|timeline| &timeline.slices);
                paint(
                    slices.map_or(&[][..], Vec::as_slice),
                    bounds,
                    &colors,
                    window,
                );
                if let Some(moment) = moment {
                    let x = bounds.left() + bounds.size.width * (moment.at / ms) as f32;
                    let line = Bounds::new(
                        point(x - px(1.), bounds.top()),
                        size(px(2.), bounds.size.height),
                    );
                    window.with_content_mask(Some(ContentMask { bounds }), |window| {
                        window.paint_quad(fill(line, colors.text));
                    });
                }
            },
        );
        let points = {
            let report = report.clone();
            move |picked: &Entity<Picked<Moment>>, position: Point<Pixels>, cx: &mut App| {
                let Some(timeline) = &report.timeline else {
                    return;
                };
                let place = picked.read(cx).place;
                let at = moment_at(position.x, place, &timeline.slices, report.ms);
                pick(picked, at, cx);
            }
        };
        let (moves, presses) = (points.clone(), points);
        let (moved, pressed) = (picked.clone(), picked.clone());
        let ribbon = div()
            .id(id)
            .role(Role::Image)
            .aria_label("What the reply waited on, in order")
            .relative()
            .h(HIGH)
            .on_mouse_move(move |event, _, cx| moves(&moved, event.position, cx))
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                presses(&pressed, event.position, cx);
            })
            .child(leaves(&picked))
            .child(ribbon.absolute().inset_0());
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(measured("ribbon", ribbon))
            .children(lane("Plan steps", &timeline.steps, ms, &look))
            .children(lane("Sub-agents", &timeline.agents, ms, &look))
            .child(axis(ms, &look))
            .child(readout(&report, timeline, moment, &look))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_tells_the_slice_it_is_over() {
        let slice = |start: f64, ms: f64| Slice {
            kind: Kind::Thinking,
            start,
            ms,
        };
        let slices = [slice(0., 100.), slice(100., 300.), slice(400., 600.)];
        let ribbon = Bounds::new(point(px(10.), px(0.)), size(px(100.), px(30.)));
        let at = |x: f32| moment_at(px(x), ribbon, &slices, 1000.).unwrap();
        assert_eq!(at(10.).slice, 0);
        assert_eq!((at(25.).slice, at(25.).at.round()), (1, 150.));
        assert_eq!(at(50.).slice, 2, "where the next begins");
        assert_eq!((at(-40.).at, at(400.).at), (0., 1000.));
        assert_eq!(moment_at(px(10.), ribbon, &[], 1000.), None);
    }
}
