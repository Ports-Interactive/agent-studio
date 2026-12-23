//! What the dialogs of this page share: a form's rows, a field under its name, and the work a form
//! waits for (`dialog :global(form)` and its labels in ConnectionDialog.svelte).
use crate::{
    look::HasLook,
    model::HasModel,
    ui::{TextStyles, field},
};
use gpui_kit::{
    App, AppContext as _, Context, Div, ElementId, Entity, IntoElement, ParentElement, Render,
    SharedString, Styled, Window,
    base::input::{InputEvent, InputState},
    div,
    prelude::*,
    px,
};

/// The name the dialogs of this page open under: one takes the place of another.
const DIALOG: &str = "connections";

/// Opens `dialog` over the window, in place of the one that is open.
pub fn open_dialog<V: Render>(dialog: Entity<V>, cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.open(DIALOG, dialog, cx));
}

pub fn close_dialog(cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.close(DIALOG, cx));
}

/// The rows of a form.
pub fn form() -> Div {
    div().flex().flex_col().gap(px(18.))
}

/// A control under its name.
pub fn labelled(name: impl IntoElement, control: impl IntoElement, cx: &App) -> Div {
    let look = cx.look();
    div()
        .flex()
        .flex_col()
        .min_w(px(0.))
        .gap(px(7.))
        .sized(look.text_sm, &look)
        .weight(500.)
        .text_color(look.text_secondary)
        .child(name)
        .child(control)
}

/// A field under its name, which puts the keyboard in it when pressed, as a page's label does.
/// Assistive technology calls it `said`.
pub fn text_row(
    id: impl Into<ElementId>,
    name: &'static str,
    said: &'static str,
    state: &Entity<InputState>,
    disabled: bool,
    cx: &App,
) -> Div {
    let id = id.into();
    let pressed = state.clone();
    let name = div()
        .id((id.clone(), "name"))
        .on_click(move |_, window, cx| {
            if !disabled {
                pressed.update(cx, |field, cx| field.focus(window, cx));
            }
        })
        .child(name);
    let field = field(id, said, state).labelled().disabled(disabled);
    labelled(name, field, cx)
}

/// A field that holds `text`, whose Enter does what the form's main button does.
pub fn text_state<F: 'static>(
    text: impl Into<SharedString>,
    submit: fn(&mut F, &mut Window, &mut Context<F>),
    window: &mut Window,
    cx: &mut Context<F>,
) -> Entity<InputState> {
    let text = text.into();
    let field = cx.new(|cx| InputState::new(window, cx).default_value(text));
    cx.subscribe_in(
        &field,
        window,
        move |form, _, told: &InputEvent, window, cx| match told {
            InputEvent::PressEnter { .. } => submit(form, window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        },
    )
    .detach();
    field
}

/// Names one after another as English lists them, `Intl.ListFormat('en')`.
pub fn listed(names: &[SharedString]) -> String {
    match names {
        [] => String::new(),
        [one] => one.to_string(),
        [one, other] => format!("{one} and {other}"),
        [first @ .., last] => format!("{}, and {last}", first.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_listed_as_english_does() {
        let of = |names: &[&str]| {
            let names: Vec<SharedString> =
                names.iter().map(|name| (*name).to_owned().into()).collect();
            listed(&names)
        };
        assert_eq!(of(&[]), "");
        assert_eq!(of(&["Desktop"]), "Desktop");
        assert_eq!(of(&["Desktop", "VPS"]), "Desktop and VPS");
        assert_eq!(
            of(&["Desktop", "Laptop", "VPS"]),
            "Desktop, Laptop, and VPS"
        );
    }
}
