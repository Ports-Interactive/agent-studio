//! CSS's `repeating-linear-gradient` of one color and nothing, as a browser draws it: its edges are
//! hard, so each of the display's pixels is of a stripe or not, by where its middle lies. It fills a
//! bar's limit while that is not measured, and the open chat's part of one.
use crate::ui::{Round, fill_pixels};
use gpui_kit::{Hsla, Window};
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

    /// Fills the first of `shapes` with it in `color`, as far as the others cover it too.
    pub fn paint(&self, shapes: &[Round], color: Hsla, window: &mut Window) {
        let Some(shape) = shapes.first() else {
            return;
        };
        let [columns, rows] = shape.pixels();
        let (left, top) = (columns.start, rows.start);
        let (wide, high) = (columns.len(), rows.len());
        let scale = f64::from(window.scale_factor());
        let runs = |row: i32| {
            let runs = self
                .runs((row - top) as usize, wide, high, scale)
                .into_iter();
            runs.map(|run| left + run.start as i32..left + run.end as i32)
                .collect()
        };
        fill_pixels(shapes, runs, rows, color, window);
    }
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
}
