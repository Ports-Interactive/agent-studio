//! Text in lines: shaped once, then broken into lines as wide as there is room, as Chromium breaks
//! and places them. What comes of it is what a frame draws, with nothing left to work out.
#[cfg(test)]
pub mod tests;

use super::{
    breaks::{self, Places, is_space},
    letters,
    shaper::Shaper,
    style::{Set, Sheet, line, reach, room},
    tree::{Inline, Object, Style},
    unit::Unit,
};
use gpui_kit::{Font, FontId, GlyphId};
use std::{cell::OnceCell, ops::Range, rc::Rc, sync::Arc};

/// A character's shape. Lengths are in the display's pixels.
#[derive(Clone, Copy, Debug)]
pub struct Glyph {
    pub id: GlyphId,
    pub font: FontId,
    pub is_emoji: bool,
    /// The byte its character begins at.
    pub at: usize,
    /// Where it is drawn, from the start of its line, and how far beneath the line it stands on.
    pub x: f32,
    pub y: f32,
}

/// A run of text that is drawn alike, with what its place in a line follows from.
#[derive(Clone, Debug)]
pub struct Part {
    pub text: Range<usize>,
    pub style: Style,
    pub object: Option<Object>,
    /// Its font's size, in the sheet's pixels.
    pub size: f32,
    /// How wide what is no text is, with the room around it.
    wide: Unit,
    /// The room of a chip's edges, where it begins and ends one.
    left: Unit,
    right: Unit,
    /// How wide a space of its font is, which stands for the end of a line where that is chosen.
    pub space: f32,
    /// How far beneath the line its letters are drawn.
    pub drop: f32,
    /// How much of a line it needs above and beneath the line letters stand on.
    pub room: (Unit, Unit),
}

/// Text whose letters are shaped, in lines of no width yet.
pub struct Shaped {
    pub text: Arc<Inline>,
    pub parts: Vec<Part>,
    /// In the order they are drawn in, `x` being how far each moves the next.
    glyphs: Vec<Glyph>,
    /// How wide each character is, by the byte it begins at.
    advances: Vec<f32>,
    /// How wide a space of its plain text is.
    pub space: f32,
    /// What stands between the stops of tabs.
    tab: f32,
    /// The glyphs follow the text, as they do where nothing in it is written from the right.
    in_order: bool,
    places: Places,
    characters: OnceCell<Places>,
    room: (Unit, Unit),
    /// How large its plain text and that of its chips is, in the sheet's pixels.
    pub size: f32,
    pub chip: f32,
}

/// A checkbox's side and the room around it, as browsers draw one.
pub const BOX: f32 = 13.;
pub const BOX_ROOM: (f32, f32, f32) = (4., 3., 3.);
/// The mark of a link's site, for its text's size: its side, the room after it, and how far beneath
/// the line letters stand on it reaches.
pub const MARK: (f32, f32, f32) = (1.02, 0.34, 0.16);
/// A chip's text for that around it, and how high its lines are for its size.
const CHIP: (f32, f32) = (0.86, 1.6);
/// The room within a chip, beside its text and above and beneath it.
pub const CHIP_ROOM: (f32, f32) = (5., 1.);
/// How many spaces a tab goes on to a multiple of.
const TAB: f32 = 8.;

/// The font of text styled as `style` in a text set as `set`.
fn set_in(style: &Style, set: &Set, sheet: &Sheet) -> Font {
    let weight = style.weight.map_or(set.weight, f32::from);
    sheet.font(set, weight, style.emphasis, style.code.is_some())
}

