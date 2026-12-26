//! The lines a change is about, each with its number and its sign, in the colors of its language, as the
//! history shows them: as many as there are, of which only those in sight are drawn.
use crate::{
    kit::{El, el, sideways},
    look::{HasLook, Tokens},
    model::Hunk,
    text::highlight::{self, Paint},
    ui::{Line, Lines, Numbers, Set, code_leading, code_lines, longest, made_of},
};
use gpui_kit::{App, FontWeight, Hsla, SharedString, Window, px};
use std::{hash::Hash, ops::Range, rc::Rc};

/// One line of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Where it is now, or was before it went.
    pub no: Option<u64>,
    /// `+`, `-`, or a space.
    pub sign: char,
    pub text: SharedString,
    pub paints: Vec<(Range<usize>, Paint)>,
}

pub struct Diff {
    pub rows: Vec<Row>,
    /// What assistive technology is told of it.
    says: SharedString,
    longest: Vec<usize>,
    highest: u64,
}

/// What a file's language is called to the highlighter, by its name.
pub fn language_of(path: &str) -> Option<&'static str> {
    let name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_lowercase();
    let end = name.rsplit('.').next().unwrap_or_default();
    // What is a page with more in it is read as a page.
    let end = match end {
        "svelte" | "vue" | "astro" => "html",
        end => end,
    };
    highlight::language(end).or_else(|| highlight::language(&name))
}

/// The paints of each line of `text`, which its lines make when put together.
pub fn painted(language: Option<&str>, lines: &[&str]) -> Vec<Vec<(Range<usize>, Paint)>> {
    let mut own = vec![Vec::new(); lines.len()];
    let Some(language) = language else {
        return own;
    };
    let text = lines.join("\n");
    let runs = highlight::runs(language, &text);
    let (mut line, mut begins, mut from) = (0, 0, 0);
    for run in runs {
        // A run may go on over several lines.
        while from < run.end && line < lines.len() {
            let ends = begins + lines[line].len();
            let to = run.end.min(ends);
            if to > from && run.paint != Paint::default() {
                own[line].push((from - begins..to - begins, run.paint));
            }
            if run.end > ends {
                begins = ends + 1;
                line += 1;
                from = begins;
            } else {
                from = run.end;
                break;
            }
        }
    }
    own
}

impl Diff {
    /// The changes `hunks` tell of, in the language of the file at `path`.
    pub fn new(hunks: &[Hunk], path: &str) -> Self {
        let language = language_of(path);
        let mut rows: Vec<Row> = Vec::new();
        for (at, hunk) in hunks.iter().enumerate() {
            if at > 0 {
                rows.push(Row {
                    no: None,
                    sign: ' ',
                    text: "⋯".into(),
                    paints: Vec::new(),
                });
            }
            let split = |line: &'_ SharedString| {
                let sign = line.chars().next().unwrap_or(' ');
                let rest = line.get(sign.len_utf8()..).unwrap_or_default().to_owned();
                (sign, rest)
            };
            // That a file ends without a line break is no line of it.
            let lines = hunk
                .lines
                .iter()
                .map(split)
                .filter(|(sign, _)| *sign != '\\');
            let lines: Vec<(char, String)> = lines.collect();
            // What went and what came are each read with what stays around them.
            let read = |leaves: char| {
                let own = lines.iter().filter(|(sign, _)| *sign != leaves);
                let own: Vec<&str> = own.map(|(_, text)| text.as_str()).collect();
                painted(language, &own).into_iter()
            };
            let (mut before, mut after) = (read('+'), read('-'));
            let (mut old, mut new) = (hunk.old_start, hunk.new_start);
            for (sign, text) in &lines {
                let (no, paints) = match sign {
                    '-' => {
                        old += 1;
                        (old - 1, before.next())
                    }
                    '+' => {
                        new += 1;
                        (new - 1, after.next())
                    }
                    _ => {
                        old += 1;
                        new += 1;
                        before.next();
                        (new - 1, after.next())
                    }
                };
                rows.push(Row {
                    no: Some(no),
                    sign: *sign,
                    text: text.clone().into(),
                    paints: paints.unwrap_or_default(),
                });
            }
        }
        let lines = rows.iter().map(|row| format!("{}{}", row.sign, row.text));
        let lines = lines.collect::<Vec<_>>().join("\n");
        Self {
            says: format!("Diff for {path}: {lines}").into(),
            longest: longest(rows.iter().map(|row| row.text.len())),
            highest: rows.iter().filter_map(|row| row.no).max().unwrap_or(0),
            rows,
        }
    }
}

/// A diff in the colors of the look.
struct Colored {
    diff: Rc<Diff>,
    added: [Hsla; 2],
    removed: [Hsla; 2],
}

