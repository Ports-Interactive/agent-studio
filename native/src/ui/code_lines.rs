//! Text in lines of one height that never wrap, as code, a program's output and a diff are. Only the
//! lines in sight are made, and of a long one only what is in sight of it, so a result of a million
//! lines, or of one line a megabyte long, scrolls as a short one does.
#[cfg(test)]
mod tests;

use super::Pass;
use crate::{
    look::{HasLook, Tokens},
    text::{
        Said,
        choice::{self, Joint, Marked, Marks, Place, Runs, Stretch, Told},
        highlight::{Paint, Run, Syntax},
    },
};
use gpui_kit::{
    App, Bounds, ContentMask, CursorStyle, Element, ElementId, Font, FontStyle, FontWeight,
    GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId, LayoutId, Pixels, Point,
    ShapedLine, SharedString, Size, Style, TextAlign, TextRun, Window, fill, point, px, relative,
    size,
};
use std::{borrow::Cow, ops::Range, rc::Rc, str::Chars, sync::Arc};

/// A line is shaped this many letters at a time.
const PART: usize = 512;

/// One line.
#[derive(Clone, Debug, Default)]
pub struct Line<'a> {
    pub text: &'a str,
    /// In place of the text's own color.
    pub color: Option<Hsla>,
    /// Parts of it drawn in a way of their own, by their bytes, one after another.
    pub paints: Vec<(Range<usize>, Paint)>,
    /// What lies beneath all of it.
    pub ground: Option<Hsla>,
    /// Its number in each column of them.
    pub numbers: [Option<u64>; 2],
    /// A sign in place of its second number, at the beginning of that column.
    pub sign: Option<(char, Hsla)>,
    /// It stands across the columns of numbers, with room above and below, as a heading among the
    /// lines does.
    pub heads: bool,
}

/// The lines of a text.
pub trait Lines {
    /// Tells the text from others: it is measured once.
    fn identity(&self) -> *const ();
    fn count(&self) -> usize;
    fn line(&self, at: usize) -> Line<'_>;
    /// Which lines may be the longest.
    fn longest(&self) -> &[usize];
    /// The headings among them, in order.
    fn heads(&self) -> &[usize] {
        &[]
    }
}

/// The places of the longest few of `lengths`, which are told in letters: the longest as it is
/// drawn is among them.
pub fn longest(lengths: impl Iterator<Item = usize>) -> Vec<usize> {
    const FEW: usize = 4;
    let mut found: Vec<(usize, usize)> = Vec::with_capacity(FEW + 1);
    for (at, length) in lengths.enumerate() {
        if found.len() == FEW && found[FEW - 1].0 >= length {
            continue;
        }
        let place = found.partition_point(|(other, _)| *other >= length);
        found.insert(place, (length, at));
        found.truncate(FEW);
    }
    found.into_iter().map(|(_, at)| at).collect()
}

/// A column of numbers before the lines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Numbers {
    pub width: Pixels,
    /// The room between its figures and what follows.
    pub after: Pixels,
}

/// How lines are set.
#[derive(Clone, Debug, PartialEq)]
pub struct Set {
    pub font: Font,
    pub size: Pixels,
    pub leading: Pixels,
    pub color: Hsla,
    /// Of the numbers.
    pub faint: Hsla,
    pub selection: Hsla,
    /// Above and below all of them.
    pub along: Pixels,
    pub left: Pixels,
    pub right: Pixels,
    pub numbers: Vec<Numbers>,
    /// The numbers stay in sight as the lines scroll sideways, on this.
    pub stays: Option<Hsla>,
    /// The room above and below a heading, and before it.
    pub head: [Pixels; 2],
    /// How many columns apart tabs stop (`tab-size`).
    pub tabs: usize,
}

/// How high a line `times` as high as its letters is, in the 64ths of the display's pixels that a
/// browser lays lines out by: the letters' size goes to the nearest, and their line is cut to one.
/// Many of them add up.
pub fn code_leading(size: Pixels, times: f32, scale: f32) -> Pixels {
    let letters = (size.as_f32() * scale * 64.).round();
    // What is a whole one but for the least of a float stays.
    px((letters * times + 1. / 256.).floor() / 64. / scale)
}

