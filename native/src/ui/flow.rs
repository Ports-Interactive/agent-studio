//! Text whose parts differ in more than their color, in the lines a browser gives it: a command in
//! smaller letters of the code font among words, a name to press. GPUI's own text is of one size.
//! White space is one space however it was written, words break where a browser breaks them and only
//! a word longer than a line breaks within, and text kept to one line ends in an ellipsis.
use crate::{
    look::{Tokens, fonts::Face},
    text::line_breaks as breaks,
};
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, Font, FontWeight, GlobalElementId,
    Hsla, InspectorElementId, IntoElement, LayoutId, ParentElement, Pixels, ShapedLine,
    SharedString, Size, Style, Styled, TextAlign, TextRun, Window, div, fill, point, px, size,
};
use std::{ops::Range, rc::Rc};

/// A hair, by which text may be wider than its line.
const HAIR: f32 = 1. / 64.;

/// Draws a control over the part of the text it is, as large as told: a name that takes several
/// lines has one for each, by its number.
type Covers = Rc<dyn Fn(usize, Size<Pixels>) -> AnyElement>;

struct Control {
    underline: Hsla,
    covers: Covers,
}

struct Span {
    text: SharedString,
    font: Font,
    size: Pixels,
    /// How high a line of it alone is.
    height: Pixels,
    color: Hsla,
    control: Option<Control>,
}

pub struct Flow {
    look: Rc<Tokens>,
    size: Pixels,
    weight: f32,
    color: Hsla,
    leading: Option<f32>,
    one_line: bool,
    most: Option<usize>,
    figures: bool,
    spans: Vec<Span>,
}

/// Text of `size` in the interface's font and in `color`, whose lines are as high as the font asks
/// for.
pub fn flow(size: Pixels, color: Hsla, look: &Rc<Tokens>) -> Flow {
    Flow {
        look: look.clone(),
        size,
        weight: 400.,
        color,
        leading: None,
        one_line: false,
        most: None,
        figures: false,
        spans: Vec::new(),
    }
}

/// White space as a page shows it, which goes on after `before`.
fn collapsed(text: &str, before: Option<&str>) -> SharedString {
    let mut after_space = before.is_none_or(|before| before.ends_with(' '));
    let mut shown = String::with_capacity(text.len());
    for letter in text.chars() {
        let space = matches!(letter, ' ' | '\n' | '\t' | '\r' | '\u{c}');
        if !space {
            shown.push(letter);
        } else if !after_space {
            shown.push(' ');
        }
        after_space = space;
    }
    shown.into()
}

impl Flow {
    /// Lines `times` as high as the text in them.
    pub fn leading(mut self, times: f32) -> Self {
        self.leading = Some(times);
        self
    }

    /// The weight of its own words.
    pub fn weight(mut self, weight: f32) -> Self {
        self.weight = weight;
        self
    }

    /// Has its figures all as wide, so that nothing moves while they change.
    pub fn figures(mut self) -> Self {
        self.figures = true;
        self
    }

    /// Keeps it to one line, cut short with an ellipsis where it has no room.
    pub fn one_line(mut self) -> Self {
        self.one_line = true;
        self
    }

    /// Keeps it to `lines` lines, the last cut short with an ellipsis where there is more of it
    /// (`line-clamp`).
    pub fn at_most(mut self, lines: usize) -> Self {
        self.most = Some(lines);
        self
    }

    fn span(
        mut self,
        text: &str,
        code: bool,
        weight: f32,
        color: Hsla,
        control: Option<Control>,
    ) -> Self {
        let before = self.spans.last().map(|span| span.text.as_ref());
        let text = collapsed(text, before);
        if text.is_empty() {
            return self;
        }
        let look = &self.look;
        let (face, size) = match code {
            true => (&look.code, look.text_xs),
            false => (&look.interface, self.size),
        };
        self.spans.push(Span {
            text,
            font: self.font(face, weight),
            size,
            height: match self.leading {
                Some(times) => size * times,
                None => face.line(size, look.scale),
            },
            color,
            control,
        });
        self
    }

