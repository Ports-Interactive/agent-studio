//! The files a reply or a chat edited (src/lib/file-changes.ts): what their recorded edits come to
//! together, which of them are the agent's own memory, and how their paths show. Nothing is read
//! from paths or guessed from prose: what was not recorded says so.
#[cfg(test)]
mod tests;

use crate::{
    format::name_order,
    model::{ActivityStatus, FileChanges, FilePatch, Hunk, Message},
};
use gpui_kit::SharedString;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ChangeKind {
    Added,
    #[default]
    Modified,
    Deleted,
    Renamed,
}

impl ChangeKind {
    pub fn of(kind: &str) -> Self {
        match kind {
            "added" => Self::Added,
            "deleted" => Self::Deleted,
            "renamed" => Self::Renamed,
            _ => Self::Modified,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Added => "Added",
            Self::Modified => "Edited",
            Self::Deleted => "Deleted",
            Self::Renamed => "Renamed",
        }
    }
}

/// A file, and what became of it (`FileSummary`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changed {
    pub path: SharedString,
    /// Where it was before, for one that moved.
    pub previous: Option<SharedString>,
    pub kind: ChangeKind,
    pub hunks: Vec<Hunk>,
    /// The same with the lines around them, as far as its edits told of these.
    pub around: Vec<Hunk>,
    /// Lines added and removed, where they are known.
    pub counts: Option<(u64, u64)>,
    /// Why there is no diff of it.
    pub unavailable: Option<&'static str>,
    /// What was done to it is undone.
    pub undone: bool,
}

impl Changed {
    /// What changed with what stands around it.
    pub fn shown(&self) -> &[Hunk] {
        match self.around.is_empty() {
            true => &self.hunks,
            false => &self.around,
        }
    }
}

/// What some replies did to files (`ChangeSummary`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changes {
    pub files: Vec<Changed>,
    /// An earlier release stopped recording them at a limit.
    pub limited: bool,
    /// Some reply recorded its edits, so none of them means that there was none.
    pub recorded: bool,
}

const INCOMPLETE: &str = "A complete diff was not recorded for this file.";
const DISCONTINUOUS: &str =
    "These edits do not form a continuous diff. Review the individual responses.";

// ── Paths ───────────────────────────────────────────────────────────────

/// A path with the slashes it shows with.
fn slashed(path: &str) -> String {
    let path = path.replace('\\', "/");
    match path.strip_prefix("./") {
        Some(rest) => rest.to_owned(),
        None => path,
    }
}

fn has_drive(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() > 2 && bytes[0].is_ascii_alphabetic() && &bytes[1..3] == b":/"
}

/// Whether a slashed path is of Windows, where names differ by more than their case.
fn is_windows(path: &str) -> bool {
    has_drive(path) || path.starts_with("//")
}

fn is_absolute(path: &str) -> bool {
    path.starts_with('/') || has_drive(path)
}

/// `path` within `base`, or whole where it lies elsewhere (`relativeFilePath`).
pub fn relative_path(path: &str, base: Option<&str>) -> String {
    let path = slashed(path);
    let Some(base) = base.filter(|base| !base.is_empty()) else {
        return path;
    };
    let base = format!("{}/", slashed(base).trim_end_matches('/'));
    let begins = path.get(..base.len()).is_some_and(|start| {
        start == base || (is_windows(&path) && start.eq_ignore_ascii_case(&base))
    });
    if begins {
        path[base.len()..].to_owned()
    } else {
        path
    }
}

/// What tells a reported path from another, whatever its slashes, and on Windows its case
/// (`filePathKey`).
pub fn path_key(path: &str) -> String {
    let path = slashed(path);
    if is_windows(&path) {
        path.to_lowercase()
    } else {
        path
    }
}