/// Shows `lines`, as wide as the longest and at least as wide as what they stand in.
pub fn code_lines(id: impl Into<ElementId>, lines: Rc<dyn Lines>, set: Set) -> CodeLines {
    CodeLines {
        id: id.into(),
        lines,
        set,
    }
}

#[derive(Clone)]
pub struct CodeLines {
    id: ElementId,
    lines: Rc<dyn Lines>,
    set: Set,
}

/// How wide the longest line is, as it was last measured.
struct Measured {
    of: *const (),
    set: Set,
    count: usize,
    width: Pixels,
}

/// `text` as it is drawn: tabs reach their stops, which are `tabs` columns apart, and what no font has
/// a letter for takes no room.
fn shown(text: &str, tabs: usize) -> Cow<'_, str> {
    if !text.contains(|letter: char| letter.is_control()) {
        return Cow::Borrowed(text);
    }
    let mut drawn = String::with_capacity(text.len() + 16);
    let mut column = 0;
    for letter in text.chars() {
        match letter {
            '\t' => {
                let stop = tabs - column % tabs;
                drawn.extend(std::iter::repeat_n(' ', stop));
                column += stop;
            }
            letter if letter.is_control() => {}
            letter => {
                drawn.push(letter);
                column += 1;
            }
        }
    }
    Cow::Owned(drawn)
}

/// Goes along a text letter by letter, by its bytes as it was and as it is drawn.
struct Walk<'a> {
    letters: Chars<'a>,
    tabs: usize,
    from: usize,
    to: usize,
    column: usize,
}

impl<'a> Walk<'a> {
    fn new(text: &'a str, tabs: usize) -> Self {
        Self {
            letters: text.chars(),
            tabs,
            from: 0,
            to: 0,
            column: 0,
        }
    }

    /// Goes on by a letter, unless there is none.
    fn step(&mut self) -> bool {
        let Some(letter) = self.letters.next() else {
            return false;
        };
        let stop = self.tabs - self.column % self.tabs;
        let (drawn, columns) = match letter {
            '\t' => (stop, stop),
            letter if letter.is_control() => (0, 0),
            letter => (letter.len_utf8(), 1),
        };
        self.from += letter.len_utf8();
        self.to += drawn;
        self.column += columns;
        true
    }

    /// Where the byte `at` is once it is drawn, for one no earlier than those asked before.
    fn drawn(&mut self, at: usize) -> usize {
        while self.from < at && self.step() {}
        self.to
    }
}

/// Where the byte `at` of `text` is once it is drawn, or the other way with `back`.
fn moved(text: &str, tabs: usize, at: usize, back: bool) -> usize {
    let mut walk = Walk::new(text, tabs);
    if back {
        while walk.to < at && walk.step() {}
        return walk.from;
    }
    walk.drawn(at)
}

/// The next letter's start at `at` or after it.
fn boundary(text: &str, mut at: usize) -> usize {
    at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at += 1;
    }
    at
}

impl Set {
    fn numbers_width(&self) -> Pixels {
        self.numbers
            .iter()
            .fold(px(0.), |sum, column| sum + column.width)
    }

    /// Where the line at `at` begins below the first, with `heads` headings among all.
    fn top(&self, at: usize, heads: &[usize]) -> Pixels {
        let before = heads.partition_point(|head| *head < at);
        self.leading * at as f32 + self.head[0] * 2. * before as f32
    }

    /// The line at `y` below the first.
    fn at(&self, y: Pixels, count: usize, heads: &[usize]) -> usize {
        let (mut low, mut high) = (0, count);
        while low + 1 < high {
            let middle = (low + high) / 2;
            if self.top(middle, heads) <= y {
                low = middle;
            } else {
                high = middle;
            }
        }
        low
    }

