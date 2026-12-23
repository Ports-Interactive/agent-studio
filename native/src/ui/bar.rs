//! A bar with round ends and what fills it. A browser cuts what such a box holds by the box's own round
//! corners (`overflow: hidden`), where a mask here is a plain box and a quad is only as round as it is
//! wide: a fill narrower than the bar's ends stood out of them, nearly square.
use gpui_kit::{
    Bounds, ContentMask, Corners, Hsla, IntoElement, Pixels, Size, Styled, Window, canvas, fill,
    point, px, size,
};
use std::{cell::Cell, ops::Range, rc::Rc};

/// `--radius-full`: as round as a box can be.
pub const FULL: Pixels = px(999.);

/// `bounds` with its edges on the display's pixels, each by itself, as a browser paints a box.
pub fn snapped(bounds: Bounds<Pixels>, window: &Window) -> Bounds<Pixels> {
    let [from, to] = [bounds.origin, bounds.bottom_right()]
        .map(|corner| corner.map(|edge| window.pixel_snap(edge)));
    Bounds::from_corners(from, to)
}

/// `corners` as CSS fits them to a box of `size`: where two along a side are longer than it, all of
/// them shrink alike.
fn fitted(corners: Corners<Pixels>, size: Size<Pixels>) -> Corners<Pixels> {
    let sides = [
        (corners.top_left + corners.top_right, size.width),
        (corners.bottom_left + corners.bottom_right, size.width),
        (corners.top_left + corners.bottom_left, size.height),
        (corners.top_right + corners.bottom_right, size.height),
    ];
    let shares = sides
        .iter()
        .filter(|(both, _)| *both > px(0.))
        .map(|(both, side)| (*side / *both).max(0.));
    let share = shares.fold(1_f32, f32::min);
    corners.map(|corner| *corner * share)
}

/// A box with round corners among the display's pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Round {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
    corners: Corners<f64>,
}

impl Round {
    pub fn new(bounds: Bounds<Pixels>, corners: Corners<Pixels>, window: &Window) -> Self {
        let scale = f64::from(window.scale_factor());
        let bounds = snapped(bounds, window);
        let pixel = |edge: Pixels| (f64::from(edge.as_f32()) * scale).round();
        Self {
            left: pixel(bounds.left()),
            top: pixel(bounds.top()),
            right: pixel(bounds.right()),
            bottom: pixel(bounds.bottom()),
            corners: fitted(corners, bounds.size).map(|corner| f64::from(corner.as_f32()) * scale),
        }
    }

    /// The columns and rows of the display's pixels it lies in.
    pub fn pixels(&self) -> [Range<i32>; 2] {
        [
            self.left as i32..self.right as i32,
            self.top as i32..self.bottom as i32,
        ]
    }

    /// How much it covers of the display's pixel in column `x` and row `y`.
    pub fn covers(&self, x: i32, y: i32) -> f64 {
        let (x, y) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
        let [left, right] = [x - self.left, self.right - x];
        let [top, bottom] = [y - self.top, self.bottom - y];
        if [left, right, top, bottom].iter().any(|within| *within < 0.) {
            return 0.;
        }
        let corner = |radius: f64, aside: f64, beyond: f64| {
            let (aside, beyond) = (radius - aside, radius - beyond);
            if aside <= 0. || beyond <= 0. {
                return 1.;
            }
            (radius - aside.hypot(beyond) + 0.5).clamp(0., 1.)
        };
        corner(self.corners.top_left, left, top)
            * corner(self.corners.top_right, right, top)
            * corner(self.corners.bottom_left, left, bottom)
            * corner(self.corners.bottom_right, right, bottom)
    }

    /// Whether a quad draws it, whose corners reach no further than its middle.
    fn is_a_quad(&self) -> bool {
        let half = (self.right - self.left).min(self.bottom - self.top) / 2. + 0.01;
        let Corners {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        } = self.corners;
        let corners = [top_left, top_right, bottom_right, bottom_left];
        corners.iter().all(|corner| *corner <= half)
    }

