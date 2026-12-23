//! Where an opened picture sits in its stage as the reader zooms and pans it (src/lib/image-zoom.ts):
//! drawn `scale` times its own size with its top left corner at `x`, `y` in the stage.
use crate::format;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

impl Size {
    pub fn new(width: f64, height: f64) -> Self {
        Self { width, height }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub scale: f64,
    pub x: f64,
    pub y: f64,
}

impl Default for View {
    fn default() -> Self {
        Self {
            scale: 1.,
            x: 0.,
            y: 0.,
        }
    }
}

/// Room a stage keeps clear around the whole picture, such as the file viewer's controls floating
/// over its edges: the picture fits and centres within the rest, and once zoomed in pans under
/// them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Inset {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

/// A stage, with the room its edges keep clear.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stage {
    pub size: Size,
    pub inset: Inset,
}

impl Stage {
    #[cfg(test)]
    pub fn new(width: f64, height: f64) -> Self {
        Self {
            size: Size::new(width, height),
            inset: Inset::default(),
        }
    }

    /// The room within its clear edges, where the whole picture stands, and its middle.
    fn frame(&self) -> (Size, Point) {
        let (size, inset) = (self.size, self.inset);
        let width = (size.width - inset.left - inset.right).max(0.);
        let height = (size.height - inset.top - inset.bottom).max(0.);
        (
            Size { width, height },
            Point {
                x: inset.left + width / 2.,
                y: inset.top + height / 2.,
            },
        )
    }

    /// The middle of the room left clear of its edges.
    pub fn center(&self) -> Point {
        let (size, inset) = (self.size, self.inset);
        Point {
            x: (inset.left + size.width - inset.right) / 2.,
            y: (inset.top + size.height - inset.bottom) / 2.,
        }
    }
}

/// A view as another picture takes it, whatever its size or its stage's: how many times the whole
/// picture it is zoomed, and the point of the picture at the stage's middle, as shares of its width
/// and height. Two pictures of one scene at different resolutions show the same region.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shared {
    pub zoom: f64,
    pub x: f64,
    pub y: f64,
}

/// Tiny pictures open enlarged to at least this many pixels on their shorter side.
const SMALLEST: f64 = 64.;
/// A scale this close to another is the same one, as the fitted view after a round trip.
const SAME: f64 = 1.001;
/// How far past the whole picture the reader may zoom: far enough that one pixel of the largest
/// photograph covers more than a stage. The limit is a share of the whole picture, so those of a
/// comparison, whatever their sizes, zoom exactly together.
pub const DEEPEST: f64 = 1024.;
/// How far past the whole picture the reader zooms before any point of it can be brought to the
/// stage's middle. Up to there it is let go gradually, so that nothing jumps.
const LOOSE_AFTER: f64 = 0.5;

/// How pictures zoom and pan. One shown alone opens at its own size when it fits, enlarging only a
/// tiny one; with `fill`, as in a comparison's panes, every picture fills its stage however small,
/// so pictures of one scene at different resolutions show at one size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Zoom {
    pub fill: bool,
}

impl Zoom {
    /// The scale that shows the whole picture.
    pub fn fit_scale(self, image: Size, stage: Stage) -> f64 {
        let (room, _) = stage.frame();
        let known = image.width > 0. && image.height > 0. && room.width > 0. && room.height > 0.;
        if !known {
            return 1.;
        }
        let enlarged = match self.fill {
            true => f64::INFINITY,
            false => (SMALLEST / image.width.min(image.height)).max(1.),
        };
        let fits = (room.width / image.width).min(room.height / image.height);
        fits.min(enlarged)
    }

    /// From the whole picture, or its own size for a tiny one, to deeper than any pixel.
    pub fn limits(self, image: Size, stage: Stage) -> (f64, f64) {
        let fit = self.fit_scale(image, stage);
        (fit.min(1.), fit * DEEPEST)
    }

