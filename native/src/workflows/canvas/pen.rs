//! Paints a graph's parts in the window at the place and zoom the canvas looks at it from, as a
//! browser paints what a CSS transform moves and scales: text at the size it is shown at, in the
//! display's own subpixels, and shapes laid out at their own size and then scaled, so that their
//! edges lie between the display's pixels rather than jump from one to the next.
use super::{
    march::DASH,
    routes::{Part, Route},
    view::{Rect, View},
};
use agent_studio_core::workflows::model::Position;
use gpui_kit::{
    Bounds, BoxShadow, ContentMask, Corners, Edges, FontId, GlyphId, Hsla, PaintQuad, PathBuilder,
    Pixels, Point, Size, Window, fill, point, px, size,
};

/// Letters of one font and color, each by where it stands on its line, from a card's corner.
#[derive(Clone)]
pub struct Letters {
    pub font: FontId,
    pub size: Pixels,
    pub color: Hsla,
    /// How far beneath a pixel of the display their line began, before it was taken to a whole one.
    pub rest: Pixels,
    pub letters: Vec<Letter>,
}

#[derive(Clone, Copy)]
pub struct Letter {
    pub id: GlyphId,
    pub at: Point<Pixels>,
    pub emoji: bool,
}

/// How a canvas paints now.
#[derive(Clone, Copy)]
pub struct Pen {
    /// The canvas's corner in the window, at a whole pixel of the display.
    pub origin: Point<Pixels>,
    /// How far from there it lies.
    pub rest: Point<Pixels>,
    /// What of the window it may paint in.
    pub clip: Bounds<Pixels>,
    pub view: View,
}

/// How much finer than the display's pixels a bend is laid out.
const FINE: f32 = 8.0;

impl Pen {
    pub fn zoom(&self) -> f32 {
        self.view.zoom as f32
    }

    /// The canvas's part of a pixel as its cards have it: a browser keeps it in a view that only moves
    /// them, and drops it in one that scales them.
    fn rest(&self) -> Point<Pixels> {
        match self.view.zoom == 1.0 {
            true => self.rest,
            false => Point::default(),
        }
    }

    /// Where the graph's point `at` is in the window.
    pub fn place(&self, at: Position) -> Point<Pixels> {
        let at = self.view.screen(at);
        self.origin + point(px(at.x as f32), px(at.y as f32))
    }

    /// Where the window's point `at` is in the graph.
    pub fn graph(&self, at: Point<Pixels>) -> Position {
        let at = at - self.origin;
        self.view.graph(Position {
            x: f64::from(at.x),
            y: f64::from(at.y),
        })
    }

    /// Where the graph's `rect` is in the window.
    pub fn rect(&self, rect: &Rect) -> Bounds<Pixels> {
        let zoom = self.view.zoom;
        let side = |length: f64| px((length * zoom) as f32);
        let corner = self.place(Position {
            x: rect.x,
            y: rect.y,
        });
        Bounds::new(corner, size(side(rect.width), side(rect.height)))
    }

    /// What of the graph shows.
    pub fn shown(&self) -> Rect {
        let (from, to) = (
            self.graph(self.clip.origin),
            self.graph(self.clip.bottom_right()),
        );
        Rect::between(from, to)
    }

    /// Where an icon laid out at `within` a card, at its own size, lies there: at whole pixels of the
    /// display.
    pub fn icon(&self, within: Bounds<Pixels>, window: &Window) -> Bounds<Pixels> {
        window.pixel_snap_bounds(within + self.rest())
    }

    /// What lies `within` something whose corner is at `corner` in the window, there.
    pub fn within(&self, corner: Point<Pixels>, within: Bounds<Pixels>) -> Bounds<Pixels> {
        let zoom = self.zoom();
        let extent = within.size.map(|side| side * zoom);
        Bounds::new(corner + within.origin * zoom, extent)
    }

    /// Text of a card whose corner is at `corner`, in `color` where that is given.
    pub fn text(
        &self,
        corner: Point<Pixels>,
        text: &[Letters],
        color: Option<Hsla>,
        window: &mut Window,
    ) {
        let (zoom, rest) = (self.zoom(), self.rest());
        let scale = window.scale_factor();
        for letters in text {
            let down = f32::from(letters.rest + rest.y) * scale;
            let down = px((down + 0.5 + 1.0 / 128.0).floor() / scale);
            let corner = corner + point(rest.x, down);
            let (size, color) = (letters.size * zoom, color.unwrap_or(letters.color));
            for letter in &letters.letters {
                let at = corner + letter.at * zoom;
                // A letter that cannot be drawn leaves its place empty.
                let _ = if letter.emoji {
                    window.paint_emoji(at, letters.font, letter.id, size)
                } else {
                    window.paint_glyph(at, letters.font, letter.id, size, color)
                };
            }
        }
    }

