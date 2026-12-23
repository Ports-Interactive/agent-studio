//! Code as it is set: which shell runs it, how its block is laid out, and its lines, of which only
//! those in sight are ever shaped.
use super::{
    highlight::{self, Paint, Run, Syntax},
    letters,
    lines::Glyph,
    shaper::Shaper,
    style::{Sheet, line, reach, room},
    unit::Unit,
};
use gpui_kit::{EntityId, Font, FontStyle, FontWeight, SharedString};
use std::{
    cell::{OnceCell, RefCell},
    collections::HashMap,
    ops::Range,
    rc::Rc,
    sync::{Arc, Mutex, OnceLock},
};

/// A family of console languages, each run by a shell of its own (`ConsoleShell` in code-blocks.ts).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Console {
    Posix,
    PowerShell,
    Cmd,
}

impl Console {
    /// What the app's `run_in_console` calls it.
    pub fn id(self) -> &'static str {
        match self {
            Self::Posix => "posix",
            Self::PowerShell => "powershell",
            Self::Cmd => "cmd",
        }
    }
}

/// The shell that runs code its fence calls `label`. Transcripts of sessions mix prompts with what
/// they print, and other languages are mostly parts of files, so neither runs.
pub fn shell(label: &str) -> Option<Console> {
    match label.to_lowercase().as_str() {
        "bash" | "sh" | "shell" | "zsh" => Some(Console::Posix),
        "powershell" | "pwsh" | "ps1" | "ps" => Some(Console::PowerShell),
        "cmd" | "bat" | "batch" | "dos" => Some(Console::Cmd),
        _ => None,
    }
}

/// How each piece of a code is colored, once that is known.
pub type Paints = Arc<Vec<Run>>;

/// Code in its colors, which take a while to find: whoever draws it first has them looked for.
#[derive(Debug, Default)]
pub struct Colors {
    found: OnceLock<Paints>,
    /// The views that drew it without them, the first of which had them looked for.
    waiting: Mutex<Vec<EntityId>>,
    /// Those of the text it goes on from, which it shows until its own are found.
    before: Option<Paints>,
}

impl Colors {
    pub fn after(before: Option<Paints>) -> Self {
        Self {
            before,
            ..Self::default()
        }
    }

    pub fn are_found(&self) -> bool {
        self.found.get().is_some()
    }

    /// Has `view` wait for them, and answers whether it is the first to, which has them found.
    pub fn ask(&self, view: EntityId) -> bool {
        let mut waiting = self.waiting.lock().expect("nothing fails while it is held");
        let is_first = waiting.is_empty();
        if !waiting.contains(&view) {
            waiting.push(view);
        }
        is_first
    }

    /// The views that wait for them, as they are found.
    pub fn waited(&self) -> Vec<EntityId> {
        let waiting = self.waiting.lock();
        waiting.expect("nothing fails while it is held").clone()
    }

    /// Finds them, which takes about a millisecond for every kilobyte.
    pub fn find(&self, language: Option<&'static str>, text: &str) {
        self.found.get_or_init(|| {
            Arc::new(match language {
                Some(language) => highlight::runs(language, text),
                None => Vec::new(),
            })
        });
    }

    pub fn now(&self) -> Option<Paints> {
        self.found.get().or(self.before.as_ref()).cloned()
    }
}

/// The lengths of a block of code.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub border: Unit,
    pub above: Unit,
    pub beside: Unit,
    /// How high a line is, and where in it its letters stand.
    pub line: Unit,
    pub baseline: Unit,
}

/// How high lines of code are for their size.
const LEADING: f32 = 1.65;
/// How many columns a tab goes on to a multiple of.
const TAB: usize = 8;

impl Frame {
    pub fn new(sheet: &Sheet) -> Self {
        let size = sheet.code_size * sheet.scale;
        let (line, own) = (line(LEADING, size), reach(&sheet.code, size));
        Self {
            border: sheet.border(1.),
            above: sheet.px(14.),
            beside: sheet.px(16.),
            line,
            baseline: room(line, own).0,
        }
    }

