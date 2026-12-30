//! Icons that explain themselves: a control says what it is called, and one without a word on it shows that as the
//! pointer rests on it.
use super::{Breaks, clear::pans, seen::Look, tour::sign};
use agent_studio_markup::rules::Part;
use gpui_kit::accesskit::Role;

/// Whether one can do something with it.
pub fn is_control(part: &Part) -> bool {
    let role = matches!(
        part.role,
        Some(
            Role::Button
                | Role::CheckBox
                | Role::ComboBox
                | Role::Link
                | Role::ListBoxOption
                | Role::MenuItem
                | Role::MenuItemCheckBox
                | Role::MenuItemRadio
                | Role::RadioButton
                | Role::Slider
                | Role::Switch
                | Role::Tab
                | Role::TextInput
                | Role::MultilineTextInput
        )
    );
    role || part.presses && !part.points
}

fn is_field(part: &Part) -> bool {
    matches!(
        part.role,
        Some(Role::TextInput | Role::MultilineTextInput | Role::ComboBox)
    )
}

/// Whether `part` shows what it is without being pointed at: by a word on it, or in the label it is the switch of, as a
/// field or an edge does by itself.
fn shows_it(look: &Look, part: &Part) -> bool {
    // A picture tells of what in it the pointer is on.
    let is_picture = matches!(part.role, Some(Role::Slider | Role::Splitter | Role::Image));
    if is_field(part) || is_picture || pans(part) {
        return true;
    }
    let label = look
        .stands(part)
        .take(3)
        .find(|own| own.sign.starts_with("label"));
    // A box to tick stands beside its word.
    let is_ticked = matches!(
        part.role,
        Some(Role::CheckBox | Role::Switch | Role::RadioButton)
    );
    let beside = look.around(part).filter(|_| is_ticked);
    let whole = label.or(beside).unwrap_or(part);
    // What somebody wrote says what it is as well, though it be no word.
    let name = part.name.as_deref().unwrap_or_default();
    let is_named = |text: &str| !text.trim().is_empty() && name.contains(text.trim());
    let writes = |text: &str| text.contains(char::is_alphanumeric) || is_named(text);
    let within = |own: &&Part| {
        look.stands(own)
            .take(12)
            .any(|around| around.path == whole.path)
    };
    let bounds = whole.bounds.unwrap_or_default();
    look.texts
        .iter()
        .any(|(text, at)| writes(text) && bounds.contains(&at.center()))
        || look
            .parts
            .iter()
            .filter(|own| writes(&own.text))
            .any(|own| within(&own))
}

/// Whether `part` is an icon alone that says nothing of itself until it is pointed at. The tour points at each.
pub fn asks_to_be_pointed_at(look: &Look, part: &Part) -> bool {
    is_control(part) && part.title.is_none() && !shows_it(look, part)
}

pub fn breaks(look: &Look) -> Vec<(&Part, Breaks)> {
    let mut found = Vec::new();
    for part in look.parts.iter().filter(|part| is_control(part)) {
        let Some(bounds) = part.bounds else { continue };
        let name = part.name.as_deref().unwrap_or_default().trim();
        if name.is_empty() && !bounds.intersect(&part.shows).is_empty() {
            let own = sign(look, part);
            let what = format!("{own} says nothing of what it is, to who sees it or not");
            found.push((part, Breaks { alike: own, what }));
        }
    }
    found
}