/// The project's folder, or else the one that several absolute paths share (`fileChangeBase`). The
/// root of a file alone is never guessed.
pub fn shared_folder<'a>(
    paths: impl Iterator<Item = &'a str>,
    project: Option<&str>,
) -> Option<String> {
    if let Some(project) = project.filter(|project| !project.is_empty()) {
        return Some(slashed(project).trim_end_matches('/').to_owned());
    }
    let mut seen = HashSet::new();
    let mut paths = paths.map(slashed).filter(|path| seen.insert(path.clone()));
    let first = paths.next().filter(|path| is_absolute(path))?;
    let windows = is_windows(&first);
    let folders = |path: &str| -> Vec<String> {
        let mut parts: Vec<String> = path.split('/').map(str::to_owned).collect();
        parts.pop();
        parts
    };
    let mut shared = folders(&first);
    let mut several = false;
    for path in paths {
        several = true;
        if !is_absolute(&path) || is_windows(&path) != windows {
            return None;
        }
        let same = |(a, b): &(&String, &String)| {
            a == b || (windows && a.to_lowercase() == b.to_lowercase())
        };
        let other = folders(&path);
        let length = shared.iter().zip(&other).take_while(same).count();
        shared.truncate(length);
    }
    // A drive, a root or a share alone tells nothing.
    let least = if first.starts_with("//") { 5 } else { 2 };
    (several && shared.len() >= least).then(|| shared.join("/"))
}

/// The folder of a slashed path in which an agent keeps its memory, if it lies in one: Claude's
/// auto memory in `projects/<project>/memory/` of its configuration, its sub-agents'
/// `agent-memory/` and `agent-memory-local/`, and Codex's `memories/`, in the CLIs' own folders
/// and in Agent Studio's separate profiles.
fn memory_folder(path: &str) -> Option<&str> {
    let parts: Vec<&str> = path.split('/').collect();
    let is = |at: usize, name: &str| {
        let part = parts.get(at);
        part.is_some_and(|part| part.eq_ignore_ascii_case(name))
    };
    // A project's key is its path with every other character a dash.
    let is_project = |at: usize| {
        let key = parts
            .get(at)
            .map(|part| part.as_bytes())
            .unwrap_or_default();
        let drive =
            key.first().is_some_and(u8::is_ascii_alphabetic) && key.get(1..3) == Some(b"--");
        (key.first() == Some(&b'-') || drive)
            && key
                .iter()
                .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
    };
    let is_profile = |at: usize, provider: &str| {
        is(at, "profiles")
            && is(at + 1, provider)
            && parts.get(at + 2).is_some_and(|id| !id.is_empty())
    };
    let is_agents = |at: usize| is(at, "agent-memory") || is(at, "agent-memory-local");
    let ends = (0..parts.len()).find_map(|at| {
        if is(at, "projects") && is_project(at + 1) && is(at + 2, "memory") {
            Some(at + 3)
        } else if is(at, ".claude") && is_agents(at + 1)
            || is(at, ".codex") && is(at + 1, "memories")
        {
            Some(at + 2)
        } else if is_profile(at, "claude") && is_agents(at + 3)
            || is_profile(at, "codex") && is(at + 3, "memories")
        {
            Some(at + 4)
        } else {
            None
        }
    })?;
    // The folder itself is no file in it.
    (ends < parts.len()).then(|| {
        let length: usize = parts[..ends].iter().map(|part| part.len() + 1).sum();
        &path[..length - 1]
    })
}

/// Whether a file is the agent's memory (`memoryFile`): one of a memory folder, or a CLAUDE.md or
/// CLAUDE.local.md, which Claude Code loads as memory wherever it is.
pub fn is_memory(path: &str) -> bool {
    let path = slashed(path);
    let name = path.rsplit('/').next().unwrap_or(&path);
    memory_folder(&path).is_some()
        || name.eq_ignore_ascii_case("claude.md")
        || name.eq_ignore_ascii_case("claude.local.md")
}

/// A changed file's path as its row shows it (`changedFilePath`): one of a memory folder within that
/// folder, any other within `base`.
pub fn shown_path(path: &str, base: Option<&str>) -> String {
    let path = slashed(path);
    match memory_folder(&path) {
        Some(folder) => path[folder.len() + 1..].to_owned(),
        None => relative_path(&path, base),
    }
}

/// The folder Files edited and Memories show their paths within (`changeBase`): the project's, or the
/// one that the paths outside memory folders share.
pub fn base<'a>(files: impl Iterator<Item = &'a Changed>, project: Option<&str>) -> Option<String> {
    let paths = files.filter(|file| memory_folder(&slashed(&file.path)).is_none());
    let paths = paths.flat_map(|file| file.previous.as_deref().into_iter().chain([&*file.path]));
    shared_folder(paths, project)
}

// ── What edits come to ──────────────────────────────────────────────────

/// A line of a diff without its sign, and whether a line break ends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Line<'a> {
    text: &'a str,
    ended: bool,
}

const NO_BREAK: &str = "\\ No newline at end of file";

