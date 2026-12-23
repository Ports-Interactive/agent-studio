//! A call as a group lists it, which opens to what it did.
use super::{Lit, MEASURED, Opens, arrow, toggles_call};
use crate::{
    format,
    look::HasLook,
    model::{Message, Tool},
    ui::{Hinted, TextStyles, icon},
    work::{
        body,
        lane::Lane,
        marks::{drawing, figures, status, told, words},
        moves,
        outcome::Outcome,
        visual::visual,
    },
};
use gpui_kit::{
    AnyElement, App, FontWeight, IntoElement, ParentElement, SharedString, Styled, Window, div,
    prelude::*, px,
};
use std::rc::Rc;

/// Whether the call at `at` made the file it edited.
pub fn is_new_file(lane: &Lane, message: &Message, tool: &Tool) -> bool {
    let work = lane.work.borrow();
    let edit = work.edit(message, &tool.id);
    edit.is_some_and(|edit| edit.files.len() == 1 && edit.files[0].kind == "added")
}

/// The name a call is open under.
pub fn call_name(tool: &Tool) -> SharedString {
    format!("tool:{}", tool.id).into()
}

/// A call as a group lists it, with what it holds under it once it is open.
pub fn card(lane: &Rc<Lane>, at: usize, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let folder = lane.folder(cx);
    let Some((tool, visual, outcome, waits)) = lane.message(cx).and_then(|message| {
        let tool = lane.call(message, at)?.into_owned();
        let visual = visual(&tool, folder.as_deref(), is_new_file(lane, message, &tool));
        let outcome = lane.outcome(message, &tool, cx);
        let waits = tool.waiting == Some(true) && outcome == Outcome::Running;
        Some((tool, visual, outcome, waits))
    }) else {
        return div().into_any_element();
    };
    let name = call_name(&tool);
    let named = name.clone();
    let open = lane.is_open(&name, cx);
    // The footer lists what goes on in the background, with its time.
    let elapsed = tool.own_elapsed().filter(|_| !waits && !outcome.aside());
    let elapsed = elapsed.map(|elapsed| format::elapsed(elapsed as i64));
    let stands: SharedString = if waits { "Waiting" } else { outcome.label() }.into();
    let mut says = visual.title.to_string();
    let more = [
        visual.detail.clone(),
        elapsed.clone().map(Into::into),
        Some(stands),
    ];
    for more in more.into_iter().flatten() {
        says.push_str(&format!(", {more}"));
    }
    // Narrow windows give the title more of the row (1.x under 1000px).
    let narrow = window.viewport_size().width <= px(1000.);
    let row = Opens {
        id: lane.key(format_args!("{name}/row")).into(),
        says: says.into(),
        hint: visual
            .hint
            .clone()
            .or(visual.detail.clone())
            .filter(|_| visual.code || visual.detail.is_some()),
        open,
        colors: [look.text_secondary; 2],
        wide: true,
        focus: None,
    };
    let sizes = look.clone();
    let row = row.row(
        move |line, Lit { turned, .. }, _, cx| {
            let look = sizes;
            let title = div().map(|this| match visual.code {
                true => this
                    .font(look.code.font(FontWeight(400.)))
                    .text_size(look.text_xs)
                    .line_height(look.code.line(look.text_xs, look.scale))
                    .text_color(look.text)
                    .one_line()
                    .child(visual.title.clone()),
                false => this.child(visual.title.clone()),
            });
            let state = words(look.text_xs, look.text_muted, &look)
                .flex_wrap()
                .gap_x(px(8.))
                .gap_y(px(4.))
                .children(elapsed.map(|elapsed| {
                    div()
                        .id("elapsed")
                        .whitespace_nowrap()
                        .font_features(figures(&look))
                        .hint(MEASURED)
                        .child(elapsed)
                }))
                .child(match waits {
                    true => words(look.text_xs, look.text_muted, &look)
                        .child(icon("hourglass", 13.).color(look.text_muted))
                        .child("Waiting")
                        .into_any_element(),
                    false => status(outcome, None, cx).into_any_element(),
                });
            line.flex()
                .items_center()
                .gap(px(if narrow { 6. } else { 9. }))
                .when(narrow, |this| this.flex_wrap())
                .px(px(8.))
                .py(px(5.))
                .child(drawing(visual.mark, 15., look.text_muted, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(if narrow { 100. } else { 0. }))
                        .sized(look.text_sm, &look)
                        .weight(500.)
                        .child(title)
                        .children(visual.detail.map(|detail| {
                            div()
                                .mt(px(1.))
                                .font(look.code.font(FontWeight(400.)))
                                .text_size(look.text_xs)
                                .line_height(look.code.line(look.text_xs, look.scale))
                                .text_color(look.text_muted)
                                .one_line()
                                .child(detail)
                        })),
                )
                .child(state)
                .child(arrow(13., turned, look.text_faint))
        },
        toggles_call(lane, name, &tool),
        window,
        cx,
    );
    div()
        .w_full()
        .min_w(px(0.))
        .child(row)
        .when(open, |this| {
            let left = match narrow {
                true => px(12.),
                false => px(17.) + look.control_px(15.),
            };
            let body = body::body(lane, &tool, left, window, cx);
            this.child(moves::revealed(
                lane.opened_at(&named, cx),
                body,
                window,
                cx,
            ))
        })
        .into_any_element()
}

/// The sub-agents of the call at `at`, which holds them, and what it says of them all.
pub fn agents(lane: &Rc<Lane>, at: usize, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let tool = lane.message(cx).and_then(|message| lane.call(message, at));
    let Some(tool) = tool.map(|tool| tool.into_owned()) else {
        return div().into_any_element();
    };
    let detail = tool.detail.clone().filter(|detail| !detail.is_empty());
    div()
        .w_full()
        .child(body::agents(lane, &tool, window, cx))
        .children(detail.map(|detail| {
            told(body::note(&look), detail.clone())
                .mx(px(8.))
                .my(px(4.))
                .child(detail)
        }))
        .into_any_element()
}
