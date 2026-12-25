//! Paints the lines of a graph in the look the sheet has for them (`.w-line`, `.w-stub`, `.w-new`): at
//! whole pixels of the display where they are straight, with round corners, at any size of the graph.
use super::{
    Went,
    routes::{Point, Route, Tip, pieces},
    view::View,
};
use crate::kit::{Computed, Ink, stands_as};
use gpui_kit::{
    App, Bounds, ContentMask, Corners, Edges, Hsla, PaintQuad, PathBuilder, Pixels, Window, fill,
    point, px, size,
};
use std::rc::Rc;

/// How a kind of line is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Pen {
    color: Hsla,
    width: f32,
    dash: Rc<[f32]>,
}

impl Pen {
    /// What the sheet has for the innermost element `signs` write.
    fn of(signs: &[&'static str], window: &mut Window, cx: &mut App) -> Self {
        let own: Rc<Computed> = stands_as(signs, window, cx);
        let color = match own.letters.stroke {
            Ink::Plain(color) => color,
            _ => gpui_kit::transparent_black(),
        };
        Self {
            color: color.opacity(own.opacity),
            width: own.letters.stroke_width,
            dash: own.letters.dash.clone(),
        }
    }
}

/// The pens of a canvas in the look it has now.
pub struct Pens {
    plain: Pen,
    done: Pen,
    ahead: Pen,
    /// Of the line the pointer is over.
    pointed: Pen,
    /// The dashes of a line home, whichever its color.
    home: Rc<[f32]>,
    pub stub: Pen,
    pub new: Pen,
}

impl Pens {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let line = |sign: &'static str, window: &mut Window, cx: &mut App| {
            Pen::of(
                &["div.w-canvas", "div.w-world", "svg", sign, "path"],
                window,
                cx,
            )
        };
        let alone = |sign: &'static str, window: &mut Window, cx: &mut App| {
            Pen::of(&["div.w-canvas", "div.w-world", "svg", sign], window, cx)
        };
        Self {
            plain: line("g.w-line", window, cx),
            done: line("g.w-line.done", window, cx),
            ahead: line("g.w-line.ahead", window, cx),
            pointed: line("g.w-line.pointed", window, cx),
            home: line("g.w-line.home", window, cx).dash,
            stub: alone("path.w-stub", window, cx),
            new: alone("path.w-new", window, cx),
        }
    }

    pub fn of(&self, went: Went, pointed: bool, home: bool) -> Pen {
        let pen = match went {
            _ if pointed => &self.pointed,
            Went::Plain => &self.plain,
            Went::Done => &self.done,
            Went::Ahead => &self.ahead,
        };
        Pen {
            dash: if home {
                self.home.clone()
            } else {
                pen.dash.clone()
            },
            ..pen.clone()
        }
    }
}

/// Where a graph is drawn: the corner of its canvas in the window, what shows of that, and the view.
#[derive(Clone, Copy)]
pub struct Ground {
    pub origin: gpui_kit::Point<Pixels>,
    pub clip: Bounds<Pixels>,
    pub view: View,
}

/// How much finer than the display's pixels a corner is laid out.
const FINE: f32 = 8.;

impl Ground {
    /// Where the graph's point `at` is in the window.
    pub fn place(&self, at: Point) -> gpui_kit::Point<Pixels> {
        let (x, y) = self.view.screen(at);
        self.origin + point(px(x as f32), px(y as f32))
    }

    /// Where the window's point `at` is in the graph.
    pub fn graph(&self, at: gpui_kit::Point<Pixels>) -> Point {
        let at = at - self.origin;
        self.view.graph((f64::from(at.x), f64::from(at.y)))
    }

    fn device(&self, at: Point, scale: f32) -> (f32, f32) {
        let at = self.place(at);
        (at.x.as_f32() * scale, at.y.as_f32() * scale)
    }