/// A line of the file as its edits left it: one it had before them, by its place, or one they wrote.
#[derive(Clone, Copy, Debug)]
enum Token<'a> {
    Original(usize),
    Written(Line<'a>),
}

/// The lines of a hunk by their signs, or none when it is not the diff it says it is.
fn lines_of(hunk: &Hunk) -> Option<Vec<(u8, Line<'_>)>> {
    let mut lines: Vec<(u8, Line)> = Vec::with_capacity(hunk.lines.len());
    let (mut old, mut new) = (0, 0);
    for line in &hunk.lines {
        if *line == NO_BREAK {
            lines.last_mut()?.1.ended = false;
            continue;
        }
        let sign = *line.as_bytes().first()?;
        match sign {
            b' ' => (old, new) = (old + 1, new + 1),
            b'-' => old += 1,
            b'+' => new += 1,
            _ => return None,
        }
        let text = &line[1..];
        lines.push((sign, Line { text, ended: true }));
    }
    (old == hunk.old_lines && new == hunk.new_lines).then_some(lines)
}

fn encoded(sign: char, line: Line, lines: &mut Vec<SharedString>) {
    lines.push(format!("{sign}{}", line.text).into());
    if !line.ended {
        lines.push(NO_BREAK.into());
    }
}

/// An edit of a file, and its hunks where they tell what it did.
#[derive(Clone, Copy)]
struct Step<'a> {
    patch: &'a FilePatch,
    hunks: Option<&'a Vec<Hunk>>,
}

/// The file as it was before the first of its edits, as far as they tell, and as they left it. A
/// line nobody told of stands for itself, and is never made up.
#[derive(Default)]
struct Followed<'a> {
    tokens: Vec<Token<'a>>,
    /// How many lines it had, as far as the edits reached.
    length: usize,
    original: HashMap<usize, Line<'a>>,
}

