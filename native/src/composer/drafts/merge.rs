//! Two versions of a draft put together, as every device does it (`mergeDrafts` and
//! `mergeDraftImages` in src/lib/drafts.ts), so that all of them come to the same.
use crate::composer::images::Attached;
use gpui_kit::SharedString;
use std::collections::HashSet;

/// `first` with `then` after it, a line between them.
pub(super) fn follow(first: &str, then: &str) -> String {
    match then.trim().is_empty() {
        true => first.trim_end().to_owned(),
        false => format!("{}\n\n{}", first.trim_end(), then.trim_start()),
    }
}

/// A draft's text after two devices changed it before either saw what the other did. `before` is
/// what both had, unless this one no longer knows. A change only one made stands; of two, both
/// texts stay, theirs first, unless one holds the other. Where one put a text ahead of what both
/// had, as this does and a queued message taken back does, what the other made of that follows it,
/// which is nothing once it was sent.
pub fn texts(before: Option<&str>, theirs: &str, mine: &str) -> String {
    if Some(mine) == before || mine == theirs {
        return theirs.to_owned();
    }
    if Some(theirs) == before {
        return mine.to_owned();
    }
    let tail = before.map(str::trim).filter(|before| !before.is_empty());
    if let Some(tail) = tail.map(|before| format!("\n\n{before}")) {
        for (ahead, other) in [(theirs.trim_end(), mine), (mine.trim_end(), theirs)] {
            if let Some(ahead) = ahead.strip_suffix(tail.as_str()) {
                return follow(ahead, other);
            }
        }
    }
    if theirs.contains(mine.trim()) {
        return theirs.to_owned();
    }
    if mine.contains(theirs.trim()) {
        return mine.to_owned();
    }
    follow(theirs, mine)
}

/// A draft's images after two devices changed it before either saw what the other did. `before`
/// names those both had, unless this one no longer knows. One that either attached stays, theirs
/// first, and one that either removed, or sent, goes.
pub fn images(
    before: Option<&[SharedString]>,
    theirs: &[Attached],
    mine: &[Attached],
) -> Vec<Attached> {
    let ids = |images: &[Attached]| -> HashSet<SharedString> {
        images.iter().map(|image| image.id.clone()).collect()
    };
    let had: HashSet<SharedString> = before.unwrap_or_default().iter().cloned().collect();
    let (there, here) = (ids(theirs), ids(mine));
    let kept = theirs
        .iter()
        .filter(|image| here.contains(&image.id) || !had.contains(&image.id));
    let added = mine
        .iter()
        .filter(|image| !there.contains(&image.id) && !had.contains(&image.id));
    kept.chain(added).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> Attached {
        Attached {
            id: crate::model::new_id(),
            name: name.to_owned().into(),
            ..Attached::default()
        }
    }

    #[test]
    fn images_two_devices_attached_stay_and_removed_ones_go() {
        let [a, b, c, d] = ["a", "b", "c", "d"].map(named);
        let of = |both: Option<Vec<&Attached>>, theirs: Vec<&Attached>, mine: Vec<&Attached>| {
            let owned = |images: Vec<&Attached>| images.into_iter().cloned().collect::<Vec<_>>();
            let ids: Option<Vec<_>> =
                both.map(|both| both.into_iter().map(|image| image.id.clone()).collect());
            let merged = images(ids.as_deref(), &owned(theirs), &owned(mine));
            merged
                .iter()
                .map(|image| image.name.as_ref())
                .collect::<String>()
        };
        assert_eq!(of(Some(vec![]), vec![&a], vec![&b]), "ab");
        assert_eq!(of(Some(vec![&a]), vec![&a, &c], vec![&a, &d]), "acd");
        assert_eq!(of(Some(vec![&a, &b]), vec![&b], vec![&a, &b]), "b");
        assert_eq!(of(Some(vec![&a, &b]), vec![&a, &b], vec![&a]), "a");
        assert_eq!(of(Some(vec![&a, &b]), vec![], vec![&a, &b, &c]), "c");
        assert_eq!(of(Some(vec![&a, &b]), vec![&a, &c], vec![&b, &d]), "cd");
        // Where this device no longer knows what both had, none is lost.
        assert_eq!(of(None, vec![&a], vec![&b]), "ab");
        assert_eq!(of(None, vec![&a, &b], vec![&b, &c]), "abc");
    }

    #[test]
    fn two_texts_written_at_once_both_stay() {
        let before = Some("Before");
        for (both, theirs, mine, left) in [
            // What only one of them changed stands.
            (before, "Theirs", "Before", "Theirs"),
            (before, "Before", "Mine", "Mine"),
            (before, "", "Before", ""),
            (before, "Same", "Same", "Same"),
            // Of two changes both stay, theirs first, unless one holds the other.
            (
                Some(""),
                "On the phone",
                "Typed here",
                "On the phone\n\nTyped here",
            ),
            (before, "Theirs\n", "\n Mine ", "Theirs\n\nMine "),
            (
                Some("Fix"),
                "Fix the login bug",
                "Fix the login",
                "Fix the login bug",
            ),
            (
                Some("Fix"),
                "Fix the login",
                "Fix the login bug ",
                "Fix the login bug ",
            ),
            // One cleared by one gives way to what the other wrote.
            (before, "", "Before and after", "Before and after"),
            (before, "Before and after", "", "Before and after"),
            // So they do where this device no longer knows what both had.
            (None, "Theirs", "Mine", "Theirs\n\nMine"),
            (None, "Theirs", "", "Theirs"),
            (None, "Same", "Same", "Same"),
            // A text put ahead of what both had stays ahead of what the other made of that.
            (
                before,
                "Queued\n\nBefore",
                "Before and after ",
                "Queued\n\nBefore and after ",
            ),
            (
                before,
                "Before and after",
                "Queued\n\nBefore",
                "Queued\n\nBefore and after",
            ),
            (
                before,
                "One\n\nBefore",
                "Two\n\nBefore",
                "One\n\nTwo\n\nBefore",
            ),
            // What the other sent does not come back with it.
            (before, "Queued\n\nBefore", "", "Queued"),
            (before, "", "Queued\n\nBefore", "Queued"),
        ] {
            assert_eq!(
                texts(both, theirs, mine),
                left,
                "{both:?} {theirs:?} {mine:?}"
            );
        }
    }
}
