//! Lines of code and of what commands print, in the boxes the entries of a reply have for them. The
//! lines are the app's own (`ui::code_lines`), set as the sheets have those boxes, so that they can be
//! chosen and only those in sight cost anything.
use crate::{
    kit::{Child, El, el},
    look::{HasLook, Tokens},
    model::Hunk,
    text::{
        Said,
        highlight::{self, Paint, Run},
    },
    ui::{Code, Line, Lines, Numbers, Set, code_leading, longest},
    work::{changes::diff_lines, visual::file_language},
};
use gpui_kit::{App, FontWeight, Hsla, SharedString, px};
use std::{ops::Range, rc::Rc};

/// Lines past this many are shown without their colors.
const COLORED: usize = 3000;

/// The language of the file at `path`, for its colors.
pub fn language(path: &str) -> Option<&'static str> {
    file_language(path).and_then(highlight::language)
}

/// How lines `times` as high as their letters are set.
fn set(times: f32, color: Hsla, cx: &App) -> Set {
    let look = cx.look();
    let size = px(cx.own().code_text);
    Set {
        font: look.code.font(FontWeight(400.)),
        size,
        leading: code_leading(size, times, look.scale),
        color,
        faint: look.text_faint.opacity(0.75),
        selection: look.selection,
        along: px(0.),
        left: px(0.),
        right: px(0.),
        numbers: Vec::new(),
        stays: None,
        head: [px(0.); 2],
        tabs: 4,
    }
}

/// A column of numbers as wide as the longest, and no narrower than the sheets have it.
fn numbers(highest: u64, set: &Set) -> Numbers {
    // Letters of code are as wide as each other, about six tenths of their size.
    let figures = highest.to_string().len() as f32;
    let width = set.size * (figures * 0.62) + px(16.);
    Numbers {
        width: width.max(px(38.)),
        after: px(9.),
    }
}

/// A line of a change.
struct Row {
    text: SharedString,
    sign: u8,
    number: u64,
    paints: Vec<(Range<usize>, Paint)>,
}

/// The lines a change is about.
pub struct Changed {
    rows: Vec<Row>,
    longest: Vec<usize>,
    /// What lies beneath those added and removed, and the color of their signs.
    added: [Hsla; 2],
    removed: [Hsla; 2],
    /// How many there are in all.
    pub count: usize,
}

/// Each of `runs` by the bytes it covers.
fn paints(runs: Vec<Run>) -> Vec<(Range<usize>, Paint)> {
    let mut from = 0;
    let own = runs.into_iter().map(|run| {
        let range = from..run.end;
        from = run.end;
        (range, run.paint)
    });
    own.filter(|(_, paint)| *paint != Paint::default())
        .collect()
}

/// How many lines `hunks` have, and how many of them show where `most` do: one more than those is no
/// use to fold away.
pub fn folds(hunks: &[Hunk], most: Option<usize>) -> (usize, usize) {
    let count = hunks.iter().map(|hunk| hunk.lines.len()).sum();
    (count, most.filter(|most| count > most + 1).unwrap_or(count))
}

impl Changed {
    /// The first `most` lines of `hunks`, or all of them.
    pub fn new(hunks: &[Hunk], path: &str, most: Option<usize>, look: &Tokens) -> Self {
        let (count, shown) = folds(hunks, most);
        let language = language(path).filter(|_| shown <= COLORED);
        let rows = hunks.iter().flat_map(diff_lines).take(shown).map(|line| {
            let sign = line.text.as_bytes().first().copied().unwrap_or(b' ');
            let text = SharedString::from(line.text.get(1..).unwrap_or_default().to_owned());
            let runs = language.map(|language| highlight::runs(language, &text));
            Row {
                paints: paints(runs.unwrap_or_default()),
                number: line.new.or(line.old).unwrap_or(0),
                sign,
                text,
            }
        });
        let rows: Vec<Row> = rows.collect();
        Self {
            longest: longest(rows.iter().map(|row| row.text.len())),
            rows,
            added: [look.diff_add_bg, look.diff_add_text],
            removed: [look.diff_remove_bg, look.diff_remove_text],
            count,
        }
    }

