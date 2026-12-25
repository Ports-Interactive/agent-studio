//! What assistive technology is told of plain text: each line of words by itself, but for those of an
//! element that says all that is in it, as a button does.
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId,
    Pixels, SharedString, Window,
    accesskit::{Node, Role},
};
use std::cell::Cell;

thread_local!(static SAID: Cell<bool> = const { Cell::new(false) });

/// Does `within` while what it lays out stands in an element that says all of it, if it does.
pub(crate) fn said_by<R>(says: bool, within: impl FnOnce() -> R) -> R {
    if !says {
        return within();
    }
    let before = SAID.replace(true);
    let done = within();
    SAID.set(before);
    done
}

/// Whether an element around says the words that are laid out now.
pub(crate) fn is_said() -> bool {
    SAID.get()
}

/// Whether what stands for `role` is called by all the words in it.
pub(crate) fn says_its_words(role: Role) -> bool {
    use Role::*;
    matches!(
        role,
        Alert
            | Button
            | CheckBox
            | Heading
            | Label
            | Link
            | ListBoxOption
            | MenuItem
            | MenuItemCheckBox
            | MenuItemRadio
            | RadioButton
            | Status
            | Switch
            | Tab
            | Tooltip
            | TreeItem
    )
}

/// Words with what draws them, which it lays out and paints as if it was not there.
pub(crate) struct Aloud {
    pub id: ElementId,
    pub words: SharedString,
    pub draws: AnyElement,
}

impl Element for Aloud {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn a11y_role(&self) -> Option<Role> {
        Some(Role::Label)
    }

    fn write_a11y_info(&self, node: &mut Node) {
        node.set_value(self.words.to_string());
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.draws.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.draws.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.draws.paint(window, cx);
    }
}
