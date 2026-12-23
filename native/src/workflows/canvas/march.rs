//! The dashes of a connection to what works now, which go on along it for as long as that does. Each
//! leg and each corner of its way is a drawing the window moves by itself, so that nothing is drawn
//! again for them. While the view moves, which draws it with every frame, `Pen::marching` has them.
use super::{
    pen::Pen,
    routes::{Part, Route},
};
use agent_studio_core::workflows::model::Position;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, Hsla, IntoElement, Pixels, Styled,
    TimedTransformation, Transformation, Window, point, px, radians, size, svg,
};
use std::{
    f64::consts::{FRAC_PI_2, PI, TAU},
    time::Duration,
};

/// How long a dash is, and the gap after it.
pub const DASH: f64 = 5.0;
/// How long the dashes take to go on by one and its gap.
pub const MARCH: Duration = Duration::from_millis(500);
/// How often the window shows them a little further on: they go too slowly for more to show.
const SHOWN: f32 = 60.0;

type Point = (f64, f64);

/// Where a drawing goes while its dashes go on by one and its gap, after which it looks as before.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Goes {
    By(Point),
    /// Around `about`, by so many radians clockwise.
    Around {
        about: Point,
        turn: f64,
    },
}

/// Dashes along a line, all in the display's pixels.
#[derive(Clone, Debug, PartialEq)]
struct Drawing {
    /// The corner and the extent of its box, both whole.
    corner: Point,
    extent: Point,
    /// What of it shows, from one corner to the other.
    shows: (Point, Point),
    /// The line, from the corner of the box, and how far into a dash and its gap it begins.
    line: String,
    into: f64,
    goes: Goes,
}

/// How a connection is drawn: how many of the display's pixels a pixel of the graph is, half of how
/// wide its line is in those, and the part of the window it shows in.
#[derive(Clone, Copy)]
struct Scale {
    unit: f64,
    half: f64,
    clip: (Point, Point),
}

impl Scale {
    /// How far a dash and its gap reach.
    fn round(&self) -> f64 {
        2.0 * DASH * self.unit
    }

    /// The straight leg from `from` to `to`, `passed` along the whole way. None out of sight.
    fn leg(&self, from: Point, to: Point, passed: f64) -> Option<Drawing> {
        let down = (from.0 - to.0).abs() < (from.1 - to.1).abs();
        let ((least, high), (most, low)) = self.clip;
        // Across it, and from one end to the other along it.
        let (across, begins, ends, sight, sides) = match down {
            true => (from.0, from.1, to.1, (high, low), (least, most)),
            false => (from.1, from.0, to.0, (least, most), (high, low)),
        };
        let start = begins.min(ends).round().max(sight.0.floor());
        let end = begins.max(ends).round().min(sight.1.ceil());
        let (near, far) = ((across - self.half).floor(), (across + self.half).ceil());
        if start >= end || far < sides.0 || near > sides.1 {
            return None;
        }
        // It reaches as far beyond what shows as it goes.
        let spare = self.round().ceil();
        let (first, last) = (start - spare, end + spare);
        let onward = if ends >= begins { 1.0 } else { -1.0 };
        let origin = if ends >= begins { first } else { last };
        let (at, long) = (across - near, last - first);
        let (a, b) = (origin - first, first + last - origin - first);
        let line = match down {
            true => format!("M{at:.3} {a:.0}V{b:.0}"),
            false => format!("M{a:.0} {at:.3}H{b:.0}"),
        };
        let turned = |along: f64, across: f64| match down {
            true => (across, along),
            false => (along, across),
        };
        Some(Drawing {
            corner: turned(first, near),
            extent: turned(long, far - near),
            shows: (turned(start, near), turned(end, far)),
            line,
            into: (passed + (origin - begins) * onward).rem_euclid(self.round()),
            goes: Goes::By(turned(self.round() * onward, 0.0)),
        })
    }