    /// Where its first line begins.
    pub fn top(&self) -> Unit {
        self.border + self.above
    }
}

/// How wide every character of the code's font is in the display's pixels, if they are all alike.
fn even(sheet: &Sheet, shaper: &dyn Shaper) -> Option<f32> {
    let font = sheet.code.font(FontWeight(400.));
    let wide = |text: &str| {
        let line = shaper.shape(text, sheet.code_size, &[(text.len(), font.clone())]);
        line.width.as_f32() * sheet.scale / text.len() as f32
    };
    let own = wide("0");
    let alike = ["i", "W", "m", " ", ".", "->"];
    alike
        .iter()
        .all(|text| (wide(text) - own).abs() < 0.01)
        .then_some(own)
}

/// The columns of a line of ASCII, or none for one that holds more than that.
fn columns(line: &str) -> Option<usize> {
    line.is_ascii().then(|| {
        line.bytes().fold(0, |column, byte| match byte {
            b'\t' => (column / TAB + 1) * TAB,
            _ => column + 1,
        })
    })
}

/// Code in lines, for one sheet.
pub struct Lines {
    pub text: SharedString,
    sheet: Rc<Sheet>,
    /// Where each line begins.
    starts: Vec<usize>,
    /// How wide the longest line is.
    pub width: Unit,
    even: Option<f32>,
    space: OnceCell<f32>,
    shown: RefCell<Shown>,
}

/// The lines shaped so far, in the colors they were shaped with.
#[derive(Default)]
struct Shown {
    paints: Option<Paints>,
    lines: HashMap<usize, Rc<Line>>,
}

/// A line of code as it is drawn.
#[derive(Debug, Default)]
pub struct Line {
    pub glyphs: Vec<Glyph>,
    /// The color of the glyphs up to each of these.
    pub colors: Vec<(usize, Syntax)>,
    pub width: f32,
}

impl Lines {
    pub fn new(text: SharedString, sheet: &Rc<Sheet>, shaper: &dyn Shaper) -> Self {
        let even = even(sheet, shaper);
        let mut lines = Self {
            starts: std::iter::once(0)
                .chain(text.match_indices('\n').map(|(at, _)| at + 1))
                .collect(),
            text,
            sheet: sheet.clone(),
            width: Unit::ZERO,
            even,
            space: OnceCell::new(),
            shown: RefCell::default(),
        };
        let wide = (0..lines.count()).map(|line| lines.wide(line, shaper));
        lines.width = Unit::holding(wide.fold(0., f32::max));
        lines
    }

    pub fn count(&self) -> usize {
        self.starts.len()
    }

    /// The text of a line, without its end.
    pub fn range(&self, line: usize) -> Range<usize> {
        let end = self.starts.get(line + 1).map(|next| next - 1);
        self.starts[line]..end.unwrap_or(self.text.len())
    }

    /// The line the byte `at` is in, or the end of which it is.
    pub fn line_of(&self, at: usize) -> usize {
        self.starts.partition_point(|start| *start <= at) - 1
    }

    fn wide(&self, line: usize, shaper: &dyn Shaper) -> f32 {
        let text = &self.text[self.range(line)];
        if let (Some(even), Some(columns)) = (self.even, columns(text)) {
            return columns as f32 * even;
        }
        self.shape(line, None, shaper).width
    }

    /// How wide a space is.
    pub fn space(&self, shaper: &dyn Shaper) -> f32 {
        *self.space.get_or_init(|| {
            let runs = [(1, self.font(Paint::default()))];
            let line = shaper.shape(" ", self.sheet.code_size, &runs);
            line.width.as_f32() * self.sheet.scale
        })
    }

