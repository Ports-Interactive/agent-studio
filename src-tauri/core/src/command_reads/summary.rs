//! What a command looked at in a line (src/lib/read-summary.ts): the files it read with their lines,
//! what it searched for and where, the folders it listed and what it asked Git. Paths show their last
//! part, with … for the folders before it (requested 2026-12-26: "instead of showing the full path
//! show only the last part (or with the start ellipsed)"), and whole where the pointer rests.
use super::{Act, Lines, Look, Reads};

/// A stretch of the line, `quiet` where it only stands between names, as the numbers of lines do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub text: String,
    pub quiet: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub said: Vec<Said>,
    /// What was looked at with whole paths, a line each.
    pub whole: String,
}

impl Summary {
    /// The line as plain text.
    pub fn text(&self) -> String {
        self.said.iter().map(|own| own.text.as_str()).collect()
    }
}

/// How much of what a search looks for a line shows.
const TEXT: usize = 40;

fn has_drive(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() > 1
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && bytes.get(2).is_none_or(|c| *c == b'/')
}

/// A path as the rest of the chat names it, with its slashes: Git Bash's `/c/work` and WSL's
/// `/mnt/c/work` are `C:/work` where the chat works on Windows.
fn local(path: &str, folder: Option<&str>) -> String {
    let slashed = path.replace('\\', "/");
    let slashed = match slashed.strip_prefix("./") {
        Some(rest) => rest.to_owned(),
        None => slashed,
    };
    let windows = folder.is_some_and(|folder| has_drive(&folder.replace('\\', "/")));
    let own = slashed.strip_prefix("/mnt/").or(slashed.strip_prefix('/'));
    let drive = own.filter(|_| windows).and_then(|own| {
        let letter = own.chars().next().filter(char::is_ascii_alphabetic)?;
        let rest = &own[1..];
        (rest.is_empty() || rest.starts_with('/')).then_some((letter, rest))
    });
    match drive {
        Some((letter, "")) => format!("{}:/", letter.to_ascii_uppercase()),
        Some((letter, rest)) => format!("{}:{rest}", letter.to_ascii_uppercase()),
        None => slashed,
    }
}

/// A path within the chat's folder, or whole where it lies elsewhere.
pub fn path_within(path: &str, folder: Option<&str>) -> String {
    let own = local(path, folder);
    let base = folder.map(|folder| folder.replace('\\', "/"));
    let base = base.as_deref().map(|base| base.trim_end_matches('/'));
    let Some(base) = base.filter(|base| !base.is_empty()) else {
        return own;
    };
    let windows = has_drive(base);
    let begins = own.get(..base.len()).is_some_and(|start| match windows {
        true => start.to_lowercase() == base.to_lowercase(),
        false => start == base,
    });
    match own.get(base.len()..).filter(|_| begins) {
        Some("") => ".".into(),
        Some(rest) if rest.starts_with('/') => rest[1..].to_owned(),
        _ => own,
    }
}

/// A path that tells one file from another, however it was written.
pub fn path_key(path: &str, folder: Option<&str>) -> String {
    let own = path_within(path, folder);
    let windows = has_drive(&own)
        || own.starts_with("//")
        || folder.is_some_and(|folder| has_drive(&folder.replace('\\', "/")));
    if windows {
        own.to_lowercase()
    } else {
        own
    }
}

