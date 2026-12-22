//! Blurs what was drawn before an element, as CSS draws one with `backdrop-filter: blur()` and a
//! translucent background.

use crate::{
    Bounds, ContentMask, Corners, DrawOrder, Hsla, Pixels, Primitive, Rgba, ScaledPixels, Window,
};

/// Blurs what was drawn before it inside `bounds`, then covers it with `tint`: both fade together
/// with `opacity`, as one picture. Nothing outside `bounds` is read: the picture is mirrored at
/// their edges, as Chromium blurs a backdrop.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BackdropBlur {
    /// The blur's place in the drawing order.
    pub order: DrawOrder,
    /// The Gaussian's standard deviation in device pixels: `blur(4px)` is 4 times the scale factor.
    pub sigma: f32,
    /// What the blurred picture is read from and drawn over.
    pub bounds: Bounds<ScaledPixels>,
    /// The clip it is drawn through.
    pub content_mask: ContentMask<ScaledPixels>,
    /// Rounds it like the element's own corners.
    pub corner_radii: Corners<ScaledPixels>,
    /// Painted over the blurred picture, as the element's background.
    pub tint: Hsla,
    /// The element's opacity.
    pub opacity: f32,
}

impl From<BackdropBlur> for Primitive {
    fn from(blur: BackdropBlur) -> Self {
        Primitive::BackdropBlur(blur)
    }
}

/// The most samples of a blur's pass, each a pair of neighboring pixels read at once.
pub const BACKDROP_BLUR_SAMPLES: usize = 16;
/// The widest Gaussian a pass covers with them, in the pixels of the reduced picture.
const WIDEST: f32 = 8.0;
/// A Gaussian narrower than this is blurred at full size, where a reduced picture would show.
const NARROWEST_REDUCED: f32 = 2.0;

/// What the shaders of a [`BackdropBlur`] read, the same in every renderer.
///
/// A renderer draws one in four passes. It reads `region` of the frame reduced by `reduction` in
/// each direction into a first texture (each pixel the average of the square it stands for, which
/// `reduction / 2` bilinear samples in each direction read), blurs that along x into a second one
/// and along y back into the first, then draws the first over the frame, enlarged bilinearly,
/// covered by the tint, through the element's rounded corners and faded by its opacity. Blurring at
/// half size, as Chromium does, costs a quarter and differs by less than a shade.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct BackdropBlurUniforms {
    /// Left, top, width and height of the frame's part read and drawn over, in whole device pixels.
    pub region: [f32; 4],
    /// Left, top, width and height of the element, whose corners round the result.
    pub shape: [f32; 4],
    /// The corners' radii: top left, top right, bottom right, bottom left.
    pub radii: [f32; 4],
    /// The tint, straight sRGB.
    pub tint: [f32; 4],
    /// The reduced picture's width and height in its own pixels: whole, then as they are, where
    /// the last pixel may stand for less than a whole square.
    pub reduced: [f32; 4],
    /// The axis a blurring pass follows (1, 0 or 0, 1), the reduction and the opacity.
    pub pass: [f32; 4],
    /// How many samples a blurring pass reads on each side, the pixel's own included.
    pub sample_count: [f32; 4],
    /// Each sample's distance from the pixel, in the reduced picture's pixels, and its weight.
    pub samples: [[f32; 4]; BACKDROP_BLUR_SAMPLES],
}

/// A [`BackdropBlur`] as a renderer draws it in a frame of a given size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackdropBlurPlan {
    /// What its shaders read.
    pub uniforms: BackdropBlurUniforms,
    /// The size of the reduced picture, which both textures must hold.
    pub reduced: [u32; 2],
}

impl BackdropBlurPlan {
    /// What the shaders read while they blur along x (`false`) or y (`true`).
    pub fn blurring(&self, along_y: bool) -> BackdropBlurUniforms {
        let mut uniforms = self.uniforms;
        uniforms.pass[0] = if along_y { 0.0 } else { 1.0 };
        uniforms.pass[1] = if along_y { 1.0 } else { 0.0 };
        uniforms
    }
}

