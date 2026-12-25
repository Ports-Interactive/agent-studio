//! Paths as the folder dialog shows and takes them (src/lib/folders.ts), of either kind of system,
//! whatever this one is.
use super::Entry;

/// A folder on the way to another: its name, and its own path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub name: String,
    pub path: String,
}

/// The letter of the drive a path begins at.
fn drive(path: &str) -> Option<char> {
    let mut letters = path.chars();
    let letter = letters.next().filter(char::is_ascii_alphabetic)?;
    let colon = letters.next() == Some(':');
    let ends = letters.next().is_none_or(|next| matches!(next, '\\' | '/'));
    (colon && ends).then_some(letter)
}

fn is_windows(path: &str) -> bool {
    drive(path).is_some() || path.starts_with("\\\\")
}

fn is_separator(letter: char) -> bool {
    matches!(letter, '\\' | '/')
}

/// Whether `text` names a folder from its root: a POSIX one, a drive's or a share's.
pub fn is_absolute(text: &str) -> bool {
    let text = text.trim();
    let share = text.strip_prefix("\\\\").is_some_and(|rest| {
        let server = rest.find(is_separator);
        server.is_some_and(|server| server > 0)
    });
    text.starts_with('/') || drive(text).is_some() || share
}

/// `text` with `~` as the home folder, where that is known.
pub fn expand_home(text: &str, home: Option<&str>) -> String {
    let text = text.trim();
    let within = text
        .strip_prefix('~')
        .filter(|rest| rest.is_empty() || rest.starts_with(is_separator));
    let (Some(home), Some(within)) = (home, within) else {
        return text.to_owned();
    };
    let within = within.trim_start_matches(is_separator);
    if within.is_empty() {
        return home.to_owned();
    }
    let separator = if is_windows(home) { '\\' } else { '/' };
    format!("{}{separator}{within}", home.trim_end_matches(is_separator))
}

/// The folders on the way to `path`, its root first, which keeps its own spelling.
pub fn segments(path: &str) -> Vec<Segment> {
    let path = path.trim();
    if path.is_empty() {
        return Vec::new();
    }
    let alone = |path: &str| Segment {
        name: path.to_owned(),
        path: path.to_owned(),
    };
    let from = |root: String, parts: &mut dyn Iterator<Item = &str>, separator: char| {
        let mut segments = vec![alone(&root)];
        for part in parts.filter(|part| !part.is_empty()) {
            let before = &segments.last().expect("it has a root").path;
            let path = format!("{}{separator}{part}", before.trim_end_matches(separator));
            segments.push(Segment {
                name: part.to_owned(),
                path,
            });
        }
        segments
    };
    if let Some(rest) = path.strip_prefix("\\\\") {
        let mut parts = rest.split(is_separator).filter(|part| !part.is_empty());
        let (Some(server), Some(share)) = (parts.next(), parts.next()) else {
            return vec![alone(path)];
        };
        return from(format!("\\\\{server}\\{share}"), &mut parts, '\\');
    }
    if let Some(letter) = drive(path) {
        let root = format!("{}:\\", letter.to_ascii_uppercase());
        let mut segments = from(root, &mut path[2..].split(is_separator), '\\');
        // A drive is called by its letter, though its path ends as that of a root does.
        segments[0].name.truncate(2);
        return segments;
    }
    if path.starts_with('/') {
        return from("/".into(), &mut path.split('/'), '/');
    }
    vec![alone(path)]
}

/// The folders to show, by their places in `entries`: hidden ones only where asked for, and those
/// named by `query`, the names that start with it first.
pub fn filtered(entries: &[Entry], query: &str, hidden: bool) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    let shown = entries.iter().enumerate();
    let shown = shown.filter(|(_, entry)| hidden || !entry.hidden);
    if query.is_empty() {
        return shown.map(|(at, _)| at).collect();
    }
    let mut starts = Vec::new();
    let mut has = Vec::new();
    for (at, entry) in shown {
        let name = entry.name.to_lowercase();
        if name.starts_with(&query) {
            starts.push(at);
        } else if name.contains(&query) {
            has.push(at);
        }
    }
    starts.append(&mut has);
    starts
}