    /// A line in the colors `paints` gives the code, shaped now if it was not before.
    pub fn line(&self, line: usize, paints: Option<&Paints>, shaper: &dyn Shaper) -> Rc<Line> {
        let mut shown = self.shown.borrow_mut();
        let same = match (&shown.paints, paints) {
            (Some(own), Some(other)) => Arc::ptr_eq(own, other),
            (None, None) => true,
            _ => false,
        };
        if !same {
            *shown = Shown {
                paints: paints.cloned(),
                lines: HashMap::new(),
            };
        }
        let shaped = shown.lines.entry(line);
        let shaped = shaped.or_insert_with(|| Rc::new(self.shape(line, paints, shaper)));
        shaped.clone()
    }

    fn font(&self, paint: Paint) -> Font {
        let mut font = self
            .sheet
            .code
            .font(FontWeight(if paint.bold { 700. } else { 400. }));
        if paint.italic && self.sheet.leans {
            font.style = FontStyle::Italic;
        }
        font
    }

    fn shape(&self, line: usize, paints: Option<&Paints>, shaper: &dyn Shaper) -> Line {
        let within = self.range(line);
        let (size, scale) = (self.sheet.code_size, self.sheet.scale);
        let mut shaped = Line::default();
        let mut from = within.start;
        let tabs = self.text[within.clone()].match_indices('\t');
        let tabs: Vec<usize> = tabs.map(|(at, _)| within.start + at).collect();
        for end in tabs.iter().copied().chain([within.end]) {
            let mut runs = Vec::new();
            let mut colors = Vec::new();
            for (run, paint) in painted(from..end, paints) {
                let (text, font) = (&self.text[run.clone()], self.font(paint));
                letters::runs(text, &font, true, shaper, |len, font| {
                    runs.push((len, font))
                });
                colors.push((run.end, paint.color));
            }
            if end > from {
                let text = shaper.shape(&self.text[from..end], size, &runs);
                let start = shaped.width;
                for run in &text.runs {
                    for glyph in run.glyphs.iter() {
                        let at = from + glyph.index;
                        let own = colors.partition_point(|(end, _)| *end <= at);
                        let color = colors.get(own).map_or(Syntax::Plain, |(_, color)| *color);
                        match shaped.colors.last_mut() {
                            Some(last) if last.1 == color => {}
                            _ => shaped.colors.push((0, color)),
                        }
                        shaped.glyphs.push(Glyph {
                            id: glyph.id,
                            font: run.font_id,
                            is_emoji: glyph.is_emoji,
                            at,
                            x: start + glyph.position.x.as_f32() * scale,
                            y: glyph.position.y.as_f32() * scale,
                        });
                        let count = shaped.glyphs.len();
                        shaped.colors.last_mut().expect("it was just added").0 = count;
                    }
                }
                shaped.width += text.width.as_f32() * scale;
            }
            if end < within.end {
                let stop = self.space(shaper) * TAB as f32;
                shaped.width = ((shaped.width / stop + 1e-3).floor() + 1.) * stop;
            }
            from = end + 1;
        }
        shaped
    }

    /// Where the character at `at` begins in its line.
    pub fn x_of(&self, line: usize, at: usize, shaper: &dyn Shaper) -> f32 {
        let paints = self.shown.borrow().paints.clone();
        let shaped = self.line(line, paints.as_ref(), shaper);
        let after = shaped.glyphs.partition_point(|glyph| glyph.at <= at);
        let next = shaped.glyphs.get(after);
        let next = next.map_or((self.range(line).end, shaped.width), |glyph| {
            (glyph.at, glyph.x)
        });
        let Some(own) = after.checked_sub(1).map(|at| &shaped.glyphs[at]) else {
            return if at > self.range(line).start {
                next.1
            } else {
                0.
            };
        };
        let count = |from: usize, to: usize| self.text[from..to].chars().count() as f32;
        own.x + (next.1 - own.x) * count(own.at, at) / count(own.at, next.0).max(1.)
    }

