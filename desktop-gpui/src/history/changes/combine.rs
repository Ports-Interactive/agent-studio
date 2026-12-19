//! A recorded hunk can refer to a line arbitrarily far into a file. Keep
//! untouched spans as ranges and text as slices until the final visible diff.
//! No allocation is sized from the input's line numbers.
use super::{
    BTreeMap, DISCONTINUOUS, File, Hunk, Kind, NO_NEWLINE, Patch, UNAVAILABLE, Value, key,
};

type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Line<'a> {
    body: &'a str,
    newline: bool,
}
impl Line<'_> {
    fn encode(self, sign: char, rows: &mut Vec<String>) {
        rows.push(format!("{sign}{}", self.body));
        if !self.newline {
            rows.push(NO_NEWLINE.into());
        }
    }
}

#[derive(Clone, Copy)]
enum Piece<'a> {
    Source { at: u64, len: u64 },
    Added(Line<'a>),
}

#[derive(Default)]
struct Document<'a> {
    source_len: u64,
    original: BTreeMap<u64, Line<'a>>,
    pieces: Vec<Piece<'a>>,
}

/// Consume the previous patch left to right. The unknown tail of an existing
/// file may be extended as more edits arrive. A created file has no such tail.
struct Previous<'a> {
    pieces: std::vec::IntoIter<Piece<'a>>,
    tail: Option<Piece<'a>>,
    existed: bool,
}

impl<'a> Previous<'a> {
    fn take(&mut self, count: u64, doc: &mut Document<'a>) -> Result<(Piece<'a>, u64)> {
        match self.tail.take().or_else(|| self.pieces.next()) {
            Some(Piece::Source { at, len }) => {
                let n = count.min(len);
                if n < len {
                    self.tail = Some(Piece::Source {
                        at: at + n,
                        len: len - n,
                    });
                }
                Ok((Piece::Source { at, len: n }, n))
            }
            Some(piece @ Piece::Added(_)) => Ok((piece, 1)),
            None if self.existed => {
                let at = doc.source_len;
                doc.source_len = at.checked_add(count).ok_or(UNAVAILABLE)?;
                Ok((Piece::Source { at, len: count }, count))
            }
            None => Err(UNAVAILABLE),
        }
    }
}

fn position(start: u64, len: u64) -> Result<u64> {
    start.checked_sub(u64::from(len > 0)).ok_or(UNAVAILABLE)
}
fn field(value: &Value, key: &str) -> Result<u64> {
    value[key].as_u64().ok_or(UNAVAILABLE)
}

impl<'a> Document<'a> {
    fn apply(&mut self, patch: Patch<'a>, existed: bool, exists: bool) -> Result<()> {
        let hunks = patch.hunks.ok_or(UNAVAILABLE)?;
        if (patch.kind == Kind::Added) == exists {
            return Err(DISCONTINUOUS);
        }
        let mut old = Previous {
            pieces: std::mem::take(&mut self.pieces).into_iter(),
            tail: None,
            existed,
        };
        let (mut before, mut after) = (0, 0);
        for h in hunks {
            let left = field(h, "oldLines")?;
            let right = field(h, "newLines")?;
            let at = position(field(h, "oldStart")?, left)?;
            let new = position(field(h, "newStart")?, right)?;
            let mut skip = at.checked_sub(before).ok_or(UNAVAILABLE)?;
            if new.checked_sub(after) != Some(skip) {
                return Err(UNAVAILABLE);
            }
            before = at.checked_add(left).ok_or(UNAVAILABLE)?;
            after = new.checked_add(right).ok_or(UNAVAILABLE)?;
            while skip > 0 {
                let (piece, count) = old.take(skip, self)?;
                self.pieces.push(piece);
                skip -= count;
            }
            let mut rows = h["lines"].as_array().ok_or(UNAVAILABLE)?.iter().peekable();
            let (mut consumed, mut written) = (0, 0);
            while let Some(raw) = rows.next() {
                let raw = raw.as_str().ok_or(UNAVAILABLE)?;
                let sign = *raw.as_bytes().first().ok_or(UNAVAILABLE)?;
                if !matches!(sign, b'+' | b'-' | b' ') {
                    return Err(UNAVAILABLE);
                }
                let newline = rows.next_if(|v| v.as_str() == Some(NO_NEWLINE)).is_none();
                let line = Line {
                    body: &raw[1..],
                    newline,
                };
                if sign == b'+' {
                    self.pieces.push(Piece::Added(line));
                    written += 1;
                    continue;
                }
                let (piece, _) = old.take(1, self)?;
                match piece {
                    Piece::Source { at, .. } => {
                        if self
                            .original
                            .insert(at, line)
                            .is_some_and(|previous| previous != line)
                        {
                            return Err(DISCONTINUOUS);
                        }
                    }
                    Piece::Added(previous) if previous != line => return Err(DISCONTINUOUS),
                    _ => {}
                }
                consumed += 1;
                if sign == b' ' {
                    self.pieces.push(piece);
                    written += 1;
                }
            }
            if consumed != left || written != right {
                return Err(UNAVAILABLE);
            }
        }
        self.pieces.extend(old.tail);
        self.pieces.extend(old.pieces);
        if patch.kind == Kind::Deleted && !self.pieces.is_empty() {
            return Err(UNAVAILABLE);
        }
        Ok(())
    }