impl<'a> Followed<'a> {
    /// Applies one hunk where it begins now. Answers why it does not fit.
    fn apply(&mut self, hunk: &'a Hunk, start: usize, existed: bool) -> Result<(), &'static str> {
        let lines = lines_of(hunk).ok_or(INCOMPLETE)?;
        let end = start + hunk.old_lines as usize;
        if !existed && end > self.tokens.len() {
            return Err(INCOMPLETE);
        }
        while self.tokens.len() < end {
            self.tokens.push(Token::Original(self.length));
            self.length += 1;
        }
        let mut at = start;
        let mut replacement = Vec::with_capacity(hunk.new_lines as usize);
        for (sign, line) in lines {
            if sign == b'+' {
                replacement.push(Token::Written(line));
                continue;
            }
            let token = self.tokens[at];
            at += 1;
            let fits = match token {
                Token::Original(place) => *self.original.entry(place).or_insert(line) == line,
                Token::Written(written) => written == line,
            };
            if !fits {
                return Err(DISCONTINUOUS);
            }
            if sign == b' ' {
                replacement.push(token);
            }
        }
        self.tokens.splice(start..end, replacement);
        Ok(())
    }

    /// Applies all of a file's edits, in their order. Answers whether it is there after them.
    fn follow(&mut self, steps: &[Step<'a>], existed: bool) -> Result<bool, &'static str> {
        let mut exists = existed;
        for step in steps {
            let kind = ChangeKind::of(&step.patch.kind);
            let hunks = step.hunks.ok_or(INCOMPLETE)?;
            if (kind == ChangeKind::Added) == exists {
                return Err(DISCONTINUOUS);
            }
            let (mut offset, mut end) = (0_i64, -1_i64);
            for hunk in hunks {
                // An empty side names the line it follows.
                let place = |start: u64, lines: u64| start as i64 - i64::from(lines > 0);
                let old = place(hunk.old_start, hunk.old_lines);
                let new = place(hunk.new_start, hunk.new_lines);
                if old < end || old < 0 || new != old + offset {
                    return Err(INCOMPLETE);
                }
                end = old + hunk.old_lines as i64;
                self.apply(hunk, (old + offset) as usize, existed)?;
                offset += hunk.new_lines as i64 - hunk.old_lines as i64;
            }
            exists = kind != ChangeKind::Deleted;
            if !exists && !self.tokens.is_empty() {
                return Err(INCOMPLETE);
            }
        }
        Ok(exists)
    }

    /// What differs between the file before its edits and after them, or none where a line that
    /// went is one nobody told of.
    fn hunks(&self) -> Option<Vec<Hunk>> {
        let mut hunks = Vec::new();
        let (mut old, mut new) = (0, 0);
        let mut written: Vec<Line> = Vec::new();
        let mut flush = |upto: usize, old: &mut usize, new: &mut usize, written: &mut Vec<Line>| {
            let removed: Option<Vec<Line>> = (*old..upto)
                .map(|at| self.original.get(&at).copied())
                .collect();
            let removed = removed?;
            // What is the same at either end was not changed, nor what a later reply put back.
            let same = |(a, b): &(&Line, &Line)| a == b;
            let first = removed.iter().zip(written.iter()).take_while(same).count();
            let (before, after) = (&removed[first..], &written[first..]);
            let backwards = before.iter().rev().zip(after.iter().rev());
            let last = backwards.take_while(same).count();
            let before = &before[..before.len() - last];
            let after = &after[..after.len() - last];
            if !before.is_empty() || !after.is_empty() {
                let mut lines = Vec::with_capacity(before.len() + after.len());
                before
                    .iter()
                    .for_each(|line| encoded('-', *line, &mut lines));
                after
                    .iter()
                    .for_each(|line| encoded('+', *line, &mut lines));
                hunks.push(Hunk {
                    old_start: (*old + first + usize::from(!before.is_empty())) as u64,
                    old_lines: before.len() as u64,
                    new_start: (*new + first + usize::from(!after.is_empty())) as u64,
                    new_lines: after.len() as u64,
                    lines,
                });
            }
            *new += written.len();
            *old = upto;
            written.clear();
            Some(())
        };
        for token in &self.tokens {
            match token {
                Token::Written(line) => written.push(*line),
                Token::Original(place) => {
                    flush(*place, &mut old, &mut new, &mut written)?;
                    old += 1;
                    new += 1;
                }
            }
        }
        flush(self.length, &mut old, &mut new, &mut written)?;
        Some(hunks)
    }
}

/// How many lines show around a change, as Git has it.
const AROUND: usize = 3;

impl Followed<'_> {
    /// `hunks` with the lines that stand around each, where some edit told of them. Those that touch are
    /// one.
    fn around(&self, hunks: &[Hunk]) -> Vec<Hunk> {
        // An empty side names the line it follows.
        let place = |start: u64, lines: u64| (start - u64::from(lines > 0)) as usize;
        let mut all: Vec<Hunk> = Vec::new();
        // The line after the last one told of, in the file as it was.
        let mut told = 0;
        for (at, hunk) in hunks.iter().enumerate() {
            let old = place(hunk.old_start, hunk.old_lines);
            let new = place(hunk.new_start, hunk.new_lines);
            let known = |at: usize| self.original.get(&at).copied();
            let mut before: Vec<Line> = (old.saturating_sub(AROUND).max(told)..old)
                .rev()
                .map_while(known)
                .collect();
            before.reverse();
            let end = old + hunk.old_lines as usize;
            let next = hunks.get(at + 1);
            let next = next.map_or(usize::MAX, |next| place(next.old_start, next.old_lines));
            let after: Vec<Line> = (end..(end + AROUND).min(next)).map_while(known).collect();
            let mut lines = Vec::with_capacity(before.len() + hunk.lines.len() + after.len());
            before
                .iter()
                .for_each(|line| encoded(' ', *line, &mut lines));
            lines.extend(hunk.lines.iter().cloned());
            after
                .iter()
                .for_each(|line| encoded(' ', *line, &mut lines));
            let same = (before.len() + after.len()) as u64;
            let from = old - before.len();
            match all.last_mut().filter(|_| from == told) {
                Some(last) => {
                    last.old_lines += hunk.old_lines + same;
                    last.new_lines += hunk.new_lines + same;
                    last.lines.extend(lines);
                }
                None => {
                    let start = |at: usize, lines: u64| (at + usize::from(lines > 0)) as u64;
                    let (old_lines, new_lines) = (hunk.old_lines + same, hunk.new_lines + same);
                    all.push(Hunk {
                        old_start: start(from, old_lines),
                        old_lines,
                        new_start: start(new - before.len(), new_lines),
                        new_lines,
                        lines,
                    });
                }
            }
            told = end + after.len();
        }
        all
    }
}

/// What the edits of one file come to together (`combine`), or none where they left it as it was.
fn combined(steps: &[Step]) -> Option<Changed> {
    let (first, last) = (steps.first()?.patch, steps.last()?.patch);
    let existed = ChangeKind::of(&first.kind) != ChangeKind::Added;
    let mut followed = Followed::default();
    let end = followed.follow(steps, existed);
    let previous = first.previous_path.as_ref().unwrap_or(&first.path);
    let moved = path_key(previous) != path_key(&last.path);
    let exists = end.unwrap_or(ChangeKind::of(&last.kind) != ChangeKind::Deleted);
    let kind = match (existed, exists) {
        (false, _) => ChangeKind::Added,
        (true, false) => ChangeKind::Deleted,
        _ if moved => ChangeKind::Renamed,
        _ => ChangeKind::Modified,
    };
    let file = Changed {
        path: last.path.clone(),
        previous: moved.then(|| previous.clone()),
        kind,
        ..Changed::default()
    };
    if !existed && end == Ok(false) {
        return None;
    }
    let hunks = end.and_then(|_| followed.hunks().ok_or(INCOMPLETE));
    let hunks = match hunks {
        Ok(hunks) => hunks,
        Err(why) => {
            return Some(Changed {
                unavailable: Some(why),
                ..file
            });
        }
    };
    if hunks.is_empty() && existed == exists && !moved {
        return None;
    }
    let sum = |lines: fn(&Hunk) -> u64| hunks.iter().map(lines).sum();
    Some(Changed {
        counts: Some((sum(|hunk| hunk.new_lines), sum(|hunk| hunk.old_lines))),
        around: followed.around(&hunks),
        hunks,
        ..file
    })
}

/// The files that calls of a reply saved before its edits were recorded say they edited: their names
/// are known, and what they were before is not.
fn unrecorded(message: &Message) -> Vec<FilePatch> {
    let edits = message.tools().filter(|tool| {
        tool.operation.as_deref() == Some("edit") && tool.status == ActivityStatus::Complete
    });
    let paths = edits.flat_map(|tool| {
        let files = tool.facts.iter().filter(|fact| fact.label == "Files");
        let files = files.flat_map(|fact| fact.value.split('\n'));
        tool.path.as_deref().into_iter().chain(files)
    });
    paths
        .filter(|path| !path.is_empty() && !path.chars().any(char::is_control))
        .map(|path| FilePatch {
            path: path.to_owned().into(),
            kind: "modified".into(),
            ..FilePatch::default()
        })
        .collect()
}

/// The edits of a reply, apart from its message, for adding them up off the window's thread.
#[derive(Clone, Debug, Default)]
pub struct Edits {
    recorded: Option<FileChanges>,
    /// The files a reply saved before edits were recorded names.
    older: Vec<FilePatch>,
    undone: Undone,
}

/// Which files of a reply are undone.
#[derive(Clone, Debug, Default)]
pub struct Undone {
    all: bool,
    files: Vec<String>,
}

impl Undone {
    pub fn of(message: &Message) -> Self {
        let edits = message.undone_edits.as_ref();
        let files = edits.map_or(&[][..], |edits| &edits.files);
        Self {
            all: message.all_undone(),
            files: files.iter().map(|file| path_key(file)).collect(),
        }
    }

    pub fn holds(&self, path: &str) -> bool {
        let path = path_key(path);
        // A checkpoint of an earlier release names a file from its folder on.
        let ends = |file: &String| {
            let before = path.strip_suffix(file.as_str());
            before.is_some_and(|before| before.is_empty() || before.ends_with('/'))
        };
        self.all || self.files.iter().any(ends)
    }
}

impl Message {
    /// Whether every edit of the reply is undone.
    pub fn all_undone(&self) -> bool {
        let edits = self.undone_edits.as_ref();
        edits.map_or(self.files_undone, |edits| edits.all)
    }
}

impl Edits {
    pub fn of(message: &Message) -> Self {
        let recorded = message.file_changes.as_deref().cloned();
        Self {
            older: match recorded {
                Some(_) => Vec::new(),
                None => unrecorded(message),
            },
            recorded,
            undone: Undone::of(message),
        }
    }

    /// How many lines they tell of.
    pub fn lines(&self) -> usize {
        let edits = self.recorded.iter().flat_map(|changes| &changes.edits);
        let files = edits.flat_map(|edit| &edit.files);
        let hunks = files.flat_map(|file| file.hunks.iter().flatten());
        hunks.map(|hunk| hunk.lines.len()).sum()
    }
}

/// What the edits of some replies come to (`summarizeFileChanges`), by the names of their files. A file whose
/// edits are all undone comes with what they were.
pub fn summarized(replies: &[Edits]) -> Changes {
    let mut changes = Changes::default();
    // Each file's edits, by what it is called now, and apart from them those that are undone.
    let mut files: HashMap<String, Vec<Step>> = HashMap::new();
    let mut gone: HashMap<String, Vec<Step>> = HashMap::new();
    for Edits {
        recorded,
        older,
        undone,
    } in replies
    {
        let recorded = recorded.as_ref();
        changes.recorded |= recorded.is_some();
        changes.limited |= recorded.is_some_and(|changes| changes.limited == Some(true));
        let edits = recorded.map_or(&[][..], |changes| &changes.edits);
        let edited = edits.iter().flat_map(|edit| &edit.files);
        for patch in edited.chain(older) {
            let was = path_key(patch.previous_path.as_ref().unwrap_or(&patch.path));
            let is = path_key(&patch.path);
            let files = match undone.holds(&patch.path) {
                true => &mut gone,
                false => &mut files,
            };
            let mut steps = files.remove(&was).unwrap_or_default();
            // A rename onto a file with edits of its own tells nothing of either.
            let hunks = patch.hunks.as_ref().filter(|_| !files.contains_key(&is));
            steps.push(Step { patch, hunks });
            files.insert(is, steps);
        }
    }
    changes.files = files.values().filter_map(|steps| combined(steps)).collect();
    let gone = gone.iter().filter(|(name, _)| !files.contains_key(*name));
    let gone = gone.filter_map(|(_, steps)| combined(steps));
    changes.files.extend(gone.map(|file| Changed {
        undone: true,
        ..file
    }));
    changes
        .files
        .sort_by_cached_key(|file| name_order(&path_key(&file.path)));
    changes
}

/// How many files some replies edited, and the lines they added and removed in all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edited {
    pub files: usize,
    pub added: u64,
    pub removed: u64,
}

/// What the edits of `messages` come to together. It takes the longer the more they edited: work it
/// out away from the window's thread where that may be much.
pub fn edited(messages: &[Message]) -> Edited {
    let edits: Vec<Edits> = messages.iter().map(Edits::of).collect();
    summarized(&edits).edited()
}

impl Changes {
    /// Parts the edits of the agents' own memory from the others (`separateMemory`): the files, then
    /// the memories.
    pub fn parted(self) -> (Self, Self) {
        let (memory, files) = self
            .files
            .into_iter()
            .partition(|file| is_memory(&file.path));
        let of = |files| Self {
            files,
            limited: self.limited,
            recorded: self.recorded,
        };
        (of(files), of(memory))
    }