/// What a folder holds, in a few words.
pub fn described(entries: &[Entry]) -> String {
    let count = |test: fn(&Entry) -> bool| entries.iter().filter(|entry| test(entry)).count();
    let named = |count: usize, one: &str, more: &str| {
        format!("{count} {}", if count == 1 { one } else { more })
    };
    let hidden = count(|entry| entry.hidden);
    let mut parts = vec![named(entries.len() - hidden, "folder", "folders")];
    if hidden > 0 {
        parts.push(format!("{hidden} hidden"));
    }
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(path: &str) -> Vec<(String, String)> {
        let named = |segment: Segment| (segment.name, segment.path);
        segments(path).into_iter().map(named).collect()
    }

    fn pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        let owned = |(name, path): &(&str, &str)| (name.to_string(), path.to_string());
        pairs.iter().map(owned).collect()
    }

    #[test]
    fn paths_of_every_system_split_into_the_folders_on_the_way() {
        assert_eq!(
            split(r"C:\Users\dev\Projects"),
            pairs(&[
                (r"C:\", r"C:\"),
                ("Users", r"C:\Users"),
                ("dev", r"C:\Users\dev"),
                ("Projects", r"C:\Users\dev\Projects"),
            ])
        );
        assert_eq!(
            split("c:/mixed/slashes/"),
            pairs(&[
                (r"C:\", r"C:\"),
                ("mixed", r"C:\mixed"),
                ("slashes", r"C:\mixed\slashes"),
            ])
        );
        assert_eq!(
            split("/home/test"),
            pairs(&[("/", "/"), ("home", "/home"), ("test", "/home/test")])
        );
        assert_eq!(split("/"), pairs(&[("/", "/")]));
        assert_eq!(
            split(r"\\server\share\team"),
            pairs(&[
                (r"\\server\share", r"\\server\share"),
                ("team", r"\\server\share\team"),
            ])
        );
        assert!(split("  ").is_empty());
        assert_eq!(split("relative/path").len(), 1);
    }

    #[test]
    fn absolute_paths_and_the_home_folder_are_told_apart() {
        for path in ["/home/test", r" C:\Projects ", "d:/work", r"\\nas\share"] {
            assert!(is_absolute(path), "{path}");
        }
        for path in ["studio", "~/studio", "", "C:work", r"\\nas"] {
            assert!(!is_absolute(path), "{path}");
        }
        let home = |text: &str, home: &str| expand_home(text, Some(home));
        assert_eq!(home("~/studio", "/home/test"), "/home/test/studio");
        assert_eq!(home("~", "/home/test/"), "/home/test/");
        assert_eq!(
            home(r"~\Projects", r"C:\Users\dev"),
            r"C:\Users\dev\Projects"
        );
        assert_eq!(home("~other", "/home/test"), "~other");
        assert_eq!(expand_home("~/studio", None), "~/studio");
        assert_eq!(home("/absolute", "/home/test"), "/absolute");
    }

    #[test]
    fn folders_are_listed_by_what_was_typed() {
        let entry = |name: &str, hidden: bool, repository: bool| Entry {
            name: name.to_owned().into(),
            path: format!("/r/{name}").into(),
            hidden,
            repository,
        };
        let entries = [
            entry(".git", true, false),
            entry("archive", false, false),
            entry("studio", false, true),
            entry("my-studio-fork", false, false),
        ];
        assert_eq!(filtered(&entries, "", false), [1, 2, 3]);
        assert_eq!(filtered(&entries, "", true), [0, 1, 2, 3]);
        assert_eq!(filtered(&entries, " STUD ", false), [2, 3]);
        assert!(filtered(&entries, "git", false).is_empty());
        assert_eq!(filtered(&entries, "git", true), [0]);
        assert_eq!(described(&entries), "4 folders · 1 repository · 1 hidden");
        assert_eq!(described(&entries[1..2]), "1 folder");
        assert_eq!(described(&[]), "0 folders");
    }
}
