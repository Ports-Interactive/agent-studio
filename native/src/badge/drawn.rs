//! The badge as Windows' taskbar shows it: a disc with a number in the app's own letters, drawn at the very pixels
//! the taskbar has for it, since a picture of another size comes out blurred there.
use super::Waiting;
use crate::look::fonts;
use tiny_skia::{Color, FillRule, Paint, Path, PathBuilder, Pixmap, Transform};
use ttf_parser::{Face, OutlineBuilder, Tag};

/// How bold the number is.
const WEIGHT: f32 = 700.;

/// The colors of a badge. They are its own in every look of the window, since the taskbar has the system's: both
/// stand out from a dark one and from a light one.
struct Look {
    disc: u32,
    /// A line around the disc.
    ring: Option<u32>,
    number: u32,
}

/// While something needs its user, and the others, as the window has them: the amber of a question and of the number
/// beside Now, for what failed too, and while something was never read the blue of what finished.
const NEEDS: Look = Look {
    disc: 0xf2bd6b,
    ring: None,
    number: 0x111113,
};
const UNREAD: Look = Look {
    disc: 0x8ebdf5,
    ring: None,
    number: 0x111113,
};
/// Once all of it was: dark, by which it steps back, with a ring that parts it from the app's own dark icon.
const READ: Look = Look {
    disc: 0x36363d,
    ring: Some(0x85858f),
    number: 0xececee,
};

/// The badge's pixels, `side` a side, as straight RGBA from the top left, or none where nothing waits.
pub fn drawn(waiting: Waiting, side: u32) -> Option<Vec<u8>> {
    let look = match waiting {
        _ if waiting.all() == 0 => return None,
        Waiting { needs: 1.., .. } => NEEDS,
        Waiting { unread: 1.., .. } => UNREAD,
        _ => READ,
    };
    let mut picture = Pixmap::new(side, side)?;
    let middle = side as f32 / 2.;
    // Sizes are those of a small icon, 16 a side.
    let unit = side as f32 / 16.;
    let mut fill = |path: Option<Path>, color: u32| {
        let Some(path) = path else { return };
        let [_, red, green, blue] = color.to_be_bytes();
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(red, green, blue, 255));
        paint.anti_alias = true;
        let still = Transform::identity();
        picture.fill_path(&path, &paint, FillRule::Winding, still, None);
    };
    let disc = |radius| PathBuilder::from_circle(middle, middle, radius);
    let inside = match look.ring {
        Some(ring) => {
            fill(disc(middle), ring);
            middle - unit
        }
        None => middle,
    };
    fill(disc(inside), look.disc);
    fill(number(waiting.all(), middle, unit), look.number);
    Some(picture.take_demultiplied())
}

/// The outlines of `count` around `middle`, across and down: 99+ above 99.
fn number(count: usize, middle: f32, unit: f32) -> Option<Path> {
    let text = match count {
        0..=99 => count.to_string(),
        _ => "99+".to_owned(),
    };
    // How large its letters are, and what lies between the ink of two, by their size.
    let (size, gap) = match text.len() {
        1 => (11.6, 0.),
        2 => (9.8, 0.075),
        _ => (7.2, 0.06),
    };
    let mut face = Face::parse(fonts::brand(), 0).ok()?;
    face.set_variation(Tag::from_bytes(b"wght"), WEIGHT)?;
    let em = f32::from(face.units_per_em());
    let scale = size * unit / em;
    // Placed by its ink, as the eye finds its middle: a 1 has more room on its left than on its right.
    let glyphs: Vec<_> = text
        .chars()
        .filter_map(|letter| {
            let glyph = face.glyph_index(letter)?;
            Some((glyph, face.glyph_bounding_box(glyph)?))
        })
        .collect();
    let ink: f32 = glyphs.iter().map(|(_, own)| f32::from(own.width())).sum();
    let across = ink + gap * em * glyphs.len().saturating_sub(1) as f32;
    let mut pen = Pen {
        path: PathBuilder::new(),
        scale,
        left: middle - across * scale / 2.,
        base: middle + f32::from(face.capital_height()?) * scale / 2.,
    };
    for (glyph, own) in glyphs {
        let from = pen.left;
        pen.left -= f32::from(own.x_min) * scale;
        face.outline_glyph(glyph, &mut pen);
        pen.left = from + (f32::from(own.width()) + gap * em) * scale;
    }
    pen.path.finish()
}

/// Puts the outlines of letters, whose up is up, where they stand in a picture, whose down is.
struct Pen {
    path: PathBuilder,
    scale: f32,
    left: f32,
    base: f32,
}

impl Pen {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (self.left + x * self.scale, self.base - y * self.scale)
    }
}