    fn font(&self, face: &Face, weight: f32) -> Font {
        let font = face.font(FontWeight(weight));
        match self.figures {
            true => Font {
                features: face.with(&[("tnum", 1)]),
                ..font
            },
            false => font,
        }
    }

    /// Words in its own weight and color.
    pub fn words(self, text: impl AsRef<str>) -> Self {
        let (weight, color) = (self.weight, self.color);
        self.span(text.as_ref(), false, weight, color, None)
    }

    /// Words in another.
    pub fn said(self, text: impl AsRef<str>, weight: f32, color: Hsla) -> Self {
        self.span(text.as_ref(), false, weight, color, None)
    }

    /// A command or a name, in smaller letters of the code font.
    pub fn code(self, text: impl AsRef<str>, color: Hsla) -> Self {
        self.span(text.as_ref(), true, 400., color, None)
    }

    /// Underlined words that can be pressed, by a control `covers` lays over them.
    pub fn control(
        self,
        text: impl AsRef<str>,
        weight: f32,
        color: Hsla,
        underline: Hsla,
        covers: impl Fn(usize, Size<Pixels>) -> AnyElement + 'static,
    ) -> Self {
        let control = Control {
            underline,
            covers: Rc::new(covers),
        };
        self.span(text.as_ref(), false, weight, color, Some(control))
    }

    /// All it says, as it is read aloud.
    pub fn says(&self) -> String {
        self.spans.iter().map(|span| span.text.as_ref()).collect()
    }

    /// How wide it is on one line.
    pub fn width(&self, window: &Window) -> Pixels {
        self.shape(window).width
    }

    fn shape(&self, window: &Window) -> Shaped {
        let shape = |text: SharedString, font: Font, size: Pixels, color: Hsla| {
            let run = TextRun {
                len: text.len(),
                font,
                color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window.text_system().shape_line(text, size, &[run], None)
        };
        let own = self.font(&self.look.interface, self.weight);
        let height = match self.leading {
            Some(times) => self.size * times,
            None => self.look.line(self.size),
        };
        let (mut text, mut left) = (String::new(), px(0.));
        let mut parts = Vec::with_capacity(self.spans.len());
        for span in &self.spans {
            let line = shape(span.text.clone(), span.font.clone(), span.size, span.color);
            let width = line.width();
            parts.push(Shape {
                line,
                height: span.height,
                start: text.len(),
                left,
                whole: span.control.is_some(),
            });
            text.push_str(&span.text);
            left += width;
        }
        // A name that can be pressed is one word, unless it is longer than a line.
        let inside = |at: &usize| {
            let mut parts = parts.iter().filter(|part| part.whole);
            parts.any(|part| *at > part.start && *at < part.start + part.line.len())
        };
        let (within, breaks) = breaks(&text).into_iter().partition(inside);
        Shaped {
            ellipsis: Shape {
                line: shape("…".into(), own, self.size, self.color),
                height,
                start: 0,
                left: px(0.),
                whole: false,
            },
            text,
            width: left,
            breaks,
            within,
            parts,
            one_line: self.one_line,
            most: self.most,
        }
    }
}

/// A part of the text, laid out as if there were room for all of it.
struct Shape {
    line: ShapedLine,
    height: Pixels,
    /// Where it begins, in bytes and from the left.
    start: usize,
    left: Pixels,
    whole: bool,
}

impl Shape {
    /// How far its letters stand from the top and from the foot of a line of it alone. Browsers take
    /// a font's ascent and descent in whole pixels of the display, and half of what the line has
    /// besides, rounded down.
    fn rises(&self, window: &Window) -> [Pixels; 2] {
        let scale = window.scale_factor();
        let ascent = window.pixel_snap(self.line.ascent);
        let descent = window.pixel_snap(self.line.descent);
        let room = (self.height - ascent - descent) * scale / 2.;
        let above = ascent + (room + px(1. / 128.)).floor() / scale;
        [above, self.height - above]
    }
}

pub struct Shaped {
    parts: Vec<Shape>,
    /// What ends a line cut short, in the text's own font, which every line is at least as high as.
    ellipsis: Shape,
    text: String,
    width: Pixels,
    breaks: Vec<usize>,
    /// Where names that can be pressed break if they have to.
    within: Vec<usize>,
    one_line: bool,
    most: Option<usize>,
}

/// One line: which bytes of the text it holds, and whether it was cut short there.
#[derive(Clone, Debug, PartialEq)]
struct Line {
    holds: Range<usize>,
    cut: bool,
}

impl Shaped {
    /// How far from the left the byte `at` begins, on one long line.
    fn place(&self, at: usize) -> Pixels {
        let part = self.parts.iter().rev().find(|part| part.start <= at);
        part.map_or(px(0.), |part| {
            part.left + part.line.x_for_index(at - part.start)
        })
    }

