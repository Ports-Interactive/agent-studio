//! CHANGELOG.md as the build holds it: each release, newest first, with what it changed
//! (src/lib/changelog.ts, whose checks keep the file to its format).
use gpui_kit::SharedString;

const TEXT: &str = include_str!("../../../CHANGELOG.md");

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Release {
    pub version: SharedString,
    /// Its day, as 2026-12-21.
    pub date: SharedString,
    pub summary: String,
    pub groups: Vec<Group>,
}

/// What was Added, Changed or Fixed.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Group {
    pub title: SharedString,
    pub changes: Vec<String>,
}

/// The releases this build knows, itself the newest. Reading them takes a moment.
pub(super) fn read() -> Vec<Release> {
    parse(TEXT)
}

/// Goes on with a sentence begun on the line before.
fn go_on(text: &mut String, line: &str) {
    if !text.is_empty() {
        text.push(' ');
    }
    text.push_str(line);
}

fn parse(text: &str) -> Vec<Release> {
    let mut releases: Vec<Release> = Vec::new();
    for line in text.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            let (version, date) = heading.split_once(" - ").unwrap_or((heading, ""));
            releases.push(Release {
                version: version.trim().to_owned().into(),
                date: date.trim().to_owned().into(),
                ..Release::default()
            });
            continue;
        }
        // What comes before the first release says what the file is.
        let Some(release) = releases.last_mut() else {
            continue;
        };
        if let Some(title) = line.strip_prefix("### ") {
            release.groups.push(Group {
                title: title.trim().to_owned().into(),
                changes: Vec::new(),
            });
            continue;
        }
        let words = line.trim();
        match (release.groups.last_mut(), line.strip_prefix("- ")) {
            _ if words.is_empty() => {}
            (Some(group), Some(change)) => group.changes.push(change.trim().to_owned()),
            (Some(group), None) => {
                if let Some(change) = group.changes.last_mut() {
                    go_on(change, words);
                }
            }
            (None, _) => go_on(&mut release.summary, words),
        }
    }
    releases
}

/// A change's words and its code, which stands between backticks (`codeSpans`).
pub(super) fn code_spans(text: &str) -> Vec<(&str, bool)> {
    let parts: Vec<&str> = text.split('`').collect();
    // One left open stays a backtick.
    if parts.len().is_multiple_of(2) {
        return vec![(text, false)];
    }
    let spans = parts.into_iter().enumerate();
    spans
        .map(|(at, part)| (part, at % 2 == 1))
        .filter(|(part, _)| !part.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_is_read_with_its_summary_and_changes() {
        let text = "# Changelog\r\n\r\nWhat this is.\r\n\r\n## 1.1.0 - 2026-09-24\r\n\r\nA summary\r\non two lines.\r\n\r\n### Added\r\n\r\n- One\r\n  that goes on\r\n- `Two`\r\n\r\n### Fixed\r\n\r\n- Three\r\n\r\n## 1.0.0 - 2026-09-01\r\n\r\n### Changed\r\n\r\n- Four\r\n";
        let releases = parse(text);
        assert_eq!(releases.len(), 2);
        let first = &releases[0];
        assert_eq!((&*first.version, &*first.date), ("1.1.0", "2026-09-24"));
        assert_eq!(first.summary, "A summary on two lines.");
        assert_eq!(first.groups[0].changes, ["One that goes on", "`Two`"]);
        assert_eq!(&*first.groups[1].title, "Fixed");
        assert_eq!(releases[1].groups[0].changes, ["Four"]);
    }

    #[test]
    fn the_app_brings_every_release_and_says_what_each_changed() {
        let releases = read();
        assert_eq!(releases.len(), TEXT.matches("\n## ").count());
        assert_eq!(&*releases[0].version, crate::identity::VERSION);
        for release in &releases {
            assert!(crate::format::parse(&format!("{}T00:00:00Z", release.date)).is_some());
            assert!(!release.groups.is_empty(), "{}", release.version);
            assert!(release.groups.iter().all(|group| !group.changes.is_empty()));
        }
    }

    #[test]
    fn code_stands_between_backticks() {
        assert_eq!(
            code_spans("Run `npm test`, then"),
            [("Run ", false), ("npm test", true), (", then", false)]
        );
        assert_eq!(code_spans("`a` b"), [("a", true), (" b", false)]);
        assert_eq!(code_spans("a ` b"), [("a ` b", false)]);
    }
}