    /// Whether the reader zoomed in past the whole picture, so that a drag pans it.
    pub fn is_zoomed(self, view: View, image: Size, stage: Stage) -> bool {
        view.scale > self.fit_scale(image, stage) * SAME
    }

    /// Keeps the scale within its limits and the picture where the reader can see it: whole or
    /// smaller it stays in the middle, and zoomed in any of its points can stand there.
    pub fn clamp(self, view: View, image: Size, stage: Stage) -> View {
        let (least, most) = self.limits(image, stage);
        let scale = view.scale.max(least).min(most);
        let fit = self.fit_scale(image, stage);
        let loose = ((scale / fit - 1.) / LOOSE_AFTER).clamp(0., 1.);
        let (room, middle) = stage.frame();
        let axis = |offset: f64, length: f64, extent: f64, middle: f64| {
            let drawn = length * scale;
            // The share of the picture at the room's middle ranges over [low, 1 - low].
            let low = ((1. - loose) * extent) / (2. * drawn);
            if drawn.is_nan() || drawn <= 0. || low >= 0.5 {
                return middle - drawn / 2.;
            }
            let share = (middle - offset) / drawn;
            // A view within bounds keeps its offset exactly, so nothing drifts as it is clamped
            // again.
            if share >= low && share <= 1. - low {
                return offset;
            }
            middle - share.max(low).min(1. - low) * drawn
        };
        View {
            scale,
            x: axis(view.x, image.width, room.width, middle.x),
            y: axis(view.y, image.height, room.height, middle.y),
        }
    }

    /// The whole picture, in the middle.
    pub fn fit(self, image: Size, stage: Stage) -> View {
        let scale = self.fit_scale(image, stage);
        self.clamp(
            View {
                scale,
                x: 0.,
                y: 0.,
            },
            image,
            stage,
        )
    }

    /// Scales by `factor`, keeping the point of the picture under `at` where it is.
    pub fn zoom_at(self, view: View, factor: f64, at: Point, image: Size, stage: Stage) -> View {
        let (least, most) = self.limits(image, stage);
        let scale = (view.scale * factor).max(least).min(most);
        let ratio = scale / view.scale;
        let view = View {
            scale,
            x: at.x - (at.x - view.x) * ratio,
            y: at.y - (at.y - view.y) * ratio,
        };
        self.clamp(view, image, stage)
    }

    pub fn zoom_to(self, view: View, scale: f64, at: Point, image: Size, stage: Stage) -> View {
        self.zoom_at(view, scale / view.scale, at, image, stage)
    }

    pub fn pan(self, view: View, by: Point, image: Size, stage: Stage) -> View {
        let view = View {
            x: view.x + by.x,
            y: view.y + by.y,
            ..view
        };
        self.clamp(view, image, stage)
    }

    /// A double click zooms in where it lands, and back out to the whole picture.
    pub fn toggle(self, view: View, at: Point, image: Size, stage: Stage) -> View {
        if self.is_zoomed(view, image, stage) {
            return self.fit(image, stage);
        }
        let fit = self.fit_scale(image, stage);
        let closer = if fit < 1. {
            (fit * 2.).max(1.)
        } else {
            fit * 2.
        };
        self.zoom_to(view, closer, at, image, stage)
    }

    /// The view as another picture takes it.
    pub fn share(self, view: View, image: Size, stage: Stage) -> Shared {
        let (_, middle) = stage.frame();
        let length = |length: f64| if length > 0. { length } else { 1. };
        Shared {
            zoom: view.scale / self.fit_scale(image, stage),
            x: (middle.x - view.x) / view.scale / length(image.width),
            y: (middle.y - view.y) / view.scale / length(image.height),
        }
    }

    /// The view of this picture that shows what `shared` shows, within this picture's limits.
    pub fn take(self, shared: Shared, image: Size, stage: Stage) -> View {
        let (_, middle) = stage.frame();
        let scale = shared.zoom * self.fit_scale(image, stage);
        let view = View {
            scale,
            x: middle.x - shared.x * image.width * scale,
            y: middle.y - shared.y * image.height * scale,
        };
        self.clamp(view, image, stage)
    }
}

