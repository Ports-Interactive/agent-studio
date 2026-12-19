//! A line number may be much larger than the number of rows actually
//! recorded. Index displayed ranges only. A block is a layout unit, never
//! a recording limit. Copy walks the same ranges including skipped blocks.
use super::{Hunk, Kind};
use std::{
    ops::{Deref, Range},
    sync::Arc,
};
use unicode_width::UnicodeWidthStr;

const BLOCK_ROWS: usize = 32;

#[derive(Debug)]
pub(in crate::history) struct Block {
    pub hunk: usize,
    pub rows: Range<usize>,
    pub old: u64,
    pub new: u64,
    pub heading: bool,
    lines: usize,
    headings: usize,
}

impl Block {
    fn top(&self, line: f64, padding: f64) -> f64 {
        line * self.lines as f64 + padding * self.headings as f64
    }

    pub fn end(&self, line: f64, padding: f64) -> f64 {
        self.top(line, padding)
            + if self.heading {
                line + padding
            } else {
                line * self.rows.len() as f64
            }
    }
}

#[derive(Default, Debug)]
struct Index {
    hunks: Vec<Hunk>,
    blocks: Vec<Block>,
    max_old: u64,
    max_new: u64,
    columns: usize,
}

#[derive(Clone, Debug)]
pub(in crate::history) struct Indexed(Arc<Index>);
impl Deref for Indexed {
    type Target = [Hunk];
    fn deref(&self) -> &[Hunk] {
        &self.0.hunks
    }
}

#[cfg(test)]
impl serde::Serialize for Indexed {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.hunks.serialize(serializer)
    }
}

impl Indexed {
    pub fn new(kind: Kind, hunks: Vec<Hunk>) -> Self {
        let mut data = Index::default();
        let (mut lines, mut headings) = (0, 0);
        for (i, h) in hunks.iter().enumerate() {
            let (mut old, mut new) = (h.old_start, h.new_start);
            if kind != Kind::Added {
                data.blocks.push(Block {
                    hunk: i,
                    rows: 0..0,
                    old,
                    new,
                    heading: true,
                    lines,
                    headings,
                });
                lines += 1;
                headings += 1;
            }
            for (n, group) in h.lines.chunks(BLOCK_ROWS).enumerate() {
                let first = n * BLOCK_ROWS;
                data.blocks.push(Block {
                    hunk: i,
                    rows: first..first + group.len(),
                    old,
                    new,
                    heading: false,
                    lines,
                    headings,
                });
                for text in group {
                    let sign = text.as_bytes().first();
                    if matches!(sign, Some(b'-' | b' ')) {
                        data.max_old = old.max(data.max_old);
                        old = old.saturating_add(1);
                    }
                    if matches!(sign, Some(b'+' | b' ')) {
                        data.max_new = new.max(data.max_new);
                        new = new.saturating_add(1);
                    }
                    data.columns = data.columns.max(columns(text));
                }
                lines += group.len();
            }
        }
        data.hunks = hunks;
        Self(Arc::new(data))
    }

    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    pub fn geometry(&self) -> (usize, usize, usize) {
        let digits = |value: u64| value.checked_ilog10().unwrap_or_default() as usize + 1;
        (
            digits(self.0.max_old),
            digits(self.0.max_new),
            self.0.columns,
        )
    }

    pub fn blocks(&self) -> &[Block] {
        &self.0.blocks
    }

    pub fn height(&self, line: f64, padding: f64) -> f64 {
        self.blocks().last().map_or(0., |b| b.end(line, padding))
    }

    pub fn visible(&self, top: f64, viewport: f64, line: f64, padding: f64) -> (f64, Range<usize>) {
        let rows = self.blocks();
        let top = top.clamp(0., (self.height(line, padding) - viewport).max(0.));
        let first = rows.partition_point(|b| b.end(line, padding) <= top);
        let end = rows.partition_point(|b| b.top(line, padding) < top + viewport);
        let y = rows.get(first).map_or(0., |b| b.top(line, padding));
        (y, first..end)
    }

