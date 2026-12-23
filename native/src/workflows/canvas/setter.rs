//! Text as a card has it: set once, cut short where it has no more room, each letter where a browser
//! would stand it.
use super::{
    pen::{Letter, Letters},
    routes::Side,
    shape::PORT,
};
use crate::look::Tokens;
use agent_studio_core::workflows::{js, model::Position};
use gpui_kit::{
    Bounds, Font, FontWeight, Hsla, Pixels, Point, SharedString, TextRun, Window, WrappedLine,
    point, px, size,
};

/// The text sizes of the sheet, at the interface's usual size.
pub const TEXT_SM: f32 = 12.0;
pub const TEXT_XS: f32 = 11.0;
pub const TEXT_2XS: f32 = 10.0;
/// More letters than the lines of a card can show where they are cut short: of a longer text, such as
/// a script on one line, no more is laid out.
const SHOWN: usize = 1000;

/// Text shaped for its place, each letter where it stands from the card's corner.
pub type Text = Vec<Letters>;

/// The name of a port, and what lies behind it.
pub struct PortLabel {
    pub words: Text,
    pub room: Bounds<Pixels>,
}

/// Shapes text with a look's font, at the sizes above.
pub struct Setter<'a> {
    pub look: &'a Tokens,
    pub window: &'a Window,
    /// Where a card's content begins, from its left edge and from its top, and how wide it is.
    pub left: f32,
    pub top: f32,
    pub inner: f32,
}

impl Setter<'_> {
    pub fn font(&self, weight: f32) -> Font {
        self.look.interface.font(FontWeight(weight))
    }

    /// How high a line of text of this size is where nothing says otherwise.
    pub fn line(&self, size: f32) -> Pixels {
        self.look.line(px(size))
    }

    /// The name of the port whose middle is at `middle`, beneath it or beside it: `words`, so wide.
    ///
    /// The port stands at a whole pixel of the display's from the card's corner, before the card is
    /// scaled, and its name at a whole one from the port's own, from where each is moved by half of
    /// what it takes. The letters alone stay exactly in the middle.
    pub fn port_label(
        &self,
        (words, wide): (Text, Pixels),
        middle: Position,
        side: Side,
    ) -> PortLabel {
        let snap = |at: Pixels| self.window.pixel_snap(at);
        let half = px(PORT as f32 / 2.0);
        // Where what is `long` begins, how long it is drawn, and where its letters begin.
        let centered = |middle: Pixels, long: Pixels| {
            let port = snap(middle);
            let within = middle - port + half;
            let name = snap(within);
            let begins = port - half + name - long / 2.;
            let over = within - name;
            (begins, snap(over + long) - snap(over), begins + over)
        };
        let (x, y) = (px(middle.x as f32), px(middle.y as f32));
        let (wide, high) = (wide + px(8.), self.line(TEXT_2XS));
        let away = half + px(4.);
        let (room, letters) = match side {
            Side::Bottom => {
                let (left, wide, letters) = centered(x, wide);
                let top = snap(y) + away;
                (
                    Bounds::new(point(left, top), size(wide, high)),
                    point(letters, top),
                )
            }
            Side::Right => {
                let (top, high, _) = centered(y, high);
                let left = snap(x) + away;
                (
                    Bounds::new(point(left, top), size(wide, high)),
                    point(left, top),
                )
            }
        };
        PortLabel {
            words: moved(words, letters + point(px(4.), px(0.))),
            room,
        }
    }

    /// `text` in at most `most` lines of `width`, the last cut short with an ellipsis.
    pub fn set(
        &self,
        text: &str,
        font: Font,
        size: f32,
        color: Hsla,
        width: f32,
        most: Option<usize>,
    ) -> Vec<WrappedLine> {
        // A page reads any room between words as one space.
        let words = text.split_whitespace();
        let words: Vec<&str> = words.take(most.map_or(usize::MAX, |_| SHOWN)).collect();
        let words = words.join(" ");
        let words = match most {
            Some(_) => js::head(&words, SHOWN),
            None => &words,
        };
        let text = SharedString::from(words.to_owned());
        let (size, width) = (px(size), px(width));
        let run = |len: usize| TextRun {
            len,
            font: font.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let wrap = (most != Some(1)).then_some(width);
        let shape = |text: SharedString| {
            let run = run(text.len());
            let system = self.window.text_system();
            let shaped = system.shape_text(text, size, &[run], wrap, None);
            shaped.map(|lines| lines.into_vec()).unwrap_or_default()
        };
        let lines = shape(text.clone());
        let (Some(most), Some(line)) = (most, lines.first()) else {
            return lines;
        };
        let end = shape("…".into())
            .first()
            .map_or(px(0.), |line| line.width());
        match cut(line, width, most, end) {
            Some(at) => shape(format!("{}…", &text[..at]).into()),
            None => lines,
        }
    }

    /// One line at `at`, and how wide it is.
    pub fn one(
        &self,
        text: &str,
        font: Font,
        size: f32,
        color: Hsla,
        width: f32,
        at: Point<Pixels>,
    ) -> (Text, Pixels) {
        // A name of several lines reads as one.
        let text = text.replace(['\n', '\r'], " ");
        let lines = self.set(&text, font, size, color, width, Some(1));
        let wide = lines
            .iter()
            .map(|line| line.width())
            .fold(px(0.), Pixels::max);
        (self.place(&lines, self.line(size), color, at), wide)
    }

    /// The letters of `lines`, each `line` high, from `at` down.
    pub fn place(
        &self,
        lines: &[WrappedLine],
        line: Pixels,
        color: Hsla,
        at: Point<Pixels>,
    ) -> Text {
        let mut text = Text::new();
        let scale = self.window.scale_factor();
        // A line begins at a whole pixel of the display, before its card is scaled.
        let begins = |top: Pixels| {
            let exact = f32::from(top) * scale;
            let whole = (exact + 0.5).floor();
            (px(whole / scale), px((exact - whole) / scale))
        };
        let mut top = at.y;
        for shaped in lines {
            let layout = &shaped.unwrapped_layout;
            // As a browser stands letters in a line: their font takes whole pixels above and below,
            // and half of what is left goes above, rounded down.
            let ascent = self.window.pixel_snap(layout.ascent);
            let descent = self.window.pixel_snap(layout.descent);
            let above = (f32::from(line - ascent - descent) * scale / 2.0 + 1.0 / 128.0).floor();
            let baseline = ascent + px(above / scale);
            let mut wraps = shaped.wrap_boundaries.iter().peekable();
            let mut start = px(0.);
            for (run_ix, run) in layout.runs.iter().enumerate() {
                let on_line = |rest, letters| Letters {
                    font: run.font_id,
                    size: layout.font_size,
                    color,
                    rest,
                    letters,
                };
                let (mut whole, mut rest) = begins(top);
                let mut letters = Vec::with_capacity(run.glyphs.len());
                for (glyph_ix, glyph) in run.glyphs.iter().enumerate() {
                    if wraps
                        .next_if(|wrap| wrap.run_ix == run_ix && wrap.glyph_ix == glyph_ix)
                        .is_some()
                    {
                        start = glyph.position.x;
                        top += line;
                        text.push(on_line(rest, std::mem::take(&mut letters)));
                        (whole, rest) = begins(top);
                    }
                    letters.push(Letter {
                        id: glyph.id,
                        at: point(
                            at.x + glyph.position.x - start,
                            whole + baseline + glyph.position.y,
                        ),
                        emoji: glyph.is_emoji,
                    });
                }
                text.push(on_line(rest, letters));
            }
            top += line;
        }
        text
    }
}

