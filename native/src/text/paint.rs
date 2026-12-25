//! Draws what was laid out, on the display's own pixels as Chromium puts it there: boxes at whole
//! ones, letters on whole lines and anywhere along them.
use super::{
    chosen::Place,
    code,
    found::{Marked, Marks, is_marked},
    highlight::Syntax,
    layout::{Fill, Mark},
    lines::{BOX, BOX_ROOM, CHIP_ROOM, Chip, Glyph, Line, MARK, Paragraph, Piece},
    links::Icons,
    style::{Ink, reach},
    tree::Object,
    unit::Unit,
};
use crate::{
    look::Tokens,
    ui::{BrowserBox, browser_gray},
};
use gpui_kit::{
    App, BorderStyle, Bounds, Corners, Edges, Hsla, PaintQuad, PathBuilder, Pixels, Point,
    TransformationMatrix, Window, fill, point, px,
};
use std::ops::Range;

/// What a text is drawn with.
pub struct Painter<'a> {
    pub look: &'a Tokens,
    /// The color of its plain text.
    pub plain: Hsla,
    /// The part of the display in sight, from its top.
    pub sight: Range<f32>,
}

/// What lies behind some of the letters of a run, which stand out from it: what of it is chosen, and
/// what is marked, one after another.
#[derive(Clone, Copy, Default)]
pub struct Behind<'a> {
    pub chosen: Option<&'a Range<usize>>,
    pub marked: &'a [Marked],
}

impl Behind<'_> {
    fn is_at(&self, at: usize) -> bool {
        self.chosen.is_some_and(|chosen| chosen.contains(&at)) || is_marked(self.marked, at)
    }
}

impl Syntax {
    pub fn color(self, look: &Tokens) -> Hsla {
        match self {
            Self::Plain => look.code_text,
            Self::Comment => look.syntax_comment,
            Self::Keyword => look.syntax_keyword,
            Self::String => look.syntax_string,
            Self::Number => look.syntax_number,
            Self::Title => look.syntax_title,
            Self::Type => look.syntax_type,
            Self::Deletion => look.syntax_deletion,
        }
    }
}

/// The part of a window in sight, in the display's pixels from its top, `scale` of which show one of
/// the window's.
pub fn sight(window: &Window, scale: f32) -> Range<f32> {
    let mask = window.content_mask().bounds;
    mask.top().as_f32() * scale..mask.bottom().as_f32() * scale
}

fn round(value: f32) -> f32 {
    (value + 0.5).floor()
}