    pub fn heading(&self, block: &Block) -> String {
        let h = &self[block.hunk];
        format!(
            "@@ \u{2212}{},{} +{},{} @@",
            h.old_start, h.old_lines, h.new_start, h.new_lines
        )
    }

    pub fn copy(&self, range: Range<usize>) -> String {
        let Some(rows) = self.blocks().get(range) else {
            return String::new();
        };
        let mut out = String::new();
        for row in rows {
            if row.heading {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&self.heading(row));
            } else {
                for line in &self[row.hunk].lines[row.rows.clone()] {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(line);
                }
            }
        }
        out
    }
}

fn columns(text: &str) -> usize {
    let mut chunks = text.split('\t');
    let mut width = chunks.next().unwrap_or_default().width();
    for chunk in chunks {
        width += 8 - width % 8 + chunk.width();
    }
    width
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(n: usize) -> Hunk {
        Hunk {
            old_start: 9_999_999_997,
            new_start: 99,
            old_lines: 1,
            new_lines: n as u64,
            lines: std::iter::once("-Removed".to_owned())
                .chain((0..n).map(|i| format!("+Row {i}")))
                .collect(),
        }
    }

    #[test]
    fn range_tracks_the_full_file_with_constant_visible_work() {
        let data = Indexed::new(Kind::Modified, vec![source(140_000)]);
        assert_eq!(data.height(19.5, 6.), 140_002. * 19.5 + 6.);
        assert_eq!(data.geometry(), (10, 6, 11));
        let (_, start) = data.visible(0., 420., 19.5, 6.);
        assert_eq!(start, 0..2);
        assert_eq!(data.blocks()[2].new, 130);
        assert_eq!(data.blocks()[2].old, 9_999_999_998);
        let (y, middle) = data.visible(40_000., 420., 19.5, 6.);
        assert!(y <= 40_000.);
        assert!(middle.len() <= 2);
        let (_, end) = data.visible(1e10, 420., 19.5, 6.);
        assert_eq!(end.end, data.blocks().len());
        assert!(data.copy(end).ends_with("+Row 139999"));
        let all = data.copy(1..data.blocks().len());
        assert_eq!(all, data[0].lines.join("\n"));
    }

    #[test]
    fn sparse_headers_and_no_newline_markers_keep_independent_gutters() {
        let mut a = source(40);
        a.lines.insert(1, super::super::NO_NEWLINE.to_owned());
        let data = Indexed::new(Kind::Modified, vec![a, source(2)]);
        assert_eq!(data.blocks()[2].new, 129);
        assert_eq!(data.blocks()[3].rows, 0..0);
        assert_eq!(data.blocks()[4].new, 99);
        assert_eq!(data.visible(0., 100., 10., 4.).1, 0..2);
        assert_eq!(data.visible(14., 1., 10., 4.), (14., 1..2));
        assert_eq!(data.visible(434., 14., 10., 4.), (434., 3..4));
        assert_eq!(data.height(10., 4.), 478.);
        assert_eq!(data.copy(1..3), data[0].lines.join("\n"));
        assert!(
            data.copy(2..5)
                .contains("\n@@ \u{2212}9999999997,1 +99,2 @@\n-Removed\n+Row 0")
        );
        assert!(data.copy(3..42).is_empty());
        assert_eq!(columns("abc\t\u{65e5}\u{672c}"), 12);
    }

    #[test]
    fn added_file_has_no_invented_hunk_or_old_line_numbers() {
        let mut add = source(70);
        add.lines.remove(0);
        add.old_lines = 0;
        let data = Indexed::new(Kind::Added, vec![add]);
        assert!(!data.blocks()[0].heading);
        assert_eq!(data.geometry().0, 1);
        assert_eq!(data.height(10., 6.), 700.);
        assert_eq!(data.copy(0..3), data[0].lines.join("\n"));
    }
}