    /// Draws a line along `points`.
    pub fn line(&self, points: &[Point], pen: &Pen, window: &mut Window) {
        if !pen.dash.is_empty() {
            return self.dashes(points, pen, window);
        }
        let scale = window.scale_factor();
        let half = (pen.width * self.view.z as f32 * scale).max(1.) / 2.;
        let (straight, bends) = pieces(points);
        for [from, to] in straight {
            let (from, to) = (self.device(from, scale), self.device(to, scale));
            self.bar(from, to, half, scale, pen.color, window);
        }
        for bend in bends {
            let bend = bend.map(|at| self.device(at, scale));
            self.bend(bend, half, scale, pen.color, window);
        }
    }

    /// A straight piece, across or down, all in the display's pixels: those it covers in part take as
    /// much of its color.
    fn bar(
        &self,
        from: (f32, f32),
        to: (f32, f32),
        half: f32,
        scale: f32,
        color: Hsla,
        window: &mut Window,
    ) {
        let down = (from.0 - to.0).abs() < (from.1 - to.1).abs();
        let (across, ends) = match down {
            true => (from.0, (from.1.min(to.1), from.1.max(to.1))),
            false => (from.1, (from.0.min(to.0), from.0.max(to.0))),
        };
        let clip = self.clip.dilate(px(2.));
        let (least, most) = match down {
            true => (clip.top(), clip.bottom()),
            false => (clip.left(), clip.right()),
        };
        let start = ends.0.round().max(least.as_f32() * scale);
        let end = ends.1.round().min(most.as_f32() * scale);
        if start >= end {
            return;
        }
        for (left, right, share) in spans(across - half, across + half) {
            let logical = |at: f32| px(at / scale);
            let bounds = match down {
                true => Bounds::from_corners(
                    point(logical(left), logical(start)),
                    point(logical(right), logical(end)),
                ),
                false => Bounds::from_corners(
                    point(logical(start), logical(left)),
                    point(logical(end), logical(right)),
                ),
            };
            if bounds.intersects(&clip) {
                window.paint_quad(fill(bounds, color.opacity(share)));
            }
        }
    }

    /// A quarter turn around a corner, all in the display's pixels.
    fn bend(
        &self,
        [from, corner, to]: [(f32, f32); 3],
        half: f32,
        scale: f32,
        color: Hsla,
        window: &mut Window,
    ) {
        // The end of the leg that goes across, and of the one that goes down.
        let (flat, steep) = match (from.1 - corner.1).abs() < (from.0 - corner.0).abs() {
            true => (from, to),
            false => (to, from),
        };
        let (side, high) = (flat.0.round(), steep.1.round());
        let (leftwards, upwards) = (flat.0 < corner.0, steep.1 < corner.1);
        let x = match leftwards {
            true => (side, corner.0 + half),
            false => (corner.0 - half, side),
        };
        let y = match upwards {
            true => (high, corner.1 + half),
            false => (corner.1 - half, high),
        };
        if x.0 >= x.1 || y.0 >= y.1 {
            return;
        }
        let logical = |device: f32| px(device / scale);
        let shows = Bounds::new(
            point(logical(x.0), logical(y.0)),
            size(logical(x.1 - x.0), logical(y.1 - y.0)),
        );
        if !self.clip.dilate(px(2.)).intersects(&shows) {
            return;
        }
        // A box is round by half its size at most: this is a quarter of one.
        let extent = shows.size.map(|side| side * 2.);
        let place = point(
            if leftwards {
                shows.left() - shows.size.width
            } else {
                shows.left()
            },
            if upwards {
                shows.top() - shows.size.height
            } else {
                shows.top()
            },
        );
        let radius = (corner.0 - flat.0).abs().min((corner.1 - steep.1).abs()) + half;
        let (none, wide) = (px(0.), logical(2. * half * FINE));
        let round = logical(radius * FINE);
        let at = |is: bool| if is { round } else { none };
        let edge = |is: bool| if is { wide } else { none };
        let fine = extent.map(|side| side * FINE);
        // What is painted is cut before it is scaled, so it is laid out within the canvas, by its corner,
        // and cut there to what of the canvas it may paint in.
        let own = window.pixel_snap_point(self.clip.origin + point(px(1.), px(1.)));
        let inside = |at: gpui_kit::Point<Pixels>| own + (at - place) * FINE;
        let shows = shows.intersect(&self.clip);
        let cut = Bounds::from_corners(inside(shows.origin), inside(shows.bottom_right()));
        let draw = |window: &mut Window| {
            window.paint_quad(PaintQuad {
                corner_radii: Corners {
                    top_left: at(!leftwards && !upwards),
                    top_right: at(leftwards && !upwards),
                    bottom_right: at(leftwards && upwards),
                    bottom_left: at(!leftwards && upwards),
                },
                border_widths: Edges {
                    top: edge(!upwards),
                    bottom: edge(upwards),
                    left: edge(!leftwards),
                    right: edge(leftwards),
                },
                border_color: color,
                ..fill(Bounds::new(own, fine), Hsla::transparent_black())
            });
        };
        window.with_content_mask(Some(ContentMask { bounds: cut }), |window| {
            // Two scales, one in the other, move what they scale anywhere.
            window.with_scale(own * 2. - place, 2., |window| {
                window.with_scale(own, 0.5 / FINE, draw);
            });
        });
    }