    fn runs(&self, text: &str, line: &Line, from: usize, look: &Tokens) -> Vec<TextRun> {
        let plain = line.color.unwrap_or(self.color);
        let run = |length: usize, paint: Paint| TextRun {
            len: length,
            font: Font {
                style: if paint.italic && look.leans {
                    FontStyle::Italic
                } else {
                    self.font.style
                },
                weight: if paint.bold {
                    FontWeight(700.)
                } else {
                    self.font.weight
                },
                ..self.font.clone()
            },
            color: syntax_color(paint.color, look).unwrap_or(plain),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let (mut runs, mut at, to) = (Vec::new(), from, from + text.len());
        let clip = |place: usize| place.clamp(from, to);
        let first = line.paints.partition_point(|(range, _)| range.end <= from);
        for (range, paint) in &line.paints[first..] {
            if range.start >= to {
                break;
            }
            let (start, end) = (clip(range.start), clip(range.end));
            if start > at {
                runs.push(run(start - at, Paint::default()));
            }
            runs.push(run(end - start, *paint));
            at = end;
        }
        if at < to {
            runs.push(run(to - at, Paint::default()));
        }
        runs
    }

    /// The runs of a part of a line that begins at `from`. Those of `bright`, one after another, are in
    /// the color such have that something is behind.
    fn runs_with(
        &self,
        (text, from): (&str, usize),
        line: &Line,
        bright: &[Range<usize>],
        look: &Tokens,
    ) -> Vec<TextRun> {
        let runs = self.runs(text, line, from, look);
        if bright.is_empty() {
            return runs;
        }
        let mut at = from;
        let mut parts = Vec::with_capacity(runs.len() + 2);
        for run in runs {
            let end = at + run.len;
            while at < end {
                let next = bright.partition_point(|own| own.end <= at);
                let next = bright.get(next).cloned().unwrap_or(end..end);
                let is_bright = next.start <= at;
                let to = if is_bright { next.end } else { next.start }.min(end);
                parts.push(TextRun {
                    len: to - at,
                    color: if is_bright { look.text } else { run.color },
                    ..run.clone()
                });
                at = to;
            }
        }
        parts
    }

    /// Shapes the parts of a line that lie between `left` and `right` from its beginning, each told
    /// with its first byte and where it begins.
    fn parts(
        &self,
        line: &Line,
        bright: &[Range<usize>],
        [left, right]: [Pixels; 2],
        look: &Tokens,
        window: &Window,
        mut each: impl FnMut(usize, Pixels, ShapedLine),
    ) {
        let written = line.text;
        let (mut from, mut x) = (0, px(0.));
        if written.len() > PART && written.is_ascii() && left > px(0.) {
            // Letters of one width need not be shaped to be passed over.
            let letter = self.letter(window);
            let parts = ((left / letter) as usize / PART).min(written.len() / PART);
            from = parts * PART;
            x = letter * from as f32;
        }
        while from < written.len() && x < right {
            let to = boundary(written, from + PART);
            let part = &written[from..to];
            let runs = self.runs_with((part, from), line, bright, look);
            let system = window.text_system();
            let shaped = system.shape_line(part.to_owned().into(), self.size, &runs, None);
            let width = shaped.width();
            if x + width >= left {
                each(from, x, shaped);
            }
            from = to;
            x += width;
        }
    }

    fn letter(&self, window: &Window) -> Pixels {
        let system = window.text_system();
        let font = system.resolve_font(&self.font);
        let advance = system.ch_advance(font, self.size);
        advance.unwrap_or(self.size * 0.6).max(px(1.))
    }

    /// Where the byte `at` of a line stands from its beginning.
    fn place(&self, line: &Line, at: usize, look: &Tokens, window: &Window) -> Pixels {
        if line.text.len() > PART && line.text.is_ascii() {
            return self.letter(window) * at as f32;
        }
        let mut place = px(0.);
        let whole = [px(0.), px(f32::MAX)];
        self.parts(line, &[], whole, look, window, |from, x, shaped| {
            if from <= at {
                place = x + shaped.x_for_index((at - from).min(shaped.len()));
            }
        });
        place
    }

    /// The byte of a line nearest to `x` from its beginning.
    fn nearest(&self, line: &Line, x: Pixels, look: &Tokens, window: &Window) -> usize {
        let mut nearest = if x <= px(0.) { 0 } else { line.text.len() };
        let near = [x.max(px(0.)), x.max(px(0.)) + px(1.)];
        self.parts(line, &[], near, look, window, |from, start, shaped| {
            if start <= x && x < start + shaped.width() {
                nearest = from + shaped.closest_index_for_x(x - start);
            }
        });
        nearest
    }
}

/// The lines as they are chosen: each is read after the one above it.
struct Read {
    own: CodeLines,
    look: Rc<Tokens>,
    size: Size<Pixels>,
}

impl Read {
    fn at(&self, at: Point<f32>) -> Point<Pixels> {
        at.map(|place| px(place / self.look.scale))
    }
}

impl Runs for Read {
    fn count(&self) -> usize {
        self.own.lines.count()
    }

