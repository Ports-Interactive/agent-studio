//! Values for live regions, popups and select-only controls painted by GPUI.
//! Editor values and numeric range text use separate, existing paths.

use super::{HasPopup, Live, Node, Role};
use std::borrow::Cow;

pub(super) fn live(node: &Node) -> Option<&'static str> {
    if node.is_hidden() {
        return None;
    }
    if node.role() == Role::Timer {
        // Never announce every tick, even inside a live region.
        return Some("off");
    }
    Some(match node.live()? {
        Live::Off => "off",
        Live::Polite => "polite",
        Live::Assertive => "assertive",
    })
}

pub(super) fn popup(node: &Node) -> Option<&'static str> {
    if node.is_hidden() {
        return None;
    }
    Some(match node.has_popup()? {
        HasPopup::Menu => "menu",
        HasPopup::Listbox => "listbox",
        HasPopup::Tree => "tree",
        HasPopup::Grid => "grid",
        HasPopup::Dialog => "dialog",
    })
}

pub(super) fn description(node: &Node) -> Option<Cow<'_, str>> {
    if node.is_hidden() {
        return None;
    }
    let hint = node.description().filter(|s| !s.is_empty());
    if !matches!(node.role(), Role::ComboBox | Role::Button) || node.numeric_value().is_some() {
        return hint.map(Cow::Borrowed);
    }
    let value = node
        .value()
        .filter(|v| !v.is_empty() && node.label() != Some(*v));
    match (value, hint) {
        (Some(value), Some(hint)) if hint != value => Some(Cow::Owned(format!("{value}. {hint}"))),
        (_, Some(hint)) => Some(Cow::Borrowed(hint)),
        (value, None) => value.map(Cow::Borrowed),
    }
}