    fn dashes(&self, points: &[Point], pen: &Pen, window: &mut Window) {
        let z = self.view.z as f32;
        let dash: Vec<Pixels> = pen.dash.iter().map(|long| px(long * z)).collect();
        let mut path = PathBuilder::stroke(px(pen.width * z)).dash_array(&dash);
        let (straight, bends) = pieces(points);
        let mut bends = bends.into_iter();
        for (at, [from, to]) in straight.into_iter().enumerate() {
            if at == 0 {
                path.move_to(self.place(from));
            }
            path.line_to(self.place(to));
            if let Some([_, corner, ends]) = bends.next() {
                path.curve_to(self.place(ends), self.place(corner));
            }
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, pen.color);
        }
    }

    /// Draws a line with its tip.
    pub fn route(&self, route: &Route, pen: &Pen, window: &mut Window) {
        self.line(&route.points, pen, window);
        let Some((x, y)) = route.points.last().copied() else {
            return;
        };
        let points = match route.tip {
            Tip::Left => [(x + 6., y - 4.5), (x + 1., y), (x + 6., y + 4.5)],
            Tip::Down => [(x - 4.5, y - 6.), (x, y - 1.), (x + 4.5, y - 6.)],
        };
        let mut path = PathBuilder::stroke(px((pen.width * self.view.z as f32).max(1.)));
        path.move_to(self.place(points[0]));
        path.line_to(self.place(points[1]));
        path.line_to(self.place(points[2]));
        if let Ok(path) = path.build() {
            window.paint_path(path, pen.color);
        }
    }
}

/// The display's pixels from `from` to `to`, in runs that something there covers as much of: the first
/// and the last it may cover in part.
fn spans(from: f32, to: f32) -> impl Iterator<Item = (f32, f32, f32)> {
    let (first, last) = (from.ceil(), to.floor());
    let runs = match first > last {
        // All of it within one pixel.
        true => [(last, first, to - from), (0., 0., 0.), (0., 0., 0.)],
        false => [
            (first - 1., first, first - from),
            (first, last, 1.),
            (last, last + 1., to - last),
        ],
    };
    let shows = |(from, to, share): &(f32, f32, f32)| from < to && *share > 0.004;
    runs.into_iter().filter(shows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_lies_between_pixels_covers_them_in_part() {
        let runs = |from, to| spans(from, to).collect::<Vec<_>>();
        assert_eq!(runs(1., 4.), [(1., 4., 1.)]);
        assert_eq!(
            runs(1.25, 4.5),
            [(1., 2., 0.75), (2., 4., 1.), (4., 5., 0.5)]
        );
        assert_eq!(runs(1.25, 1.75), [(1., 2., 0.5)]);
        assert!(runs(2., 2.).is_empty());
    }
}