impl BackdropBlur {
    /// How to draw the blur in a frame of `width` by `height` device pixels, or nothing where it
    /// shows nowhere in it.
    pub fn plan(&self, width: u32, height: u32) -> Option<BackdropBlurPlan> {
        let area = self.bounds.intersect(&self.content_mask.bounds);
        let left = area.origin.x.0.floor().max(0.0);
        let top = area.origin.y.0.floor().max(0.0);
        let right = (area.origin.x.0 + area.size.width.0)
            .ceil()
            .min(width as f32);
        let bottom = (area.origin.y.0 + area.size.height.0)
            .ceil()
            .min(height as f32);
        if right <= left || bottom <= top || self.opacity <= 0.0 {
            return None;
        }
        let (across, down) = (right - left, bottom - top);

        let mut reduction = 1.0;
        if self.sigma >= NARROWEST_REDUCED {
            reduction = 2.0;
            while self.sigma / reduction > WIDEST {
                reduction *= 2.0;
            }
        }
        // Reducing averages a square, and enlarging blends neighbors: both blur a little too.
        let blurred_already = if reduction > 1.0 {
            (reduction * reduction - 1.0) / 12.0 + reduction * reduction / 6.0
        } else {
            0.0
        };
        let sigma = (self.sigma * self.sigma - blurred_already).max(0.0).sqrt() / reduction;
        let (samples, sample_count) = samples(sigma);
        let edges = [across / reduction, down / reduction];
        let reduced = edges.map(|length| length.ceil() as u32);
        let tint = Rgba::from(self.tint);
        Some(BackdropBlurPlan {
            uniforms: BackdropBlurUniforms {
                region: [left, top, across, down],
                shape: [
                    self.bounds.origin.x.0,
                    self.bounds.origin.y.0,
                    self.bounds.size.width.0,
                    self.bounds.size.height.0,
                ],
                radii: [
                    self.corner_radii.top_left.0,
                    self.corner_radii.top_right.0,
                    self.corner_radii.bottom_right.0,
                    self.corner_radii.bottom_left.0,
                ],
                tint: [tint.r, tint.g, tint.b, tint.a],
                reduced: [reduced[0] as f32, reduced[1] as f32, edges[0], edges[1]],
                pass: [0.0, 0.0, reduction, self.opacity.min(1.0)],
                sample_count: [sample_count as f32, 0.0, 0.0, 0.0],
                samples,
            },
            reduced,
        })
    }
}

/// The samples on one side of a pixel, its own first, whose weights with the other side's come to
/// one. A bilinear sample between two pixels reads both at their share of its weight.
fn samples(sigma: f32) -> ([[f32; 4]; BACKDROP_BLUR_SAMPLES], usize) {
    let mut samples = [[0.0; 4]; BACKDROP_BLUR_SAMPLES];
    if sigma < 0.05 {
        samples[0][1] = 1.0;
        return (samples, 1);
    }
    let weight = |offset: usize| (-((offset * offset) as f32) / (2.0 * sigma * sigma)).exp();
    let reach = ((sigma * 3.0).ceil() as usize).min(2 * (BACKDROP_BLUR_SAMPLES - 1));
    samples[0][1] = 1.0;
    let mut count = 1;
    let mut offset = 1;
    while offset <= reach {
        let (near, far) = (weight(offset), weight(offset + 1));
        samples[count] = [offset as f32 + far / (near + far), near + far, 0.0, 0.0];
        count += 1;
        offset += 2;
    }
    let total: f32 = 1.0 + 2.0 * samples[1..].iter().map(|sample| sample[1]).sum::<f32>();
    for sample in &mut samples {
        sample[1] /= total;
    }
    (samples, count)
}