    /// The quarter turn from `from` to `to` around `corner`. None where it is too narrow for its
    /// dashes to go around.
    fn turn(&self, from: Point, corner: Point, to: Point, passed: f64) -> Option<Drawing> {
        let middle = (from.0 + to.0 - corner.0, from.1 + to.1 - corner.1);
        let radius = (from.0 - corner.0).hypot(from.1 - corner.1);
        let spare = self.round() / radius;
        let whole = FRAC_PI_2 + 2.0 * spare;
        if radius <= 0.0 || whole >= TAU {
            return None;
        }
        let angle = |at: Point| (at.1 - middle.1).atan2(at.0 - middle.0);
        let begins = angle(from);
        // Clockwise as the display has it, which counts down.
        let clockwise = (angle(to) - begins).rem_euclid(TAU) < PI;
        let onward = if clockwise { 1.0 } else { -1.0 };
        let reach = (radius + self.half).ceil() + 1.0;
        let near = ((middle.0 - reach).floor(), (middle.1 - reach).floor());
        let side = 2.0 * reach + 1.0;
        let own = (middle.0 - near.0, middle.1 - near.1);
        let at = |angle: f64| {
            let (sin, cos) = angle.sin_cos();
            format!("{:.3} {:.3}", own.0 + radius * cos, own.1 + radius * sin)
        };
        let first = begins - onward * spare;
        let last = first + onward * whole;
        let (large, sweep) = (u8::from(whole > PI), u8::from(clockwise));
        // From where it meets the legs, whole pixels as theirs, to its outer edge.
        let range = |middle: f64, corner: f64| match corner < middle {
            true => ((corner - self.half).floor(), middle.round()),
            false => (middle.round(), (corner + self.half).ceil()),
        };
        let (x, y) = (range(middle.0, corner.0), range(middle.1, corner.1));
        Some(Drawing {
            corner: near,
            extent: (side, side),
            shows: ((x.0, y.0), (x.1, y.1)),
            line: format!(
                "M{}A{radius:.3} {radius:.3} 0 {large} {sweep} {}",
                at(first),
                at(last)
            ),
            into: passed.rem_euclid(self.round()),
            goes: Goes::Around {
                about: middle,
                turn: onward * spare,
            },
        })
    }
}

/// A part of a connection's way as this frame has it.
pub enum Piece {
    Goes {
        drawing: AnyElement,
        shows: Bounds<Pixels>,
    },
    /// A corner too narrow for dashes to go around: where it begins, turns and ends in the graph.
    Turns([Position; 3]),
}

/// The dashes along `route`, `width` wide in the graph, which `Piece::paint` then paints.
pub fn pieces(
    route: &Route,
    width: f32,
    color: Hsla,
    pen: &Pen,
    window: &mut Window,
    cx: &mut App,
) -> Vec<Piece> {
    let scale = f64::from(window.scale_factor());
    let device = |at: gpui_kit::Point<Pixels>| (f64::from(at.x) * scale, f64::from(at.y) * scale);
    let unit = pen.view.zoom * scale;
    let of = Scale {
        unit,
        half: (f64::from(width) * unit).max(0.5) / 2.0,
        clip: (device(pen.clip.origin), device(pen.clip.bottom_right())),
    };
    let mut pieces = Vec::new();
    let (mut from, mut passed) = (route.start, 0.0);
    for part in &route.parts {
        let at = |at: Position| device(pen.place(at));
        match *part {
            Part::Line(to) => {
                let drawing = of.leg(at(from), at(to), passed);
                pieces.extend(drawing.map(|drawing| drawing.piece(&of, color, window, cx)));
                passed += (to.x - from.x).hypot(to.y - from.y) * unit;
                from = to;
            }
            Part::Curve(corner, to) => {
                pieces.push(match of.turn(at(from), at(corner), at(to), passed) {
                    Some(drawing) => drawing.piece(&of, color, window, cx),
                    None => Piece::Turns([from, corner, to]),
                });
                passed += (from.x - corner.x).hypot(from.y - corner.y) * unit * FRAC_PI_2;
                from = to;
            }
            // Only a connection that is dragged bends so.
            Part::Bend(_, _, to) => from = to,
        }
    }
    pieces
}

