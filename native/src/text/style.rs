//! What the lengths of a text follow from (`.prose` in styles.css): the fonts and sizes the look
//! gives it on this display. Colors are none of it, so that a layout stays through another theme.
use super::{tree::LineKind, unit::Unit};
use crate::look::{Tokens, fonts::Face};
use gpui_kit::{Font, FontStyle, FontWeight, Pixels};
use std::rc::Rc;

/// The look of a text, as far as its layout goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    /// How many of the display's pixels show one of the sheet's.
    pub scale: f32,
    /// How large and heavy its plain text is.
    pub size: f32,
    pub weight: f32,
    pub chat_scale: f32,
    pub code_size: f32,
    /// How large what went wrong with a block of code is told, and how high its lines are.
    pub note: (f32, f32),
    /// How high lines are for their text's size, and a heading's.
    pub leading: f32,
    pub tight: f32,
    pub tracking: f32,
    /// Emphasis leans (`Tokens::leans`).
    pub leans: bool,
    /// Headings are as large as the text, which they only stand out of.
    pub flat: bool,
    pub chat: Face,
    pub code: Face,
}

/// The color of a piece of text, by what it is.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Ink {
    /// The text's own.
    #[default]
    Plain,
    /// What stands out of it: headings, strong text and code.
    Strong,
    /// A quote's.
    Quiet,
    Link,
    /// What went wrong.
    Danger,
    Warning,
}

/// How the lines of a block are set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Set {
    pub size: f32,
    /// How high its lines are for their size.
    pub leading: f32,
    pub weight: f32,
    /// How much further apart its letters stand, for a size of 1.
    pub spacing: f32,
    pub ink: Ink,
}

impl Sheet {
    /// The sheet of `look` for text of `size`.
    pub fn new(look: &Tokens, size: Pixels) -> Rc<Self> {
        Rc::new(Self {
            leans: look.leans,
            flat: false,
            scale: look.scale,
            size: size.as_f32(),
            weight: 400.,
            chat_scale: look.chat_scale,
            code_size: look.code_size.as_f32(),
            note: (look.text_xs.as_f32(), look.leading_normal),
            leading: look.leading_prose,
            tight: look.leading_tight,
            tracking: look.tracking_tight,
            chat: look.chat.clone(),
            code: look.code.clone(),
        })
    }

    /// That of a card of the window, whose text is the interface's.
    pub fn of_card(look: &Tokens) -> Rc<Self> {
        let own = Self::new(look, look.text_base);
        Rc::new(Self {
            flat: true,
            leading: look.leading_normal,
            chat: look.interface.clone(),
            ..(*own).clone()
        })
    }

    /// That of words the side panel shows, whose lines are as high as the window's.
    pub fn of_panel(look: &Tokens) -> Rc<Self> {
        Rc::new(Self {
            leading: 1.5,
            ..(*Self::of_card(look)).clone()
        })
    }

    /// A length the sheet has in pixels.
    pub fn px(&self, pixels: f32) -> Unit {
        Unit::new(pixels * self.scale)
    }

    /// One it has at the chat text's usual size.
    pub fn chat_px(&self, pixels: f32) -> Unit {
        Unit::new(pixels * self.chat_scale * self.scale)
    }

    /// A border's width, which is as many whole pixels of the display as fit in it, one at least.
    pub fn border(&self, pixels: f32) -> Unit {
        Unit::whole(((pixels * self.scale).floor() as i32).max(1))
    }

    /// How text that is no heading's is set.
    pub fn plain(&self) -> Set {
        Set {
            size: self.size,
            leading: self.leading,
            weight: self.weight,
            spacing: 0.,
            ink: Ink::Plain,
        }
    }

    /// How the lines of `kind` are set within text that is set as `around`.
    pub fn set(&self, kind: LineKind, around: Set) -> Set {
        let own = |size: f32| Set {
            size: size * self.chat_scale,
            leading: self.tight,
            weight: 600.,
            spacing: self.tracking,
            ink: Ink::Strong,
        };
        match kind {
            LineKind::Paragraph | LineKind::Bare => around,
            LineKind::Heading(_) if self.flat => Set {
                weight: 600.,
                ink: Ink::Strong,
                ..around
            },
            LineKind::Heading(1) => own(21.),
            LineKind::Heading(2) => own(18.),
            LineKind::Heading(3) => own(15.5),
            // The sheet gives it the size of the chat's text, whatever stands around it.
            LineKind::Heading(4) => own(14.),
            // The sheet leaves the smallest two as browsers have them.
            LineKind::Heading(depth) => Set {
                size: around.size * if depth == 5 { 0.83 } else { 0.67 },
                weight: 700.,
                ..around
            },
        }
    }

    pub fn font(&self, set: &Set, weight: f32, italic: bool, code: bool) -> Font {
        let face = if code { &self.code } else { &self.chat };
        let mut font = face.font(FontWeight(weight));
        if italic && self.leans {
            font.style = FontStyle::Italic;
        }
        if set.spacing != 0. {
            font.features = face.spaced(set.spacing);
        }
        font
    }
}

/// How high lines of text of `size` are, `leading` times that, in the display's pixels.
pub fn line(leading: f32, size: f32) -> Unit {
    // What is a whole unit but for the least of a float stays.
    Unit::new(leading * Unit::nearest(size).pixels() + 1. / 16384.)
}

/// How far text of `size` reaches above and beneath the line its letters stand on, in whole pixels
/// of the display as browsers take them.
pub fn reach(face: &Face, size: f32) -> (i32, i32) {
    let whole = |share: f32| (size * share).round() as i32;
    (whole(face.ascent), whole(face.descent))
}

/// How much of a line `height` high stands above and beneath that line, for text that reaches
/// `above` and `below` it.
pub fn room(height: Unit, (above, below): (i32, i32)) -> (Unit, Unit) {
    let spare = height - Unit::whole(above + below);
    let above = Unit::whole(above + (spare / 2).floor());
    (above, height - above)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_has_the_room_a_browser_gives_it() {
        // 14px prose and a chip in it at 150%.
        assert_eq!(
            room(line(1.7, 21.), (21, 6)),
            (Unit::whole(25), Unit::new(10.6875))
        );
        assert_eq!(room(line(1.6, 18.06), (18, 5)).0, Unit::whole(20));
        // A fifth heading's text, whose size is taken to the nearest 64th of a pixel first.
        assert_eq!(line(1.7, 17.43).pixels(), 29.640625);
        // A line lower than its text begins above it.
        assert_eq!(room(Unit::whole(20), (21, 6)).0, Unit::whole(17));
    }
}
