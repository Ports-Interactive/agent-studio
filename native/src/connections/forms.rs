//! What the dialogs of the accounts and the computers share: a field under its name, and the work a form
//! waits for.
use crate::kit::{self, El, el, field};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Render, SharedString, Window,
    base::input::{InputEvent, InputState},
};

/// Opens `dialog` over the window under the name `id`.
pub fn open_dialog<V: Render>(
    id: &'static str,
    dialog: Entity<V>,
    window: &mut Window,
    cx: &mut App,
) {
    kit::open_dialog(id, dialog, window, cx);
}

/// A field under its name.
pub fn named(name: &'static str, key: &'static str, state: &Entity<InputState>) -> El {
    el("label.f")
        .child(el("span").child(name))
        .child(field(state, name).key(key))
}

/// A field that holds `text`, whose Enter does what the form's main button does.
pub fn text_state<F: 'static>(
    text: impl Into<SharedString>,
    hint: impl Into<SharedString>,
    submit: fn(&mut F, &mut Window, &mut Context<F>),
    window: &mut Window,
    cx: &mut Context<F>,
) -> Entity<InputState> {
    let (text, hint) = (text.into(), hint.into());
    let field = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(hint)
            .default_value(text)
    });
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

/// What went wrong, in a line of a dialog.
pub fn trouble(error: &SharedString) -> El {
    el("p.error")
        .key(SharedString::from(format!("alert: {error}")))
        .role("alert")
        .child(error.clone())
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
