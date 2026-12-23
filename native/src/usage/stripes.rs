//! CSS's `repeating-linear-gradient` of one color and nothing, as a browser draws it: its edges are
//! hard, so each of the display's pixels is of a stripe or not, by where its middle lies. It fills a
//! bar's limit while that is not measured, and the open chat's part of one.
use gpui_kit::{Bounds, Hsla, Pixels, Window, fill, point, px, size};
use std::ops::Range;

/// A pattern of lines, in lengths of the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stripes {
    /// Which way the gradient runs, in degrees, as CSS has them: 0 up, and on to the right.
    pub angle: f64,
    /// How much of each `period` the color takes, from its start.
    pub on: f64,
    pub period: f64,
}

/// How round the ends of what the pattern fills are, in the display's pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ends {
    pub start: f64,
    pub end: f64,
}

impl Stripes {
    /// The runs of pixels its lines cover in row `row` of a box `wide` by `high` of the display's
    /// pixels, `scale` of them to one of the page's.
    fn runs(&self, row: usize, wide: usize, high: usize, scale: f64) -> Vec<Range<usize>> {
        let (sin, cos) = self.angle.to_radians().sin_cos();
        let (width, height) = (wide as f64, high as f64);
        // Down a page, up is less.
        let (across, down) = (sin, -cos);
        let length = (width * sin).abs() + (height * cos).abs();
        let y = row as f64 + 0.5 - height / 2.;
        let is_on = |x: usize| {
            let x = x as f64 + 0.5 - width / 2.;
            let along = (x * across + y * down + length / 2.) / scale;
            along.rem_euclid(self.period) < self.on
        };
        let mut runs: Vec<Range<usize>> = Vec::new();
        for x in (0..wide).filter(|x| is_on(*x)) {
            match runs.last_mut() {
                Some(run) if run.end == x => run.end = x + 1,
                _ => runs.push(x..x + 1),
            }
        }
        runs
    }

    /// Fills `bounds` with it in `color`, within `ends`.
    pub fn paint(&self, bounds: Bounds<Pixels>, ends: Ends, color: Hsla, window: &mut Window) {
        let scale = window.scale_factor();
        let bounds = snapped(bounds, window);
        let pixels = |length: Pixels| (f32::from(length) * scale).round().max(0.) as usize;
        let (wide, high) = (pixels(bounds.size.width), pixels(bounds.size.height));
        let mut paint = |run: Range<usize>, row: usize, share: f64| {
            let from = point(px(run.start as f32 / scale), px(row as f32 / scale));
            let area = size(px(run.len() as f32 / scale), px(1. / scale));
            let part = Bounds::new(bounds.origin + from, area);
            window.paint_quad(fill(part, color.opacity(share as f32)));
        };
        for row in 0..high {
            for run in self.runs(row, wide, high, f64::from(scale)) {
                let whole = |x: usize| covered(x, row, wide, high, ends) >= 1.;
                let mut from = run.start;
                // What the round ends cut is painted pixel by pixel, the rest at once.
                for x in run.clone() {
                    if whole(x) {
                        continue;
                    }
                    if from < x {
                        paint(from..x, row, 1.);
                    }
                    from = x + 1;
                    let share = covered(x, row, wide, high, ends);
                    if share > 0. {
                        paint(x..x + 1, row, share);
                    }
                }
                if from < run.end {
                    paint(from..run.end, row, 1.);
                }
            }
        }
    }
}

/// `bounds` with its edges on the display's pixels, each by itself, as a browser paints a box.
pub fn snapped(bounds: Bounds<Pixels>, window: &Window) -> Bounds<Pixels> {
    let [from, to] = [bounds.origin, bounds.bottom_right()]
        .map(|corner| corner.map(|edge| window.pixel_snap(edge)));
    Bounds::from_corners(from, to)
}

/// How much of a pixel lies within a box of round `ends`.
fn covered(x: usize, row: usize, wide: usize, high: usize, ends: Ends) -> f64 {
    let (x, y) = (x as f64 + 0.5, row as f64 + 0.5);
    let (width, height) = (wide as f64, high as f64);
    let corner = |radius: f64, from_edge: f64| {
        let radius = radius.min(height / 2.).min(width / 2.);
        let aside = radius - from_edge;
        let beyond = radius - y.min(height - y);
        if aside <= 0. || beyond <= 0. {
            return 1.;
        }
        (radius - aside.hypot(beyond) + 0.5).clamp(0., 1.)
    };
    corner(ends.start, x).min(corner(ends.end, width - x))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upright_lines_begin_where_the_gradient_does() {
        let upright = Stripes {
            angle: 90.,
            on: 4.,
            period: 8.,
        };
        assert_eq!(upright.runs(0, 20, 4, 1.), [0..4, 8..12, 16..20]);
        assert_eq!(upright.runs(3, 20, 4, 1.), [0..4, 8..12, 16..20]);
        // Twice as fine a display draws them twice as sharp.
        assert_eq!(upright.runs(0, 40, 8, 2.), [0..8, 16..24, 32..40]);
    }

    #[test]
    fn slanted_lines_move_with_each_row() {
        let slash = Stripes {
            angle: -45.,
            on: 1.5,
            period: 3.5,
        };
        let row = |row| slash.runs(row, 30, 6, 1.5);
        // Each row lies further along, by a pixel.
        let moved: Vec<Range<usize>> = row(1)
            .iter()
            .map(|run| run.start + 1..run.end + 1)
            .collect();
        assert_eq!(row(0)[1..3], moved[1..3]);
        let lit: usize = (0..6).flat_map(row).map(|run| run.len()).sum();
        let share = lit as f64 / (30. * 6.);
        assert!((share - 1.5 / 3.5).abs() < 0.05, "{share}");
    }

    #[test]
    fn round_ends_cut_their_corners_alone() {
        let ends = Ends { start: 3., end: 0. };
        assert!(covered(0, 0, 20, 6, ends) < 0.3);
        assert_eq!(covered(0, 3, 20, 6, Ends { start: 0., end: 3. }), 1.);
        assert_eq!(covered(5, 0, 20, 6, ends), 1.);
        assert_eq!(covered(19, 0, 20, 6, ends), 1.);
        assert!(covered(19, 5, 20, 6, Ends { start: 0., end: 3. }) < 0.3);
    }
}