impl View {
    /// Whether a point of the stage falls on the picture as it is drawn.
    pub fn is_on(self, at: Point, image: Size) -> bool {
        at.x >= self.x
            && at.y >= self.y
            && at.x <= self.x + image.width * self.scale
            && at.y <= self.y + image.height * self.scale
    }
}

/// A zoom as the viewer shows it: a share of the picture's own pixels, or past ten, a multiple.
pub fn label(scale: f64) -> String {
    if scale >= 10. {
        format!("{}×", format::english(scale.round(), 0))
    } else {
        format!("{}%", (scale * 100.).round())
    }
}

/// How far a turn of the wheel zooms, `down` in pixels: a mouse's notch is a step, and with Ctrl
/// held it follows the fingers of a touchpad's pinch, as a browser reports one.
pub fn wheel_factor(down: f64, control: bool) -> f64 {
    (-down * if control { 0.01 } else { 0.002 }).exp()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALONE: Zoom = Zoom { fill: false };

    fn stage() -> Stage {
        Stage::new(1000., 600.)
    }

    fn screenshot() -> Size {
        Size::new(1920., 1080.)
    }

    #[track_caller]
    fn near(value: f64, want: f64) {
        assert!((value - want).abs() < 0.005, "{value} for {want}");
    }

    #[test]
    fn a_picture_opens_whole_in_the_middle_and_only_a_tiny_one_is_enlarged() {
        near(ALONE.fit_scale(screenshot(), stage()), 1000. / 1920.);
        let view = ALONE.fit(screenshot(), stage());
        near(view.x, 0.);
        // 1080 × 0.52 = 562.5 of 600 pixels, with the rest shared above and below.
        near(view.y, (600. - 1080. * (1000. / 1920.)) / 2.);
        // A picture smaller than the stage keeps its own size.
        assert_eq!(ALONE.fit_scale(Size::new(400., 300.), stage()), 1.);
        // An icon grows to 64 pixels, as the chat shows it, and can still go back to its own size.
        let icon = Size::new(16., 16.);
        assert_eq!(ALONE.fit_scale(icon, stage()), 4.);
        assert_eq!(ALONE.limits(icon, stage()).0, 1.);
        // Nothing measured yet leaves the picture as it is.
        assert_eq!(ALONE.fit_scale(Size::default(), stage()), 1.);
    }

    #[test]
    fn it_zooms_around_the_point_under_the_pointer_and_stops_at_its_limits() {
        let view = ALONE.fit(screenshot(), stage());
        let at = Point::new(250., 300.);
        let zoomed = ALONE.zoom_at(view, 2., at, screenshot(), stage());
        near(zoomed.scale, view.scale * 2.);
        // The point under the pointer stays under it.
        let under =
            |view: View| Point::new((at.x - view.x) / view.scale, (at.y - view.y) / view.scale);
        near(under(zoomed).x, under(view).x);
        near(under(zoomed).y, under(view).y);
        assert!(ALONE.is_zoomed(zoomed, screenshot(), stage()));
        // Never smaller than the whole picture, and deeper than any of its pixels: a thousand
        // times the whole, where one pixel of this screenshot covers more than half the stage.
        assert_eq!(ALONE.zoom_at(view, 0.1, at, screenshot(), stage()), view);
        let deepest = ALONE.zoom_at(view, 1e9, at, screenshot(), stage());
        near(deepest.scale, view.scale * DEEPEST);
        assert!(deepest.scale > 300.);
        near(under(deepest).x, under(view).x);
        near(under(deepest).y, under(view).y);
        near(ALONE.zoom_to(view, 1., at, screenshot(), stage()).scale, 1.);
    }

    #[test]
    fn a_zoomed_picture_pans_until_any_of_its_points_stands_in_the_middle_and_none_past_it() {
        // At its own pixels the screenshot is nearly twice the stage's width: zoomed in for good.
        let own = View::default();
        let zoomed = ALONE.clamp(own, screenshot(), stage());
        assert_eq!(zoomed, own);
        let pan = |by: f64| ALONE.pan(zoomed, Point::new(by, by), screenshot(), stage());
        // Its top left corner comes to the middle, and goes no further, and so does its last.
        let corner = pan(10_000.);
        assert_eq!((corner.x, corner.y), (500., 300.));
        let far = pan(-10_000.);
        assert_eq!((far.x, far.y), (500. - 1920., 300. - 1080.));
        // At the fitted scale the width fills the stage and the height is in the middle.
        let fit = ALONE.fit(screenshot(), stage());
        assert_eq!(
            ALONE.pan(fit, Point::new(50., 50.), screenshot(), stage()),
            fit
        );
        // A stage of another size keeps a view still within bounds, and brings one past them back.
        let larger = Stage::new(1400., 900.);
        assert_eq!(ALONE.clamp(corner, screenshot(), larger), corner);
        let smaller = ALONE.clamp(corner, screenshot(), Stage::new(600., 400.));
        assert_eq!((smaller.x, smaller.y), (300., 200.));
    }

    #[test]
    fn a_zoomed_picture_is_let_go_gradually_so_that_nothing_jumps() {
        let fit = ALONE.fit(screenshot(), stage());
        let at = |scale: f64, x: f64| {
            let view = View {
                scale: fit.scale * scale,
                x,
                y: 0.,
            };
            ALONE.clamp(view, screenshot(), stage()).x
        };
        // Just past the whole picture, it still covers the width from edge to edge, nearly.
        let barely = at(1.02, 400.);
        assert!(barely < 25.);
        // Further in it gives more way, then lets any point reach the middle.
        let further = at(1.25, 400.);
        assert!(further > barely + 50. && further < 500.);
        assert_eq!(at(1.5, 1e6), 500.);
        // Zooming out from a corner brings the picture back to the middle step by step.
        let far = Point::new(1e6, 1e6);
        let mut view = ALONE.pan(View::default(), far, screenshot(), stage());
        for _ in 0..40 {
            let middle = Point::new(500., 300.);
            let next = ALONE.zoom_at(view, 0.95, middle, screenshot(), stage());
            assert!((next.x - view.x).abs() < 80.);
            view = next;
        }
        assert_eq!(view, fit);
    }

    #[test]
    fn it_fits_within_the_room_its_stage_keeps_clear_and_pans_under_it() {
        let window = Stage {
            size: Size::new(1200., 800.),
            inset: Inset {
                top: 50.,
                right: 100.,
                bottom: 100.,
                left: 100.,
            },
        };
        // The whole picture fits the 1000 × 650 room left between the controls, in its middle.
        let fit = ALONE.fit(screenshot(), window);
        near(fit.scale, 1000. / 1920.);
        near(fit.x, 100.);
        near(fit.y, 50. + (650. - 1080. * (1000. / 1920.)) / 2.);
        let whole = ALONE.share(fit, screenshot(), window);
        assert!((whole.x - 0.5).abs() < 1e-9 && (whole.y - 0.5).abs() < 1e-9);
        // Zoomed in, it reaches the window's edges, under the controls.
        let at = Point::new(600., 375.);
        let zoomed = ALONE.zoom_at(fit, 4., at, screenshot(), window);
        assert!(zoomed.x < 0. && zoomed.x + 1920. * zoomed.scale > 1200.);
        // Any point can stand in the room's middle, which is not the window's.
        let corner = ALONE.pan(zoomed, Point::new(1e6, 1e6), screenshot(), window);
        assert_eq!((corner.x, corner.y), (600., 375.));
        assert_eq!(window.center(), Point::new(600., 375.));
    }

    #[test]
    fn a_point_on_the_picture_is_told_from_the_room_around_it() {
        let fit = ALONE.fit(screenshot(), stage());
        assert!(fit.is_on(Point::new(500., 300.), screenshot()));
        // The bands above and below the whole screenshot are not the picture.
        assert!(!fit.is_on(Point::new(500., 5.), screenshot()));
        assert!(!fit.is_on(Point::new(500., 595.), screenshot()));
    }

    #[test]
    fn a_double_click_goes_between_the_whole_picture_and_a_closer_look() {
        let fit = ALONE.fit(screenshot(), stage());
        let closer = ALONE.toggle(fit, Point::new(800., 100.), screenshot(), stage());
        near(closer.scale, (1000. / 1920.) * 2.);
        let back = ALONE.toggle(closer, Point::default(), screenshot(), stage());
        assert_eq!(back, fit);
        // A photograph far larger than the stage goes to its own pixels.
        let photo = Size::new(6000., 4000.);
        let own = ALONE.toggle(ALONE.fit(photo, stage()), Point::default(), photo, stage());
        near(own.scale, 1.);
    }

    #[test]
    fn a_wheel_zooms_a_notch_at_a_time_and_a_pinch_by_the_fingers() {
        let notch = wheel_factor(100., false);
        assert!(notch < 1.);
        near(wheel_factor(-100., false), 1. / notch);
        near(wheel_factor(-10., true), 0.1f64.exp());
    }

    #[test]
    fn panes_fill_with_every_picture_and_share_a_view_whatever_their_sizes() {
        let panes = Zoom { fill: true };
        // Alone, a small picture keeps its own size; in a pane it fills the stage like a large one.
        let (texture, pane) = (Size::new(256., 256.), Stage::new(400., 400.));
        assert_eq!(ALONE.fit_scale(texture, pane), 1.);
        assert_eq!(panes.fit_scale(texture, pane), 400. / 256.);
        assert!(!panes.is_zoomed(panes.fit(texture, pane), texture, pane));
        // The whole picture, seen from its middle.
        let fit = panes.fit(screenshot(), stage());
        let whole = panes.share(fit, screenshot(), stage());
        assert!((whole.zoom - 1.).abs() < 1e-9 && (whole.x - 0.5).abs() < 1e-9);
        // Zoomed in on the upper left, the half-size render beside it shows the same region.
        let at = Point::new(200., 150.);
        let closer = panes.zoom_at(fit, 3., at, screenshot(), stage());
        let shared = panes.share(closer, screenshot(), stage());
        let half = Size::new(960., 540.);
        let taken = panes.take(shared, half, stage());
        let seen = |view: View, image: Size, at: Point| {
            Point::new(
                (at.x - view.x) / view.scale / image.width,
                (at.y - view.y) / view.scale / image.height,
            )
        };
        for corner in [Point::default(), Point::new(1000., 600.)] {
            let (one, two) = (
                seen(taken, half, corner),
                seen(closer, screenshot(), corner),
            );
            assert!((one.x - two.x).abs() < 1e-9 && (one.y - two.y).abs() < 1e-9);
        }
        // Taken back by the picture it came from, it is the same view.
        let back = panes.take(shared, screenshot(), stage());
        assert!((back.x - closer.x).abs() < 1e-6 && (back.scale - closer.scale).abs() < 1e-9);
        // Each stays within its own limits: whole at least, and as deep as any other pane.
        let least = Shared {
            zoom: 0.01,
            x: 0.,
            y: 0.,
        };
        assert_eq!(panes.take(least, screenshot(), stage()), fit);
        let deep = Shared {
            zoom: 900.,
            x: 0.97,
            y: 0.03,
        };
        let taken = panes.take(deep, half, stage());
        near(panes.share(taken, half, stage()).zoom, 900.);
        near(panes.share(taken, half, stage()).x, 0.97);
    }

    #[test]
    fn a_zoom_reads_as_a_share_and_deep_as_a_multiple() {
        assert_eq!(label(0.5208), "52%");
        assert_eq!(label(1.), "100%");
        assert_eq!(label(9.99), "999%");
        assert_eq!(label(1234.4), "1,234×");
    }
}