    /// How many of them do not show.
    pub fn hidden(&self) -> usize {
        self.count - self.rows.len()
    }

    pub fn said(&self) -> Said {
        Said::Runs(self.rows.iter().map(|row| row.text.clone()).collect())
    }

    /// The change as Git writes one.
    pub fn told(&self) -> String {
        let rows = self
            .rows
            .iter()
            .map(|row| format!("{}{}", char::from(row.sign), row.text));
        rows.collect::<Vec<_>>().join("\n")
    }

    /// How they are set (`.dl`).
    pub fn set(&self, cx: &App) -> Set {
        let color = cx.look().code_text;
        let set = set(1.62, color, cx);
        let highest = self.rows.iter().map(|row| row.number).max();
        Set {
            // The signs have a column of their own after the numbers.
            numbers: vec![
                numbers(highest.unwrap_or(0), &set),
                Numbers {
                    width: px(16.),
                    after: px(0.),
                },
            ],
            right: px(14.),
            ..set
        }
    }
}

impl Lines for Changed {
    fn identity(&self) -> *const () {
        std::ptr::from_ref(self).cast()
    }

    fn count(&self) -> usize {
        self.rows.len()
    }

    fn line(&self, at: usize) -> Line<'_> {
        let row = &self.rows[at];
        let (sign, own) = match row.sign {
            b'+' => ('+', Some(self.added)),
            b'-' => ('−', Some(self.removed)),
            _ => (' ', None),
        };
        Line {
            text: &row.text,
            paints: row.paints.clone(),
            ground: own.map(|[ground, _]| ground),
            numbers: [Some(row.number), None],
            sign: own.map(|[_, color]| (sign, color)),
            ..Line::default()
        }
    }

    fn longest(&self) -> &[usize] {
        &self.longest
    }
}

/// What a command printed, or the end of it.
pub struct Printed {
    streams: Vec<Rc<Code>>,
    /// The first line that shows, and how many do.
    from: usize,
    count: usize,
    longest: Vec<usize>,
    fails: Hsla,
    works: Hsla,
    /// The command went well, whatever words its lines hold.
    well: bool,
}

/// What Claude Code writes after what a command printed, for its agent alone.
const NOTE: &str = "Shell cwd was reset to ";

impl Printed {
    /// The last `most` lines of `streams`, one after another, that say something, or all of them.
    pub fn new(streams: Vec<Rc<Code>>, most: Option<usize>, look: &Tokens) -> Self {
        let all: usize = streams.iter().map(|code| code.count()).sum();
        let mut printed = Self {
            from: 0,
            count: all,
            longest: Vec::new(),
            streams,
            fails: look.code_danger,
            works: look.code_success,
            well: false,
        };
        if let Some(most) = most {
            let says_nothing = |at: &usize| {
                let line = printed.text(*at).trim();
                line.is_empty() || line.starts_with(NOTE)
            };
            let end = (0..all)
                .rev()
                .find(|at| !says_nothing(at))
                .map_or(0, |at| at + 1);
            printed.count = most.min(end);
            printed.from = end - printed.count;
        }
        printed.longest = match printed.streams.as_slice() {
            // It is known of a stream that is long.
            [one] if printed.count == all => one.longest().to_vec(),
            _ => longest((0..printed.count).map(|at| printed.text(at).len())),
        };
        printed
    }

    /// Of a command that went well where `well`: a line of it is wrong only as it begins as an error does.
    pub fn went(self, well: bool) -> Self {
        Self { well, ..self }
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// How many lines stand above those that show.
    #[cfg(test)]
    pub fn hidden(&self) -> usize {
        self.from
    }

    pub fn text(&self, at: usize) -> &str {
        let mut at = self.from + at;
        for stream in &self.streams {
            if at < stream.count() {
                return stream.line(at).text;
            }
            at -= stream.count();
        }
        ""
    }

    pub fn said(&self) -> Said {
        let texts = (0..self.count).map(|at| self.text(at).to_owned().into());
        Said::Runs(texts.collect())
    }

    /// How they are set (`.printed`).
    pub fn set(&self, cx: &App) -> Set {
        set(1.6, cx.look().text_muted, cx)
    }
}

impl Lines for Printed {
    fn identity(&self) -> *const () {
        std::ptr::from_ref(self).cast()
    }