    /// The files whose edits stand.
    pub fn standing(&self) -> impl Iterator<Item = &Changed> {
        self.files.iter().filter(|file| !file.undone)
    }

    /// What they come to.
    pub fn edited(&self) -> Edited {
        self.standing().fold(Edited::default(), |sum, file| {
            let (added, removed) = file.counts.unwrap_or_default();
            Edited {
                files: sum.files + 1,
                added: sum.added + added,
                removed: sum.removed + removed,
            }
        })
    }

    /// Lines added to and removed from the files that were there before.
    pub fn counts(&self) -> (u64, u64) {
        let there = self
            .standing()
            .filter(|file| file.kind != ChangeKind::Added);
        there.fold((0, 0), |(added, removed), file| {
            let (more, fewer) = file.counts.unwrap_or_default();
            (added + more, removed + fewer)
        })
    }
}

/// A line of a diff as its table shows it, with its number before and after (`diffRows`).
#[derive(Clone, Debug, PartialEq)]
pub struct DiffLine {
    pub old: Option<u64>,
    pub new: Option<u64>,
    /// With its sign.
    pub text: SharedString,
}

pub fn diff_lines(hunk: &Hunk) -> impl Iterator<Item = DiffLine> + '_ {
    let (mut old, mut new) = (hunk.old_start, hunk.new_start);
    let next = |counts: bool, at: &mut u64| {
        counts.then(|| {
            *at += 1;
            *at - 1
        })
    };
    hunk.lines.iter().map(move |line| {
        let sign = line.as_bytes().first();
        DiffLine {
            old: next(matches!(sign, Some(b' ' | b'-')), &mut old),
            new: next(matches!(sign, Some(b' ' | b'+')), &mut new),
            text: line.clone(),
        }
    })
}
