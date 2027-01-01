//! Text of more than one kind on its lines, with boxes among it, laid out as a browser lays out what
//! stands in a line: each kind shaped by itself, all of it on one line to stand on, words broken where
//! a browser breaks them, and what does not fit on one line cut short with an ellipsis.
use crate::{
    computed::{Aligned, Computed, Letters, White},
    motion::{fading, pulses_in, tinted},
    notes::note,
    paint,
};
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, Hsla,
    InspectorElementId, LayoutId, Pixels, ShapedLine, SharedString, Size, Style, TextAlign,
    TextRun, Window, point, px, size,
};
use icu_segmenter::{LineSegmenter, LineSegmenterBorrowed};
use std::{ops::Range, rc::Rc, sync::LazyLock};

/// A hair, by which text may be wider than its line.
const HAIR: f32 = 1. / 64.;

/// What stands in the place of a box among letters.
const BOX: char = '\u{fffc}';

/// What stands in a line, one after another.
pub enum Piece {
    Text(SharedString, Rc<Letters>, f32),
    /// A box of its own size, which stands on its foot or on its first line of text.
    Box(AnyElement, Rc<Computed>, bool),
    /// An element begins, whose own box surrounds what follows up to its end.
    Begin(Rc<Computed>, Known),
    End,
}

/// What the checks know an element in a line by: the pictures by its number, and the tests of the rules as a part.
#[derive(Clone, Default)]
pub struct Known {
    number: Option<u32>,
    #[cfg(feature = "rules")]
    part: Option<u32>,
    #[cfg(feature = "rules")]
    may: (u64, Rc<[crate::rules::May]>),
}

impl Known {
    pub fn of(number: Option<u32>, el: &crate::el::El, path: u64) -> Self {
        #[cfg(not(feature = "rules"))]
        let _ = (el, path);
        Self {
            number,
            #[cfg(feature = "rules")]
            part: el.part,
            #[cfg(feature = "rules")]
            may: (path, el.may.as_slice().into()),
        }
    }

    fn lies(&self, bounds: Bounds<Pixels>, computed: &Rc<Computed>, window: &mut Window) {
        note(self.number, bounds);
        #[cfg(not(feature = "rules"))]
        let _ = (computed, window);
        #[cfg(feature = "rules")]
        {
            crate::rules::lies(self.part, bounds, computed, window);
            crate::rules::flows(self.part);
            crate::rules::paints(self.part);
        }
    }

    /// Notes that what is drawn in `bounds` until `crate::rules::ends` is in it, where it has an exception.
    #[cfg(feature = "rules")]
    fn holds(&self, bounds: Bounds<Pixels>, window: &mut Window) -> bool {
        let (path, may) = &self.may;
        let kind = crate::rules::Noted::Holds;
        !may.is_empty() && crate::rules::begins("", *path, kind, may, bounds, window)
    }
}

/// White space as CSS shows it: one space however much was written, none at the ends of the whole.
pub fn collapsed(text: &str, white: White, after_space: &mut bool) -> String {
    if matches!(white, White::Pre | White::PreWrap) {
        *after_space = text.ends_with([' ', '\n']);
        return text.to_owned();
    }
    let mut shown = String::with_capacity(text.len());
    for letter in text.chars() {
        if letter == '\n' && white == White::PreLine {
            shown.push(letter);
            *after_space = true;
            continue;
        }
        let space = matches!(letter, ' ' | '\n' | '\t' | '\r' | '\u{c}');
        if !space {
            shown.push(letter);
        } else if !*after_space {
            shown.push(' ');
        }
        *after_space = space;
    }
    shown
}

pub struct Inline {
    pieces: Vec<Piece>,
    letters: Rc<Letters>,
    ellipsis: bool,
    most: Option<usize>,
}

impl Inline {
    pub fn new(
        pieces: Vec<Piece>,
        letters: Rc<Letters>,
        ellipsis: bool,
        most: Option<usize>,
    ) -> Self {
        Self {
            pieces,
            letters,
            ellipsis,
            most,
        }
    }
}

