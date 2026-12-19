//! Keep the release-note grammar and plain-text code spans in sync with
//! changelog.ts. No link, markup, provider or script interpreter is involved.
use jiff::civil::Date;
use std::{cmp::Ordering, sync::OnceLock};

pub(super) struct Group {
    pub title: &'static str,
    pub items: Vec<String>,
}

pub(super) struct Release {
    pub version: &'static str,
    pub date: Date,
    pub summary: String,
    pub groups: Vec<Group>,
}

pub(super) fn bundled() -> Result<&'static [Release], ()> {
    static RELEASES: OnceLock<Result<Vec<Release>, ()>> = OnceLock::new();
    RELEASES
        .get_or_init(|| parse(include_str!("../../../../CHANGELOG.md")))
        .as_deref()
        .map_err(|_| ())
}

fn numbers(version: &str) -> impl Iterator<Item = (usize, &str)> {
    version.split('.').map(|part| (part.len(), part))
}
fn heading(text: &'static str) -> Result<(&'static str, Date), ()> {
    let (version, date) = text.split_once(" - ").ok_or(())?;
    if numbers(version).count() != 3
        || numbers(version).any(|(len, part)| {
            len == 0
                || (len > 1 && part.starts_with('0'))
                || !part.bytes().all(|b| b.is_ascii_digit())
        })
    {
        return Err(());
    }
    let parsed = date.parse::<Date>().map_err(|_| ())?;
    if date.len() != 10 || date != parsed.to_string() {
        return Err(());
    }
    Ok((version, parsed))
}
fn parse(text: &'static str) -> Result<Vec<Release>, ()> {
    let mut releases: Vec<Release> = Vec::new();
    let mut continuing = false;
    for raw in text.lines() {
        let line = raw.trim_end();
        let more = continuing;
        continuing = false;
        if line.is_empty() {
            continue;
        }
        if let Some(note) = line.strip_prefix("## ") {
            let (version, date) = heading(note)?;
            if releases.last().is_some_and(|old| {
                numbers(version).cmp(numbers(old.version)) != Ordering::Less || date > old.date
            }) {
                return Err(());
            }
            releases.push(Release {
                version,
                date,
                summary: String::new(),
                groups: Vec::new(),
            });
        } else if let Some(raw_title) = line.strip_prefix("### ") {
            let release = releases.last_mut().ok_or(())?;
            let title = raw_title.trim();
            if !matches!(
                title,
                "Added" | "Changed" | "Deprecated" | "Removed" | "Fixed" | "Security"
            ) || release.groups.iter().any(|g| g.title == title)
            {
                return Err(());
            }
            release.groups.push(Group {
                title,
                items: Vec::new(),
            });
        } else if let Some(item) = line.strip_prefix("- ") {
            let group = releases
                .last_mut()
                .and_then(|release| release.groups.last_mut())
                .ok_or(())?;
            group.items.push(item.trim().to_owned());
            continuing = true;
        } else if line.starts_with(char::is_whitespace) {
            if !more {
                return Err(());
            }
            let item = releases
                .last_mut()
                .and_then(|release| release.groups.last_mut())
                .and_then(|group| group.items.last_mut())
                .ok_or(())?;
            item.push(' ');
            item.push_str(line.trim());
            continuing = true;
        } else if let Some(release) = releases.last_mut() {
            if line.starts_with('#') || !release.groups.is_empty() {
                return Err(());
            }
            if !release.summary.is_empty() {
                release.summary.push(' ');
            }
            release.summary.push_str(line.trim());
        }
    }
    if releases
        .iter()
        .any(|r| r.groups.is_empty() || r.groups.iter().any(|g| g.items.is_empty()))
    {
        return Err(());
    }
    Ok(releases)
}

pub(super) fn spans(item: &str) -> Vec<(&str, bool)> {
    if !item
        .bytes()
        .filter(|b| *b == b'`')
        .count()
        .is_multiple_of(2)
    {
        return vec![(item, false)];
    }
    item.split('`')
        .enumerate()
        .filter(|(_, piece)| !piece.is_empty())
        .map(|(i, piece)| (piece, i % 2 == 1))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compiled_history_is_valid_and_ordered() {
        let notes = bundled().unwrap();
        assert!(notes.len() > 5);
        assert!(notes.iter().any(|r| r.version == "1.5.9"));
        assert!(notes.windows(2).all(|w| w[0].date >= w[1].date));
    }
    #[test]
    fn joined_items_and_lone_backticks_match_the_release_script() {
        let input = "# Notes\r\n## 1.10.2 - 2024-02-29\r\nShort\r\nsummary\r\n### Added\r\n- A `code`\r\n  sample\r\n## 1.9.3 - 2024-02-28\r\n### Fixed\r\n- Older";
        let notes = parse(input).unwrap();
        assert_eq!(notes[0].summary, "Short summary");
        assert_eq!(notes[0].groups[0].items[0], "A `code` sample");
        assert_eq!(
            spans("ordinary <em> `code` 🇨🇦"),
            vec![("ordinary <em> ", false), ("code", true), (" 🇨🇦", false)]
        );
        assert_eq!(spans("x `y `z`"), vec![("x `y `z`", false)]);
    }
    #[test]
    fn malformed_history_is_rejected_instead_of_mixing_sections() {
        for input in [
            "## 1.1.1 - 2024-02-29\n### Fix\n- Item",
            "## 1.2.3 - 2024-02-29\n### Fixed\n- One\n### Fixed\n- Other",
            "## 01.2.3 - 2024-02-29\n### Added\n- One",
            "## 2.2.3 - 2023-02-29\n### Added\n- One",
            "## 2.2.3 - 2024-02-28\n### Added\n- One\n\n  Orphan",
            "## 2.2.3 - 2024-02-28\n### Added\n- One\n## 2.2.2 - 2024-02-29\n### Fixed\n- Two",
            "## 2.2.3 - 2024-02-28\n### Added\n- One\n## 2.2.4 - 2024-02-28\n### Fixed\n- Two",
            "## 2.2.3 - 2024-02-28\n### Added\n### Changed\n- Fix",
        ] {
            assert!(parse(input).is_err(), "{input}");
        }
    }
}