    /// Whether `part`, which lies among its edges, does among its corners as well.
    fn holds(&self, part: &Self) -> bool {
        let within = |aside: f64, beyond: f64, own: f64, corner: f64| {
            aside + own >= corner || beyond + own >= corner
        };
        let (left, right) = (part.left - self.left, self.right - part.right);
        let (top, bottom) = (part.top - self.top, self.bottom - part.bottom);
        let (own, bar) = (part.corners, self.corners);
        within(left, top, own.top_left, bar.top_left)
            && within(right, top, own.top_right, bar.top_right)
            && within(left, bottom, own.bottom_left, bar.bottom_left)
            && within(right, bottom, own.bottom_right, bar.bottom_right)
    }
}

/// The display's pixels between `from` and `to`, with how much of each lies there: all of it but for the
/// first and the last.
fn stretches(from: f64, to: f64) -> impl Iterator<Item = (Range<f64>, f64)> {
    let (whole, ends) = (from.ceil(), to.floor());
    let parts = if whole > ends {
        // Both in one pixel.
        [(ends..whole, to - from), (0.0..0., 0.), (0.0..0., 0.)]
    } else {
        [
            (from.floor()..whole, whole - from),
            (whole..ends, 1.),
            (ends..to.ceil(), to - ends),
        ]
    };
    // Less of one than shows is what comes of rounding.
    let shows = |(pixels, share): &(Range<f64>, f64)| pixels.end > pixels.start && *share > 0.004;
    parts.into_iter().filter(shows)
}

/// Fills in `color` what of the display's pixels all of `shapes` cover, those in `runs` of each row.
pub fn fill_pixels(
    shapes: &[Round],
    runs: impl Fn(i32) -> Vec<Range<i32>>,
    rows: Range<i32>,
    color: Hsla,
    window: &mut Window,
) {
    let scale = window.scale_factor();
    let mut paint = |columns: Range<i32>, row: i32, share: f64| {
        let from = point(px(columns.start as f32 / scale), px(row as f32 / scale));
        let area = size(px(columns.len() as f32 / scale), px(1. / scale));
        let color = color.opacity(share as f32);
        window.paint_quad(fill(Bounds::new(from, area), color));
    };
    for row in rows {
        for run in runs(row) {
            // Pixels covered alike are painted at once: all but those the round ends cut.
            let mut from = run.start;
            let mut share = 0.;
            for x in run.clone() {
                let covered: f64 = shapes.iter().map(|shape| shape.covers(x, row)).product();
                if covered != share {
                    if share > 0. {
                        paint(from..x, row, share);
                    }
                    (from, share) = (x, covered);
                }
            }
            if share > 0. {
                paint(from..run.end, row, share);
            }
        }
    }
}

/// A bar as it is drawn, which cuts what fills it.
#[derive(Clone, Copy, Debug)]
pub struct Bar {
    bounds: Bounds<Pixels>,
    corners: Corners<Pixels>,
}

impl Bar {
    /// Draws an empty bar in `color`, as round at its corners as `corners` says.
    pub fn draw(
        bounds: Bounds<Pixels>,
        corners: impl Into<Corners<Pixels>>,
        color: Hsla,
        window: &mut Window,
    ) -> Self {
        let bar = Self::over(bounds, corners, window);
        window.paint_quad(fill(bar.bounds, color).corner_radii(bar.corners));
        bar
    }

    /// The bar that is drawn already where `bounds` is.
    pub fn over(
        bounds: Bounds<Pixels>,
        corners: impl Into<Corners<Pixels>>,
        window: &Window,
    ) -> Self {
        let bounds = snapped(bounds, window);
        Self {
            bounds,
            corners: fitted(corners.into(), bounds.size),
        }
    }

    /// Its shape among the display's pixels.
    pub fn shape(&self, window: &Window) -> Round {
        Round::new(self.bounds, self.corners, window)
    }

    /// So much of it from its start, where all of it is one.
    pub fn from_start(&self, share: f32) -> Bounds<Pixels> {
        let mut part = self.bounds;
        part.size.width *= share;
        part
    }