    fn count(&self) -> usize {
        self.count
    }

    fn line(&self, at: usize) -> Line<'_> {
        let text = self.text(at);
        Line {
            text,
            color: match tells(text, self.well) {
                Tells::Wrong => Some(self.fails),
                Tells::Right => Some(self.works),
                Tells::Nothing => None,
            },
            ..Line::default()
        }
    }

    fn longest(&self) -> &[usize] {
        &self.longest
    }
}

/// How the lines of a file it read are set, numbered from `first`.
pub fn read(code: &Code, cx: &App) -> Set {
    let set = set(1.6, cx.look().code_text, cx);
    match code.first {
        Some(first) => Set {
            numbers: vec![numbers(first + code.count() as u64, &set)],
            left: px(4.),
            ..set
        },
        None => set,
    }
}

/// How something given to a call is set.
pub fn given(cx: &App) -> Set {
    set(1.6, cx.look().code_text, cx)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tells {
    Wrong,
    Right,
    Nothing,
}

/// Whether a line of what a command printed tells that something went wrong, or right. One of a command
/// that went `well` may speak of errors, as any text does.
fn tells(line: &str, well: bool) -> Tells {
    // A line that long is no message.
    if line.len() > 2000 {
        return Tells::Nothing;
    }
    let line = line.trim();
    let low = line.to_ascii_lowercase();
    let holds = |words: &[&str]| words.iter().any(|word| low.contains(word));
    let wrong = || {
        let fine = holds(&["0 errors", "no errors", "0 failed", "0 failures"]);
        let begins = [
            "error:",
            "error[",
            "fatal:",
            "npm err!",
            "traceback (most recent",
        ];
        let begins = begins.iter().any(|mark| low.starts_with(mark));
        let speaks = || {
            low.starts_with("error")
                || holds(&[
                    "error:",
                    "error[",
                    " denied",
                    "refused",
                    "etimedout",
                    "fatal:",
                ])
                || holds(&["panicked at", "traceback (most recent", " failed"])
        };
        !fine && (begins || !well && speaks())
    };
    let right = || low.ends_with(" ok") || low.ends_with(" successful");
    if line.starts_with(['✗', '×', '✖']) || wrong() {
        Tells::Wrong
    } else if line.starts_with(['✓', '✔']) || right() {
        Tells::Right
    } else {
        Tells::Nothing
    }
}

/// `text` with each `word` in it marked.
pub fn wanted(text: &str, word: &str) -> Vec<Child> {
    let (low, sought) = (text.to_lowercase(), word.to_lowercase());
    // Letters that change how long they are would tell another place.
    if sought.is_empty() || low.len() != text.len() {
        return vec![text.to_owned().into()];
    }
    let mut parts = Vec::new();
    let mut from = 0;
    while let Some(at) = low[from..].find(&sought) {
        let (begin, end) = (from + at, from + at + sought.len());
        let (Some(before), Some(own)) = (text.get(from..begin), text.get(begin..end)) else {
            break;
        };
        parts.push(before.to_owned().into());
        parts.push(el("mark").child(own.to_owned()).into());
        from = end;
    }
    parts.push(text.get(from..).unwrap_or_default().to_owned().into());
    parts
}

/// The path of a file with its folders quieter than its name, before which they give way.
pub fn path(own: El, path: &str) -> El {
    let whole = path.trim_end_matches(['/', '\\']);
    let at = whole.rfind(['/', '\\']).map_or(0, |at| at + 1);
    let (folders, name) = path.split_at(at);
    let folders = (!folders.is_empty()).then(|| el("i").child(folders.to_owned()));
    own.children(folders)
        .child(el("span").child(name.to_owned()))
}

/// The name of a file, without its folders.
pub fn name_of(path: &str) -> SharedString {
    let at = path.rfind(['/', '\\']).map_or(0, |at| at + 1);
    path[at..].to_owned().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_tells_how_it_went() {
        let bad = |line| tells(line, false);
        assert_eq!(bad("error[E0599]: no method"), Tells::Wrong);
        assert_eq!(bad("npm ERR! connect ECONNREFUSED"), Tells::Wrong);
        assert_eq!(bad("ssh: Permission denied"), Tells::Wrong);
        assert_eq!(bad("Found 0 errors"), Tells::Nothing);
        assert_eq!(bad("test result: ok. 12 passed; 0 failed"), Tells::Nothing);
        assert_eq!(bad("test a::b ... ok"), Tells::Right);
        assert_eq!(bad("✓ built in 3s"), Tells::Right);
        assert_eq!(bad("Compiling serde"), Tells::Nothing);
        // What went well only speaks of errors, unless a line begins as one.
        assert_eq!(
            tells("- a worktree whose merge was refused", true),
            Tells::Nothing
        );
        assert_eq!(tells("error: two of them", true), Tells::Wrong);
    }

    #[test]
    fn what_was_looked_for_is_marked() {
        let says = |parts: Vec<Child>| {
            let parts = parts.iter().map(|part| match part {
                Child::Text(text) => text.to_string(),
                Child::El(el) => format!("[{}]", el.to_string().trim_start_matches("mark: ")),
                Child::Any(_) => "?".into(),
            });
            parts.collect::<String>()
        };
        let line = "const next = windAt(station) // WINDAT";
        assert_eq!(
            says(wanted(line, "windat")),
            "const next = [windAt](station) // [WINDAT]"
        );
        assert_eq!(says(wanted("nothing", "windAt")), "nothing");
        assert_eq!(says(wanted("nothing", "")), "nothing");
    }

    fn look(cx: &mut gpui_kit::TestAppContext) -> Rc<Tokens> {
        let staged = serde_json::json!({ "conversations": [] });
        cx.update(|cx| {
            crate::model::Model::stage(staged, 0, cx);
            crate::look::init(&Default::default(), None, cx);
            cx.look()
        })
    }

    #[gpui_kit::test]
    fn a_change_shows_its_first_lines_with_their_numbers(cx: &mut gpui_kit::TestAppContext) {
        let look = look(cx);
        let hunk = Hunk {
            old_start: 4,
            old_lines: 2,
            new_start: 4,
            new_lines: 2,
            lines: [" a", "-b", "+c", "+d", " e"].map(Into::into).to_vec(),
        };
        let all = Changed::new(std::slice::from_ref(&hunk), "a.txt", None, &look);
        let numbers: Vec<_> = all.rows.iter().map(|row| (row.sign, row.number)).collect();
        let told = [(b' ', 4), (b'-', 5), (b'+', 5), (b'+', 6), (b' ', 7)];
        assert_eq!(numbers, told);
        let some = |most| Changed::new(std::slice::from_ref(&hunk), "a.txt", Some(most), &look);
        assert_eq!((some(2).count(), some(2).hidden()), (2, 3));
        // One line alone is not folded away.
        assert_eq!((some(4).count(), some(4).hidden()), (5, 0));
    }

    #[gpui_kit::test]
    fn a_command_shows_the_end_of_what_it_printed(cx: &mut gpui_kit::TestAppContext) {
        let look = look(cx);
        let code = |text: &str| Rc::new(Code::new(text.to_owned()));
        let streams = || vec![code("one\ntwo\nthree\n"), code("error: four\n")];
        let printed = Printed::new(streams(), Some(2), &look);
        let lines: Vec<_> = (0..printed.count()).map(|at| printed.text(at)).collect();
        assert_eq!((lines, printed.hidden()), (vec!["three", "error: four"], 2));
        assert_eq!(printed.line(1).color, Some(look.code_danger));
        assert_eq!(Printed::new(streams(), None, &look).count(), 4);
        assert!(Printed::new(vec![code("")], Some(5), &look).is_empty());
        // What its CLI tells the agent after it is none of it.
        let noted = || vec![code("one\ntwo\n\nShell cwd was reset to C:\\home\n")];
        let printed = Printed::new(noted(), Some(5), &look);
        let lines: Vec<_> = (0..printed.count()).map(|at| printed.text(at)).collect();
        assert_eq!(lines, ["one", "two"]);
        assert!(
            Printed::new(noted(), None, &look).count() > 3,
            "all of it is all of it"
        );
    }
}