    fn width_of(&self, holds: &Range<usize>) -> Pixels {
        self.place(holds.end) - self.place(holds.start)
    }

    /// The furthest a line that begins at `start` reaches within `width`, cutting anywhere.
    fn reach(&self, start: usize, width: Pixels) -> usize {
        let letters = self.text[start..].char_indices();
        let ends = letters.map(|(at, letter)| start + at + letter.len_utf8());
        ends.take_while(|end| self.width_of(&(start..*end)) <= width + px(HAIR))
            .last()
            .unwrap_or(start)
    }

    /// The lines of it in `width`, or one where there is room for all of it.
    fn lines(&self, width: Option<Pixels>) -> Vec<Line> {
        let whole = Line {
            holds: 0..self.text.trim_end_matches(' ').len(),
            cut: false,
        };
        let Some(width) = width else {
            return vec![whole];
        };
        let fits = |holds: &Range<usize>| self.width_of(holds) <= width + px(HAIR);
        if fits(&whole.holds) {
            return vec![whole];
        }
        if self.one_line {
            let end = self.reach(0, (width - self.ellipsis.line.width()).max(px(0.)));
            return vec![Line {
                holds: 0..end,
                cut: true,
            }];
        }
        let mut lines = Vec::new();
        let mut start = 0;
        let mut candidate = None;
        for &at in &self.breaks {
            // The space that ends a word hangs over the edge.
            let end = start.max(self.text[..at].trim_end_matches(' ').len());
            while !fits(&(start..end)) {
                let word = |at: &&usize| {
                    **at > start && fits(&(start..self.text[..**at].trim_end_matches(' ').len()))
                };
                let next = candidate.take();
                let next = match next.or_else(|| self.within.iter().rfind(word).copied()) {
                    Some(at) => at,
                    None => {
                        // At least a letter goes on each line.
                        let letter = self.text[start..].chars().next();
                        let least = start + letter.map_or(1, char::len_utf8);
                        self.reach(start, width).max(least)
                    }
                };
                if next >= end {
                    break;
                }
                let held = self.text[start..next].trim_end_matches(' ').len();
                lines.push(start..start + held);
                start = next;
            }
            candidate = (at > start).then_some(at);
        }
        lines.push(start..whole.holds.end.max(start));
        let line = |holds| Line { holds, cut: false };
        let mut lines: Vec<Line> = lines.into_iter().map(line).collect();
        if let Some(most) = self.most.filter(|most| lines.len() > *most) {
            lines.truncate(most);
            if let Some(last) = lines.last_mut() {
                let room = (width - self.ellipsis.line.width()).max(px(0.));
                if self.width_of(&last.holds) > room {
                    let end = self.reach(last.holds.start, room);
                    last.holds.end = end.min(last.holds.end);
                }
                last.cut = true;
            }
        }
        lines
    }

    /// The parts of the text that `holds` has, each with its bytes and its place on the line.
    fn on(&self, holds: &Range<usize>) -> impl Iterator<Item = (usize, Range<usize>, Pixels)> {
        let from = self.place(holds.start);
        let holds = holds.clone();
        self.parts.iter().enumerate().filter_map(move |(at, part)| {
            let end = part.start + part.line.len();
            let (start, end) = (holds.start.max(part.start), holds.end.min(end));
            let within = start.checked_sub(part.start)?..end.checked_sub(part.start)?;
            (start < end).then(|| (at, within, self.place(start) - from))
        })
    }