impl Shaped {
    pub fn new(text: &Arc<Inline>, set: &Set, sheet: &Sheet, shaper: &dyn Shaper) -> Self {
        let plain = set.size * sheet.scale;
        let own = room(line(set.leading, plain), reach(&sheet.chat, plain));
        let size = set.size * CHIP.0;
        let small = size * sheet.scale;
        let chip = room(line(CHIP.1, small), reach(&sheet.code, small));
        // Chromium takes the room above a chip's text in whole pixels as it draws that.
        let above = CHIP_ROOM.1 * sheet.scale;
        let drop = (above + 0.5).floor() - above;
        let edge = sheet.border(1.) + sheet.px(CHIP_ROOM.0);
        let code = |at: usize| text.spans.get(at).and_then(|span| span.style.code);
        let mut start = 0;
        let parts = text.spans.iter().enumerate().map(|(at, span)| {
            let within = std::mem::replace(&mut start, span.end)..span.end;
            let mut part = Part {
                text: within,
                style: span.style,
                object: span.object,
                size: set.size,
                wide: Unit::ZERO,
                left: Unit::ZERO,
                right: Unit::ZERO,
                space: 0.,
                drop: 0.,
                room: own,
            };
            if let Some(chip_of) = span.style.code {
                part.size = size;
                part.drop = drop;
                part.room = chip;
                let begins = at == 0 || code(at - 1) != Some(chip_of);
                let ends = code(at + 1) != Some(chip_of);
                part.left = if begins { edge } else { Unit::ZERO };
                part.right = if ends { edge } else { Unit::ZERO };
            }
            match span.object {
                Some(Object::Mark) => {
                    let em = |share: f32| Unit::new(share * part.size * sheet.scale);
                    let below = Unit::nearest(MARK.2 * part.size * sheet.scale);
                    part.wide = em(MARK.0) + em(MARK.1);
                    part.room = (em(MARK.0) - below, below);
                }
                Some(Object::Checkbox(_)) => {
                    let (before, around, after) = BOX_ROOM;
                    part.wide = sheet.px(BOX) + sheet.px(before) + sheet.px(after);
                    part.room = (sheet.px(BOX) + sheet.px(around), sheet.px(around));
                }
                None => {}
            }
            part
        });
        let mut shaped = Self {
            parts: parts.collect(),
            glyphs: Vec::with_capacity(text.text.len()),
            advances: vec![0.; text.text.len()],
            space: 0.,
            tab: 0.,
            in_order: true,
            places: breaks::places(&text.text),
            characters: OnceCell::new(),
            room: own,
            size: set.size,
            chip: size,
            text: text.clone(),
        };
        let space = |size: f32, font: Font| {
            let line = shaper.shape(" ", size, &[(1, font)]);
            line.width.as_f32() * sheet.scale
        };
        shaped.space = space(set.size, sheet.font(set, set.weight, false, false));
        shaped.shape(set, sheet, shaper);
        let mut known: Option<(Style, f32)> = None;
        for part in &mut shaped.parts {
            let own = |style: &Style| (style.weight, style.emphasis, style.code.is_some());
            part.space = match known {
                _ if own(&part.style) == own(&Style::default()) => shaped.space,
                Some((style, space)) if own(&part.style) == own(&style) => space,
                _ => space(part.size, set_in(&part.style, set, sheet)),
            };
            known = Some((part.style, part.space));
        }
        if text.text.contains('\t') {
            shaped.tab = shaped.space * TAB;
        }
        shaped
    }

    /// Shapes the text, as much of it at once as is of one size.
    fn shape(&mut self, set: &Set, sheet: &Sheet, shaper: &dyn Shaper) {
        let text = self.text.clone();
        let mut runs: Vec<(usize, Font)> = Vec::new();
        let mut begun = 0;
        let mut size = 0.;
        let mut emphasis = false;
        for at in 0..self.parts.len() {
            let part = &self.parts[at];
            let within = part.text.clone();
            if part.object.is_some() {
                self.add(begun, &mut runs, size, sheet.scale, shaper);
                continue;
            }
            // Letters do not move closer to those of another font, nor of emphasis that has none.
            if part.size != size || part.style.emphasis != emphasis {
                self.add(begun, &mut runs, size, sheet.scale, shaper);
                size = self.parts[at].size;
                emphasis = self.parts[at].style.emphasis;
            }
            let style = &self.parts[at].style;
            let (font, is_code) = (set_in(style, set, sheet), style.code.is_some());
            let mut from = within.start;
            // Lines end and tabs go where no letter is.
            let breaks = text.text[within.clone()].match_indices(['\n', '\t']);
            let breaks = breaks.map(|(at, _)| within.start + at);
            for end in breaks.chain([within.end]) {
                if end > from {
                    if runs.is_empty() {
                        begun = from;
                    }
                    letters::runs(
                        &text.text[from..end],
                        &font,
                        is_code,
                        shaper,
                        |len, font| {
                            runs.push((len, font));
                        },
                    );
                }
                if end < within.end {
                    self.add(begun, &mut runs, size, sheet.scale, shaper);
                }
                from = end + 1;
            }
        }
        self.add(begun, &mut runs, size, sheet.scale, shaper);
    }

