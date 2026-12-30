//! What messages say that the user did not write (story/people.rs), and the chats they lead to.
use crate::model::{HasModel, Place};
use gpui_kit::{App, SharedString};

/// Shows the chat `id`.
pub fn open_chat(id: SharedString, cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.go(Place::Chat(id), cx));
}

/// What an update says happened: its first event without the ids of chats written for the
/// orchestrator, and how many more it lists, or else its first line of substance.
pub fn first_event(text: &str) -> String {
    let is_heading = |line: &str| matches!(line.trim(), "[Workflow update]" | "[Mission update]");
    let lines: Vec<&str> = text.lines().collect();
    let events: Vec<&str> = match lines.iter().position(|line| is_heading(line)) {
        Some(at) => {
            let listed = lines[at + 1..].iter().copied();
            listed.take_while(|line| line.starts_with("- ")).collect()
        }
        None => Vec::new(),
    };
    let mut others = lines.iter().copied();
    let first = events
        .first()
        .copied()
        .or_else(|| others.find(|line| line.contains(char::is_alphanumeric) && !is_heading(line)));
    let first = first.unwrap_or_default();
    let first = first.trim_start_matches(|letter: char| {
        letter == '-' || letter == '#' || letter.is_whitespace()
    });
    let first = without_ids(first);
    match events.len() {
        0 | 1 => first,
        count => format!("{first} · {} more", count - 1),
    }
}

/// `text` without the ids in brackets after what they are of.
fn without_ids(text: &str) -> String {
    let is_id = |part: &str| {
        part.len() == 36
            && part.char_indices().all(|(at, letter)| match at {
                8 | 13 | 18 | 23 => letter == '-',
                _ => letter.is_ascii_hexdigit(),
            })
    };
    let mut said = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('(') {
        let inside = &rest[open + 1..];
        match inside.find(')') {
            Some(close) if is_id(&inside[..close]) => {
                said.push_str(rest[..open].trim_end());
                rest = &inside[close + 1..];
            }
            _ => {
                said.push_str(&rest[..=open]);
                rest = inside;
            }
        }
    }
    said.push_str(rest);
    said.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_update_is_told_by_what_happened_first() {
        let update = "[Workflow update]\n\
            - Step \"Build\" finished (1b2c3d4e-0000-4000-8000-000000000001)\n\
            - Step \"Test\" started\n- Step \"Lint\" started\n\nThe agent wrote:\n- not an event";
        assert_eq!(first_event(update), "Step \"Build\" finished · 2 more");
        assert_eq!(
            first_event("Context for you\n[Mission update]\n- All done (yes)"),
            "All done (yes)"
        );
        assert_eq!(
            first_event("\n## Begin with the plan\nand go on"),
            "Begin with the plan"
        );
        assert_eq!(first_event(""), "");
    }
}