impl Painter<'_> {
    pub fn color(&self, ink: Ink) -> Hsla {
        match ink {
            Ink::Plain => self.plain,
            Ink::Strong => self.look.text,
            Ink::Quiet => self.look.text_secondary,
            Ink::Link => self.look.accent_text,
            Ink::Danger => self.look.danger,
            Ink::Warning => self.look.warning,
        }
    }

    fn at(&self, x: f32, y: f32) -> Point<Pixels> {
        point(px(x / self.look.scale), px(y / self.look.scale))
    }

    /// The whole pixels a box takes.
    pub fn whole(&self, corner: Point<f32>, wide: Unit, high: Unit) -> Bounds<Pixels> {
        let from = self.at(round(corner.x), round(corner.y));
        let to = self.at(
            round(corner.x + wide.pixels()),
            round(corner.y + high.pixels()),
        );
        Bounds::from_corners(from, to)
    }

    /// Letters that stand on a line, from `corner` there, those with something `behind` them in the
    /// color such have.
    pub fn glyphs(
        &self,
        glyphs: &[Glyph],
        corner: Point<f32>,
        size: f32,
        color: Hsla,
        behind: Behind,
        window: &mut Window,
    ) {
        let baseline = round(corner.y);
        for glyph in glyphs {
            let at = self.at(corner.x + glyph.x, baseline + glyph.y);
            let color = match behind.is_at(glyph.at) {
                true => self.look.text,
                false => color,
            };
            // One that cannot be drawn leaves its place empty.
            let _ = match glyph.is_emoji {
                true => window.paint_emoji(at, glyph.font, glyph.id, px(size)),
                false => window.paint_glyph(at, glyph.font, glyph.id, px(size), color),
            };
        }
    }

    pub fn fill(&self, bounds: Bounds<Pixels>, color: Fill, window: &mut Window) {
        let color = match color {
            Fill::Border => self.look.border,
            Fill::Strong => self.look.border_strong,
            Fill::Head => self.look.surface_2,
        };
        window.paint_quad(fill(bounds, color));
    }

    /// The mark of a list's item.
    pub fn mark(&self, mark: Mark, side: i32, corner: Point<f32>, window: &mut Window) {
        let color = self.look.text_faint;
        let side = Unit::whole(side);
        let corner = corner.map(round);
        let bounds = self.whole(corner, side, side);
        match mark {
            Mark::Disc => {
                let radius = bounds.size.width / 2.;
                window.paint_quad(fill(bounds, color).corner_radii(radius));
            }
            Mark::Square => window.paint_quad(fill(bounds, color)),
            Mark::Circle => {
                // A line one of the display's pixels wide, half of it out of its box.
                let mut path = PathBuilder::stroke(px(1. / self.look.scale));
                let (middle, radius) = (bounds.center(), bounds.size.width / 2.);
                let (across, radii) = (point(radius, px(0.)), point(radius, radius));
                path.move_to(middle + across);
                path.arc_to(radii, px(0.), false, true, middle - across);
                path.arc_to(radii, px(0.), false, true, middle + across);
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            }
        }
    }

    /// Lines of text whose corner is `corner`, with what is `behind` some of it.
    pub fn lines(
        &self,
        lines: &Paragraph,
        ink: Ink,
        corner: Point<f32>,
        behind: Behind,
        window: &mut Window,
        cx: &mut App,
    ) {
        let from = Unit::new(self.sight.start - corner.y);
        let shown = lines.lines_between(from, Unit::new(self.sight.end - corner.y));
        for line in &lines.lines[shown] {
            #[cfg(test)]
            self.noted(
                &lines.shaped.text.text[line.text.clone()],
                line,
                corner,
                window,
            );
            for chip in &lines.chips[line.chips.clone()] {
                self.chip(lines, line, chip, corner, window);
            }
            self.marked_line(lines, line, corner, behind.marked, window);
            if let Some(chosen) = behind.chosen {
                self.chosen_line(lines, line, corner, chosen, window);
            }
            for piece in &lines.pieces[line.pieces.clone()] {
                let part = lines.part(piece);
                let own = if part.style.ink == Ink::Plain {
                    ink
                } else {
                    part.style.ink
                };
                let color = self.color(own);
                let stands = point(corner.x, corner.y + line.baseline.pixels() + part.drop);
                if let Some(object) = part.object {
                    let at = point(corner.x + piece.x.pixels(), stands.y);
                    self.object(lines, object, piece, at, color, window, cx);
                    continue;
                }
                let glyphs = &lines.glyphs[piece.glyphs.clone()];
                self.glyphs(glyphs, stands, part.size, color, behind, window);
                if let Some(struck) = part.style.deleted {
                    let color = self.color(if struck == Ink::Plain { ink } else { struck });
                    let stands = point(stands.x, stands.y - part.drop);
                    self.strike(lines, piece, stands, color, window);
                }
            }
        }
    }

    /// Tells the tests the line of text drawn, as GPUI's own elements tell theirs.
    #[cfg(test)]
    fn noted(&self, text: &str, line: &Line, corner: Point<f32>, window: &mut Window) {
        let top = corner.y + line.top.pixels();
        let bounds = Bounds::from_corners(
            self.at(corner.x, top),
            self.at(corner.x + line.width.pixels(), top + line.height.pixels()),
        );
        window.note_drawn_text(text.trim_end(), bounds);
    }

    /// What is marked of a line of text.
    fn marked_line(
        &self,
        lines: &Paragraph,
        line: &Line,
        corner: Point<f32>,
        marked: &[Marked],
        window: &mut Window,
    ) {
        let first = marked.partition_point(|own| own.within.end <= line.text.start);
        let own = marked[first..].iter();
        for own in own.take_while(|own| own.within.start < line.text.end) {
            let across = lines.across(line, &own.within);
            let across = corner.x + across.start..corner.x + across.end;
            let top = corner.y + line.top.pixels();
            self.behind(across, top, line.height, self.mark_of(own), window);
        }
    }

    fn mark_of(&self, marked: &Marked) -> Hsla {
        match marked.is_at {
            true => self.look.find_current,
            false => self.look.find_match,
        }
    }

    /// What is chosen of a line of text: its letters, and the end after them where more is chosen.
    fn chosen_line(
        &self,
        lines: &Paragraph,
        line: &Line,
        corner: Point<f32>,
        chosen: &Range<usize>,
        window: &mut Window,
    ) {
        let top = corner.y + line.top.pixels();
        let (mut shown, mut space) = (line.text.start, lines.shaped.space);
        for piece in &lines.pieces[line.pieces.clone()] {
            let part = lines.part(piece);
            (shown, space) = (piece.text.end, part.space);
            let (from, to) = (
                chosen.start.max(piece.text.start),
                chosen.end.min(piece.text.end),
            );
            if from >= to || part.object.is_some() {
                continue;
            }
            let right = match to == piece.text.end {
                true => (piece.x + piece.width).pixels(),
                false => lines.x_of(line, to),
            };
            let across = corner.x + lines.x_of(line, from)..corner.x + right;
            let color = self.look.selection;
            self.behind(across.clone(), top, line.height, color, window);
            // A link that is chosen shows the line beneath it.
            if part.style.link.is_some() {
                let under = round(corner.y + line.baseline.pixels() + UNDER * self.look.scale);
                let thick = stroke(lines.shaped.size * self.look.scale);
                let bounds = Bounds::from_corners(
                    self.at(round(across.start), under),
                    self.at(round(across.end), under + thick),
                );
                window.paint_quad(fill(bounds, self.look.text));
            }
        }
        // The end of a line is chosen with the letters before it, or by itself where it was written.
        let breaks = lines.shaped.text.text[shown..].starts_with('\n');
        let begins = chosen.start < shown || breaks && chosen.start == shown;
        if begins && chosen.end > shown {
            let left = corner.x + line.width.pixels();
            let color = self.look.selection;
            self.behind(left..left + space, top, line.height, color, window);
        }
    }

    /// Fills some of a line, behind its letters.
    fn behind(&self, across: Range<f32>, top: f32, high: Unit, color: Hsla, window: &mut Window) {
        let bounds = Bounds::from_corners(
            self.at(round(across.start), round(top)),
            self.at(round(across.end), round(top + high.pixels())),
        );
        window.paint_quad(fill(bounds, color));
    }

    /// The line through text that is struck.
    fn strike(
        &self,
        lines: &Paragraph,
        piece: &Piece,
        corner: Point<f32>,
        color: Hsla,
        window: &mut Window,
    ) {
        let size = lines.shaped.size * self.look.scale;
        let thick = stroke(size);
        // It goes on through a chip as far beneath the top of its letters as through any other.
        let (above, _) = reach(&self.look.chat, size);
        let own = match lines.part(piece).style.code {
            Some(_) => reach(&self.look.code, lines.shaped.chip * self.look.scale).0,
            None => above,
        };
        let top = round(corner.y - own as f32 + (2 * above / 3) as f32 - thick / 2.);
        let left = corner.x + piece.x.pixels();
        let bounds = Bounds::from_corners(
            self.at(round(left), top),
            self.at(round(left + piece.width.pixels()), top + thick),
        );
        window.paint_quad(fill(bounds, color));
    }

    /// The box around a piece of code.
    fn chip(
        &self,
        lines: &Paragraph,
        line: &Line,
        chip: &Chip,
        corner: Point<f32>,
        window: &mut Window,
    ) {
        let look = self.look;
        let (above, below) = reach(&look.code, lines.shaped.chip * look.scale);
        let border = Unit::whole((look.scale.floor() as i32).max(1));
        let room = border + Unit::new(CHIP_ROOM.1 * look.scale);
        let top = line.baseline - Unit::whole(above) - room;
        let high = Unit::whole(above + below) + room * 2;
        let corner = point(corner.x + chip.left.pixels(), corner.y + top.pixels());
        let radius = look.radius_px(5.);
        let rounded = |rounded: bool| if rounded { radius } else { px(0.) };
        let border = px(border.pixels() / look.scale);
        let edge = |edge: bool| if edge { border } else { px(0.) };
        window.paint_quad(PaintQuad {
            bounds: self.whole(corner, chip.right - chip.left, high),
            corner_radii: Corners {
                top_left: rounded(chip.begins),
                bottom_left: rounded(chip.begins),
                top_right: rounded(chip.ends),
                bottom_right: rounded(chip.ends),
            },
            background: look.code_inline_bg.into(),
            border_widths: Edges {
                top: border,
                bottom: border,
                left: edge(chip.begins),
                right: edge(chip.ends),
            },
            border_color: look.border,
            border_style: BorderStyle::Solid,
        });
    }

    #[allow(clippy::too_many_arguments, reason = "each is of its own kind")]
    fn object(
        &self,
        lines: &Paragraph,
        object: Object,
        piece: &Piece,
        at: Point<f32>,
        color: Hsla,
        window: &mut Window,
        cx: &mut App,
    ) {
        let part = lines.part(piece);
        let scale = self.look.scale;
        match object {
            Object::Mark => {
                let own = Unit::new(MARK.0 * part.size * scale).pixels();
                let (left, top) = (at.x, at.y - part.room.0.pixels());
                // It is as large as fits in the whole pixels its box takes, in the middle of the box.
                let whole = |from: f32| round(from + own) - round(from);
                let side = whole(left).min(whole(top));
                let place = |from: f32| round(from + (own - side) / 2.);
                let (left, top) = (place(left), place(top));
                let bounds =
                    Bounds::from_corners(self.at(left, top), self.at(left + side, top + side));
                let link = part
                    .style
                    .link
                    .and_then(|link| lines.shaped.text.links.get(link as usize));
                let site = link.and_then(|link| link.site.clone());
                let dark = self.look.is_dark();
                let icon = site.and_then(|site| Icons::of(&site, side as u32, dark, cx));
                let _ = match icon {
                    Some(icon) => {
                        let corners = Corners::all(px(3.));
                        window.paint_image(bounds, bounds, corners, icon, 0, false)
                    }
                    None => {
                        let globe = "icons/globe.svg".into();
                        let still = TransformationMatrix::unit();
                        window.paint_svg(bounds, globe, None, still, color, cx)
                    }
                };
            }
            Object::Checkbox(checked) => {
                let left = round(at.x + BOX_ROOM.0 * scale);
                let top = round(at.y - BOX * scale);
                self.checkbox(checked, left, top, window);
            }
        }
    }

    /// A task's box, which the user cannot change, as Edge draws one.
    fn checkbox(&self, checked: bool, left: f32, top: f32, window: &mut Window) {
        let (filled, mark, empty, edge) = match self.look.is_dark() {
            true => (0x75, 0x3b, 0x3b, 0x62),
            false => (0xd1, 0xed, 0xf8, 0xd1),
        };
        let gray = browser_gray;
        let task = match checked {
            true => BrowserBox {
                fill: gray(filled),
                edge: None,
                mark: Some(gray(mark)),
            },
            false => BrowserBox {
                fill: gray(empty),
                edge: Some(gray(edge)),
                mark: None,
            },
        };
        task.paint(self.at(left, top), px(BOX), window);
    }

    /// Lines of code whose first begins at `corner`, with what is chosen of them, and the marks of the
    /// run they are.
    #[allow(clippy::too_many_arguments, reason = "each is of its own kind")]
    pub fn code(
        &self,
        lines: &code::Lines,
        paints: Option<&code::Paints>,
        frame: &code::Frame,
        size: f32,
        corner: Point<f32>,
        chosen: Option<&Range<usize>>,
        marks: Option<(&Marks, Place)>,
        window: &mut Window,
    ) {
        let shaper = window.text_system().clone();
        let sight = window.content_mask().bounds;
        let sight = [sight.left(), sight.right()].map(|edge| edge.as_f32() * self.look.scale);
        let sight = sight[0]..sight[1];
        for number in code_lines(&self.sight, lines, frame, corner) {
            let line = lines.line(number, paints, &*shaper);
            let top = corner.y + (frame.line * number as i32).pixels();
            let own = lines.range(number);
            #[cfg(test)]
            {
                let from = self.at(corner.x, top);
                let to = self.at(corner.x + line.width, top + frame.line.pixels());
                window.note_drawn_text(&lines.text[own.clone()], Bounds::from_corners(from, to));
            }
            let within = |chosen: &Range<usize>| {
                let from = chosen.start.max(own.start);
                let to = chosen.end.min(own.end + 1);
                let place = |at: usize| match at > own.end {
                    // The line's end takes the room of a space.
                    true => line.width + lines.space(&*shaper),
                    false => lines.x_of(number, at, &*shaper),
                };
                (from < to).then(|| (place(from), place(to)))
            };
            let marked = marks.map(|(marks, place)| {
                let text = &lines.text[own.clone()];
                marks.within(place, text, own.start)
            });
            let marked = marked.unwrap_or_default();
            // Many may be marked in a long line, of which those in sight are filled.
            let place = |at: usize| corner.x + lines.x_of(number, at, &*shaper);
            let first = marked.partition_point(|own| place(own.within.end) <= sight.start);
            for own in &marked[first..] {
                let across = place(own.within.start)..place(own.within.end);
                if across.start >= sight.end {
                    break;
                }
                self.behind(across, top, frame.line, self.mark_of(own), window);
            }
            if let Some((left, right)) = chosen.and_then(within) {
                let across = corner.x + left..corner.x + right;
                self.behind(across, top, frame.line, self.look.selection, window);
            }
            let behind = Behind {
                chosen,
                marked: &marked,
            };
            let stands = point(corner.x, top + frame.baseline.pixels());
            let mut from = 0;
            for (to, color) in &line.colors {
                let color = color.color(self.look);
                self.glyphs(&line.glyphs[from..*to], stands, size, color, behind, window);
                from = *to;
            }
        }
    }
}

/// The lines of some code that are in `sight`, whose first begins at `corner`.
pub fn code_lines(
    sight: &Range<f32>,
    lines: &code::Lines,
    frame: &code::Frame,
    corner: Point<f32>,
) -> Range<usize> {
    let high = frame.line.pixels();
    let first = ((sight.start - corner.y) / high).floor().max(0.) as usize;
    let last = ((sight.end - corner.y) / high).ceil().max(0.) as usize;
    let last = last.min(lines.count());
    first.min(last)..last
}

/// How far beneath the line letters stand on that beneath a link lies, in the sheet's pixels.
pub const UNDER: f32 = 3.;

/// How thick a line through or beneath text of `size` is, in whole pixels.
pub fn stroke(size: f32) -> f32 {
    round(size / 10.).max(1.)
}