    /// So much of it up from its foot.
    pub fn from_foot(&self, share: f32) -> Bounds<Pixels> {
        let mut part = self.bounds;
        part.size.height *= share;
        part.origin.y = self.bounds.bottom() - part.size.height;
        part
    }

    /// Fills `part` of it in `color`, which ends as the bar does or straight. The display's pixels it
    /// covers in part take as much of the color, as of what a page scales (`transform: scaleX`).
    pub fn fill(&self, part: Bounds<Pixels>, color: Hsla, window: &mut Window) {
        let scale = window.scale_factor();
        let pixel = |edge: Pixels| f64::from(edge.as_f32()) * f64::from(scale);
        let shape = self.shape(window);
        let edge = |pixel: f64| px(pixel as f32 / scale);
        for (rows, high) in stretches(pixel(part.top()), pixel(part.bottom())) {
            for (columns, wide) in stretches(pixel(part.left()), pixel(part.right())) {
                let bounds = Bounds::from_corners(
                    point(edge(columns.start), edge(rows.start)),
                    point(edge(columns.end), edge(rows.end)),
                );
                let color = color.opacity((high * wide) as f32);
                if shape.holds(&Round::new(bounds, Corners::default(), window)) {
                    window.paint_quad(fill(bounds, color));
                    continue;
                }
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    window.paint_quad(fill(self.bounds, color).corner_radii(self.corners));
                });
            }
        }
    }

    /// Fills `part` of it in `color`, which has corners of its own besides.
    pub fn fill_round(
        &self,
        part: Bounds<Pixels>,
        corners: impl Into<Corners<Pixels>>,
        color: Hsla,
        window: &mut Window,
    ) {
        let part = snapped(part, window);
        let corners = fitted(corners.into(), part.size);
        let shapes = [Round::new(part, corners, window), self.shape(window)];
        if shapes[1].holds(&shapes[0]) && shapes[0].is_a_quad() {
            window.paint_quad(fill(part, color).corner_radii(corners));
            return;
        }
        let [columns, rows] = shapes[0].pixels();
        fill_pixels(&shapes, |_| vec![columns.clone()], rows, color, window);
    }
}

/// A bar whose parts are laid out in it as elements of their own, for what each says (`TimeMakeup.svelte`):
/// it draws them cut by its round ends all the same.
#[derive(Clone, Default)]
pub struct Parted(Rc<Cell<Bounds<Pixels>>>);

impl Parted {
    /// The bar itself in `color`, over all of what holds it and its parts.
    pub fn bar(&self, color: Hsla) -> impl IntoElement + use<> {
        let placed = self.0.clone();
        canvas(
            move |bounds, _, _| placed.set(bounds),
            move |bounds, _, window, _| {
                Bar::draw(bounds, FULL, color, window);
            },
        )
        .absolute()
        .inset_0()
    }

