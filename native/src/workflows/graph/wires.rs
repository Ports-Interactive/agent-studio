//! Paints the lines of a graph in the look the sheet has for them (`.w-line`, `.w-stub`, `.w-new`): at
//! whole pixels of the display where they are straight, with round corners, at any size of the graph.
use super::{
    Went,
    routes::{Point, Route, Tip, pieces},
    view::View,
};
use crate::{
    kit::{Computed, Ink, stands_as},
    look::HasLook,
};
use gpui_kit::{
    App, Bounds, ContentMask, Corners, DevicePixels, Edges, Hsla, PaintQuad, PathBuilder, Pixels,
    Size, TransformationMatrix, Window, fill, point, px, size,
};
use std::rc::Rc;

/// How a kind of line is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Pen {
    color: Hsla,
    width: f32,
    dash: Rc<[f32]>,
}

/// The color the sheet draws the innermost element `signs` write with.
pub fn ink(signs: &[&'static str], window: &mut Window, cx: &mut App) -> Hsla {
    stroke(&stands_as(signs, window, cx))
}

fn stroke(own: &Computed) -> Hsla {
    match own.letters.stroke {
        Ink::Plain(color) => color,
        _ => gpui_kit::transparent_black(),
    }
}

impl Pen {
    /// What the sheet has for the innermost element `signs` write.
    fn of(signs: &[&'static str], window: &mut Window, cx: &mut App) -> Self {
        let own: Rc<Computed> = stands_as(signs, window, cx);
        let color = stroke(&own);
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
        // Many lines may go the same way, which would add up if one saw through them.
        let ground = cx.look().bg;
        let whole = |pen: Pen| Pen {
            color: ground.blend(pen.color),
            ..pen
        };
        let line = |sign: &'static str, window: &mut Window, cx: &mut App| {
            let signs = ["div.w-canvas", "div.w-world", "svg", sign, "path"];
            whole(Pen::of(&signs, window, cx))
        };
        let alone = |sign: &'static str, window: &mut Window, cx: &mut App| {
            let signs = ["div.w-canvas", "div.w-world", "svg", sign];
            whole(Pen::of(&signs, window, cx))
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

    /// Whether something of what lies along `points` may be in sight.
    fn shows(&self, points: &[Point]) -> bool {
        const AROUND: f32 = 12.;
        let mut placed = points.iter().map(|at| self.place(*at));
        let Some(first) = placed.next() else {
            return false;
        };
        let (from, to) = placed.fold((first, first), |(from, to), at| {
            (from.min(&at), to.max(&at))
        });
        let all = Bounds::from_corners(from, to).dilate(px(AROUND));
        self.clip.intersects(&all)
    }

    /// Draws a line along `points`.
    pub fn line(&self, points: &[Point], pen: &Pen, window: &mut Window) {
        if !self.shows(points) {
            return;
        }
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
        // It is laid out by whole pixels, and what clips it lies where it shows.
        let own = window.pixel_snap_point(place);
        let shows = shows.intersect(&self.clip);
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
        window.with_content_mask(Some(ContentMask { bounds: shows }), |window| {
            window.with_scale_between(own, place, 1. / FINE, draw);
        });
    }

    /// Dashes along `points`: those in sight alone, of a line that may be many windows long.
    fn dashes(&self, points: &[Point], pen: &Pen, window: &mut Window) {
        let straight = points.windows(2).all(|ends| {
            (ends[0].0 - ends[1].0)
                .abs()
                .min((ends[0].1 - ends[1].1).abs())
                < 1e-6
        });
        let [on, off] = [0, 1].map(|at| pen.dash.get(at).or(pen.dash.first()).copied());
        let (Some(on), Some(off), true) = (on, off, straight) else {
            return self.dashes_across(points, pen, window);
        };
        let scale = window.scale_factor();
        let z = self.view.z as f32 * scale;
        let half = (pen.width * z).max(1.) / 2.;
        let (on, every) = (on * z, (on + off) * z);
        // So near to one another they are a fainter line.
        const LEAST: f32 = 4.;
        let (on, every, color) = match every < LEAST {
            true => (f32::MAX, f32::MAX, pen.color.opacity(on / every)),
            false => (on, every, pen.color),
        };
        let clip = self.clip.dilate(px(2.));
        let clip = [
            clip.left().as_f32() * scale,
            clip.top().as_f32() * scale,
            clip.right().as_f32() * scale,
            clip.bottom().as_f32() * scale,
        ];
        let (straight, bends) = pieces(points);
        let mut bends = bends.into_iter();
        // How far it has come before each piece, by which its dashes go on around the corners.
        let mut come = 0.;
        for [from, to] in straight {
            let (from, to) = (self.device(from, scale), self.device(to, scale));
            let long = (to.0 - from.0).hypot(to.1 - from.1);
            if long > 0. {
                let way = ((to.0 - from.0) / long, (to.1 - from.1) / long);
                let seen = |least: f32, most: f32, from: f32, way: f32| match way == 0. {
                    true if from < least || from > most => (0., 0.),
                    true => (0., long),
                    false => {
                        let (a, b) = ((least - from) / way, (most - from) / way);
                        (a.min(b).max(0.), a.max(b).min(long))
                    }
                };
                let across = seen(clip[0], clip[2], from.0, way.0);
                let down = seen(clip[1], clip[3], from.1, way.1);
                let (first, last) = (across.0.max(down.0), across.1.min(down.1));
                let at = |along: f32| (from.0 + way.0 * along, from.1 + way.1 * along);
                let mut dash = ((come + first) / every).floor() * every - come;
                while dash < last {
                    let (begins, ends) = (dash.max(first), (dash + on).min(last));
                    if begins < ends {
                        self.bar(at(begins), at(ends), half, scale, color, window);
                    }
                    dash += every;
                }
                come += long;
            }
            if let Some(bend) = bends.next() {
                let bend = bend.map(|at| self.device(at, scale));
                self.bend(bend, half, scale, color, window);
                come += (bend[0].0 - bend[1].0).hypot(bend[0].1 - bend[1].1) * 1.57;
            }
        }
    }

    /// Dashes of a line that goes anywhere, as one that is pulled does.
    fn dashes_across(&self, points: &[Point], pen: &Pen, window: &mut Window) {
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
        if let Some(at) = route.points.last() {
            self.tip(*at, route.tip, pen, window);
        }
    }

    /// Two strokes to a point, which is one of a few pictures: each is made once for a size and a place
    /// within a pixel.
    fn tip(&self, at: Point, tip: Tip, pen: &Pen, window: &mut Window) {
        let points = match tip {
            Tip::Left => [(6., -4.5), (1., 0.), (6., 4.5)],
            Tip::Right => [(-6., -4.5), (-1., 0.), (-6., 4.5)],
            Tip::Down => [(-4.5, -6.), (0., -1.), (4.5, -6.)],
            Tip::None => return,
        };
        if !self.shows(&[at]) {
            return;
        }
        let scale = window.scale_factor();
        let part = |of: f32, parts: f32| (of * parts).round() / parts;
        let z = part(self.view.z as f32 * scale, 16.);
        let half = (pen.width * z).max(scale) / 2.;
        let (x, y) = self.device(at, scale);
        let reach = (6. * z + half).ceil() + 1.;
        let (left, top) = ((x - reach).floor(), (y - reach).floor());
        let (x, y) = (part(x - left, 4.), part(y - top, 4.));
        let side = 2. * reach + 1.;
        let logical = |device: f32| px(device / scale);
        let bounds = Bounds::new(
            point(logical(left), logical(top)),
            size(logical(side), logical(side)),
        );
        let points = points.map(|(dx, dy): (f32, f32)| (x + dx * z, y + dy * z));
        let key = format!("tip {tip:?} {z} {half} {x} {y}");
        let still = TransformationMatrix::unit();
        let mut draw = |mask: Size<DevicePixels>, _: Size<f32>| {
            let [wide, high] = [mask.width, mask.height].map(|side| i32::from(side) as usize);
            let fine = wide as f32 / side;
            let covers = |at: usize| {
                let own = [at % wide, at / wide].map(|at| (at as f32 + 0.5) / fine);
                let near = points.windows(2).map(|ends| away(own, ends[0], ends[1]));
                let near = near.fold(f32::MAX, f32::min);
                (((half - near) * fine + 0.5).clamp(0., 1.) * 255.) as u8
            };
            (0..wide * high).map(covers).collect()
        };
        let _ = window.paint_mask(bounds, key.into(), still, None, pen.color, &mut draw);
    }
}

/// How far `at` is from the line between `from` and `to`.
fn away([x, y]: [f32; 2], from: (f32, f32), to: (f32, f32)) -> f32 {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let along = ((x - from.0) * dx + (y - from.1) * dy) / (dx * dx + dy * dy).max(f32::EPSILON);
    let along = along.clamp(0., 1.);
    (x - from.0 - dx * along).hypot(y - from.1 - dy * along)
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
    use gpui_kit::{
        Context, IntoElement, Render, ScaledPixels, Styled as _, TestAppContext, canvas,
    };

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

    const POINTS: [Point; 4] = [(20., 20.), (120., 20.), (120., 90.), (40., 90.)];

    /// A canvas with one line, at this size.
    struct Drawn(f64);

    impl Render for Drawn {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let z = self.0;
            let draws = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
                let view = View { x: 7., y: 5., z };
                let ground = Ground {
                    origin: bounds.origin,
                    clip: bounds,
                    view,
                };
                let pen = Pen {
                    color: gpui_kit::red(),
                    width: 1.5,
                    dash: Rc::new([]),
                };
                ground.line(&POINTS, &pen, window);
            };
            canvas(|_, _, _| {}, draws).size_full()
        }
    }

    /// Each corner is painted, at every size: a clip that lies elsewhere than what it is for takes all of it away without a
    /// word.
    #[gpui_kit::test]
    fn a_line_goes_around_its_corners(cx: &mut TestAppContext) {
        for z in [0.4, 0.74, 1., 1.6] {
            let (_, cx) = cx.add_window_view(|_, _| Drawn(z));
            cx.run_until_parked();
            let (quads, scale) = cx.update(|window, _| {
                let quads = window.painted_quads().into_iter();
                let shown = quads.map(|quad| quad.bounds.intersect(&quad.content_mask.bounds));
                (shown.collect::<Vec<_>>(), window.scale_factor())
            });
            let at = |(x, y): Point| {
                let place = |own: f64, off: f64| ScaledPixels::from((own * z + off) as f32 * scale);
                (place(x, 7.), place(y, 5.))
            };
            let (_, bends) = pieces(&POINTS);
            assert_eq!(bends.len(), 2);
            for bend in bends {
                // Halfway around, which no straight piece comes near.
                let [from, corner, to] = bend;
                let half = |from: f64, corner: f64, to: f64| {
                    let center = from + to - corner;
                    center + (corner - center) * std::f64::consts::FRAC_1_SQRT_2
                };
                let half = (half(from.0, corner.0, to.0), half(from.1, corner.1, to.1));
                let (x, y) = at(half);
                let is_there = |quad: &Bounds<ScaledPixels>| {
                    let own = quad.dilate(ScaledPixels::from(0.5));
                    own.contains(&point(x, y))
                };
                assert!(quads.iter().any(is_there), "at {z}: {bend:?} of {quads:?}");
            }
        }
    }
}