    /// Shapes the text from `begun` that `runs` name, and forgets them.
    fn add(
        &mut self,
        begun: usize,
        runs: &mut Vec<(usize, Font)>,
        size: f32,
        scale: f32,
        shaper: &dyn Shaper,
    ) {
        if runs.is_empty() {
            return;
        }
        let end = begun + runs.iter().map(|(len, _)| len).sum::<usize>();
        let line = shaper.shape(&self.text.text[begun..end], size, runs);
        runs.clear();
        let mut last: Option<usize> = None;
        let mut before = 0.;
        let mut settle = |glyphs: &mut Vec<Glyph>, advances: &mut Vec<f32>, x: f32| {
            if let Some(last) = last.replace(glyphs.len()) {
                let glyph: &mut Glyph = &mut glyphs[last];
                glyph.x = x - before;
                advances[glyph.at] += glyph.x;
            }
            before = x;
        };
        for run in &line.runs {
            for glyph in run.glyphs.iter() {
                let at = begun + glyph.index;
                settle(
                    &mut self.glyphs,
                    &mut self.advances,
                    glyph.position.x.as_f32() * scale,
                );
                self.in_order &= self.glyphs.last().is_none_or(|last| last.at <= at);
                self.glyphs.push(Glyph {
                    id: glyph.id,
                    font: run.font_id,
                    is_emoji: glyph.is_emoji,
                    at,
                    x: 0.,
                    y: glyph.position.y.as_f32() * scale,
                });
            }
        }
        settle(
            &mut self.glyphs,
            &mut self.advances,
            line.width.as_f32() * scale,
        );
    }

    fn part_at(&self, at: usize) -> usize {
        self.parts.partition_point(|part| part.text.end <= at)
    }

    /// How far a character moves what follows it, `from` the start of its line.
    fn advance(&self, at: usize, part: &Part, from: f32) -> f32 {
        if part.object.is_some() {
            return part.wide.pixels();
        }
        if self.tab > 0. && self.text.text.as_bytes()[at] == b'\t' {
            return ((from / self.tab).floor() + 1.) * self.tab - from;
        }
        self.advances[at]
    }

    /// Where the line that begins at `start` ends in `width`, and where the next one begins.
    fn end(&self, start: usize, width: Unit) -> (usize, usize) {
        let text = &*self.text.text;
        let mut number = self.part_at(start);
        // What stands in the line before the run of text a character is in, and that run so far.
        let (mut before, mut run) = (Unit::ZERO, 0.);
        let mut place = None;
        for (at, c) in text[start..].char_indices() {
            let at = start + at;
            if at == self.parts[number].text.end {
                before += Unit::holding(run) + self.parts[number].right;
                run = 0.;
                number += 1;
            }
            let part = &self.parts[number];
            if at == part.text.start {
                before += part.left;
            }
            if c == '\n' {
                return (at, at + 1);
            }
            if at > start && self.places.contains(at) {
                place = Some(at);
            }
            run += self.advance(at, part, before.pixels() + run);
            if is_space(c) {
                // Spaces may stand past a line's end.
                continue;
            }
            let ends = at + c.len_utf8() == part.text.end;
            let right = if ends { part.right } else { Unit::ZERO };
            if before + Unit::holding(run) + right <= width {
                continue;
            }
            if let Some(place) = place {
                return (place, place);
            }
            // A word longer than the line is cut where no character is, but never to nothing.
            let characters = self.characters.get_or_init(|| breaks::characters(text));
            let cut = (start..=at).rev().find(|at| characters.contains(*at));
            if let Some(cut) = cut.filter(|cut| *cut > start) {
                return (cut, cut);
            }
        }
        (text.len(), text.len())
    }

    /// How wide it is with no more lines than it was written with.
    pub fn most(&self) -> Unit {
        let mut most = Unit::ZERO;
        let mut start = 0;
        while start < self.text.text.len() {
            let (end, next) = self.end(start, Unit::MOST);
            let mut x = Unit::ZERO;
            self.pieces(start..self.trimmed(start, end), |part, within, _| {
                x = self.after(part, &within, x);
            });
            most = most.max(x);
            start = next;
        }
        most
    }

    /// The narrowest it can be: a word may be cut at any character.
    pub fn least(&self) -> Unit {
        let widest = self.advances.iter().copied().fold(0., f32::max);
        let parts = self
            .parts
            .iter()
            .map(|part| part.wide.max(part.left + part.right));
        parts.fold(Unit::holding(widest), Unit::max)
    }