enum What {
    Letters {
        line: Box<ShapedLine>,
        letters: Rc<Letters>,
        underlined: Option<Hsla>,
    },
    Box(usize, Standing),
    /// The space an element has before or after what is in it.
    Room,
}

/// How a box stands in a line: how far it reaches above and below what letters stand on, with its
/// margins, and where in that it is.
#[derive(Clone, Copy)]
struct Standing {
    above: Pixels,
    below: Pixels,
    by: Aligned,
}

struct Shape {
    what: What,
    /// Where it begins, in bytes and from the left, on one long line.
    start: usize,
    left: Pixels,
    width: Pixels,
    raised: Pixels,
    long: usize,
}

/// An element among the text: the shapes it holds, its own rooms among them.
struct Around {
    known: Known,
    computed: Rc<Computed>,
    shapes: Range<usize>,
}

pub struct Laid {
    shapes: Vec<Shape>,
    around: Vec<Around>,
    text: String,
    width: Pixels,
    breaks: Vec<usize>,
    letters: Rc<Letters>,
    ellipsis: ShapedLine,
    cuts: bool,
    wraps: bool,
    most: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
struct Line {
    holds: Range<usize>,
    cut: bool,
}

/// Where a line may end, in bytes, as browsers break text.
fn line_breaks(text: &str) -> Vec<usize> {
    static LINES: LazyLock<LineSegmenterBorrowed<'static>> =
        LazyLock::new(|| LineSegmenter::new_for_non_complex_scripts(Default::default()));
    LINES.segment_str(text).skip(1).collect()
}

fn shape(text: &str, letters: &Letters, window: &Window) -> ShapedLine {
    let run = TextRun {
        len: text.len(),
        font: letters.font(),
        color: tinted(letters.color),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let text = SharedString::from(text.replace('\n', " "));
    window
        .text_system()
        .shape_line(text, px(letters.size), &[run], None)
}

/// A length of a sheet that is in pixels.
fn fixed(length: &Option<gpui_kit::DefiniteLength>, window: &Window) -> Pixels {
    length.map_or(px(0.), |length| {
        length.to_pixels(px(0.).into(), window.rem_size())
    })
}

fn margin(length: &Option<gpui_kit::Length>, window: &Window) -> Pixels {
    match length {
        Some(gpui_kit::Length::Definite(length)) => {
            length.to_pixels(px(0.).into(), window.rem_size())
        }
        _ => px(0.),
    }
}

impl Inline {
    fn lay(&mut self, window: &mut Window, cx: &mut App) -> Laid {
        let (mut text, mut left) = (String::new(), px(0.));
        let mut shapes: Vec<Shape> = Vec::new();
        let mut around: Vec<Around> = Vec::new();
        let mut open: Vec<usize> = Vec::new();
        let mut after_space = true;
        for (at, piece) in self.pieces.iter_mut().enumerate() {
            let start = text.len();
            let room = |left: Pixels, width: Pixels| Shape {
                what: What::Room,
                start,
                left,
                width,
                raised: px(0.),
                long: 0,
            };
            match piece {
                Piece::Text(own, letters, raised) => {
                    let own = collapsed(own, letters.white, &mut after_space);
                    if own.is_empty() {
                        continue;
                    }
                    let line = Box::new(shape(&own, letters, window));
                    let width = line.width();
                    let underlined = open.iter().rev().find_map(|at| {
                        let around: &Around = &around[*at];
                        let shade = around.computed.underline?;
                        Some(shade.unwrap_or(around.computed.letters.color))
                    });
                    shapes.push(Shape {
                        what: What::Letters {
                            line,
                            letters: letters.clone(),
                            underlined,
                        },
                        start,
                        left,
                        width,
                        raised: px(*raised),
                        long: own.len(),
                    });
                    text.push_str(&own);
                    left += width;
                }
                Piece::Box(element, computed, on_foot) => {
                    let most = Size::default().map(|_: Pixels| AvailableSpace::MaxContent);
                    let own = element.layout_as_root(most, window, cx);
                    let base = window.root_baseline().filter(|_| !*on_foot);
                    let margins = &computed.style.margin;
                    let [top, right, bottom, before] =
                        [&margins.top, &margins.right, &margins.bottom, &margins.left]
                            .map(|side| margin(side, window));
                    let whole = top + own.height + bottom;
                    let above = match computed.stands {
                        Aligned::Raised(by) => base.map_or(whole, |base| top + base) + px(by),
                        // Its middle stands half as high as small letters.
                        Aligned::Middle => whole / 2. + px(self.letters.size * 0.265),
                        Aligned::Top | Aligned::Bottom => whole,
                    };
                    let standing = Standing {
                        above,
                        below: whole - above,
                        by: computed.stands,
                    };
                    let width = before + own.width + right;
                    text.push(BOX);
                    shapes.push(Shape {
                        what: What::Box(at, standing),
                        start,
                        left,
                        width,
                        raised: px(0.),
                        long: BOX.len_utf8(),
                    });
                    left += width;
                    after_space = false;
                }
                Piece::Begin(computed, known) => {
                    left += margin(&computed.style.margin.left, window);
                    open.push(around.len());
                    around.push(Around {
                        known: known.clone(),
                        computed: computed.clone(),
                        shapes: shapes.len()..shapes.len(),
                    });
                    let padding = fixed(&computed.style.padding.left, window);
                    if padding > px(0.) {
                        shapes.push(room(left, padding));
                        left += padding;
                    }
                }
                Piece::End => {
                    let Some(own) = open.pop() else {
                        continue;
                    };
                    let computed = around[own].computed.clone();
                    let padding = fixed(&computed.style.padding.right, window);
                    if padding > px(0.) {
                        shapes.push(room(left, padding));
                        left += padding;
                    }
                    around[own].shapes.end = shapes.len();
                    left += margin(&computed.style.margin.right, window);
                }
            }
        }
        let white = self.letters.white;
        Laid {
            breaks: line_breaks(&text),
            ellipsis: shape("…", &self.letters, window),
            shapes,
            around,
            text,
            width: left,
            letters: self.letters.clone(),
            cuts: self.ellipsis && self.most.is_none(),
            wraps: !matches!(white, White::Nowrap | White::Pre),
            most: self.most,
        }
    }
}

impl Laid {
    /// How far from the left the byte `at` begins, on one long line. The room an element has before
    /// what is in it belongs to that.
    fn place(&self, at: usize) -> Pixels {
        let mut place = px(0.);
        for shape in &self.shapes {
            if shape.start > at {
                return place;
            }
            if shape.start == at && shape.long > 0 {
                // Rooms that begin here come along.
                let mut rooms = self.shapes.iter();
                let first = rooms.find(|own| own.start == at && own.long == 0);
                return first.map_or(shape.left, |room| room.left.min(shape.left));
            }
            place = match &shape.what {
                What::Letters { line, .. } if at < shape.start + shape.long => {
                    return shape.left + line.x_for_index(at - shape.start);
                }
                _ => shape.left + shape.width,
            };
        }
        place
    }

    /// How far the byte before `at` reaches, with the room that ends there.
    fn end_of(&self, at: usize) -> Pixels {
        let mut end = self.place(at);
        for shape in &self.shapes {
            let ends = shape.start + shape.long;
            if ends <= at {
                end = shape.left + shape.width;
            } else if let What::Letters { line, .. } = &shape.what
                && shape.start < at
            {
                end = shape.left + line.x_for_index(at - shape.start);
            }
        }
        end
    }

    fn width_of(&self, holds: &Range<usize>) -> Pixels {
        (self.end_of(holds.end) - self.place(holds.start)).max(px(0.))
    }

    /// The furthest a line that begins at `start` reaches within `width`, cutting anywhere.
    fn reach(&self, start: usize, width: Pixels) -> usize {
        let letters = self.text[start..].char_indices();
        let ends = letters.map(|(at, letter)| start + at + letter.len_utf8());
        ends.take_while(|end| self.width_of(&(start..*end)) <= width + px(HAIR))
            .last()
            .unwrap_or(start)
    }

    fn trimmed(&self, from: usize, to: usize) -> usize {
        from + self.text[from..to].trim_end_matches([' ', '\n']).len()
    }

    fn lines(&self, width: Option<Pixels>) -> Vec<Line> {
        let mut lines = Vec::new();
        let mut from = 0;
        for stretch in self.text.split_inclusive('\n') {
            self.stretch(from..from + stretch.len(), width, &mut lines);
            from += stretch.len();
        }
        if lines.is_empty() {
            lines.push(Line {
                holds: 0..0,
                cut: false,
            });
        }
        if let (Some(most), Some(width)) = (self.most, width)
            && lines.len() > most
        {
            lines.truncate(most);
            if let Some(last) = lines.last_mut() {
                let room = (width - self.ellipsis.width()).max(px(0.));
                if self.width_of(&last.holds) > room {
                    let end = self.reach(last.holds.start, room);
                    last.holds.end = end.min(last.holds.end);
                }
                last.cut = true;
            }
        }
        lines
    }

    /// The lines of a stretch of text that ends with one by itself.
    fn stretch(&self, holds: Range<usize>, width: Option<Pixels>, lines: &mut Vec<Line>) {
        let whole = holds.start..self.trimmed(holds.start, holds.end);
        let fits = |holds: &Range<usize>, width: Pixels| self.width_of(holds) <= width + px(HAIR);
        let line = |holds| Line { holds, cut: false };
        let Some(width) = width.filter(|width| !fits(&whole, *width)) else {
            return lines.push(line(whole));
        };
        if !self.wraps {
            if !self.cuts {
                return lines.push(line(whole));
            }
            let end = self.reach(whole.start, (width - self.ellipsis.width()).max(px(0.)));
            return lines.push(Line {
                holds: whole.start..end,
                cut: true,
            });
        }
        let mut start = holds.start;
        let mut candidate = None;
        let breaks = self.breaks.iter().copied();
        for at in breaks.filter(|at| *at > holds.start && *at <= holds.end) {
            let end = self.trimmed(start, at.max(start));
            while !fits(&(start..end), width) {
                let next = match candidate.take() {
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
                lines.push(line(start..self.trimmed(start, next)));
                start = next;
            }
            candidate = (at > start).then_some(at);
        }
        lines.push(line(start..whole.end.max(start)));
    }

    /// How far letters stand from the top and from the foot of a line of them alone. Browsers take a
    /// font's ascent and descent in whole pixels of the display, and half of what the line has
    /// besides, rounded down.
    fn rises(&self, line: &ShapedLine, letters: &Letters, window: &Window) -> [Pixels; 2] {
        let scale = window.scale_factor();
        let height = px(letters.line_px(scale));
        let [ascent, descent] = reaches(line, letters.drawn, window);
        let room = (height - ascent - descent) / letters.drawn * scale / 2.;
        let above = ascent + (room + px(1. / 128.)).floor() / scale * letters.drawn;
        [above, height - above]
    }

    /// What of the text a line holds, each with its bytes and its place on the line.
    fn on(&self, holds: &Range<usize>) -> Vec<(usize, Range<usize>, Pixels)> {
        let from = self.place(holds.start);
        let mut on = Vec::new();
        for (at, shape) in self.shapes.iter().enumerate() {
            let end = shape.start + shape.long;
            if shape.long == 0 {
                if shape.start >= holds.start && shape.start <= holds.end {
                    on.push((at, 0..0, shape.left - from));
                }
                continue;
            }
            let (start, end) = (holds.start.max(shape.start), holds.end.min(end));
            if start < end {
                let left = match start == shape.start {
                    true => shape.left,
                    false => self.place(start),
                };
                on.push((at, start - shape.start..end - shape.start, left - from));
            }
        }
        on
    }

    /// How far a line's letters stand from its top, and how high it is.
    fn height(&self, line: &Line, window: &Window) -> [Pixels; 2] {
        let mut rises = self.rises(&self.ellipsis, &self.letters, window);
        // What stands by the line's own top or foot, whatever that is.
        let mut whole = px(0.);
        for (at, ..) in self.on(&line.holds) {
            let shape = &self.shapes[at];
            let of = match &shape.what {
                What::Letters { line, letters, .. } => {
                    let [above, below] = self.rises(line, letters, window);
                    [above + shape.raised, below - shape.raised]
                }
                What::Box(_, own) if matches!(own.by, Aligned::Top | Aligned::Bottom) => {
                    whole = whole.max(own.above + own.below);
                    continue;
                }
                What::Box(_, own) => [own.above, own.below],
                What::Room => continue,
            };
            rises = [rises[0].max(of[0]), rises[1].max(of[1])];
        }
        let height = rises[0] + rises[1];
        [rises[0] + (whole - height).max(px(0.)), height.max(whole)]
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

    fn indent(&self, line: &Line, width: Pixels) -> Pixels {
        let ellipsis = match line.cut {
            true => self.ellipsis.width(),
            false => px(0.),
        };
        let free = (width - self.width_of(&line.holds) - ellipsis).max(px(0.));
        match self.letters.align {
            TextAlign::Left => px(0.),
            TextAlign::Center => free / 2.,
            TextAlign::Right => free,
        }
    }

    /// Draws the boxes of the elements among the text, which lie beneath it.
    fn paint_around(&self, line: &Line, from: Pixels, base: Pixels, window: &mut Window) {
        let on = self.on(&line.holds);
        for around in &self.around {
            let (mut left, mut right) = (None::<Pixels>, None::<Pixels>);
            let own = on.iter().filter(|(at, ..)| around.shapes.contains(at));
            for (at, within, place) in own {
                let shape = &self.shapes[*at];
                let width = match &shape.what {
                    What::Letters { line, .. } => {
                        line.x_for_index(within.end) - line.x_for_index(within.start)
                    }
                    _ => shape.width,
                };
                left = Some(left.map_or(*place, |left| left.min(*place)));
                right = Some(right.map_or(*place + width, |right| right.max(*place + width)));
            }
            let (Some(left), Some(right)) = (left, right) else {
                continue;
            };
            let own = shape("x", &around.computed.letters, window);
            let [ascent, descent] = reaches(&own, around.computed.letters.drawn, window);
            let padding = &around.computed.style.padding;
            let bounds = Bounds::from_corners(
                point(from + left, base - ascent - fixed(&padding.top, window)),
                point(
                    from + right,
                    base + descent + fixed(&padding.bottom, window),
                ),
            );
            around.known.lies(bounds, &around.computed, window);
            paint::beneath(&around.computed, bounds, window);
        }
    }
}

/// How far the letters of `line` reach above and below where they stand, in whole pixels of the display at
/// the size they were set in, of which they are drawn `drawn` times.
fn reaches(line: &ShapedLine, drawn: f32, window: &Window) -> [Pixels; 2] {
    [line.ascent, line.descent].map(|own| window.pixel_snap(own / drawn) * drawn)
}

impl Element for Inline {
    type RequestLayoutState = Rc<Laid>;
    type PrepaintState = ();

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
        cx: &mut App,
    ) -> (LayoutId, Rc<Laid>) {
        let laid = Rc::new(self.lay(window, cx));
        let measured = laid.clone();
        let layout =
            window.request_measured_layout(Style::default(), move |known, available, window, _| {
                let width = known.width.or(match available.width {
                    AvailableSpace::Definite(width) => Some(width),
                    AvailableSpace::MinContent if measured.wraps => Some(px(0.)),
                    _ => None,
                });
                let mut size = measured.size(width, window);
                size.width = known.width.unwrap_or(size.width);
                let lines = measured.lines(width);
                let first = lines.first().map(|line| measured.height(line, window)[0]);
                window.tell_baseline(first);
                size
            });
        (layout, laid)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        laid: &mut Rc<Laid>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !self
            .pieces
            .iter()
            .any(|piece| matches!(piece, Piece::Box(..)))
        {
            return;
        }
        let mut top = bounds.top();
        for line in laid.lines(Some(bounds.size.width)) {
            let [stands, height] = laid.height(&line, window);
            let from = bounds.left() + laid.indent(&line, bounds.size.width);
            for (at, _, left) in laid.on(&line.holds) {
                let shape = &laid.shapes[at];
                if let What::Box(piece, own) = &shape.what
                    && let Piece::Box(element, ..) = &mut self.pieces[*piece]
                {
                    let from_top = match own.by {
                        Aligned::Top => px(0.),
                        Aligned::Bottom => height - own.above - own.below,
                        _ => stands - own.above,
                    };
                    // Where it is laid out by itself has its margins already.
                    let corner = point(from + left, top + from_top);
                    element.prepaint_at(corner, window, cx);
                }
            }
            top += height;
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        laid: &mut Rc<Laid>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let scale = window.scale_factor();
        let mut top = bounds.top();
        for line in laid.lines(Some(bounds.size.width)) {
            let [stands, height] = laid.height(&line, window);
            let from = bounds.left() + laid.indent(&line, bounds.size.width);
            let base = top + stands;
            laid.paint_around(&line, from, base, window);
            let mut end = from;
            for (at, within, left) in laid.on(&line.holds) {
                let shape = &laid.shapes[at];
                #[cfg(feature = "rules")]
                let held = {
                    let corner = point(from + left, top);
                    let bounds = Bounds::new(corner, size(shape.width, height));
                    let around = laid.around.iter().filter(|own| own.shapes.contains(&at));
                    let held = around.filter(|own| own.known.holds(bounds, window)).count();
                    (held, bounds)
                };
                match &shape.what {
                    What::Letters {
                        line,
                        letters,
                        underlined,
                    } => {
                        let shown = line.split_at(within.start).1;
                        let shown = shown.split_at(within.len()).0;
                        let left = from + left;
                        let [above, _] = laid.rises(line, letters, window);
                        let corner = point(left, base - above - shape.raised);
                        if letters.visible {
                            let high = px(letters.line_px(scale));
                            let align = TextAlign::Left;
                            // A letter without a drawing leaves its place empty.
                            let mut draw = |window: &mut Window| {
                                let _ = shown.paint(corner, high, align, None, window, cx);
                            };
                            let color = tinted(letters.color);
                            match fading(color) {
                                None => draw(window),
                                own => window.with_letter_light(left, &pulses_in(color, own), draw),
                            }
                        }
                        end = left + shown.width();
                        if let Some(color) = underlined {
                            // As thick as a browser has it: a tenth of its letters, in whole pixels of
                            // the display and one at least.
                            let thick = (letters.size * scale / 10.).floor().max(1.) / scale;
                            let foot = point(left, base + px(2.));
                            let under = Bounds::new(foot, size(shown.width(), px(thick)));
                            window.paint_quad(gpui_kit::fill(under, *color));
                        }
                    }
                    What::Box(piece, _) => {
                        if let Piece::Box(element, ..) = &mut self.pieces[*piece] {
                            element.paint(window, cx);
                        }
                        end = from + left + shape.width;
                    }
                    What::Room => {}
                }
                #[cfg(feature = "rules")]
                for _ in 0..held.0 {
                    crate::rules::ends(held.1, window);
                }
            }
            if line.cut {
                let [above, _] = laid.rises(&laid.ellipsis, &laid.letters, window);
                let high = px(laid.letters.line_px(scale));
                let corner = point(end, base - above);
                let ellipsis = &laid.ellipsis;
                let _ = ellipsis.paint(corner, high, TextAlign::Left, None, window, cx);
            }
            top += height;
        }
    }
}