    fn text(&self, run: usize) -> SharedString {
        self.own.lines.line(run).text.to_owned().into()
    }

    fn place(&self, run: usize) -> Place {
        (run as u32, 0, 0)
    }

    fn joint(&self, _: usize) -> Joint {
        Joint::default()
    }

    fn nearest(&self, at: Point<f32>) -> Option<(usize, (f32, f32))> {
        let count = self.count();
        let (at, set) = (self.at(at), &self.own.set);
        let past = |at: Pixels, length: Pixels| (-at).max(at - length).max(px(0.)).as_f32();
        let off = (past(at.y, self.size.height), past(at.x, self.size.width));
        (count > 0).then(|| (set.at(at.y - set.along, count, self.own.heads()), off))
    }

    fn index_at(&self, run: usize, at: Point<f32>, window: &Window) -> usize {
        let own = &self.own;
        let line = own.lines.line(run);
        let text = own.shown(line.text);
        let x = self.at(at).x - own.inset(&line);
        let drawn = Line {
            text: &text,
            paints: Vec::new(),
            ..line
        };
        let nearest = own.set.nearest(&drawn, x, &self.look, window);
        moved(own.lines.line(run).text, own.tabs(), nearest, true)
    }

    fn bounds(&self, run: usize, within: Range<usize>, window: &Window) -> Bounds<f32> {
        let own = &self.own;
        let line = own.lines.line(run);
        let text = own.shown(line.text);
        let place = |at: usize| moved(line.text, own.tabs(), at, false);
        let (from, to) = (place(within.start), place(within.end));
        let drawn = Line {
            text: &text,
            paints: Vec::new(),
            ..line
        };
        let place = |at: usize| own.set.place(&drawn, at, &self.look, window);
        let (from, to) = (place(from), place(to));
        let room = if drawn.heads { own.set.head[0] } else { px(0.) };
        let top = own.set.along + own.set.top(run, own.heads()) + room;
        let scaled = |length: Pixels| length.as_f32() * self.look.scale;
        Bounds::new(
            point(own.inset(&drawn) + from, top).map(scaled),
            size(to - from, own.set.leading).map(scaled),
        )
    }
}

/// A part of a line that was shaped: its first byte, where that begins, and its letters.
type Part = (usize, Pixels, ShapedLine);

/// From where to where in a line its bytes `within` go, as far as they are in `parts` of it.
fn across(parts: &[Part], within: &Range<usize>) -> Option<Range<Pixels>> {
    let first = parts.partition_point(|(from, _, shaped)| from + shaped.len() <= within.start);
    let last = parts.partition_point(|(from, ..)| *from < within.end);
    let own = parts.get(first..last)?;
    let place = |(from, x, shaped): &Part, at: usize| {
        *x + shaped.x_for_index(at.saturating_sub(*from).min(shaped.len()))
    };
    Some(place(own.first()?, within.start)..place(own.last()?, within.end))
}

/// `own`, one after another, with `other` among them.
fn joined(own: Vec<Range<usize>>, other: Range<usize>) -> Vec<Range<usize>> {
    let mut all = own;
    all.push(other);
    all.sort_by_key(|range| range.start);
    let mut joined: Vec<Range<usize>> = Vec::with_capacity(all.len());
    for range in all.into_iter().filter(|range| !range.is_empty()) {
        match joined.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => joined.push(range),
        }
    }
    joined
}

impl CodeLines {
    fn heads(&self) -> &[usize] {
        self.lines.heads()
    }

    fn tabs(&self) -> usize {
        self.set.tabs.max(1)
    }