impl Drawing {
    fn svg(&self, of: &Scale) -> String {
        let (wide, high) = self.extent;
        let (dash, width) = (DASH * of.unit, 2.0 * of.half);
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{wide}" height="{high}" viewBox="0 0 {wide} {high}"><path d="{}" fill="none" stroke="#000" stroke-width="{width:.3}" stroke-dasharray="{dash:.4} {dash:.4}" stroke-dashoffset="{:.4}"/></svg>"##,
            self.line, self.into
        )
    }

    fn piece(self, of: &Scale, color: Hsla, window: &mut Window, cx: &mut App) -> Piece {
        let scale = f64::from(window.scale_factor());
        let logical = |length: f64| px((length / scale) as f32);
        let place = |at: Point| point(logical(at.0), logical(at.1));
        let to = match self.goes {
            Goes::By(by) => Transformation::translate(place(by)),
            Goes::Around { about, turn } => {
                // The window turns it about the middle of its box, which is not quite the corner's.
                let middle = (
                    self.corner.0 + self.extent.0 / 2.0,
                    self.corner.1 + self.extent.1 / 2.0,
                );
                let off = (about.0 - middle.0, about.1 - middle.1);
                let (sin, cos) = turn.sin_cos();
                let turned = (off.0 * cos - off.1 * sin, off.0 * sin + off.1 * cos);
                Transformation::rotate(radians(turn as f32))
                    .with_translation(place((off.0 - turned.0, off.1 - turned.1)))
            }
        };
        let extent = size(logical(self.extent.0), logical(self.extent.1));
        let mut drawing = svg()
            .data(self.svg(of).as_bytes())
            .w(extent.width)
            .h(extent.height)
            .text_color(color)
            .with_timed_transformation(TimedTransformation::new(MARCH).to(to).with_max_fps(SHOWN))
            .into_any_element();
        let room = extent.map(AvailableSpace::Definite);
        drawing.prepaint_as_root(place(self.corner), room, window, cx);
        Piece::Goes {
            drawing,
            shows: Bounds::from_corners(place(self.shows.0), place(self.shows.1)),
        }
    }
}

impl Piece {
    pub fn paint(&mut self, width: f32, color: Hsla, pen: &Pen, window: &mut Window, cx: &mut App) {
        match self {
            Self::Goes { drawing, shows } => {
                let mask = ContentMask { bounds: *shows };
                window.with_content_mask(Some(mask), |window| drawing.paint(window, cx));
            }
            Self::Turns(corner) => pen.turn(*corner, width, color, window),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scale() -> Scale {
        Scale {
            unit: 1.0,
            half: 1.0,
            clip: ((0.0, 0.0), (400.0, 300.0)),
        }
    }

    #[test]
    fn a_leg_reaches_beyond_what_shows_by_as_much_as_it_goes() {
        let down = scale().leg((50.25, 20.0), (50.25, 80.0), 3.0).unwrap();
        assert_eq!(down.shows, ((49.0, 20.0), (52.0, 80.0)));
        assert_eq!((down.corner, down.extent), ((49.0, 10.0), (3.0, 80.0)));
        assert_eq!(down.line, "M1.250 0V80");
        assert_eq!(down.goes, Goes::By((0.0, 10.0)));
        // It begins as far into a dash as the way is there, a whole round earlier.
        assert_eq!(down.into, 3.0);
        // One that goes back is drawn from its other end.
        let back = scale().leg((80.0, 20.0), (50.0, 20.0), 0.0).unwrap();
        assert_eq!(back.line, "M50 1.000H0");
        assert_eq!(back.goes, Goes::By((-10.0, 0.0)));
        assert_eq!(back.into, 0.0);
    }

    #[test]
    fn a_leg_is_drawn_only_where_it_is_in_sight() {
        let long = scale().leg((10.0, -5000.0), (10.0, 5000.0), 0.0).unwrap();
        assert_eq!(long.shows, ((9.0, 0.0), (11.0, 300.0)));
        assert_eq!(long.extent, (2.0, 320.0));
        assert!(scale().leg((-20.0, 0.0), (-20.0, 90.0), 0.0).is_none());
        assert!(scale().leg((10.0, 400.0), (10.0, 900.0), 0.0).is_none());
    }

    #[test]
    fn a_corner_turns_about_the_middle_of_its_round() {
        // Down, then to the right: counterclockwise, as the display has it.
        let turn = scale()
            .turn((50.0, 40.0), (50.0, 50.0), (60.0, 50.0), 0.0)
            .unwrap();
        let Goes::Around { about, turn: by } = turn.goes else {
            panic!("{turn:?}");
        };
        assert_eq!(about, (60.0, 40.0));
        assert!(
            (by + 1.0).abs() < 1e-9,
            "a dash and its gap over the radius"
        );
        assert_eq!(turn.shows, ((49.0, 40.0), (60.0, 51.0)));
        // To the right, then down.
        let turn = scale()
            .turn((50.0, 40.0), (60.0, 40.0), (60.0, 50.0), 0.0)
            .unwrap();
        assert!(matches!(turn.goes, Goes::Around { turn, .. } if turn > 0.0));
        assert_eq!(turn.shows, ((50.0, 39.0), (61.0, 50.0)));
        // One hardly there keeps still.
        let narrow = scale().turn((50.0, 48.0), (50.0, 50.0), (52.0, 50.0), 0.0);
        assert!(narrow.is_none());
    }
}
