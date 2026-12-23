//! One of the things an agent is given, as Model context lists it: its name, where it holds and how it
//! stands, its place, and for a skill what can be done with it.
use super::{
    inspector::{Inspector, can_turn, in_line},
    parts::{copies, quiet, text_button},
};
use crate::{
    format,
    look::HasLook,
    model::{
        Provider,
        sources::{Kind, Source, Standing},
    },
    ui::{CodeStyles, TextStyles, icon, measured, selectable, spoken},
};
use gpui_kit::{Context, IntoElement, ParentElement, SharedString, Styled, div, px};

/// The entry `entry`, `at` its place in the list; while a reply of the chat is `running`, nothing of
/// it is changed.
pub fn entry(
    inspector: &Inspector,
    entry: &Source,
    at: usize,
    running: bool,
    cx: &mut Context<Inspector>,
) -> impl IntoElement + use<> {
    let look = cx.look();
    let id = |part: &str| SharedString::from(format!("{part}/{}{}", entry.path, entry.name));
    let numbers = look.interface.with(&[("tnum", 1)]);
    let size = entry.bytes.filter(|_| entry.kind == Kind::Instructions);
    let title = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .sized(look.text_base, &look)
        .child(
            div()
                .min_w(px(0.))
                .weight(600.)
                .child(selectable(id("name"), entry.name.clone())),
        )
        .child(
            spoken(id("scope"), entry.scope.clone())
                .px(px(7.))
                .rounded(look.radius_full)
                .bg(look.hover)
                .text_size(look.text_2xs)
                .line_height(look.text_px(17.))
                .weight(500.)
                .text_color(look.text_muted)
                .child(entry.scope.clone()),
        )
        .children(size.map(|size| {
            let size = format::bytes(size);
            spoken(id("size"), size.clone())
                .sized(look.text_xs, &look)
                .text_color(look.text_muted)
                .font_features(numbers)
                .child(size)
        }))
        .child(
            spoken(id("status"), entry.status.name())
                .ml_auto()
                .sized(look.text_xs, &look)
                .weight(500.)
                .text_color(match entry.status {
                    Standing::Reported => look.success,
                    _ => look.text_muted,
                })
                .child(entry.status.name()),
        );
    let copied = inspector.copied.as_ref() == Some(&entry.path);
    let path = entry.path.clone();
    let path = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .mt(px(4.))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .code(look.text_xs, &look)
                .text_color(look.text_secondary)
                .child(selectable(id("path"), path.clone())),
        )
        .child(
            copies(id("copy"), "Copy path", copied)
                .says(format!("Copy path for {}", entry.name))
                .side(look.control_sm)
                .on_click(cx.listener(move |inspector, _, _, cx| {
                    inspector.copy_path(path.clone(), cx);
                })),
        );
    let detail = Some(entry.detail.clone()).filter(|detail| !detail.is_empty());
    let detail = detail.map(|detail| {
        let detail = selectable(id("detail"), detail);
        quiet(detail, look.text_xs, cx).mt(px(2.)).mr(px(25.))
    });
    let acts = entry.kind == Kind::Skills && inspector.selection.provider != Provider::Gemini;
    let acts = acts.then(|| skill(inspector, entry, running, cx).into_any_element());
    let whole = div()
        .w_full()
        .px(px(2.))
        .py(px(12.))
        .border_b_1()
        .border_color(look.border)
        .child(title)
        .child(path)
        .children(detail)
        .children(acts);
    measured(format!("entry at {}", at + 1), whole)
}

/// What can be done with a skill: turning one of Codex's on or off, and using it next.
fn skill(
    inspector: &Inspector,
    entry: &Source,
    running: bool,
    cx: &mut Context<Inspector>,
) -> impl IntoElement + use<> {
    let look = cx.look();
    let id = |part: &str| SharedString::from(format!("{part}/{}", entry.path));
    let off = entry.status == Standing::Disabled;
    let mut buttons = Vec::new();
    if inspector.selection.provider == Provider::Codex && can_turn(entry.status) {
        let label = match () {
            () if inspector.changing.as_ref() == Some(&entry.path) => "Saving…",
            () if off => "Enable",
            () => "Disable",
        };
        let does = if off { "Enable" } else { "Disable" };
        let path = entry.path.clone();
        let turn = text_button(id("turn"), label)
            .says(format!("{does} skill {}", entry.name))
            .disabled(running || inspector.loading || inspector.changing.is_some())
            .on_click(cx.listener(move |inspector, _, _, cx| {
                inspector.turn_skill(path.clone(), off, cx);
            }));
        buttons.push(turn.into_any_element());
    }
    let hint = match off {
        true => "Disabled in the selected CLI profile",
        false => "Add this skill to your next message",
    };
    let chosen = entry.clone();
    let uses = text_button(id("use"), "Use in next message")
        .leading(icon("sparkles", 13.))
        .says(format!("Use skill {}", entry.name))
        .hint(hint)
        .disabled(off)
        .on_click(cx.listener(move |inspector, _, _, cx| inspector.use_skill(&chosen, cx)));
    buttons.push(uses.into_any_element());
    in_line(&look, buttons)
}