    /// A line's text as it is drawn.
    fn shown<'a>(&self, text: &'a str) -> Cow<'a, str> {
        shown(text, self.tabs())
    }

    fn height(&self) -> Pixels {
        let count = self.lines.count();
        self.set.top(count, self.heads()) + self.set.along * 2.
    }

    /// The text of the lines begins this far from their left edge.
    fn inset(&self, line: &Line) -> Pixels {
        match line.heads {
            true => self.set.head[1],
            false => self.set.numbers_width() + self.set.left,
        }
    }

    fn paint_line(
        &self,
        at: usize,
        origin: Point<Pixels>,
        sight: Bounds<Pixels>,
        (chosen, marks): (Option<(&Stretch, &Told)>, Option<&Marks>),
        window: &mut Window,
        cx: &mut App,
    ) {
        let (set, look) = (&self.set, cx.look());
        let line = self.lines.line(at);
        let text = self.shown(line.text);
        let inset = self.inset(&line);
        // They are told by the bytes of the text as it was, not as it is drawn.
        let paints = match &text {
            Cow::Borrowed(_) => line.paints,
            Cow::Owned(_) => {
                let place = |at: usize| moved(line.text, self.tabs(), at, false);
                let paints = line.paints.into_iter();
                paints
                    .map(|(range, paint)| (place(range.start)..place(range.end), paint))
                    .collect()
            }
        };
        let line = Line {
            text: &text,
            paints,
            ..line
        };
        let start = origin.x + inset;
        // What is marked and what is chosen, by the bytes of the text as it was, and its end where
        // that is chosen too.
        let whole = self.lines.line(at).text;
        let mut walk = Walk::new(whole, self.tabs());
        let marked = marks.map(|marks| marks.within((at as u32, 0, 0), whole, 0));
        let marked = marked.into_iter().flatten().map(|own| Marked {
            within: walk.drawn(own.within.start)..walk.drawn(own.within.end),
            ..own
        });
        let marked: Vec<Marked> = marked.collect();
        let chosen = chosen.and_then(|(chosen, told)| {
            let within = chosen.within(told, (at as u32, 0, 0), whole.len())?;
            let place = |at: usize| moved(whole, self.tabs(), at.min(whole.len()), false);
            Some((
                place(within.start)..place(within.end),
                within.end > whole.len(),
            ))
        });
        let mut bright: Vec<_> = marked.iter().map(|own| own.within.clone()).collect();
        if let Some((chosen, _)) = &chosen {
            bright = joined(bright, chosen.clone());
        }
        let from = [sight.left() - start, sight.right() - start];
        let mut parts: Vec<Part> = Vec::new();
        set.parts(&line, &bright, from, &look, window, |first, x, shaped| {
            parts.push((first, x, shaped))
        });
        // Many may be marked in a long line, of which those in sight are filled.
        let first = parts.first().map_or(0, |(from, ..)| *from);
        let first = marked.partition_point(|own| own.within.end <= first);
        for own in &marked[first..] {
            let Some(across) = across(&parts, &own.within) else {
                break;
            };
            let color = match own.is_at {
                true => look.find_current,
                false => look.find_match,
            };
            let corner = point(start + across.start, origin.y);
            let bounds = Bounds::new(corner, size(across.end - across.start, set.leading));
            window.paint_quad(fill(bounds, color));
        }
        if let Some((chosen, with_end)) = &chosen {
            let place = |byte| set.place(&line, byte, &look, window);
            let end = if *with_end {
                set.letter(window)
            } else {
                px(0.)
            };
            let (from, to) = (place(chosen.start), place(chosen.end) + end);
            let corner = point(start + from, origin.y);
            let bounds = Bounds::new(corner, size(to - from, set.leading));
            window.paint_quad(fill(bounds, set.selection));
        }
        // The tests' own text system draws no letter.
        #[cfg(test)]
        if let (Some((from, x, _)), Some((_, to, last))) = (parts.first(), parts.last()) {
            let room = size(*to + last.width() - *x, set.leading);
            let bounds = Bounds::new(point(start + *x, origin.y), room);
            window.note_drawn_text(&line.text[*from..], bounds);
        }
        for (_, x, shaped) in parts {
            let corner = point(start + x, origin.y);
            let _ = shaped.paint(corner, set.leading, TextAlign::Left, None, window, cx);
        }
    }

    fn paint_numbers(&self, of: &Line, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let (set, look) = (&self.set, cx.look());
        let mut right = origin.x;
        if let (Some((sign, color)), Some(first)) = (of.sign, set.numbers.first()) {
            let line = Line {
                color: Some(color),
                ..Line::default()
            };
            let text = sign.to_string();
            let runs = set.runs(&text, &line, 0, &look);
            let shaped = window
                .text_system()
                .shape_line(text.into(), set.size, &runs, None);
            let corner = point(origin.x + first.width, origin.y);
            let _ = shaped.paint(corner, set.leading, TextAlign::Left, None, window, cx);
        }
        for (column, number) in set.numbers.iter().zip(of.numbers) {
            right += column.width;
            let Some(number) = number else { continue };
            let line = Line {
                color: Some(set.faint),
                ..Line::default()
            };
            let text = number.to_string();
            let runs = set.runs(&text, &line, 0, &look);
            let system = window.text_system();
            let shaped = system.shape_line(text.into(), set.size, &runs, None);
            let corner = point(right - column.after - shaped.width(), origin.y);
            let _ = shaped.paint(corner, set.leading, TextAlign::Left, None, window, cx);
        }
    }
}