/// The files a command read, or the folders it listed, by their keys.
pub fn look_keys(reads: &Reads, act: Act, folder: Option<&str>) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    let own = reads.looks.iter().filter(|look| look.act == act);
    for path in own.filter_map(|look| look.path.as_deref()) {
        let key = path_key(path, folder);
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Whether a name says by itself what it is: a file's, no folder's, and none that many files share.
fn tells(name: &str) -> bool {
    const SHARED: [&str; 14] = [
        "mod", "lib", "main", "tests", "index", "page", "layout", "route", "types", "utils",
        "__init__", "readme", "skill", "claude",
    ];
    const PACKAGES: [&str; 2] = ["package", "cargo"];
    let Some((stem, end)) = name.rsplit_once('.') else {
        return false;
    };
    let is_file =
        !stem.is_empty() && !end.is_empty() && end.bytes().all(|c| c.is_ascii_alphanumeric());
    let low = stem.to_lowercase();
    let shared = SHARED.contains(&low.as_str()) || PACKAGES.contains(&low.as_str());
    let shared = shared && end.bytes().all(|c| c.is_ascii_alphabetic());
    is_file && !name.contains('*') && !shared && !name.starts_with('+')
}

/// The end of a path: its last folder and its name, after … where more stands before them. All of a
/// path that is no longer than that shows.
pub fn short_path(path: &str, folder: Option<&str>) -> String {
    let own = path_within(path, folder);
    if own == "." {
        let folder = folder.map(|folder| folder.replace('\\', "/"));
        let name = folder
            .as_deref()
            .and_then(|folder| folder.rsplit('/').find(|own| !own.is_empty()));
        return name.unwrap_or(".").to_owned();
    }
    let mut ends = own.rmatch_indices('/').map(|(at, _)| at);
    match ends.nth(1) {
        // The folders before them are longer than what stands for them.
        Some(at) if own[..at].chars().count() > 3 => format!("…{}", &own[at..]),
        _ => own,
    }
}
/// The name alone where others stand beside it, with its folder where that says too little.
fn name(path: &str, among: &[&str], folder: Option<&str>) -> String {
    if among.len() < 2 {
        return short_path(path, folder);
    }
    let own = path_within(path, folder);
    if own == "." {
        return short_path(path, folder);
    }
    let alone = among
        .iter()
        .all(|other| *other == path || last(other) != last(path));
    if tells(last(&own)) && alone {
        return last(&own).to_owned();
    }
    match own.rmatch_indices('/').nth(1) {
        Some((at, _)) => own[at + 1..].to_owned(),
        None => own,
    }
}

/// Some lines of a file as a row names them: `1–30, 60–100`, `from 100`, `last 20 lines`.
pub fn lines_text(lines: &[Lines]) -> String {
    let lines = lines.iter().map(|(first, last)| match (*first, *last) {
        (-1, _) => "last line".to_owned(),
        (first, _) if first < 0 => format!("last {} lines", -first),
        (first, 0) => format!("from {first}"),
        (first, last) if first == last => first.to_string(),
        (first, last) => format!("{first}–{last}"),
    });
    lines.collect::<Vec<_>>().join(", ")
}

/// What a search looks for in quotes, on one line and no longer than some words.
fn quoted(text: &str, cut: bool) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let line = words.join(" ");
    match cut && line.chars().count() > TEXT {
        true => format!("\"{}…\"", line.chars().take(TEXT - 1).collect::<String>()),
        false => format!("\"{line}\""),
    }
}

/// Looks that say the same but for where.
#[derive(Default)]
struct Gathered<'a> {
    texts: Vec<&'a str>,
    paths: Vec<&'a str>,
}
/// Looks that say the same but for where, together, and then those of the same place.
fn gathered<'a>(looks: impl Iterator<Item = &'a Look>) -> Vec<Gathered<'a>> {
    let mut by_text: Vec<(&str, Vec<&str>)> = Vec::new();
    for look in looks {
        let text = look.text.as_deref().unwrap_or_default();
        let at = by_text.iter().position(|(known, _)| *known == text);
        let at = at.unwrap_or_else(|| {
            by_text.push((text, Vec::new()));
            by_text.len() - 1
        });
        let paths = &mut by_text[at].1;
        if let Some(path) = look.path.as_deref().filter(|path| !paths.contains(path)) {
            paths.push(path);
        }
    }
    let mut found: Vec<Gathered> = Vec::new();
    for (text, paths) in by_text {
        match found.iter_mut().find(|own| own.paths == paths) {
            Some(same) => same.texts.push(text),
            None => found.push(Gathered {
                texts: vec![text],
                paths,
            }),
        }
    }
    found
}

