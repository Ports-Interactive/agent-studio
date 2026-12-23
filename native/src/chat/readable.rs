//! What the chat says in words of its own or of others, apart from a reply's answer: its reader can
//! choose and copy it, and assistive technology reads it.
use crate::ui::selectable;
use gpui_kit::{Div, ElementId, InteractiveElement, ParentElement, SharedString, Stateful, div};

/// A block that holds `text`, set in whatever style it is given.
pub fn readable(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Stateful<Div> {
    div().id(id).child(selectable("text", text))
}