    /// Where a line's text ends without the spaces it ends with.
    fn trimmed(&self, start: usize, end: usize) -> usize {
        start + self.text.text[start..end].trim_end_matches(is_space).len()
    }

    fn pieces(&self, within: Range<usize>, mut each: impl FnMut(&Part, Range<usize>, usize)) {
        if within.is_empty() {
            return;
        }
        for (number, part) in self
            .parts
            .iter()
            .enumerate()
            .skip(self.part_at(within.start))
        {
            if part.text.start >= within.end {
                break;
            }
            let from = part.text.start.max(within.start);
            each(part, from..part.text.end.min(within.end), number);
        }
    }

    /// How wide some of a part is that begins `from` the start of its line.
    fn wide(&self, part: &Part, within: &Range<usize>, from: f32) -> Unit {
        let characters = self.text.text[within.clone()].char_indices();
        let wide = characters.fold(0., |wide, (at, _)| {
            wide + self.advance(within.start + at, part, from + wide)
        });
        Unit::holding(wide)
    }

    /// Where what follows some of a part begins that begins at `x`.
    fn after(&self, part: &Part, within: &Range<usize>, x: Unit) -> Unit {
        let left = if within.start == part.text.start {
            part.left
        } else {
            Unit::ZERO
        };
        let right = if within.end == part.text.end {
            part.right
        } else {
            Unit::ZERO
        };
        let x = x + left;
        x + self.wide(part, within, x.pixels()) + right
    }

    /// The text in lines of `width`.
    pub fn broken(self: &Rc<Self>, width: Unit) -> Paragraph {
        let mut lines = Paragraph {
            shaped: self.clone(),
            lines: Vec::new(),
            pieces: Vec::new(),
            glyphs: Vec::with_capacity(self.glyphs.len()),
            chips: Vec::new(),
            width: Unit::ZERO,
            height: Unit::ZERO,
        };
        let mut start = 0;
        while start < self.text.text.len() {
            let (end, next) = self.end(start, width);
            lines.push(start, self.trimmed(start, end), next);
            start = next;
        }
        lines
    }
}

/// Text in lines. Places are from its corner.
pub struct Paragraph {
    pub shaped: Rc<Shaped>,
    pub lines: Vec<Line>,
    pub pieces: Vec<Piece>,
    pub glyphs: Vec<Glyph>,
    pub chips: Vec<Chip>,
    /// How wide its widest line is.
    pub width: Unit,
    pub height: Unit,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub top: Unit,
    pub height: Unit,
    /// Where its letters stand.
    pub baseline: Unit,
    pub width: Unit,
    /// Its text, with the spaces and the line's end after it.
    pub text: Range<usize>,
    pub pieces: Range<usize>,
    pub chips: Range<usize>,
}

/// What one line shows of a part.
#[derive(Clone, Debug)]
pub struct Piece {
    pub part: usize,
    pub text: Range<usize>,
    pub x: Unit,
    pub width: Unit,
    pub glyphs: Range<usize>,
}

/// The box around a piece of code, or as much of it as stands in one line.
#[derive(Clone, Debug)]
pub struct Chip {
    pub left: Unit,
    pub right: Unit,
    /// It has its rounded edge there.
    pub begins: bool,
    pub ends: bool,
}

impl Paragraph {
    fn push(&mut self, start: usize, end: usize, next: usize) {
        let shaped = self.shaped.clone();
        let (pieces, chips) = (self.pieces.len(), self.chips.len());
        let mut x = Unit::ZERO;
        let mut room = shaped.room;
        let mut chip_of = None;
        shaped.pieces(start..end, |part, text, number| {
            let begins = text.start == part.text.start && part.left > Unit::ZERO;
            let ends = text.end == part.text.end && part.right > Unit::ZERO;
            let left = x;
            if begins {
                x += part.left;
            }
            let from = self.glyphs.len();
            self.place(&text, x);
            let width = shaped.wide(part, &text, x.pixels());
            self.pieces.push(Piece {
                part: number,
                text,
                x,
                width,
                glyphs: from..self.glyphs.len(),
            });
            x += width;
            if ends {
                x += part.right;
            }
            room = (room.0.max(part.room.0), room.1.max(part.room.1));
            if part.style.code.is_some() {
                if chip_of != part.style.code {
                    self.chips.push(Chip {
                        left,
                        right: x,
                        begins,
                        ends,
                    });
                } else if let Some(chip) = self.chips.last_mut() {
                    chip.right = x;
                    chip.ends = ends;
                }
            }
            chip_of = part.style.code;
        });
        self.lines.push(Line {
            top: self.height,
            height: room.0 + room.1,
            baseline: self.height + room.0,
            width: x,
            text: start..next,
            pieces: pieces..self.pieces.len(),
            chips: chips..self.chips.len(),
        });
        self.width = self.width.max(x);
        self.height += room.0 + room.1;
    }