impl Element for CodeLines {
    type RequestLayoutState = ();
    type PrepaintState = Option<(Hitbox, Rc<Told>)>;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Pass {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let of = self.lines.identity();
        let kept = window.use_keyed_state("longest", cx, |_, _| None::<Measured>);
        let count = self.lines.count();
        let known = kept
            .read(cx)
            .as_ref()
            .filter(|known| known.of == of && known.count == count && known.set == self.set);
        let width = known.map(|known| known.width).unwrap_or_else(|| {
            let look = cx.look();
            let widths = self.lines.longest().iter().map(|at| {
                let line = self.lines.line(*at);
                let text = self.shown(line.text);
                let line = Line {
                    text: &text,
                    ..line
                };
                self.inset(&line) + self.set.place(&line, text.len(), &look, window)
            });
            let width = widths.fold(px(0.), Pixels::max);
            // Kept for the frames to come: nothing shown changes with it.
            kept.update(cx, |kept, _| {
                *kept = Some(Measured {
                    of,
                    set: self.set.clone(),
                    count,
                    width,
                });
            });
            width
        });
        let mut style = Style {
            flex_shrink: 0.,
            flex_grow: 1.,
            ..Style::default()
        };
        style.size.width = (width + self.set.right).ceil().into();
        style.size.height = self.height().into();
        style.min_size.width = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let look = cx.look();
        let scale = look.scale;
        let corner = bounds.origin.map(|place| place.as_f32() * scale);
        let read = Read {
            own: self.clone(),
            look,
            size: bounds.size,
        };
        let told = choice::tell(id?, Rc::new(read), corner, scale, window, cx);
        let sight = bounds.intersect(&window.content_mask().bounds);
        let shows = sight.size.width > px(0.) && sight.size.height > px(0.);
        shows.then(|| (window.insert_hitbox(sight, HitboxBehavior::Normal), told))
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some((hitbox, told)) = hitbox.take() else {
            return;
        };
        let count = self.lines.count();
        if count == 0 {
            return;
        }
        let sight = hitbox.bounds;
        window.set_cursor_style(CursorStyle::IBeam, &hitbox);
        choice::listen(&told, &hitbox, window);
        let chosen = choice::chosen(&told, window, cx);
        let chosen = chosen.as_ref().map(|chosen| (chosen, &*told));
        let marks = Marks::of(&told);
        let set = self.set.clone();
        let top = bounds.top() + set.along;
        let first = set.at(sight.top() - top, count, self.heads());
        let last = set.at(sight.bottom() - top, count, self.heads());
        let left = match set.stays {
            Some(_) => bounds.left().max(sight.left()),
            None => bounds.left(),
        };
        let numbers = set.numbers_width();
        let row = |at: usize| {
            let y = top + set.top(at, self.lines.heads());
            let head = self.lines.line(at).heads;
            let room = if head { set.head[0] } else { px(0.) };
            (y, room)
        };
        for at in first..=last {
            let (y, room) = row(at);
            if let Some(ground) = self.lines.line(at).ground {
                let high = Size::new(bounds.size.width, set.leading + room * 2.);
                let beneath = Bounds::new(point(bounds.left(), y), high);
                window.paint_quad(fill(beneath, ground));
            }
        }
        for at in first..=last {
            let (y, room) = row(at);
            let origin = point(bounds.left(), y + room);
            self.paint_line(at, origin, sight, (chosen, marks.as_ref()), window, cx);
        }
        if numbers > px(0.) {
            // Lines scrolled sideways pass beneath them.
            let column = Bounds::new(point(left, sight.top()), size(numbers, sight.size.height));
            let mask = ContentMask {
                bounds: column.intersect(&sight),
            };
            window.with_content_mask(Some(mask), |window| {
                if let Some(ground) = set.stays {
                    window.paint_quad(fill(column, ground));
                }
                for at in first..=last {
                    let line = self.lines.line(at);
                    if line.heads {
                        continue;
                    }
                    let (y, room) = row(at);
                    self.paint_numbers(&line, point(left, y + room), window, cx);
                }
            });
        }
    }
}