    /// Runs `paint` to paint something at its own size, whose corner is at `corner` in the window and
    /// which reaches `before` and `after` of it: it gets the place of the corner to paint from.
    pub fn at_its_size(
        &self,
        corner: Point<Pixels>,
        before: Size<Pixels>,
        after: Size<Pixels>,
        window: &mut Window,
        mut paint: impl FnMut(&mut Window, Point<Pixels>),
    ) {
        let rest = self.rest();
        scaled(
            corner,
            self.zoom(),
            (before, after),
            self.clip,
            window,
            &mut |window, from| paint(window, from + rest),
        );
    }

    /// A connection's way, `width` wide in the graph.
    pub fn wire(&self, route: &Route, width: f32, color: Hsla, window: &mut Window) {
        let scale = window.scale_factor();
        let half = (width * self.zoom() * scale).max(0.5) / 2.0;
        // In the display's pixels.
        let device = |at: Position| {
            let at = self.place(at);
            (f32::from(at.x) * scale, f32::from(at.y) * scale)
        };
        let clip = self.clip.dilate(px(2.));
        let (left, top) = (
            f32::from(clip.left()) * scale,
            f32::from(clip.top()) * scale,
        );
        let (right, bottom) = (
            f32::from(clip.right()) * scale,
            f32::from(clip.bottom()) * scale,
        );
        let mut from = device(route.start);
        for part in &route.parts {
            match *part {
                Part::Line(to) => {
                    let to = device(to);
                    let down = (from.0 - to.0).abs() < (from.1 - to.1).abs();
                    let (across, ends) = match down {
                        true => (from.0, (from.1, to.1)),
                        false => (from.1, (from.0, to.0)),
                    };
                    let (least, most) = if down { (top, bottom) } else { (left, right) };
                    let start = ends.0.min(ends.1).round().max(least);
                    let end = ends.0.max(ends.1).round().min(most);
                    let shown = if down {
                        left <= across + half && across - half <= right
                    } else {
                        top <= across + half && across - half <= bottom
                    };
                    if shown && start < end {
                        bar(
                            down,
                            across - half,
                            across + half,
                            (start, end),
                            scale,
                            color,
                            window,
                        );
                    }
                    from = to;
                }
                Part::Curve(corner, to) => {
                    let (corner, to) = (device(corner), device(to));
                    self.bend(from, corner, to, half, scale, color, window);
                    from = to;
                }
                Part::Bend(_, _, to) => from = device(to),
            }
        }
    }

    /// A corner of a connection's way, as `wire` draws one.
    pub fn turn(
        &self,
        [from, corner, to]: [Position; 3],
        width: f32,
        color: Hsla,
        window: &mut Window,
    ) {
        let scale = window.scale_factor();
        let half = (width * self.zoom() * scale).max(0.5) / 2.0;
        let device = |at: Position| {
            let at = self.place(at);
            (f32::from(at.x) * scale, f32::from(at.y) * scale)
        };
        let (from, corner, to) = (device(from), device(corner), device(to));
        self.bend(from, corner, to, half, scale, color, window);
    }