    /// Adds the glyphs of some text that begins at `x`.
    fn place(&mut self, text: &Range<usize>, x: Unit) {
        let shaped = &self.shaped;
        let mut x = x.pixels();
        let mut add = |glyph: &Glyph| {
            self.glyphs.push(Glyph { x, ..*glyph });
            x += glyph.x;
        };
        if shaped.in_order {
            let from = shaped.glyphs.partition_point(|glyph| glyph.at < text.start);
            let own = shaped.glyphs[from..].iter();
            own.take_while(|glyph| glyph.at < text.end).for_each(add);
        } else {
            let own = shaped.glyphs.iter();
            own.filter(|glyph| text.contains(&glyph.at))
                .for_each(&mut add);
        }
    }

    pub fn part(&self, piece: &Piece) -> &Part {
        &self.shaped.parts[piece.part]
    }

    /// The lines that show anything between two heights.
    pub fn lines_between(&self, top: Unit, bottom: Unit) -> Range<usize> {
        let first = self
            .lines
            .partition_point(|line| line.top + line.height <= top);
        let last = self.lines.partition_point(|line| line.top < bottom);
        first..last.max(first)
    }

    /// Where the character at `at` begins in its line, or the end of what the line shows.
    pub fn x_of(&self, line: &Line, at: usize) -> f32 {
        let pieces = &self.pieces[line.pieces.clone()];
        let Some(piece) = pieces.iter().find(|piece| at < piece.text.end) else {
            return line.width.pixels();
        };
        if at <= piece.text.start {
            return piece.x.pixels();
        }
        let glyphs = &self.glyphs[piece.glyphs.clone()];
        let after = glyphs.partition_point(|glyph| glyph.at <= at);
        let end = glyphs.get(after);
        let end = end.map_or(
            (piece.text.end, (piece.x + piece.width).pixels()),
            |glyph| (glyph.at, glyph.x),
        );
        let Some(own) = after.checked_sub(1).map(|at| &glyphs[at]) else {
            return piece.x.pixels();
        };
        // The letters of a ligature share its width.
        let text = &self.shaped.text.text;
        let count = |from: usize, to: usize| text[from..to].chars().count() as f32;
        let share = count(own.at, at) / count(own.at, end.0).max(1.);
        own.x + (end.1 - own.x) * share
    }

    /// From where to where along its line some of the text goes, as much of it as is in the line.
    pub fn across(&self, line: &Line, within: &Range<usize>) -> Range<f32> {
        let start = self.x_of(line, within.start.max(line.text.start));
        let mut pieces = self.pieces[line.pieces.clone()].iter().rev();
        let end = match pieces.find(|piece| piece.text.start < within.end) {
            // Not where what follows begins, which may have an edge before it.
            Some(last) if last.text.end <= within.end => (last.x + last.width).pixels(),
            Some(_) => self.x_of(line, within.end),
            None => start,
        };
        start..end.max(start)
    }

    /// The place in the text nearest to `x` in a line.
    pub fn index_at(&self, line: &Line, x: f32) -> usize {
        let shown = self.pieces[line.pieces.clone()].last();
        let end = shown.map_or(line.text.start, |piece| piece.text.end);
        let text = &self.shaped.text.text;
        let characters = self
            .shaped
            .characters
            .get_or_init(|| breaks::characters(text));
        let mut before = (line.text.start, 0.);
        let places =
            (line.text.start..=end).filter(|at| *at == text.len() || characters.contains(*at));
        for at in places {
            let place = self.x_of(line, at);
            if place >= x {
                let nearer = if place - x < x - before.1 {
                    at
                } else {
                    before.0
                };
                return nearer;
            }
            before = (at, place);
        }
        end
    }
}