/// Where `line` is cut for as much of it as fits `most` lines of `width` with an ellipsis `end` wide
/// after it, as letters stand once shaped: none where all of it fits.
fn cut(line: &WrappedLine, width: Pixels, most: usize, end: Pixels) -> Option<usize> {
    let layout = &line.unwrapped_layout;
    let glyphs = |run: usize, glyph: usize| &layout.runs[run].glyphs[glyph];
    let wraps = &line.wrap_boundaries;
    // The last line that shows, from its first letter to the one the next begins with.
    let first = match most.checked_sub(2) {
        Some(at) => wraps.get(at).map(|wrap| glyphs(wrap.run_ix, wrap.glyph_ix)),
        None => None,
    };
    let next = wraps
        .get(most - 1)
        .map(|wrap| glyphs(wrap.run_ix, wrap.glyph_ix));
    let from = first.map_or(px(0.), |glyph| glyph.position.x);
    let fits = layout.width - from <= width + px(1. / 1024.);
    if next.is_none() && fits {
        return None;
    }
    let room = from + width - end;
    let last = next.map_or(layout.len, |glyph| glyph.index);
    let begins = first.map_or(0, |glyph| glyph.index);
    // Where each letter ends, which is where the next begins.
    let letters = layout.runs.iter().flat_map(|run| run.glyphs.iter());
    let ends = letters.map(|glyph| (glyph.index, glyph.position.x));
    let ends = ends.chain([(layout.len, layout.width)]);
    let fitting = ends
        .filter(|(at, _)| *at > begins)
        .take_while(|(at, end)| *at <= last && *end <= room);
    let at = fitting.last().map_or(begins, |(at, _)| at);
    // A line that fits whole ends with its last word.
    Some(match at == last {
        true => line.text[..at].trim_end().len(),
        false => at,
    })
}

/// `text` moved by `by`.
pub fn moved(mut text: Text, by: Point<Pixels>) -> Text {
    for letters in &mut text {
        for letter in &mut letters.letters {
            letter.at += by;
        }
    }
    text
}

pub fn height(lines: &[WrappedLine], line: Pixels) -> Pixels {
    lines.iter().map(|text| text.size(line).height).sum()
}