    fn finish(self) -> Result<Vec<Hunk>> {
        let mut result = Vec::new();
        let mut inserted = Vec::new();
        let (mut before, mut after) = (0u64, 0u64);
        let end = Piece::Source {
            at: self.source_len,
            len: 0,
        };
        for piece in self.pieces.into_iter().chain([end]) {
            let (at, len) = match piece {
                Piece::Added(line) => {
                    inserted.push(line);
                    continue;
                }
                Piece::Source { at, len } => (at, len),
            };
            if before > at {
                return Err(UNAVAILABLE);
            }
            if before != at || !inserted.is_empty() {
                let removed: Vec<_> = self
                    .original
                    .range(before..at)
                    .map(|(_, line)| *line)
                    .collect();
                if removed.len() as u64 != at - before {
                    return Err(UNAVAILABLE);
                }
                let prefix = removed
                    .iter()
                    .zip(&inserted)
                    .take_while(|(a, b)| a == b)
                    .count();
                let suffix = removed[prefix..]
                    .iter()
                    .rev()
                    .zip(inserted[prefix..].iter().rev())
                    .take_while(|(a, b)| a == b)
                    .count();
                let left = &removed[prefix..removed.len() - suffix];
                let right = &inserted[prefix..inserted.len() - suffix];
                if !left.is_empty() || !right.is_empty() {
                    let mut lines = Vec::with_capacity(left.len() + right.len());
                    for line in left {
                        line.encode('-', &mut lines);
                    }
                    for line in right {
                        line.encode('+', &mut lines);
                    }
                    result.push(Hunk {
                        old_start: before
                            .checked_add(prefix as u64)
                            .and_then(|n| n.checked_add(u64::from(!left.is_empty())))
                            .ok_or(UNAVAILABLE)?,
                        old_lines: left.len() as u64,
                        new_start: after
                            .checked_add(prefix as u64)
                            .and_then(|n| n.checked_add(u64::from(!right.is_empty())))
                            .ok_or(UNAVAILABLE)?,
                        new_lines: right.len() as u64,
                        lines,
                    });
                }
                after = after
                    .checked_add(inserted.len() as u64)
                    .ok_or(UNAVAILABLE)?;
                inserted.clear();
            }
            before = at.checked_add(len).ok_or(UNAVAILABLE)?;
            after = after.checked_add(len).ok_or(UNAVAILABLE)?;
        }
        Ok(result)
    }
}

pub(super) fn chain(patches: &[Patch<'_>]) -> Option<File> {
    let first = patches.first()?;
    let path = patches.last()?.path;
    let existed = first.kind != Kind::Added;
    let mut exists = existed;
    let mut doc = Document::default();
    let status = patches
        .iter()
        .try_for_each(|patch| {
            doc.apply(*patch, existed, exists)?;
            exists = patch.kind != Kind::Deleted;
            Ok(())
        })
        .and_then(|()| doc.finish());
    let previous = first.previous.unwrap_or(first.path);
    let renamed = key(previous) != key(path);
    let kind = if !existed {
        Kind::Added
    } else if !exists {
        Kind::Deleted
    } else if renamed {
        Kind::Renamed
    } else {
        Kind::Modified
    };
    let mut file = File {
        path: path.into(),
        previous_path: renamed.then(|| previous.to_owned()),
        kind,
        hunks: None,
        added: None,
        removed: None,
        unavailable: None,
    };
    match status {
        Err(reason) => file.unavailable = Some(reason),
        Ok(hunks) => {
            // A later reply can reverse a change, including a file creation.
            if (!existed && !exists) || (hunks.is_empty() && existed == exists && !renamed) {
                return None;
            }
            file.added = Some(hunks.iter().map(|h| h.new_lines).sum());
            file.removed = Some(hunks.iter().map(|h| h.old_lines).sum());
            file.hunks = Some(super::Indexed::new(kind, hunks));
        }
    }
    Some(file)
}