    /// One of its parts in `color`, over all of what holds that. Its own corners are all but none,
    /// unless it is the `first` or the `last`, which end as the bar does.
    pub fn part(&self, first: bool, last: bool, color: Hsla) -> impl IntoElement + use<> {
        let placed = self.0.clone();
        let [start, end] = [first, last].map(|ends| if ends { FULL } else { px(2.) });
        let corners = Corners {
            top_left: start,
            bottom_left: start,
            top_right: end,
            bottom_right: end,
        };
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let bar = Bar::over(placed.get(), FULL, window);
                bar.fill_round(bounds, corners, color, window);
            },
        )
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(bounds: [f64; 4], corners: [f64; 4]) -> Round {
        let [left, top, right, bottom] = bounds;
        let [top_left, top_right, bottom_right, bottom_left] = corners;
        Round {
            left,
            top,
            right,
            bottom,
            corners: Corners {
                top_left,
                top_right,
                bottom_right,
                bottom_left,
            },
        }
    }

    #[test]
    fn corners_that_do_not_fit_shrink_alike() {
        let corners = |[top_left, top_right, bottom_right, bottom_left]: [f32; 4]| Corners {
            top_left: px(top_left),
            top_right: px(top_right),
            bottom_right: px(bottom_right),
            bottom_left: px(bottom_left),
        };
        let fit = |own: [f32; 4], wide: f32, high: f32| {
            let fitted = fitted(corners(own), size(px(wide), px(high)));
            [
                fitted.top_left,
                fitted.top_right,
                fitted.bottom_right,
                fitted.bottom_left,
            ]
            .map(|corner| (corner.as_f32() * 100.).round() / 100.)
        };
        assert_eq!(fit([999.; 4], 40., 4.), [2.; 4]);
        assert_eq!(fit([999.; 4], 2., 4.), [1.; 4]);
        assert_eq!(fit([2.; 4], 40., 4.), [2.; 4], "they fit");
        // Beside one as round as can be, a small one is none.
        assert_eq!(fit([999., 2., 2., 999.], 40., 6.), [3., 0.01, 0.01, 3.]);
        assert_eq!(fit([0., 4., 4., 0.], 2., 8.), [0., 2., 2., 0.]);
    }

    #[test]
    fn a_pixel_covered_in_part_takes_as_much_of_the_color() {
        let of = |from: f64, to: f64| {
            let parts = stretches(from, to);
            parts
                .map(|(pixels, share)| (pixels.start, pixels.end, (share * 100.).round() / 100.))
                .collect::<Vec<_>>()
        };
        assert_eq!(of(10., 14.), [(10., 14., 1.)]);
        assert_eq!(of(10., 14.25), [(10., 14., 1.), (14., 15., 0.25)]);
        assert_eq!(of(9.75, 12.), [(9., 10., 0.25), (10., 12., 1.)]);
        assert_eq!(of(10., 10.1), [(10., 11., 0.1)], "less than one");
        assert_eq!(of(10.25, 10.5), [(10., 11., 0.25)], "within one");
        assert_eq!(of(10., 10.), [], "nothing");
        assert_eq!(of(10., 14.0001), [(10., 14., 1.)], "a hair more");
    }

    /// A fill of 4 pixels in a bar 6 high begins as round as the bar, and ends straight.
    #[test]
    fn a_narrow_fill_is_as_round_as_its_bar() {
        let bar = round([10., 0., 110., 6.], [3.; 4]);
        let flat = round([10., 0., 14., 6.], [0.; 4]);
        let long = round([10., 0., 60., 6.], [0.; 4]);
        let shown = |part: &Round, x: i32, y: i32| part.covers(x, y) * bar.covers(x, y);
        for y in 0..6 {
            for x in 10..14 {
                assert_eq!(shown(&flat, x, y), shown(&long, x, y), "{x}, {y}");
            }
            assert_eq!(shown(&flat, 13, y), 1.);
            assert_eq!(shown(&flat, 14, y), 0.);
        }
        assert!(shown(&flat, 10, 0) < 0.1);
        assert!(shown(&flat, 10, 2) > 0.9);
        // With ends of its own it does not fit in the bar's, unless it is as wide as they are.
        assert!(!bar.holds(&round([10., 0., 13., 6.], [1.5; 4])));
        assert!(bar.holds(&round([10., 0., 60., 6.], [3.; 4])));
        assert!(bar.holds(&round([12., 0., 15., 6.], [1.5; 4])));
        assert!(!bar.holds(&round([100., 0., 109., 6.], [0.; 4])));
        // As the first part of several is, round at its start alone: further than to its middle.
        assert!(!round([10., 0., 15., 9.], [4.5, 0., 0., 4.5]).is_a_quad());
        assert!(round([10., 0., 19., 9.], [4.5, 0., 0., 4.5]).is_a_quad());
        // One that stands is cut at its foot alone, by what lies there.
        let stands = round([0., 0., 6., 24.], [3.; 4]);
        assert!(!stands.holds(&round([0., 22., 6., 24.], [0.; 4])));
        assert!(stands.holds(&round([0., 4., 6., 20.], [0.; 4])));
    }
}