/// A summary as it is put together.
struct Says<'a> {
    summary: Summary,
    whole: Vec<String>,
    /// Every path it names.
    paths: Vec<&'a str>,
    folder: Option<&'a str>,
}
impl Says<'_> {
    fn say(&mut self, text: impl Into<String>, quiet: bool) {
        let text = text.into();
        self.summary.said.push(Said { text, quiet });
    }
    /// Begins something else, after what stands between two.
    fn next(&mut self) {
        if !self.summary.said.is_empty() {
            self.say(", ", true);
        }
    }
    fn names(&mut self, paths: &[&str]) {
        for (at, path) in paths.iter().enumerate() {
            if at > 0 {
                self.say(", ", true);
            }
            self.say(name(path, &self.paths, self.folder), false);
        }
    }
    fn within(&self, path: &str) -> String {
        path_within(path, self.folder)
    }
}

/// The line of what a command looked at, its paths within `folder`, or none where it names nothing.
pub fn summary(reads: &Reads, folder: Option<&str>) -> Option<Summary> {
    let mut paths: Vec<&str> = Vec::new();
    for path in reads.looks.iter().filter_map(|look| look.path.as_deref()) {
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    let mut says = Says {
        summary: Summary::default(),
        whole: Vec::new(),
        paths,
        folder,
    };
    let of = |act| reads.looks.iter().filter(move |look| look.act == act);
    let named = |act| of(act).filter_map(|look| Some((look, look.path.as_deref()?)));
    for (look, path) in named(Act::Read) {
        says.next();
        says.names(&[path]);
        let lines = lines_text(&look.lines);
        let whole = says.within(path);
        says.whole.push(match lines.is_empty() {
            true => whole,
            false => format!("{whole} {lines}"),
        });
        if !lines.is_empty() {
            says.say(format!(" {lines}"), true);
        }
    }
    for own in gathered(of(Act::Search)) {
        let texts: Vec<&str> = own
            .texts
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect();
        if texts.is_empty() && own.paths.is_empty() {
            continue;
        }
        says.next();
        for (at, text) in texts.iter().enumerate() {
            if at > 0 {
                says.say(", ", true);
            }
            says.say(quoted(text, true), false);
        }
        if !texts.is_empty() && !own.paths.is_empty() {
            says.say(" in ", true);
        }
        says.names(&own.paths);
        let sought: Vec<String> = texts.iter().map(|text| quoted(text, false)).collect();
        let places: Vec<String> = own.paths.iter().map(|path| says.within(path)).collect();
        let whole = [sought.join(", "), places.join(", ")];
        let whole: Vec<String> = whole.into_iter().filter(|own| !own.is_empty()).collect();
        says.whole.push(whole.join(" in "));
    }
    for (_, path) in named(Act::List) {
        says.next();
        says.names(&[path]);
        let whole = says.within(path);
        says.whole.push(whole);
    }
    for own in gathered(of(Act::Git)) {
        says.next();
        let asked: Vec<String> = own.texts.iter().map(|text| format!("git {text}")).collect();
        says.say(asked.join(", "), false);
        if !own.paths.is_empty() {
            says.say(" ", true);
        }
        says.names(&own.paths);
        let places: Vec<String> = own.paths.iter().map(|path| says.within(path)).collect();
        let whole = asked.into_iter().chain([places.join(" ")]);
        let whole: Vec<String> = whole.filter(|own| !own.is_empty()).collect();
        says.whole.push(whole.join(" "));
    }
    let Says {
        mut summary, whole, ..
    } = says;
    summary.whole = whole.join("\n");
    (!summary.said.is_empty()).then_some(summary)
}
