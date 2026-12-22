use super::row;
use agent_studio_native::ui::{Button, Kind, icon, measured};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Window, div};

pub fn draw(_: &mut Window, _: &mut App) -> AnyElement {
    let button = |id: &'static str, label: &'static str, kind| {
        measured(id, Button::new(id, label).kind(kind))
    };
    let off = |id: &'static str, label: &'static str, kind| {
        measured(id, Button::new(id, label).kind(kind).disabled(true))
    };
    let plus = Button::new("primary-icon", "New chat")
        .kind(Kind::Primary)
        .leading(icon("plus", 15.));
    let settings = Button::new("secondary-icon", "Settings").leading(icon("settings", 15.));
    let gear = || icon("settings", 17.);
    div()
        .child(
            row(24., 17.)
                .child(button("primary", "Send message", Kind::Primary))
                .child(button("secondary", "Cancel", Kind::Secondary))
                .child(button("danger", "Delete", Kind::Danger))
                .child(button("text", "Show more", Kind::Text)),
        )
        .child(
            row(88., 17.)
                .child(measured("primary-icon", plus))
                .child(measured("secondary-icon", settings))
                .child(measured("icon", Button::icon("icon", gear(), "Settings")))
                .child(measured(
                    "icon-two",
                    Button::icon("icon-two", icon("trash", 16.), "Delete"),
                )),
        )
        .child(
            row(152., 17.)
                .child(off("primary-off", "Send message", Kind::Primary))
                .child(off("secondary-off", "Cancel", Kind::Secondary))
                .child(off("danger-off", "Delete", Kind::Danger))
                .child(measured(
                    "icon-off",
                    Button::icon("icon-off", gear(), "Settings").disabled(true),
                )),
        )
        .into_any_element()
}
