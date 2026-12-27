//! What a job printed, as a terminal leaves it (`terminalText` in src/lib/screens.ts), in blocks of
//! lines that are laid out one by one: a log of a million lines follows its end as a short one does.
use super::calls::{Chunk, Stream};
use crate::{
    chat::{
        Piece,
        column::{Handle, Lies, Messages, column as column_of},
    },
    kit, text, ui,
};
use gpui_kit::{
    App, Font, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use std::{ops::Range, rc::Rc};

/// A block ends with the line that makes it this long.
const LINES: usize = 60;
const BYTES: usize = 8 << 10;
/// A line longer than this goes on in a block of its own.
const LONGEST: usize = 64 << 10;

const ESCAPE: char = '\u{1b}';
const BELL: char = '\u{7}';

/// What follows an escape sequence at the start of `rest`: the colors, moves of the cursor and
/// titles a command prints for a terminal.
fn past_sequence(rest: &str) -> Option<&str> {
    let after = rest.strip_prefix(ESCAPE)?;
    let control = |text: &str| {
        let text = text.trim_start_matches(|c| ('0'..='?').contains(&c));
        let text = text.trim_start_matches(|c| (' '..='/').contains(&c));
        let end = text.chars().next().filter(|c| ('@'..='~').contains(c))?;
        Some(text.len() - end.len_utf8())
    };
    let title = |text: &str| {
        let text = &text[text.find([BELL, ESCAPE])?..];
        let ended = text.strip_prefix(BELL).or(text.strip_prefix("\u{1b}\\"))?;
        Some(ended.len())
    };
    let left = match after.chars().next()? {
        '[' => control(&after[1..]),
        ']' => title(&after[1..]),
        _ => None,
    };
    let left = left.or_else(|| {
        let own = after.chars().next().filter(|c| ('@'..='_').contains(c))?;
        Some(after.len() - own.len_utf8())
    })?;
    Some(&rest[rest.len() - left..])
}

/// `text` without its escape sequences, each line as its last carriage return redrew it.
pub fn settled(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(ESCAPE) {
        plain.push_str(&rest[..at]);
        rest = &rest[at..];
        rest = past_sequence(rest).unwrap_or_else(|| {
            plain.push(ESCAPE);
            &rest[1..]
        });
    }
    plain.push_str(rest);
    if !plain.contains('\r') {
        return plain;
    }
    let lines = plain.split('\n').map(|line| {
        let line = line.strip_suffix('\r').unwrap_or(line);
        line.rsplit('\r').next().unwrap_or(line)
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// Some of the lines, with their line ends.
#[derive(Clone, Debug, Default, PartialEq)]
struct Block {
    text: SharedString,
    /// What of it was printed as an error.
    warned: Vec<Range<usize>>,
    lines: usize,
}

impl Block {
    fn is_full(&self) -> bool {
        let ends = self.text.ends_with('\n');
        (ends && (self.lines >= LINES || self.text.len() >= BYTES)) || self.text.len() >= LONGEST
    }

    fn push(&mut self, stream: Stream, text: &str) {
        let from = self.text.len();
        let to = from + text.len();
        self.text = format!("{}{text}", self.text).into();
        self.lines += text.matches('\n').count();
        if stream == Stream::Stderr {
            match self.warned.last_mut().filter(|last| last.end == from) {
                Some(last) => last.end = to,
                None => self.warned.push(from..to),
            }
        }
    }
}

/// How much of `text` a block still takes that holds `lines` lines and `length` bytes.
fn takes(text: &str, mut lines: usize, length: usize) -> usize {
    let mut taken = 0;
    for line in text.split_inclusive('\n') {
        if length + taken + line.len() > LONGEST {
            // A line without end is cut where a letter begins.
            let mut room = (LONGEST - (length + taken).min(LONGEST)).min(line.len());
            while !line.is_char_boundary(room) {
                room += 1;
            }
            return taken + room;
        }
        taken += line.len();
        lines += 1;
        if line.ends_with('\n') && (lines >= LINES || length + taken >= BYTES) {
            break;
        }
    }
    taken
}

/// All a job printed so far.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Printout {
    blocks: Vec<Rc<Block>>,
}

impl Printout {
    pub fn push(&mut self, chunk: &Chunk) {
        let text = settled(&chunk.text);
        let mut rest = text.as_str();
        while !rest.is_empty() {
            if self.blocks.last().is_none_or(|last| last.is_full()) {
                self.blocks.push(Rc::default());
            }
            let Some(last) = self.blocks.last_mut() else {
                return;
            };
            let (own, after) = rest.split_at(takes(rest, last.lines, last.text.len()));
            Rc::make_mut(last).push(chunk.stream, own);
            rest = after;
        }
    }

    /// The last `count` lines, fewer where it has no more: a look at its end, for which one longer than any
    /// box begins where it may.
    pub fn last_lines(&self, count: usize) -> Vec<SharedString> {
        let mut text = String::new();
        for block in self.blocks.iter().rev() {
            text.insert_str(0, &block.text);
            let lines = text.trim_end_matches('\n').matches('\n').count();
            if lines >= count || text.len() > LONGEST {
                break;
            }
        }
        let text = text.trim_end_matches('\n');
        if text.is_empty() {
            return Vec::new();
        }
        let mut lines: Vec<_> = text.rsplit('\n').take(count).collect();
        lines.reverse();
        lines
            .into_iter()
            .map(|line| line.to_owned().into())
            .collect()
    }
}

/// What the printout's column is named by there.
const ALL: SharedString = SharedString::new_static("printed");

/// A column for a printout, which opens at its end and follows it.
pub fn column() -> Handle {
    let handle = Handle::default();
    handle.set_messages(std::iter::once((ALL, 0.)));
    handle
}

/// All of a printout in a column of its own, which follows its end and whose text can be chosen, in the
/// letters of the element it fills.
#[derive(IntoElement)]
pub struct Whole {
    pub name: SharedString,
    pub printed: Rc<Printout>,
    pub column: Handle,
}

impl RenderOnce for Whole {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let set = kit::around().map(|around| {
            let letters = &around.computed().letters;
            Set {
                font: letters.font(),
                size: px(letters.size),
                line: px(letters.line_px(window.scale_factor())),
                color: letters.color,
            }
        });
        let shown = Shown {
            printed: self.printed,
            looks: ui::made_of(format!("{set:?}")),
            set,
        };
        let lies = Lies {
            // As wide as there is room for, within what its element has around it.
            widest: px(1e5),
            aside: px(0.),
            above: px(0.),
            below: px(0.),
        };
        let column = column_of(self.name, &self.column, Rc::new(shown), lies, false);
        div().size_full().child(column)
    }
}

/// How letters are set.
#[derive(Clone, Debug)]
struct Set {
    font: Font,
    size: Pixels,
    line: Pixels,
    color: Hsla,
}

/// A block of it.
fn draw(number: usize, block: &Block, set: Option<&Set>) -> impl IntoElement + use<> {
    let id = ("printed", number);
    let words = text::selectable(id, block.text.clone()).warned(block.warned.clone());
    div()
        .id(("block", number))
        .role(Role::Paragraph)
        .aria_label(block.text.clone())
        .w_full()
        .when_some(set.cloned(), |this, set| {
            this.font(set.font)
                .text_size(set.size)
                .line_height(set.line)
                .text_color(set.color)
        })
        .child(words)
}

#[cfg(test)]
impl Printout {
    pub fn text(&self) -> String {
        self.blocks.iter().map(|block| &*block.text).collect()
    }
}

/// A printout as its column asks for it.
struct Shown {
    printed: Rc<Printout>,
    set: Option<Set>,
    /// A number for how that is.
    looks: u64,
}

impl Shown {
    /// A number for how much was printed.
    fn count(&self) -> u64 {
        let last = self.printed.blocks.last().map_or(0, |last| last.text.len());
        ui::made_of((self.printed.blocks.len(), last))
    }
}

impl Messages for Shown {
    fn generation(&self, _: usize, _: &SharedString, _: &mut App) -> u64 {
        ui::made_of((self.count(), self.looks))
    }

    fn changes(&self, _: usize, _: &SharedString, _: &mut App) -> u64 {
        self.count()
    }

    fn pieces(&self, _: usize, _: &SharedString, _: &mut Window, _: &mut App) -> Vec<Piece> {
        if self.printed.blocks.is_empty() {
            // The column asks for more of what it shows, so something always does.
            return vec![Piece::new("printed", 0, |_, _| div().into_any_element())];
        }
        let blocks = self.printed.blocks.iter().enumerate();
        blocks
            .map(|(number, block)| {
                let version = ui::made_of((block.text.len(), self.looks));
                let (block, set) = (block.clone(), self.set.clone());
                Piece::new(format!("printed/{number}"), version, move |_, _| {
                    draw(number, &block, set.as_ref()).into_any_element()
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(stream: Stream, text: &str) -> Chunk {
        Chunk {
            stream,
            text: text.into(),
        }
    }

    #[test]
    fn text_reads_as_a_terminal_leaves_it() {
        for (printed, read) in [
            (
                "\u{1b}[32mPASS\u{1b}[0m src/a.test.ts",
                "PASS src/a.test.ts",
            ),
            ("\u{1b}]0;npm run build\u{7}Building", "Building"),
            (
                "\u{1b}]8;;https://a.dev\u{1b}\\link\u{1b}]8;;\u{1b}\\",
                "link",
            ),
            ("10%\r50%\r100%\nDone\r\n", "100%\nDone\n"),
            ("\u{1b}[2K\u{1b}[1Gready \u{1b}7x", "ready \u{1b}7x"),
            ("\u{1b}Mup \u{1b}", "up \u{1b}"),
            ("plain é", "plain é"),
        ] {
            assert_eq!(settled(printed), read, "{printed:?}");
        }
    }

    #[test]
    fn a_printout_grows_at_its_end_alone() {
        let mut printout = Printout::default();
        printout.push(&chunk(Stream::Stdout, "Compiling "));
        printout.push(&chunk(Stream::Stderr, "warning: unused\nnote: "));
        printout.push(&chunk(Stream::Stderr, "here\n"));
        assert_eq!(printout.blocks.len(), 1);
        let first = &printout.blocks[0];
        assert_eq!(first.text, "Compiling warning: unused\nnote: here\n");
        assert_eq!((first.warned.len(), &first.warned[0]), (1, &(10..37)));
        let first = first.clone();
        let lines: String = (0..200).map(|line| format!("line {line}\n")).collect();
        printout.push(&chunk(Stream::Stdout, &lines));
        let lines_of: Vec<_> = printout.blocks.iter().map(|block| block.lines).collect();
        assert_eq!(lines_of, [60, 60, 60, 22]);
        assert!(printout.blocks[0].text.starts_with(&*first.text));
        assert_eq!(printout.text(), format!("{}{lines}", first.text));
    }

    #[test]
    fn a_look_at_its_end_has_whole_lines() {
        let mut printout = Printout::default();
        assert!(printout.last_lines(3).is_empty());
        printout.push(&chunk(Stream::Stdout, "one\n"));
        assert_eq!(printout.last_lines(3), ["one"]);
        let lines: String = (0..200).map(|line| format!("line {line}\n")).collect();
        printout.push(&chunk(Stream::Stdout, &lines));
        printout.push(&chunk(Stream::Stderr, "last, still "));
        printout.push(&chunk(Stream::Stderr, "going"));
        let end = ["line 198", "line 199", "last, still going"];
        assert_eq!(printout.last_lines(3), end);
        let long = "é".repeat(LONGEST);
        printout.push(&chunk(Stream::Stdout, &long));
        assert_eq!(printout.last_lines(3).len(), 1);
    }

    #[test]
    fn a_line_without_end_goes_on_in_another_block() {
        let mut printout = Printout::default();
        let long = "é".repeat(LONGEST);
        printout.push(&chunk(Stream::Stdout, &long));
        assert!(printout.blocks.len() > 1);
        assert!(
            printout
                .blocks
                .iter()
                .all(|block| block.text.len() <= LONGEST + 1)
        );
        assert_eq!(printout.text(), long);
    }
}
