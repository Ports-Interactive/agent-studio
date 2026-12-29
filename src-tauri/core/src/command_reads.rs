//! What a shell command only looked at (src/lib/command-reads.ts): the files it read and which lines of
//! them, what it searched for and where, the folders it listed and what it asked Git (requested
//! 2026-12-26: "many chats are actually read but show as command, could you handle and consider these
//! as read action … summarize what was read (with the file, it's lines, etc)"; that month 127,000 of
//! Claude's 240,000 did).
//!
//! It is told from the command's own text, which nothing here runs. A command only looks where all of
//! it does: every program it pipes into, loops over or substitutes. One that this does not know, or
//! anything written to a file, makes it a command like any other. The time a reply waits on such a
//! command is time it read (protocol/time_spent.rs), and the native window shows it as a read.
//!
//! The page tells the same, statement by statement: `command_reads/cases.json` holds the two
//! to one another. Change them together.
//! In doubt it is a command: docs/decisions/commands-that-only-read.md.
mod reader;
mod scripts;
mod shell;
mod summary;
#[cfg(test)]
mod tests;

pub use summary::{
    lines_text, look_keys, path_key, path_within, short_path, summary, Said, Summary,
};

use crate::command_kind::is_hook_line;
use std::sync::LazyLock;

/// Some lines of a file, its first and its last, which is 0 where they go on to the file's end. A
/// first below zero counts from there: (-20, 0) are the last twenty.
pub type Lines = (i64, i64);

/// What a look looks at: a file's text, places that hold something, what lies in a folder, or what
/// Git knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Act {
    Read,
    Search,
    List,
    Git,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub act: Act,
    /// The file or folder, within the folder the command began in unless it names a whole path. None
    /// where the command does not say it, as what a loop's variable holds.
    pub path: Option<String>,
    /// The lines of the file; none where it is all of it, or nobody can tell.
    pub lines: Vec<Lines>,
    /// What a search looks for, or what Git is asked: `diff main`, `log`.
    pub text: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reads {
    pub looks: Vec<Look>,
    /// What the command prints are those lines of its one file and nothing else.
    pub plain: bool,
}

/// What the command as a whole does, by the most telling of what it looked at.
impl Reads {
    pub fn act(&self) -> Act {
        let any = |act| self.looks.iter().any(|look| look.act == act);
        let acts = [Act::Read, Act::Search, Act::List];
        acts.into_iter().find(|act| any(*act)).unwrap_or(Act::Git)
    }
}

/// What a command only looks at, or none where it does anything else.
pub fn reads(command: &str, shell: Option<&str>) -> Option<Reads> {
    if shell == Some("cmd") {
        return None;
    }
    let own = own_part(command)?;
    let power = match shell {
        Some(shell) if !shell.is_empty() => shell == "powershell",
        _ => is_power(own),
    };
    let mut reader = reader::Reader::new(power);
    reader.goes_through(own).ok()?;
    let alone = reader.looks.len() == 1 && !reader.mixed;
    let looks = together(reader.told());
    let look = looks.first()?;
    let plain = alone && look.act == Act::Read && look.path.is_some() && look.lines.len() < 2;
    Some(Reads { plain, looks })
}

/// The command without the lines a CLI hook put before it.
fn own_part(command: &str) -> Option<&str> {
    let mut from = 0;
    for line in command.split_inclusive('\n') {
        let own = line.trim();
        if !own.is_empty() && !is_hook_line(own) {
            return Some(&command[from..]);
        }
        from += line.len();
    }
    None
}

/// Whether a command nobody named the shell of is written for PowerShell.
fn is_power(command: &str) -> bool {
    static SIGNS: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"(?-u:\b)(?:Get|Set|Select|Where|ForEach|Write|Test|Join|Out|Resolve|Sort|Measure)-[A-Z][a-z]|\$env:|\$_(?-u:\b)",
        )
        .expect("the signs of PowerShell")
    });
    SIGNS.is_match(command)
}

/// Lines in the file's order, those that touch one another as one.
fn joined(lines: &[Lines]) -> Vec<Lines> {
    if lines.len() < 2 || lines.iter().any(|(first, _)| *first < 0) {
        return lines.to_vec();
    }
    let mut lines = lines.to_vec();
    lines.sort_by_key(|(first, _)| *first);
    let mut found: Vec<Lines> = Vec::new();
    for (first, last) in lines {
        match found.last_mut() {
            Some(before) if before.1 == 0 || first <= before.1 + 1 => {
                before.1 = match before.1 != 0 && last != 0 {
                    true => before.1.max(last),
                    false => 0,
                };
            }
            _ => found.push((first, last)),
        }
    }
    found
}

/// Each file once with all the lines that were read of it, and each search and folder once.
pub fn together(looks: Vec<Look>) -> Vec<Look> {
    let mut all: Vec<Look> = Vec::new();
    for look in looks {
        let same = |known: &&mut Look| {
            known.act == look.act && known.path == look.path && known.text == look.text
        };
        match all.iter_mut().find(same) {
            None => all.push(look),
            Some(known) if known.lines.is_empty() || look.lines.is_empty() => known.lines.clear(),
            Some(known) => known.lines.extend(look.lines),
        }
    }
    // What nobody can name says nothing beside what is named, nor how long a file is that was read.
    let read: Vec<Option<String>> = all
        .iter()
        .filter(|look| look.act == Act::Read)
        .map(|look| look.path.clone())
        .collect();
    let tells = |look: &Look| {
        (look.path.is_some() || look.text.is_some())
            && !(look.act == Act::List && read.contains(&look.path))
    };
    if !all.iter().any(tells) {
        all.truncate(1);
        return all;
    }
    all.retain(tells);
    for look in &mut all {
        look.lines = joined(&look.lines);
    }
    all
}
