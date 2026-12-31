//! What the tour finds and does not go to or press, each with why: a test never passes on something it did not look at, so
//! one more fails, and so does one that is come to by now.
use super::tour::plain;
use std::{collections::BTreeMap, fmt::Write as _};

/// What these do shows in no window of a test. Known by its box and its name, and not pressed.
pub const ELSEWHERE: &[(&str, &str, &str)] = &[
    (
        ".pv-bar",
        "Load again",
        "a page of the web, which nobody has here",
    ),
    (
        ".head",
        "Load again",
        "a page of the web, which nobody has here",
    ),
    (".m3-bar", "", "a model shows in a page of the web"),
    (".sound", "", "a sound is played by a page of the web"),
    (".film-start", "", "a film is played by a page of the web"),
    (
        ".waits",
        "Retry",
        "a page of the web, which nobody has here",
    ),
    ("", "GitHub", "the browser of the computer"),
    ("", "Open the page again", "the browser of the computer"),
    ("", "Open the sign-in page", "the browser of the computer"),
    ("", "Restart to update", "the app ends"),
    ("", "Restart", "the app ends"),
    ("", "Show in its folder", "a window of the system's"),
];

/// The places and controls that could not be gone to or pressed, by some of how a fault calls them without the numbers in
/// it, and why.
const UNREACHED: &[(&str, &str)] = &[
    (
        "passing > the other button",
        "what passes there is gone by then",
    ),
    (
        "that are gone, #K in # folders > The context of",
        "what an agent proposes takes its place a moment later",
    ),
    // A second walk does not come to these, and nobody has looked into why.
    (
        "the other button > Worktree (on)",
        "found once and not again",
    ),
    (
        "the other button > ·, remote (on)",
        "found once and not again",
    ),
    (
        "the other button > ·, Gemini (on)",
        "found once and not again",
    ),
    ("longruns > Run the · npx", "found once and not again"),
    ("Browse > old", "found once and not again"),
    ("sides > #s $#.# > ", "found once and not again"),
];

/// What of `lost` is not known to be, and what of that is not lost any more.
pub fn told(lost: &BTreeMap<String, String>) -> String {
    let is_known = |place: &str| {
        UNREACHED
            .iter()
            .any(|(own, _)| plain_of(place).contains(own))
    };
    let mut told = String::new();
    let unknown: Vec<_> = lost.iter().filter(|(place, _)| !is_known(place)).collect();
    if !unknown.is_empty() {
        let _ = writeln!(
            told,
            "{} places and controls could not be gone to or pressed, so nothing held them to a rule. Have the tour come to \
             them, or write in rules/lost.rs why it cannot:",
            unknown.len()
        );
        for (place, why) in unknown {
            let _ = writeln!(told, "  {}: {why}", plain_of(place));
        }
    }
    if std::env::var_os("RULES_AT").is_none() {
        let is_lost = |own: &str| lost.keys().any(|place| plain_of(place).contains(own));
        for (own, _) in UNREACHED.iter().filter(|(own, _)| !is_lost(own)) {
            let _ = writeln!(
                told,
                "The tour comes to {own:?} by now. Take it out of rules/lost.rs."
            );
        }
    }
    told
}

/// `place` without the numbers and ids in it.
fn plain_of(place: &str) -> String {
    let parts = place.split(" > ").map(plain);
    parts.collect::<Vec<_>>().join(" > ")
}
