//! Values for select-only controls whose current choice is painted by GPUI.
//! Editor values and numeric range text use separate, existing paths.

use super::{Node, Role};
use std::borrow::Cow;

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