    /// How far a line's letters stand from its top, and how high it is.
    fn height(&self, line: &Line, window: &Window) -> [Pixels; 2] {
        let mut rises = self.ellipsis.rises(window);
        for (at, ..) in self.on(&line.holds) {
            let of = self.parts[at].rises(window);
            rises = [rises[0].max(of[0]), rises[1].max(of[1])];
        }
        [rises[0], rises[0] + rises[1]]
    }

    fn size(&self, width: Option<Pixels>, window: &Window) -> Size<Pixels> {
        let lines = self.lines(width);
        let widest = lines.iter().map(|line| match line.cut {
            true => width.unwrap_or(self.width),
            false => self.width_of(&line.holds),
        });
        let widest = widest.fold(px(0.), Pixels::max);
        let heights = lines.iter().map(|line| self.height(line, window)[1]);
        size(widest, heights.fold(px(0.), |sum, height| sum + height))
    }
}

impl Element for Flow {
    type RequestLayoutState = Rc<Shaped>;
    type PrepaintState = Vec<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, Rc<Shaped>) {
        let shaped = Rc::new(self.shape(window));
        let measured = shaped.clone();
        let layout =
            window.request_measured_layout(Style::default(), move |known, available, window, _| {
                let width = known.width.or(match available.width {
                    AvailableSpace::Definite(width) => Some(width),
                    AvailableSpace::MinContent if !measured.one_line => Some(px(0.)),
                    _ => None,
                });
                let mut size = measured.size(width, window);
                size.width = known.width.unwrap_or(size.width);
                size
            });
        (layout, shaped)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        shaped: &mut Rc<Shaped>,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        if self.spans.iter().all(|span| span.control.is_none()) {
            return Vec::new();
        }
        let mut drawn = Vec::new();
        let mut counts = vec![0; self.spans.len()];
        let mut top = bounds.top();
        for line in shaped.lines(Some(bounds.size.width)) {
            let [_, height] = shaped.height(&line, window);
            for (at, within, left) in shaped.on(&line.holds) {
                let Some(control) = &self.spans[at].control else {
                    continue;
                };
                let start = shaped.parts[at].start;
                let holds = start + within.start..start + within.end;
                let room = size(shaped.width_of(&holds), height);
                let corner = point(bounds.left() + left, top);
                // What is laid out by itself begins on a whole pixel of the display: the control
                // lies as far into it as the text does into that pixel.
                let scale = window.scale_factor();
                let whole = corner.map(|value| (value * scale).floor() / scale);
                let into = corner - whole;
                let covers = (control.covers)(counts[at], room);
                counts[at] += 1;
                let over = div().pl(into.x).pt(into.y).child(covers);
                let mut over = over.into_any_element();
                let all = size(into.x + room.width, into.y + room.height);
                over.layout_as_root(all.map(AvailableSpace::Definite), window, cx);
                over.prepaint_at(whole, window, cx);
                drawn.push(over);
            }
            top += height;
        }
        drawn
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        shaped: &mut Rc<Shaped>,
        controls: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let draw =
            |line: &ShapedLine, left: Pixels, top: Pixels, height, window: &mut _, cx: &mut _| {
                // A letter without a drawing leaves its place empty.
                let _ = line.paint(point(left, top), height, TextAlign::Left, None, window, cx);
            };
        let mut top = bounds.top();
        for line in shaped.lines(Some(bounds.size.width)) {
            let [stands, height] = shaped.height(&line, window);
            let mut end = bounds.left();
            for (at, within, left) in shaped.on(&line.holds) {
                let part = &shaped.parts[at];
                let shown = part.line.split_at(within.start).1;
                let shown = shown.split_at(within.len()).0;
                let left = bounds.left() + left;
                let raised = top + stands - part.rises(window)[0];
                draw(&shown, left, raised, part.height, window, cx);
                end = left + shown.width();
                if let Some(control) = &self.spans[at].control {
                    let from = point(left, top + stands + px(2.));
                    // As thick as a browser has it: a tenth of its letters, in whole pixels of the
                    // display and one at least.
                    let scale = window.scale_factor();
                    let thick = (self.spans[at].size * scale / 10.).floor().max(px(1.)) / scale;
                    let under = Bounds::new(from, size(shown.width(), thick));
                    window.paint_quad(fill(under, control.underline));
                }
            }
            if line.cut {
                let ellipsis = &shaped.ellipsis;
                let raised = top + stands - ellipsis.rises(window)[0];
                draw(&ellipsis.line, end, raised, ellipsis.height, window, cx);
            }
            top += height;
        }
        for control in controls {
            control.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        look::{self, HasLook},
        ui,
    };
    use gpui_kit::TestAppContext;
    use std::collections::BTreeMap;

    /// The lines `flow` takes in a width that holds `letters` letters of a test's font, whose
    /// letters are all as wide.
    fn lines(
        letters: Option<f32>,
        make: impl FnOnce(&Rc<Tokens>) -> Flow,
        cx: &mut TestAppContext,
    ) -> Vec<String> {
        cx.update(|cx| {
            look::init(&BTreeMap::new(), None, cx);
            ui::init(cx);
        });
        let cx = cx.add_empty_window();
        cx.update(|window, cx| {
            let look = cx.look();
            let shaped = make(&look).shape(window);
            let letter = flow(px(12.), look.text, &look)
                .words("0")
                .shape(window)
                .width;
            let lines = shaped.lines(letters.map(|letters| letter * letters));
            let said = lines.into_iter().map(|line| {
                let end = if line.cut { "…" } else { "" };
                format!("{}{end}", &shaped.text[line.holds])
            });
            said.collect()
        })
    }

    #[gpui_kit::test]
    fn words_go_on_the_next_line_and_a_long_one_breaks_within(cx: &mut TestAppContext) {
        let text = |text: &'static str| {
            move |look: &Rc<Tokens>| flow(px(12.), look.text, look).words(text)
        };
        assert_eq!(
            lines(None, text("one  two\n three "), cx),
            ["one two three"]
        );
        // A space hangs over the edge: "one two" fits in seven.
        assert_eq!(
            lines(Some(7.), text("one two three"), cx),
            ["one two", "three"]
        );
        assert_eq!(
            lines(Some(4.), text("abcdefghij kl"), cx),
            ["abcd", "efgh", "ij", "kl"]
        );
        assert_eq!(
            lines(Some(0.2), text("ab"), cx),
            ["a", "b"],
            "a letter at least"
        );
        let short = |look: &Rc<Tokens>| {
            let flow = flow(px(12.), look.text, look).one_line();
            flow.words("one two three")
        };
        assert_eq!(lines(Some(13.), short, cx), ["one two three"]);
        assert_eq!(lines(Some(7.), short, cx), ["one tw…"]);
    }

    #[gpui_kit::test]
    fn the_last_of_a_few_lines_ends_what_there_is_no_room_for(cx: &mut TestAppContext) {
        let two = |look: &Rc<Tokens>| {
            let flow = flow(px(12.), look.text, look).at_most(2);
            flow.words("one two three four five")
        };
        assert_eq!(lines(Some(12.), two, cx), ["one two", "three four…"]);
        assert_eq!(lines(Some(10.), two, cx), ["one two", "three fou…"]);
        assert_eq!(lines(Some(14.), two, cx), ["one two three", "four five"]);
    }

    #[gpui_kit::test]
    fn a_name_to_press_is_one_word(cx: &mut TestAppContext) {
        let named = |look: &Rc<Tokens>| {
            flow(px(12.), look.text, look)
                .words("by ")
                .control("Level art", 400., look.text, look.text, |_, _| {
                    gpui_kit::div().into_any_element()
                })
                .words(" now")
        };
        assert_eq!(lines(Some(10.), named, cx), ["by", "Level art", "now"]);
        assert_eq!(lines(None, named, cx), ["by Level art now"]);
        // Longer than a line, it breaks where its words do.
        assert_eq!(lines(Some(6.), named, cx), ["by", "Level", "art", "now"]);
    }
}
