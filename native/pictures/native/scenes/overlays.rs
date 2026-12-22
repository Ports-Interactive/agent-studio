use super::at;
use agent_studio_native::{
    look::HasLook,
    ui::{Button, Item, Kind, Menu, TextStyles, dialog, dialog_actions, measured, menu},
};
use gpui_kit::{
    AnyElement, App, AppContext, Entity, FontWeight, HighlightStyle, IntoElement, ParentElement,
    Styled, StyledText, Window, div, point, prelude::*, px,
};

#[derive(Default)]
pub struct State {
    open: bool,
    menu: Option<Entity<Menu>>,
}

pub fn draw(state: &Entity<State>, _: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let now = state.read(cx);
    let (is_open, shown) = (now.open, now.menu.clone());
    let set = |open: bool| {
        let state = state.clone();
        move |cx: &mut App| {
            state.update(cx, |state, cx| {
                state.open = open;
                cx.notify();
            })
        }
    };
    let (opens, cancels, closes) = (set(true), set(false), set(false));
    let more = state.clone();
    let gone = state.clone();
    let text = "Behind the dialog lies the window, blurred and dimmed: text, bold text and a \
                marked word.";
    let within = |part: &str| {
        let at = text.find(part).unwrap_or(0);
        at..at + part.len()
    };
    let text = StyledText::new(text).with_highlights([
        (within("bold text"), FontWeight(700.).into()),
        (
            within("marked"),
            HighlightStyle {
                color: Some(look.accent_fg),
                background_color: Some(look.accent),
                ..Default::default()
            },
        ),
    ]);
    div()
        .child(
            at(24., 24.)
                .w(px(640.))
                .text_size(px(20.))
                .leading(look.leading_normal)
                .child(text),
        )
        .child(at(24., 120.).child(measured(
            "open",
            Button::new("open", "Rename account").on_click(move |_, _, cx| opens(cx)),
        )))
        .child(at(200., 120.).child(measured(
            "more",
            Button::new("more", "More").on_click(move |_, window, cx| {
                let menu = Menu::open(point(px(200.), px(160.)), window, cx);
                let menu = cx.new(|_| menu);
                more.update(cx, |state, cx| {
                    state.menu = Some(menu);
                    cx.notify();
                })
            }),
        )))
        .when(is_open, |this| {
            this.child(
                dialog("dialog", "Rename account")
                    .on_close(move |_, cx| closes(cx))
                    .child(
                        div()
                            .text_color(look.text_muted)
                            .text_size(look.text_base)
                            .leading(look.leading_normal)
                            .child("The name shows wherever this account does."),
                    )
                    .child(
                        dialog_actions(cx)
                            .mt(px(18.))
                            .child(
                                Button::new("cancel", "Cancel")
                                    .on_click(move |_, _, cx| cancels(cx)),
                            )
                            .child(Button::new("save", "Save").kind(Kind::Primary)),
                    ),
            )
        })
        .children(shown.map(|open| {
            let items = vec![
                Item::new("snooze", "Snooze", "alarm-clock", |_, _| {}),
                Item::new("pin", "Pin", "pin", |_, _| {}),
                Item::new("remove", "Move to history", "trash", |_, _| {}).danger(),
            ];
            menu("menu", "Actions for A chat", &open, items, move |_, cx| {
                gone.update(cx, |state, cx| {
                    state.menu = None;
                    cx.notify();
                })
            })
        }))
        .into_any_element()
}