impl OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.path.move_to(x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.path.line_to(x, y);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let ((x1, y1), (x, y)) = (self.at(x1, y1), self.at(x, y));
        self.path.quad_to(x1, y1, x, y);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let ((x1, y1), (x2, y2), (x, y)) = (self.at(x1, y1), self.at(x2, y2), self.at(x, y));
        self.path.cubic_to(x1, y1, x2, y2, x, y);
    }

    fn close(&mut self) {
        self.path.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(needs: usize, unread: usize, read: usize) -> Waiting {
        Waiting {
            needs,
            unread,
            read,
        }
    }

    /// The color at a point of a badge `side` pixels a side.
    fn at(picture: &[u8], side: u32, x: u32, y: u32) -> [u8; 4] {
        let from = ((y * side + x) * 4) as usize;
        picture[from..from + 4].try_into().unwrap()
    }

    fn color(color: u32) -> [u8; 4] {
        let [_, red, green, blue] = color.to_be_bytes();
        [red, green, blue, 255]
    }

    /// What needs its user and what was never read have the colors the window itself has for them, as the app comes.
    #[test]
    fn its_colors_are_those_of_the_lights() {
        use crate::look::sheet::{Mode, sheet};
        for (own, token) in [
            (NEEDS.disc, "--warning"),
            (NEEDS.number, "--bg"),
            (UNREAD.disc, "--info"),
            (UNREAD.number, "--bg"),
        ] {
            assert_eq!(format!("#{own:06x}"), sheet(Mode::Dark)[token], "{token}");
        }
    }

    /// How many pixels are of the very color.
    fn count(picture: &[u8], of: u32) -> usize {
        let pixels = picture.as_chunks::<4>().0.iter();
        pixels.filter(|pixel| **pixel == color(of)).count()
    }

    #[test]
    fn it_is_amber_for_what_needs_its_user_blue_for_what_was_never_read_and_dark_after() {
        assert_eq!(drawn(of(0, 0, 0), 24), None, "nothing waits");
        for side in [16, 20, 24, 28, 32, 40] {
            let states = [
                of(1, 0, 0),
                of(1, 3, 51),
                of(0, 3, 0),
                of(0, 3, 51),
                of(0, 0, 3),
            ];
            let [needs, all, unread, both, read] =
                states.map(|waiting| drawn(waiting, side).unwrap());
            for picture in [&needs, &all, &unread, &both, &read] {
                assert_eq!(picture.len() as u32, side * side * 4);
                assert_eq!(at(picture, side, 0, 0)[3], 0, "its corners are clear");
                assert_eq!(at(picture, side, side - 1, side - 1)[3], 0);
            }
            // Above the number, within the ring.
            let above = |picture| at(picture, side, side / 2, side / 6);
            assert_eq!(above(&needs), color(NEEDS.disc));
            assert_eq!(above(&all), color(NEEDS.disc), "it comes first");
            assert_eq!(above(&unread), color(UNREAD.disc));
            assert_eq!(above(&both), color(UNREAD.disc));
            assert_eq!(above(&read), color(READ.disc));
            // The very edge, which is soft: the ring of the one, and the disc of the other.
            for (picture, own) in [(&read, READ.ring.unwrap()), (&unread, UNREAD.disc)] {
                let edge = at(picture, side, 0, side / 2);
                assert!(edge[3] > 200, "{side}: {edge:?}");
                for (is, own) in edge.iter().zip(&color(own)[..3]) {
                    assert!(is.abs_diff(*own) <= 2, "{side}: {edge:?}");
                }
            }
            for (picture, own) in [(&needs, NEEDS), (&unread, UNREAD), (&read, READ)] {
                assert!(count(picture, own.number) > 0, "its number shows");
            }
        }
    }

    #[test]
    fn its_number_is_that_of_all_and_stands_in_the_middle() {
        assert_eq!(drawn(of(0, 3, 4), 24), drawn(of(0, 7, 0), 24));
        assert_eq!(drawn(of(1, 2, 4), 24), drawn(of(7, 0, 0), 24));
        assert_ne!(drawn(of(0, 3, 4), 24), drawn(of(0, 3, 0), 24));
        assert_eq!(drawn(of(0, 1, 99), 24), drawn(of(0, 5_000, 0), 24), "99+");
        assert_ne!(drawn(of(0, 0, 99), 24), drawn(of(0, 0, 100), 24));
        let unit = 2.;
        for count in [1, 4, 7, 11, 28, 99, 100] {
            let number = number(count, 16., unit).unwrap().bounds();
            let off = (number.left() + number.right()) / 2. - 16.;
            assert!(off.abs() < 0.05, "{count} stands {off} beside the middle");
            // Within the ring at every point of it.
            let far = (number.width() / 2.).hypot(number.height() / 2.);
            assert!(
                far < 15. * unit / 2.,
                "{count} reaches {far} from the middle"
            );
        }
    }
}