    /// The place in the code nearest to `x` in a line.
    pub fn index_at(&self, line: usize, x: f32, shaper: &dyn Shaper) -> usize {
        let within = self.range(line);
        let mut before = (within.start, 0.);
        let text = &self.text[within.clone()];
        for (at, _) in text.char_indices().skip(1).chain([(text.len(), ' ')]) {
            let at = within.start + at;
            let place = self.x_of(line, at, shaper);
            if place >= x {
                return if place - x < x - before.1 {
                    at
                } else {
                    before.0
                };
            }
            before = (at, place);
        }
        within.end
    }
}

/// The runs of some code that are drawn alike.
fn painted(within: Range<usize>, paints: Option<&Paints>) -> Vec<(Range<usize>, Paint)> {
    let mut runs = Vec::new();
    let mut from = within.start;
    if let Some(paints) = paints {
        let first = paints.partition_point(|run| run.end <= from);
        for run in &paints[first..] {
            if from >= within.end {
                break;
            }
            let end = run.end.min(within.end);
            runs.push((from..end, run.paint));
            from = end;
        }
    }
    if from < within.end {
        runs.push((from..within.end, Paint::default()));
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::lines::tests::{Even, sheet};

    #[test]
    fn console_languages_have_a_shell() {
        let shell = |label: &str| shell(label).map(Console::id);
        for label in ["bash", "sh", "shell", "zsh", "Bash"] {
            assert_eq!(shell(label), Some("posix"), "{label}");
        }
        for label in ["powershell", "pwsh", "ps1", "ps"] {
            assert_eq!(shell(label), Some("powershell"), "{label}");
        }
        for label in ["cmd", "bat", "batch", "dos"] {
            assert_eq!(shell(label), Some("cmd"), "{label}");
        }
        for label in ["console", "shell-session", "text", "js", "", "docker"] {
            assert_eq!(shell(label), None, "{label}");
        }
    }

    #[test]
    fn lines_are_as_wide_as_their_columns() {
        let sheet = Rc::new(sheet());
        let lines = |text: &str| Lines::new(text.to_owned().into(), &sheet, &Even);
        assert_eq!(lines("one\n\nthree").count(), 3);
        assert_eq!(lines("one\n\nthree").width, Unit::whole(25));
        // A tab goes on to the eighth column, and to the sixteenth from there.
        assert_eq!(lines("\tx").width, Unit::whole(45));
        assert_eq!(lines("12345678\tx").width, Unit::whole(85));
        assert_eq!(lines("é\té").width, Unit::whole(45));
    }

    #[test]
    fn places_in_a_line_of_code_and_in_its_text_answer_each_other() {
        let sheet = Rc::new(sheet());
        let lines = Lines::new("let x;\n\ty".into(), &sheet, &Even);
        assert_eq!(lines.x_of(0, 4, &Even), 20.);
        assert_eq!(lines.x_of(1, 8, &Even), 40.);
        assert_eq!(lines.x_of(1, 7, &Even), 0.);
        assert_eq!(lines.index_at(0, 21., &Even), 4);
        assert_eq!(lines.index_at(0, 400., &Even), 6);
        assert_eq!(lines.index_at(1, 41., &Even), 8);
    }

    #[test]
    fn each_piece_of_a_line_has_its_color() {
        let sheet = Rc::new(sheet());
        let lines = Lines::new("let x = 1;".into(), &sheet, &Even);
        let paints = Arc::new(highlight::runs("javascript", &lines.text));
        let line = lines.line(0, Some(&paints), &Even);
        assert_eq!(line.colors[0], (3, Syntax::Keyword));
        assert_eq!(line.colors.last().unwrap().0, 10);
        assert!(line.colors.contains(&(9, Syntax::Number)));
        assert_eq!(lines.line(0, None, &Even).colors, [(10, Syntax::Plain)]);
    }
}