impl Lines for Colored {
    fn identity(&self) -> *const () {
        Rc::as_ptr(&self.diff).cast()
    }

    fn count(&self) -> usize {
        self.diff.rows.len()
    }

    fn line(&self, at: usize) -> Line<'_> {
        let row = &self.diff.rows[at];
        let of = match row.sign {
            '+' => Some(('+', self.added)),
            '-' => Some(('\u{2212}', self.removed)),
            _ => None,
        };
        Line {
            text: &row.text,
            paints: row.paints.clone(),
            ground: of.map(|(_, [ground, _])| ground),
            numbers: [row.no, None],
            sign: of.map(|(sign, [_, color])| (sign, color)),
            ..Line::default()
        }
    }

    fn longest(&self) -> &[usize] {
        &self.diff.longest
    }
}

/// How code is set as the sheets set it in `.dl`, with its numbers and its signs before it.
fn set(highest: u64, cx: &App) -> Set {
    let (look, own): (Rc<Tokens>, _) = (cx.look(), cx.own());
    let size = px(own.code_text);
    // A number of more figures than the column has room for makes it wider.
    let figures = highest.to_string().len() as f32 * own.code_text * 0.62 + 11.;
    Set {
        font: look.code.font(FontWeight(400.)),
        size,
        leading: code_leading(size, 1.62, look.scale),
        color: look.code_text,
        faint: look.text_faint.opacity(0.75),
        selection: look.selection,
        along: px(0.),
        left: px(0.),
        right: px(14.),
        numbers: vec![
            Numbers {
                width: px(figures.max(38.)),
                after: px(9.),
            },
            Numbers {
                width: px(16.),
                after: px(0.),
            },
        ],
        stays: None,
        head: [px(0.), px(0.)],
        tabs: 4,
    }
}

/// The lines `hunks` of the file at `path` change, known by `id`. `of` tells one version of them from
/// another.
pub fn diff(
    id: SharedString,
    path: &str,
    hunks: &[Hunk],
    of: impl Hash,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let of = made_of((of, path, hunks.len()));
    let kept = window.use_keyed_state(SharedString::from(format!("{id}/diff")), cx, |_, _| {
        None::<(u64, Rc<Diff>)>
    });
    let known = kept
        .read(cx)
        .as_ref()
        .filter(|own| own.0 == of)
        .map(|own| own.1.clone());
    let diff = known.unwrap_or_else(|| {
        let diff = Rc::new(Diff::new(hunks, path));
        kept.update(cx, |kept, _| *kept = Some((of, diff.clone())));
        diff
    });
    let look = cx.look();
    let set = set(diff.highest, cx);
    let says = diff.says.clone();
    let lines = Colored {
        diff,
        added: [look.diff_add_bg, look.diff_add_text],
        removed: [look.diff_remove_bg, look.diff_remove_text],
    };
    let own = el("div.dl")
        .key(id.clone())
        .role("label")
        .says(says)
        .put(code_lines("lines", Rc::new(lines), set));
    sideways(id, own, window, cx)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hunk(old: u64, new: u64, lines: &[&str]) -> Hunk {
        Hunk {
            old_start: old,
            new_start: new,
            lines: lines.iter().map(|line| (*line).to_owned().into()).collect(),
            ..Hunk::default()
        }
    }

    #[test]
    fn each_line_has_its_own_number_and_sign() {
        let hunks = [
            hunk(121, 121, &[" a", "-b", "+c", "+d", " e"]),
            hunk(300, 301, &["-x"]),
        ];
        let diff = Diff::new(&hunks, "src/tide.ts");
        let rows: Vec<_> = diff
            .rows
            .iter()
            .map(|row| (row.no, row.sign, row.text.as_ref()))
            .collect();
        assert_eq!(
            rows,
            [
                (Some(121), ' ', "a"),
                (Some(122), '-', "b"),
                (Some(122), '+', "c"),
                (Some(123), '+', "d"),
                (Some(124), ' ', "e"),
                (None, ' ', "⋯"),
                (Some(300), '-', "x"),
            ]
        );
        assert_eq!(diff.highest, 300);
    }

    #[test]
    fn a_line_is_colored_as_the_code_around_it_is() {
        // The second line lies in a comment the first one opens.
        let hunks = [hunk(1, 1, &["+/* one", "+two */ const a = 1;"])];
        let diff = Diff::new(&hunks, "a.ts");
        assert!(!diff.rows[1].paints.is_empty());
        let first = &diff.rows[1].paints[0];
        assert_eq!(first.0.start, 0);
        assert_eq!(first.1, diff.rows[0].paints[0].1);
        assert!(Diff::new(&hunks, "notes.unknown").rows[0].paints.is_empty());
    }
}