    /// A quarter turn from `from` to `to` around `corner`, all in the display's pixels.
    #[allow(clippy::too_many_arguments)]
    fn bend(
        &self,
        from: (f32, f32),
        corner: (f32, f32),
        to: (f32, f32),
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
        let x = if leftwards {
            (side, corner.0 + half)
        } else {
            (corner.0 - half, side)
        };
        let y = if upwards {
            (high, corner.1 + half)
        } else {
            (corner.1 - half, high)
        };
        if x.0 >= x.1 || y.0 >= y.1 {
            return;
        }
        let radius = (corner.0 - flat.0).abs() + half;
        let logical = |device: f32| px(device / scale);
        let place = point(logical(x.0), logical(y.0));
        let extent = size(logical(x.1 - x.0), logical(y.1 - y.0));
        if !self
            .clip
            .dilate(px(2.))
            .intersects(&Bounds::new(place, extent))
        {
            return;
        }
        let wide = logical(2.0 * half * FINE);
        let (none, round) = (px(0.), logical(radius * FINE));
        let quad = |bounds: Bounds<Pixels>| PaintQuad {
            corner_radii: Corners {
                top_left: if !leftwards && !upwards { round } else { none },
                top_right: if leftwards && !upwards { round } else { none },
                bottom_right: if leftwards && upwards { round } else { none },
                bottom_left: if !leftwards && upwards { round } else { none },
            },
            border_widths: Edges {
                top: if upwards { none } else { wide },
                bottom: if upwards { wide } else { none },
                left: if leftwards { none } else { wide },
                right: if leftwards { wide } else { none },
            },
            border_color: color,
            ..fill(bounds, Hsla::transparent_black())
        };
        let fine = extent.map(|side| side * FINE);
        let reach = (Size::default(), fine);
        scaled(
            place,
            1.0 / FINE,
            reach,
            self.clip,
            window,
            &mut |window, at| {
                window.paint_quad(quad(Bounds::new(at, fine)));
            },
        );
    }

    /// A connection to what works now: dashes of 5 that move 10 on in each round, `share` of one
    /// having passed.
    pub fn marching(
        &self,
        route: &Route,
        width: f32,
        share: f32,
        color: Hsla,
        window: &mut Window,
    ) {
        let shown = self.shown().grown(2.0 * DASH);
        if !shown.meets(&route.bounds.grown(1.0)) {
            return;
        }
        let mut path = PathBuilder::stroke(px(width * self.zoom()));
        let points = route.points();
        // How far into a dash, or the gap after it, the way begins.
        let mut on = true;
        let mut left = DASH;
        let mut skip = 2.0 * DASH * (1.0 - f64::from(share).fract());
        while skip >= left {
            skip -= left;
            (on, left) = (!on, DASH);
        }
        left -= skip;
        path.move_to(self.place(points[0]));
        let mut any = false;
        for ends in points.windows(2) {
            let (mut from, to) = (ends[0], ends[1]);
            loop {
                let rest = (to.x - from.x).hypot(to.y - from.y);
                if rest <= 0.0 {
                    break;
                }
                let step = rest.min(left);
                let next = Position {
                    x: from.x + (to.x - from.x) * step / rest,
                    y: from.y + (to.y - from.y) * step / rest,
                };
                if on && (shown.contains(from) || shown.contains(next)) {
                    path.line_to(self.place(next));
                    any = true;
                } else {
                    path.move_to(self.place(next));
                }
                left -= step;
                from = next;
                if left <= 1e-9 {
                    (on, left) = (!on, DASH);
                    path.move_to(self.place(from));
                }
            }
        }
        if any && let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }

    /// The way of a connection being dragged.
    pub fn curve(&self, route: &Route, width: f32, color: Hsla, window: &mut Window) {
        let mut path = PathBuilder::stroke(px(width));
        path.move_to(self.place(route.start));
        for part in &route.parts {
            match *part {
                Part::Line(to) => path.line_to(self.place(to)),
                Part::Curve(pull, to) => path.curve_to(self.place(to), self.place(pull)),
                Part::Bend(a, b, to) => {
                    path.cubic_bezier_to(self.place(to), self.place(a), self.place(b));
                }
            }
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }
}

/// Paints the shadows of a box at `bounds` around it, and none beneath it, as a page's never are: a box
/// that is not opaque shows what it lies on.
pub fn shadows(
    bounds: Bounds<Pixels>,
    radius: Corners<Pixels>,
    shadows: &[BoxShadow],
    window: &mut Window,
) {
    let far = shadows
        .iter()
        .map(|shadow| shadow.blur_radius * 3. + shadow.spread_radius + shadow.offset.y.abs())
        .fold(px(0.), Pixels::max);
    let all = bounds.dilate(far);
    let (left, right) = (bounds.left(), bounds.right());
    let sides = [
        Bounds::from_corners(all.origin, point(all.right(), bounds.top())),
        Bounds::from_corners(point(all.left(), bounds.bottom()), all.bottom_right()),
        Bounds::from_corners(
            point(all.left(), bounds.top()),
            point(left, bounds.bottom()),
        ),
        Bounds::from_corners(
            point(right, bounds.top()),
            point(all.right(), bounds.bottom()),
        ),
    ];
    for bounds_of in sides {
        window.with_content_mask(Some(ContentMask { bounds: bounds_of }), |window| {
            window.paint_drop_shadows(bounds, radius, shadows);
        });
    }
}

/// The display's pixels from `from` to `to`, in runs that something there covers as much of: the first
/// and the last it may cover in part.
fn spans(from: f32, to: f32) -> impl Iterator<Item = (f32, f32, f32)> {
    let (first, last) = (from.ceil(), to.floor());
    let runs = if first > last {
        // All of it within one pixel.
        [(last, first, to - from), (0., 0., 0.), (0., 0., 0.)]
    } else {
        [
            (first - 1.0, first, first - from),
            (first, last, 1.0),
            (last, last + 1.0, to - last),
        ]
    };
    let shows = |(from, to, share): &(f32, f32, f32)| from < to && *share > 0.004;
    runs.into_iter().filter(shows)
}

/// Fills `bounds` wherever its edges lie between the display's pixels: those it covers in part take as
/// much of its color.
pub fn covered(bounds: Bounds<Pixels>, color: Hsla, window: &mut Window) {
    let scale = window.scale_factor();
    let device = |at: Pixels| f32::from(at) * scale;
    let (left, right) = (device(bounds.left()), device(bounds.right()));
    for (top, bottom, high) in spans(device(bounds.top()), device(bounds.bottom())) {
        for (left, right, wide) in spans(left, right) {
            let from = point(px(left / scale), px(top / scale));
            let to = point(px(right / scale), px(bottom / scale));
            let share = color.opacity(high * wide);
            window.paint_quad(fill(Bounds::from_corners(from, to), share));
        }
    }
}

/// Fills the border of a box at `bounds`, `wide` within it, as `covered` fills a box.
pub fn rim(bounds: Bounds<Pixels>, wide: Pixels, color: Hsla, window: &mut Window) {
    let inner = bounds.dilate(-wide);
    let (left, right) = (bounds.left(), bounds.right());
    let sides = [
        (bounds.origin, point(right, inner.top())),
        (point(left, inner.top()), inner.bottom_left()),
        (inner.top_right(), point(right, inner.bottom())),
        (point(left, inner.bottom()), bounds.bottom_right()),
    ];
    for (from, to) in sides {
        covered(Bounds::from_corners(from, to), color, window);
    }
}

/// The part of its color that the straight edges of a box at `bounds`, round by `radius`, leave in the
/// pixels whose middle it does not reach: the graphics draw none of a box there.
pub fn slivers(bounds: Bounds<Pixels>, radius: Pixels, color: Hsla, window: &mut Window) {
    let scale = window.scale_factor();
    let device = |at: Pixels| f32::from(at) * scale;
    let (left, top) = (device(bounds.left()), device(bounds.top()));
    let (right, bottom) = (device(bounds.right()), device(bounds.bottom()));
    let radius = device(radius);
    // A box takes in the pixels whose middle its upper and left edges go through, and not those that
    // its others do.
    let mut paint = |(left, top): (f32, f32), (right, bottom): (f32, f32), share: f32| {
        if share <= 0.004 || left >= right || top >= bottom {
            return;
        }
        let corner = |x: f32, y: f32| point(px(x / scale), px(y / scale));
        let bounds = Bounds::from_corners(corner(left, top), corner(right, bottom));
        window.paint_quad(fill(bounds, color.opacity(share)));
    };
    let across = ((left + radius).ceil(), (right - radius).floor());
    let down = ((top + radius).ceil(), (bottom - radius).floor());
    let missed = |share: f32, drawn: bool| if drawn { 0. } else { share };
    let first = |at: f32| (at.floor(), missed(at.ceil() - at, at.ceil() - at >= 0.5));
    let last = |at: f32| (at.floor(), missed(at - at.floor(), at - at.floor() > 0.5));
    for (row, share) in [first(top), last(bottom)] {
        paint((across.0, row), (across.1, row + 1.), share);
    }
    for (column, share) in [first(left), last(right)] {
        paint((column, down.0), (column + 1., down.1), share);
    }
}

/// A straight piece from `ends.0` to `ends.1`, between `from` and `to` across, all in the display's
/// pixels: those it covers in part take as much of its color.
fn bar(
    down: bool,
    from: f32,
    to: f32,
    ends: (f32, f32),
    scale: f32,
    color: Hsla,
    window: &mut Window,
) {
    for (from, to, share) in spans(from, to) {
        let (at, extent) = match down {
            true => (point(from, ends.0), size(to - from, ends.1 - ends.0)),
            false => (point(ends.0, from), size(ends.1 - ends.0, to - from)),
        };
        let bounds = Bounds::new(
            at.map(|at| px(at / scale)),
            extent.map(|side| px(side / scale)),
        );
        window.paint_quad(fill(bounds, color.opacity(share)));
    }
}

/// Runs `paint` with what it paints scaled by `scale`, whose corner then lies at `corner` in the
/// window; `reach` is how far around that corner it paints, before it is scaled.
///
/// What is painted is clipped before it is scaled as well, to what the window lets the canvas paint
/// in, so it is laid out from that area's own corner, and one taller than the area in parts.
fn scaled(
    corner: Point<Pixels>,
    scale: f32,
    (before, after): (Size<Pixels>, Size<Pixels>),
    clip: Bounds<Pixels>,
    window: &mut Window,
    paint: &mut dyn FnMut(&mut Window, Point<Pixels>),
) {
    let room = window.content_mask().bounds;
    let whole = before.height + after.height;
    let part = (room.size.height - px(2.)).max(px(1.));
    let mut done = px(0.);
    while done < whole {
        // Each part ends where a pixel of the display does.
        let ratio = window.scale_factor() * scale;
        let end = if whole - done > part {
            let at = f32::from(corner.y) * window.scale_factor()
                + f32::from(done + part - before.height) * ratio;
            let whole = done + part - px((at - at.floor()) / ratio);
            whole.max(done + px(1.))
        } else {
            whole
        };
        let left = room.origin.x + px(1.) + before.width;
        let top = room.origin.y + px(1.) + before.height - done;
        let from = window.pixel_snap_point(point(left, top));
        // The part of the canvas this one may paint in, laid out with it.
        let inside = |at: Point<Pixels>| from + (at - corner) * (1.0 / scale);
        let clip = Bounds::from_corners(inside(clip.origin), inside(clip.bottom_right()));
        let slice = Bounds::from_corners(
            point(clip.left(), from.y - before.height + done),
            point(clip.right(), from.y - before.height + end),
        );
        let mask = ContentMask {
            bounds: if whole > part {
                clip.intersect(&slice)
            } else {
                clip
            },
        };
        window.with_content_mask(Some(mask), |window| {
            // Two scales, one in the other, move what they scale anywhere.
            window.with_scale(from * 2.0 - corner, 2.0, |window| {
                window.with_scale(from, scale / 2.0, |window| paint(window, from));
            });
        });
        done = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_lies_between_pixels_covers_them_in_part() {
        let runs = |from, to| spans(from, to).collect::<Vec<_>>();
        assert_eq!(runs(1.0, 4.0), [(1.0, 4.0, 1.0)]);
        assert_eq!(
            runs(1.25, 4.5),
            [(1.0, 2.0, 0.75), (2.0, 4.0, 1.0), (4.0, 5.0, 0.5)]
        );
        assert_eq!(runs(1.75, 2.5), [(1.0, 2.0, 0.25), (2.0, 3.0, 0.5)]);
        assert_eq!(runs(1.25, 1.75), [(1.0, 2.0, 0.5)]);
        assert!(runs(2.0, 2.0).is_empty());
    }

    #[test]
    fn a_pen_places_the_graph_in_the_window() {
        let pen = Pen {
            origin: point(px(100.), px(50.)),
            rest: point(px(0.), px(-0.25)),
            clip: Bounds::new(point(px(100.), px(50.)), size(px(400.), px(300.))),
            view: View {
                x: 20.0,
                y: -10.0,
                zoom: 0.5,
            },
        };
        let at = Position { x: 40.0, y: 60.0 };
        let shown = pen.place(at);
        assert_eq!(shown, point(px(140.), px(70.)));
        assert_eq!(pen.graph(shown), at);
        let inner = Bounds::new(point(px(10.), px(20.)), size(px(8.), px(6.)));
        let within = pen.within(shown, inner);
        assert_eq!(
            within,
            Bounds::new(point(px(145.), px(80.)), size(px(4.), px(3.)))
        );
        // Cards have the canvas's part of a pixel at their own size alone.
        assert_eq!(pen.rest(), Point::default());
        let view = View {
            zoom: 1.0,
            ..pen.view
        };
        assert_eq!(Pen { view, ..pen }.rest(), pen.rest);
    }
}