impl Window {
    /// Paints a Gaussian blur of what was painted before it inside `bounds`, covered by `tint`, as
    /// CSS draws an element with `backdrop-filter: blur(sigma)` and a translucent background. The
    /// element's opacity fades the two together. What the platform composites itself, such as a
    /// native view, stays sharp.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_backdrop_blur(
        &mut self,
        bounds: Bounds<Pixels>,
        corner_radii: Corners<Pixels>,
        sigma: Pixels,
        tint: impl Into<Hsla>,
    ) {
        self.invalidator.debug_assert_paint();
        let scale_factor = self.scale_factor();
        let bounds = self.snap_bounds(bounds);
        let blur = BackdropBlur {
            order: 0,
            sigma: sigma.0 * scale_factor,
            bounds,
            content_mask: self.snapped_content_mask(),
            corner_radii: corner_radii
                .scale(scale_factor)
                .clamp_radii_for_quad_size(bounds.size),
            tint: tint.into(),
            opacity: self.element_opacity(),
        };
        self.next_frame.scene.insert_primitive(blur);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PrimitiveBatch, Quad, Scene, point, size};

    fn area(x: f32, y: f32, width: f32, height: f32) -> Bounds<ScaledPixels> {
        Bounds {
            origin: point(ScaledPixels(x), ScaledPixels(y)),
            size: size(ScaledPixels(width), ScaledPixels(height)),
        }
    }

    fn blur(sigma: f32, bounds: Bounds<ScaledPixels>) -> BackdropBlur {
        BackdropBlur {
            sigma,
            bounds,
            content_mask: ContentMask { bounds },
            opacity: 1.0,
            ..Default::default()
        }
    }

    fn quad(bounds: Bounds<ScaledPixels>) -> Quad {
        Quad {
            bounds,
            content_mask: ContentMask { bounds },
            ..Default::default()
        }
    }

    /// The weight a pass gives the pixel `offset` away, read back from its bilinear samples.
    fn weights(plan: &BackdropBlurPlan) -> Vec<f32> {
        let count = plan.uniforms.sample_count[0] as usize;
        let mut weights = vec![plan.uniforms.samples[0][1]];
        for [offset, weight, ..] in &plan.uniforms.samples[1..count] {
            let far = offset.fract();
            weights.push(weight * (1.0 - far));
            weights.push(weight * far);
        }
        weights
    }

    #[test]
    fn a_wide_blur_is_drawn_from_a_picture_of_half_the_size() {
        // blur(4px) on a display at 150%.
        let plan = blur(6.0, area(10., 20., 301., 200.))
            .plan(1920, 1080)
            .unwrap();
        assert_eq!(plan.uniforms.region, [10., 20., 301., 200.]);
        assert_eq!(plan.uniforms.pass[2], 2.0);
        assert_eq!(plan.reduced, [151, 100]);
        assert_eq!(plan.uniforms.reduced, [151., 100., 150.5, 100.]);
        // A narrow one shows its pixels, and a very wide one is reduced further, so that its
        // samples always cover it.
        assert_eq!(
            blur(1.5, area(0., 0., 64., 64.))
                .plan(64, 64)
                .unwrap()
                .uniforms
                .pass[2],
            1.0
        );
        for sigma in [2.0, 6.0, 12.0, 16.0, 18.0, 54.0, 200.0] {
            let plan = blur(sigma, area(0., 0., 640., 640.))
                .plan(640, 640)
                .unwrap();
            let covered = plan.uniforms.samples[plan.uniforms.sample_count[0] as usize - 1][0];
            assert!(
                covered * plan.uniforms.pass[2] >= sigma * 2.4,
                "sigma {sigma} reaches {covered} reduced by {}",
                plan.uniforms.pass[2]
            );
        }
    }

    #[test]
    fn the_samples_are_the_gaussian_in_all() {
        for sigma in [2.0, 3.7, 6.0, 9.0, 16.0] {
            let plan = blur(sigma, area(0., 0., 640., 640.))
                .plan(640, 640)
                .unwrap();
            let weights = weights(&plan);
            let total = weights[0] + 2.0 * weights[1..].iter().sum::<f32>();
            assert!((total - 1.0).abs() < 1e-4, "sigma {sigma}: {total}");
            let variance: f32 = 2.0
                * weights
                    .iter()
                    .enumerate()
                    .map(|(offset, weight)| (offset * offset) as f32 * weight)
                    .sum::<f32>();
            let reduction = plan.uniforms.pass[2];
            // With what reducing and enlarging the picture add, as wide as asked for.
            let whole = variance * reduction * reduction
                + (reduction * reduction - 1.0) / 12.0
                + reduction * reduction / 6.0;
            assert!(
                (whole.sqrt() - sigma).abs() < sigma * 0.02,
                "sigma {sigma} came out as {}",
                whole.sqrt()
            );
        }
        // No blur at all is the picture as it is.
        let plan = blur(0.0, area(0., 0., 64., 64.)).plan(64, 64).unwrap();
        assert_eq!(weights(&plan), [1.0]);
    }

    #[test]
    fn a_blur_shows_only_inside_the_frame_and_its_clip() {
        let bounds = area(-20., 30., 100., 100.);
        let clipped = BackdropBlur {
            content_mask: ContentMask {
                bounds: area(0., 50., 1000., 1000.),
            },
            ..blur(6.0, bounds)
        };
        let plan = clipped.plan(60, 90).unwrap();
        assert_eq!(plan.uniforms.region, [0., 50., 60., 40.]);
        // Its corners stay the element's.
        assert_eq!(plan.uniforms.shape, [-20., 30., 100., 100.]);
        assert!(clipped.plan(60, 50).is_none());
        assert!(
            BackdropBlur {
                opacity: 0.0,
                ..clipped
            }
            .plan(60, 90)
            .is_none()
        );
    }

    #[test]
    fn a_blur_comes_after_what_it_blurs_and_before_what_covers_it() {
        let full = area(0., 0., 100., 100.);
        let kinds =
            |scene: &Scene| -> Vec<String> { scene.batches().map(|batch| batch.label()).collect() };
        for layered in [false, true] {
            let mut scene = Scene::default();
            if layered {
                scene.push_layer();
            }
            scene.insert_primitive(quad(full));
            scene.insert_primitive(quad(area(10., 10., 10., 10.)));
            scene.insert_primitive(blur(6.0, full));
            scene.insert_primitive(quad(area(20., 20., 50., 50.)));
            scene.insert_primitive(blur(3.0, area(30., 30., 20., 20.)));
            if layered {
                scene.pop_layer();
            }
            scene.finish();
            assert_eq!(
                kinds(&scene),
                [
                    "quads (2)",
                    "backdrop blurs (1)",
                    "quads (1)",
                    "backdrop blurs (1)"
                ],
                "layered: {layered}"
            );
            let blurs: Vec<_> = scene
                .batches()
                .filter_map(|batch| match batch {
                    PrimitiveBatch::BackdropBlurs(range) => {
                        Some(scene.backdrop_blurs[range][0].sigma)
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(blurs, [6.0, 3.0]);
        }
    }
}
