//! What a canvas shows of its graph: how far that is moved, and how large it is.
use super::lay::Around;

/// The room a graph keeps to the edges of its canvas.
pub const PAD: f64 = 30.;
/// As small as one can make it, but for one that shows whole only smaller, and as large.
const LEAST: f64 = 0.4;
const MOST: f64 = 1.5;
/// Smaller than this by itself only where not even its width fits.
const READS: f64 = 0.74;
/// How large one is of which only a part can be seen, however small it was made.
const PART: f64 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Default for View {
    fn default() -> Self {
        Self {
            x: 0.,
            y: 0.,
            z: 1.,
        }
    }
}

impl View {
    /// The point of the graph at `at` in the canvas.
    pub fn graph(&self, at: (f64, f64)) -> (f64, f64) {
        ((at.0 - self.x) / self.z, (at.1 - self.y) / self.z)
    }

    /// Where the graph's point `at` lies in the canvas.
    pub fn screen(&self, at: (f64, f64)) -> (f64, f64) {
        (at.0 * self.z + self.x, at.1 * self.z + self.y)
    }

    /// How large it is with `all` in it, by its width and by its height.
    fn fits(all: &Around, (wide, high): (f64, f64)) -> (f64, f64) {
        (
            (wide - 2. * PAD) / (all.right - all.left).max(1.),
            (high - 2. * PAD) / (all.foot - all.top).max(1.),
        )
    }

    /// The whole graph, or as much of it from its top, around `first`, as can be read.
    pub fn whole(all: &Around, first: f64, size: (f64, f64)) -> Self {
        let (across, down) = Self::fits(all, size);
        let least = if across < LEAST {
            PART
        } else {
            READS.min(across)
        };
        let z = across.min(down).clamp(least, 1.);
        let middle = if across < z {
            first
        } else {
            (all.left + all.right) / 2.
        };
        let room = size.1 - (all.foot - all.top) * z;
        let view = Self {
            x: size.0 / 2. - middle * z,
            y: PAD.max((room / 2.).min(96.)) - all.top * z,
            z,
        };
        view.held(all, size)
    }

    /// All of the graph, however small that makes it.
    pub fn entire(all: &Around, size: (f64, f64)) -> Self {
        let (across, down) = Self::fits(all, size);
        let z = across.min(down).clamp(0.02, 1.);
        Self {
            x: size.0 / 2. - (all.left + all.right) / 2. * z,
            y: size.1 / 2. - (all.top + all.foot) / 2. * z,
            z,
        }
    }

    /// The same without losing the graph out of sight: a small one keeps within the canvas, and of a
    /// large one an edge is never further in than its room.
    pub fn held(&self, all: &Around, (wide, high): (f64, f64)) -> Self {
        let span = |from: f64, to: f64, long: f64| {
            let (a, b) = (PAD - from * self.z, long - PAD - to * self.z);
            (a.min(b), a.max(b))
        };
        let (left, right) = span(all.left, all.right, wide);
        let (top, foot) = span(all.top, all.foot, high);
        Self {
            x: self.x.clamp(left, right),
            y: self.y.clamp(top, foot),
            z: self.z,
        }
    }

    /// `by` times as large, what lies at `about` in the canvas staying there, and no smaller than one
    /// that is `entire` or that can be read.
    pub fn zoomed(&self, by: f64, about: (f64, f64), entire: f64) -> Self {
        let z = (self.z * by).clamp(LEAST.min(entire).min(self.z), MOST.max(self.z));
        let kept = self.graph(about);
        Self {
            x: about.0 - kept.0 * z,
            y: about.1 - kept.1 * z,
            z,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Around = Around {
        left: -116.,
        top: 0.,
        right: 434.,
        foot: 1100.,
    };

    #[test]
    fn a_graph_opens_whole_or_at_a_size_that_reads() {
        let small = Around {
            left: -116.,
            top: 0.,
            right: 116.,
            foot: 300.,
        };
        let view = View::whole(&small, 0., (900., 700.));
        assert_eq!((view.x, view.y, view.z), (450., 96., 1.));
        // One too high begins at its top.
        let view = View::whole(&ALL, 0., (900., 700.));
        assert_eq!((view.y, view.z), (30., 0.74));
        // One too wide for that is as small as it takes.
        let view = View::whole(&ALL, 0., (300., 700.));
        assert!((view.z - 240. / 550.).abs() < 1e-9);
        // One far too wide begins at its first step, at a size that reads.
        let wide = Around {
            right: 12_000.,
            ..ALL
        };
        let view = View::whole(&wide, 5_000., (900., 700.));
        assert_eq!((view.z, view.screen((5_000., 0.))), (0.6, (450., 30.)));
        let view = View::whole(&wide, 0., (900., 700.));
        assert!((view.screen((-116., 0.)).0 - PAD).abs() < 1e-9);
        // All of it is seen once that is asked for.
        let view = View::entire(&wide, (900., 700.));
        assert!((view.screen((-116., 0.)).0 - PAD).abs() < 1e-9);
        assert!((view.screen((12_000., 0.)).0 - (900. - PAD)).abs() < 1e-9);
    }

    #[test]
    fn it_never_leaves_its_canvas() {
        let view = View {
            x: 5000.,
            y: -9000.,
            z: 1.,
        };
        let held = view.held(&ALL, (900., 700.));
        // Its own left edge no further in than the canvas has room for all of it.
        assert_eq!(held.x, 900. - PAD - 434.);
        assert_eq!(held.y, 700. - PAD - 1100.);
        assert_eq!(held.held(&ALL, (900., 700.)), held);
    }

    #[test]
    fn what_lies_under_the_pointer_stays_there() {
        let view = View {
            x: 40.,
            y: -20.,
            z: 0.8,
        };
        let pointer = (300., 200.);
        let zoomed = view.zoomed(1.5, pointer, 1.);
        let (before, after) = (view.graph(pointer), zoomed.graph(pointer));
        assert!((before.0 - after.0).abs() < 1e-9 && (before.1 - after.1).abs() < 1e-9);
        assert_eq!(view.zoomed(10., pointer, 1.).z, 1.5);
        assert_eq!(view.zoomed(0.01, pointer, 1.).z, 0.4);
        // One that is whole only smaller can be made so small.
        assert_eq!(view.zoomed(0.01, pointer, 0.1).z, 0.1);
    }
}