/// A whole text by its lines.
pub struct Code {
    text: SharedString,
    lines: Arc<[Range<usize>]>,
    longest: Vec<usize>,
    /// How its parts are drawn, in order, or nothing for all of it alike.
    pub paints: Vec<Run>,
    /// The number of its first line, where its lines are numbered.
    pub first: Option<u64>,
}

impl Code {
    /// Draws its parts so, as `highlight::runs` tells them.
    pub fn painted(mut self, paints: Vec<Run>) -> Self {
        self.paints = paints;
        self
    }

    /// Numbers its lines from `first` on.
    pub fn numbered(mut self, first: Option<u64>) -> Self {
        self.first = first;
        self
    }
}

impl Code {
    /// The lines of `text`, whose last ends with it: a line ending there begins none.
    pub fn new(text: impl Into<SharedString>) -> Self {
        let text: SharedString = text.into();
        let mut lines = Vec::new();
        let mut from = 0;
        while from < text.len() {
            let rest = &text.as_bytes()[from..];
            let to = rest.iter().position(|byte| *byte == b'\n');
            let end = to.map_or(text.len(), |to| from + to);
            // A carriage return before it is part of the line's ending.
            let trimmed = usize::from(end > from && text.as_bytes()[end - 1] == b'\r');
            lines.push(from..end - trimmed);
            from = end + 1;
        }
        let longest = longest(lines.iter().map(|line| line.len()));
        Self {
            text,
            lines: lines.into(),
            longest,
            paints: Vec::new(),
            first: None,
        }
    }

    pub fn text(&self) -> &SharedString {
        &self.text
    }

    pub fn said(&self) -> Said {
        Said::Lines(self.text.clone(), self.lines.clone())
    }
}

impl Lines for Code {
    fn identity(&self) -> *const () {
        std::ptr::from_ref(self).cast()
    }

    fn count(&self) -> usize {
        self.lines.len()
    }

    fn line(&self, at: usize) -> Line<'_> {
        let range = self.lines[at].clone();
        let first = self.paints.partition_point(|run| run.end <= range.start);
        let (mut paints, mut from) = (Vec::new(), range.start);
        for run in &self.paints[first.min(self.paints.len())..] {
            if from >= range.end {
                break;
            }
            let to = run.end.min(range.end);
            if run.paint != Paint::default() {
                paints.push((from - range.start..to - range.start, run.paint));
            }
            from = to;
        }
        Line {
            text: &self.text[range],
            paints,
            numbers: [self.first.map(|first| first + at as u64), None],
            ..Line::default()
        }
    }

    fn longest(&self) -> &[usize] {
        &self.longest
    }
}

/// The color of a part of code, unless it has the code's own.
pub fn syntax_color(syntax: Syntax, look: &Tokens) -> Option<Hsla> {
    Some(match syntax {
        Syntax::Plain => return None,
        Syntax::Comment => look.syntax_comment,
        Syntax::Keyword => look.syntax_keyword,
        Syntax::String => look.syntax_string,
        Syntax::Number => look.syntax_number,
        Syntax::Title => look.syntax_title,
        Syntax::Type => look.syntax_type,
        Syntax::Deletion => look.syntax_deletion,
    })
}
