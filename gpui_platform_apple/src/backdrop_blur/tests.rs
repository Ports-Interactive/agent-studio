//! What blurs look like: drawn on the GPU, and compared with what they should.

use super::*;
use crate::metal_renderer::MetalHeadlessRenderer;
use anyhow::Result;
use gpui::{
    Bounds, ContentMask, Corners, DevicePixels, Hsla, PlatformHeadlessRenderer, Quad, Rgba,
    ScaledPixels, Scene, black, hsla, point, red, size, white,
};
use image::RgbaImage;

fn area(x: f32, y: f32, width: f32, height: f32) -> Bounds<ScaledPixels> {
    Bounds {
        origin: point(ScaledPixels::from(x), ScaledPixels::from(y)),
        size: size(ScaledPixels::from(width), ScaledPixels::from(height)),
    }
}

fn corners(
    top_left: f32,
    top_right: f32,
    bottom_right: f32,
    bottom_left: f32,
) -> Corners<ScaledPixels> {
    Corners {
        top_left: top_left.into(),
        top_right: top_right.into(),
        bottom_right: bottom_right.into(),
        bottom_left: bottom_left.into(),
    }
}

fn blur(bounds: Bounds<ScaledPixels>, sigma: f32) -> BackdropBlur {
    BackdropBlur {
        sigma,
        bounds,
        content_mask: ContentMask { bounds },
        opacity: 1.0,
        ..Default::default()
    }
}

#[derive(Clone, Copy)]
enum Paint {
    Quad(Bounds<ScaledPixels>, Hsla),
    Blur(BackdropBlur),
}

/// A scene that paints these in order, all in one layer or without any.
fn scene(paints: &[Paint], layered: bool) -> Scene {
    let mut scene = Scene::default();
    if layered {
        scene.push_layer();
    }
    for paint in paints {
        match *paint {
            Paint::Quad(bounds, color) => scene.insert_primitive(Quad {
                bounds,
                content_mask: ContentMask { bounds },
                background: color.into(),
                ..Default::default()
            }),
            Paint::Blur(blur) => scene.insert_primitive(blur),
        }
    }
    if layered {
        scene.pop_layer();
    }
    scene.finish();
    scene
}

fn draw(
    renderer: &mut MetalHeadlessRenderer,
    scene: &Scene,
    [width, height]: [u32; 2],
) -> Result<RgbaImage> {
    renderer.render_scene_to_image(
        scene,
        size(DevicePixels(width as i32), DevicePixels(height as i32)),
    )
}

/// The distance of a pixel's center from the edge of a rounded rectangle, negative inside.
fn distance(bounds: Bounds<ScaledPixels>, radii: Corners<ScaledPixels>, x: u32, y: u32) -> f32 {
    let half = [bounds.size.width.0 / 2.0, bounds.size.height.0 / 2.0];
    let from_center = [
        x as f32 + 0.5 - bounds.origin.x.0 - half[0],
        y as f32 + 0.5 - bounds.origin.y.0 - half[1],
    ];
    let radius = match (from_center[0] < 0.0, from_center[1] < 0.0) {
        (true, true) => radii.top_left.0,
        (false, true) => radii.top_right.0,
        (false, false) => radii.bottom_right.0,
        (true, false) => radii.bottom_left.0,
    };
    let past = [0, 1].map(|axis| from_center[axis].abs() - half[axis] + radius);
    past[0].max(0.0).hypot(past[1].max(0.0)) + past[0].max(past[1]).min(0.0) - radius
}

/// What a scene looks like, painted on the CPU: slowly, but as exactly as `f32` allows.
struct Reference {
    size: [u32; 2],
    /// Premultiplied colors, from 0 to 1.
    pixels: Vec<[f32; 4]>,
}

impl Reference {
    /// Paints these over black.
    fn paint(paints: &[Paint], size: [u32; 2]) -> Self {
        let mut reference = Self {
            size,
            pixels: vec![[0.0, 0.0, 0.0, 1.0]; (size[0] * size[1]) as usize],
        };
        for paint in paints {
            match *paint {
                Paint::Quad(bounds, color) => reference.paint_quad(bounds, color.into()),
                Paint::Blur(blur) => reference.paint_blur(&blur),
            }
        }
        reference
    }

    fn paint_quad(&mut self, bounds: Bounds<ScaledPixels>, color: Rgba) {
        for (x, y) in self.pixels_in(bounds) {
            self.mix(x, y, 1.0, |below| over(color, below));
        }
    }

    fn paint_blur(&mut self, blur: &BackdropBlur) {
        let shown = blur.bounds.intersect(&blur.content_mask.bounds);
        let places: Vec<_> = self.pixels_in(shown).collect();
        let sharp: Vec<_> = places.iter().map(|&(x, y)| *self.pixel(x, y)).collect();
        let (width, height) = (shown.size.width.0 as usize, shown.size.height.0 as usize);
        let turned = blurred_and_turned(&sharp, width, blur.sigma);
        let blurred = blurred_and_turned(&turned, height, blur.sigma);
        for ((x, y), backdrop) in places.into_iter().zip(blurred) {
            let extent = (0.5 - distance(blur.bounds, blur.corner_radii, x, y)).clamp(0.0, 1.0);
            self.mix(x, y, extent * blur.opacity, |_| {
                over(blur.tint.into(), backdrop)
            });
        }
    }

    /// The whole pixels in `bounds`, which must lie inside the picture, row by row.
    fn pixels_in(&self, bounds: Bounds<ScaledPixels>) -> impl Iterator<Item = (u32, u32)> + use<> {
        let columns = bounds.left().0 as u32..bounds.right().0 as u32;
        let rows = bounds.top().0 as u32..bounds.bottom().0 as u32;
        rows.flat_map(move |y| columns.clone().map(move |x| (x, y)))
    }

    fn pixel(&mut self, x: u32, y: u32) -> &mut [f32; 4] {
        &mut self.pixels[(y * self.size[0] + x) as usize]
    }

    fn mix(&mut self, x: u32, y: u32, extent: f32, color: impl Fn([f32; 4]) -> [f32; 4]) {
        let pixel = self.pixel(x, y);
        let color = color(*pixel);
        *pixel = std::array::from_fn(|at| pixel[at] + (color[at] - pixel[at]) * extent);
    }

    /// Fails where a pixel is further than `tolerance` of 255 from this picture.
    fn assert_matches(&self, image: &RgbaImage, tolerance: f32, what: &str) {
        for (expected, (x, y, actual)) in self.pixels.iter().zip(image.enumerate_pixels()) {
            let expected = expected.map(|value| value * 255.0);
            let is_close =
                |(actual, expected): (u8, f32)| (actual as f32 - expected).abs() <= tolerance;
            assert!(
                actual.0.into_iter().zip(expected).all(is_close),
                "{what}: pixel ({x}, {y}) is {:?} rather than {expected:?}",
                actual.0
            );
        }
    }
}

/// A straight color over a premultiplied one.
fn over(Rgba { r, g, b, a }: Rgba, below: [f32; 4]) -> [f32; 4] {
    let above = [r * a, g * a, b * a, a];
    std::array::from_fn(|at| above[at] + below[at] * (1.0 - a))
}

/// Blurs a picture along its rows, mirrored at their ends, and turns it on its side: done twice,
/// it is blurred along both axes and stands as it did.
fn blurred_and_turned(pixels: &[[f32; 4]], width: usize, sigma: f32) -> Vec<[f32; 4]> {
    let reach = (sigma * 5.0).ceil() as isize;
    let weights: Vec<_> = (-reach..=reach)
        .map(|offset| (-(offset * offset) as f32 / (2.0 * sigma * sigma)).exp())
        .collect();
    let total: f32 = weights.iter().sum();
    let height = pixels.len() / width;
    let mut turned = vec![[0.0; 4]; pixels.len()];
    for (index, row) in pixels.chunks_exact(width).enumerate() {
        for x in 0..width {
            let sum = &mut turned[x * height + index];
            for (offset, weight) in (-reach..=reach).zip(&weights) {
                let along = (x as isize + offset).rem_euclid(2 * width as isize) as usize;
                let pixel = row[along.min(2 * width - 1 - along)];
                *sum = std::array::from_fn(|at| sum[at] + pixel[at] * weight / total);
            }
        }
    }
    turned
}

/// The share of a Gaussian around 0 that lies before `end`, by Abramowitz and Stegun's 7.1.26.
fn gaussian_before(end: f64, sigma: f64) -> f64 {
    let z = end / (sigma * std::f64::consts::SQRT_2);
    let t = 1.0 / (1.0 + 0.3275911 * z.abs());
    let terms = [
        0.254829592,
        -0.284496736,
        1.421413741,
        -1.453152027,
        1.061405429,
    ];
    let series = terms.iter().rev().fold(0.0, |sum, term| (sum + term) * t);
    0.5 + 0.5 * (1.0 - series * (-z * z).exp()).copysign(z)
}

#[test]
fn a_blurred_step_is_the_gaussians_integral_mirrored_at_the_blurs_edges() -> Result<()> {
    let mut renderer = MetalHeadlessRenderer::new()?;
    // Black before 64 and white after, seen by a blur from `first` to `last`.
    for (sigma, first, last) in [
        (6.0, 54.0, 114.0),
        (6.0, 53.0, 78.0),
        (1.5, 60.0, 100.0),
        (20.0, 30.0, 151.0),
    ] {
        for along_y in [false, true] {
            let turned = |x, y, width, height| match along_y {
                false => area(x, y, width, height),
                true => area(y, x, height, width),
            };
            let scene = scene(
                &[
                    // What the blur does not cover must not reach into it.
                    Paint::Quad(area(0., 0., 160., 160.), red()),
                    Paint::Quad(turned(first, 20., 64. - first, 100.), black()),
                    Paint::Quad(turned(64., 20., last - 64., 100.), white()),
                    Paint::Blur(blur(turned(first, 20., last - first, 100.), sigma)),
                ],
                false,
            );
            let image = draw(&mut renderer, &scene, [160, 160])?;
            for along in first as u32..last as u32 {
                let before =
                    |end: f32| gaussian_before(end as f64 - (along as f64 + 0.5), sigma as f64);
                // The white goes on to where the far edge mirrors the step, and starts again
                // where the near edge does.
                let white = before(2. * last - 64.) - before(64.) + before(2. * first - 64.);
                for across in [20, 21, 70, 119] {
                    let [r, g, b, a] = match along_y {
                        false => image.get_pixel(along, across).0,
                        true => image.get_pixel(across, along).0,
                    };
                    assert!(
                        (r as f64 - white * 255.0).abs() <= 2.0 && [g, b, a] == [r, r, 255],
                        "sigma {sigma}, along y: {along_y}, {along} is {:?} rather than {}",
                        [r, g, b, a],
                        white * 255.0
                    );
                }
            }
        }
    }
    Ok(())
}

#[test]
fn a_tint_covers_the_blurred_picture_and_opacity_fades_both_over_the_sharp_one() -> Result<()> {
    let mut renderer = MetalHeadlessRenderer::new()?;
    // Stripes of a pixel each, which come out of the blur as one gray.
    let stripes = (0..32).map(|index| Paint::Quad(area(index as f32 * 2., 0., 1., 64.), white()));
    for tint in [
        hsla(0., 0., 0., 0.),
        hsla(0.6, 0.8, 0.4, 0.35),
        hsla(0.1, 1., 0.5, 1.),
    ] {
        for opacity in [1.0, 0.4, 0.05] {
            let blur = BackdropBlur {
                tint,
                opacity,
                ..blur(area(0., 0., 64., 64.), 6.0)
            };
            let paints: Vec<_> = stripes.clone().chain([Paint::Blur(blur)]).collect();
            let image = draw(&mut renderer, &scene(&paints, false), [64, 64])?;
            for (x, y, pixel) in image.enumerate_pixels() {
                let before = if x % 2 == 0 {
                    [1.0; 4]
                } else {
                    [0.0, 0.0, 0.0, 1.0]
                };
                let covered = over(tint.into(), [0.5, 0.5, 0.5, 1.0]);
                for at in 0..4 {
                    let expected = before[at] + (covered[at] - before[at]) * opacity;
                    assert!(
                        (pixel.0[at] as f32 - expected * 255.0).abs() <= 2.0,
                        "{tint:?} at {opacity}: channel {at} of ({x}, {y}) is {} rather than {}",
                        pixel.0[at],
                        expected * 255.0
                    );
                }
            }
        }
    }
    Ok(())
}

#[test]
fn what_lies_outside_a_blurs_rounded_corners_stays_as_it_was() -> Result<()> {
    let mut renderer = MetalHeadlessRenderer::new()?;
    let bounds = area(5., 7., 90., 60.);
    let radii = corners(0., 9., 17., 26.);
    let tint = hsla(0.4, 0.7, 0.5, 1.);
    // A different color in every few pixels.
    let tiles = (0..500).map(|index| {
        let bounds = area((index % 25) as f32 * 4., (index / 25) as f32 * 4., 4., 4.);
        Paint::Quad(
            bounds,
            hsla(
                index as f32 * 0.37 % 1.,
                0.8,
                0.2 + index as f32 * 0.13 % 0.6,
                1.,
            ),
        )
    });
    let mut paints: Vec<_> = tiles.collect();
    let before = draw(&mut renderer, &scene(&paints, false), [100, 80])?;
    // Rounded also where a clip cuts into the blur: the corners stay the element's.
    for content_mask in [bounds, area(0., 0., 80., 80.)] {
        paints.push(Paint::Blur(BackdropBlur {
            corner_radii: radii,
            tint,
            content_mask: ContentMask {
                bounds: content_mask,
            },
            ..blur(bounds, 6.0)
        }));
        let after = draw(&mut renderer, &scene(&paints, false), [100, 80])?;
        paints.pop();
        for (x, y, pixel) in after.enumerate_pixels() {
            let before = before.get_pixel(x, y).0;
            let edge = distance(bounds, radii, x, y);
            if edge >= 0.5 || x as f32 >= content_mask.right().0 {
                assert_eq!(
                    pixel.0, before,
                    "({x}, {y}) is outside, {edge} from the edge"
                );
                continue;
            }
            let covered = over(tint.into(), [0.0; 4]);
            for at in 0..4 {
                let before = before[at] as f32;
                let expected = before + (covered[at] * 255.0 - before) * (0.5 - edge).min(1.0);
                assert!(
                    (pixel.0[at] as f32 - expected).abs() <= 2.0,
                    "channel {at} of ({x}, {y}) is {} rather than {expected}",
                    pixel.0[at]
                );
            }
        }
    }
    Ok(())
}

#[test]
fn a_blur_reads_all_that_was_painted_before_it_and_nothing_painted_after() -> Result<()> {
    let mut renderer = MetalHeadlessRenderer::new()?;
    let paints = [
        Paint::Quad(area(0., 0., 160., 120.), hsla(0.6, 0.5, 0.2, 1.)),
        Paint::Quad(area(20., 0., 40., 120.), white()),
        Paint::Quad(area(90., 40., 50., 50.), hsla(0.1, 0.9, 0.5, 1.)),
        Paint::Quad(area(40., 60., 70., 30.), hsla(0.4, 1., 0.4, 0.6)),
        Paint::Blur(BackdropBlur {
            corner_radii: corners(12., 12., 12., 12.),
            tint: hsla(0., 0., 1., 0.2),
            ..blur(area(10., 10., 100., 90.), 6.0)
        }),
        // Opaque and translucent quads stay sharp over it ...
        Paint::Quad(area(30., 30., 40., 40.), hsla(0.15, 1., 0.5, 1.)),
        Paint::Quad(area(60., 20., 40., 40.), hsla(0.85, 1., 0.5, 0.5)),
        // ... until another blurs them with what is beneath, the first blur's edge included.
        Paint::Blur(BackdropBlur {
            opacity: 0.8,
            ..blur(area(50., 40., 100., 70.), 5.0)
        }),
        Paint::Quad(area(100., 50., 30., 40.), hsla(0.5, 1., 0.5, 1.)),
        Paint::Quad(area(110., 30., 10., 50.), black()),
        // One right after the other, and one inside another.
        Paint::Blur(blur(area(90., 30., 60., 70.), 7.0)),
        Paint::Blur(BackdropBlur {
            tint: hsla(0., 1., 0.5, 0.3),
            ..blur(area(100., 45., 30., 40.), 4.0)
        }),
        Paint::Quad(area(110., 60., 10., 10.), white()),
    ];
    for count in 1..=paints.len() {
        let paints = &paints[..count];
        let expected = Reference::paint(paints, [160, 120]);
        for layered in [false, true] {
            let image = draw(&mut renderer, &scene(paints, layered), [160, 120])?;
            expected.assert_matches(&image, 3.0, &format!("{count} paints, layered: {layered}"));
        }
    }
    Ok(())
}

/// Quads of many sizes and colors, about half of them opaque.
fn many_quads(count: usize) -> Vec<Paint> {
    let mut state = 0x9E3779B97F4A7C15_u64;
    let mut below = |end: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % end) as f32
    };
    let mut quad = || {
        let (x, y) = (below(180), below(100));
        let bounds = area(x, y, 1. + below(200 - x as u64), 1. + below(120 - y as u64));
        let alpha = if below(2) == 0. {
            1.
        } else {
            below(100) / 100.
        };
        Paint::Quad(
            bounds,
            hsla(below(100) / 100., 0.8, below(100) / 100., alpha),
        )
    };
    (0..count).map(|_| quad()).collect()
}

#[test]
fn a_frame_with_a_blur_differs_only_where_the_blur_is() -> Result<()> {
    let mut renderer = MetalHeadlessRenderer::new()?;
    let quads = many_quads(120);
    let without = draw(&mut renderer, &scene(&quads, false), [200, 120])?;
    let covered = area(60., 40., 50., 30.);
    for at in [0, 1, 60, 119, 120] {
        for layered in [false, true] {
            let mut paints = quads.clone();
            paints.insert(at, Paint::Blur(blur(covered, 6.0)));
            // These show nowhere, though what is painted after them still waits its turn.
            let hidden = Paint::Blur(BackdropBlur {
                opacity: 0.0,
                ..blur(covered, 6.0)
            });
            paints.insert(at / 2, hidden);
            paints.insert((at + 60).min(paints.len()), hidden);
            let with = draw(&mut renderer, &scene(&paints, layered), [200, 120])?;
            for (x, y, pixel) in with.enumerate_pixels() {
                if distance(covered, Corners::default(), x, y) > 0.0 {
                    assert_eq!(
                        pixel,
                        without.get_pixel(x, y),
                        "({x}, {y}), blurred at {at}"
                    );
                }
            }
        }
    }
    let after = draw(&mut renderer, &scene(&quads, false), [200, 120])?;
    assert!(after == without, "a blur left its mark on the next frame");
    Ok(())
}

#[test]
fn a_renderer_draws_each_frame_as_a_new_one_would() -> Result<()> {
    let mut renderer = MetalHeadlessRenderer::new()?;
    let blurred = |blurs: &[Bounds<ScaledPixels>]| {
        let blurs = blurs.iter().map(|bounds| Paint::Blur(blur(*bounds, 4.0)));
        let paints: Vec<_> = many_quads(40).into_iter().chain(blurs).collect();
        scene(&paints, false)
    };
    let none = blurred(&[]);
    let small = blurred(&[area(3., 2., 21., 9.)]);
    let wide = blurred(&[area(10., 5., 180., 20.)]);
    let tall = blurred(&[area(10., 5., 30., 100.)]);
    let many = blurred(&[area(20., 10., 90., 70.); 12]);
    let usual = [200, 120];
    for (at, (scene, size)) in [
        // Blurs that grow, and more of them, in frames of one size.
        (&small, usual),
        (&wide, usual),
        (&tall, usual),
        (&many, usual),
        (&none, usual),
        // Frames that change size.
        (&many, [64, 48]),
        (&many, [320, 200]),
        (&small, [31, 7]),
        (&wide, [33, 300]),
        (&many, [21, 11]),
        (&many, usual),
    ]
    .into_iter()
    .enumerate()
    {
        let expected = draw(&mut MetalHeadlessRenderer::new()?, scene, size)?;
        let image = draw(&mut renderer, scene, size)?;
        // The renderer may hold larger pictures for its blurs than a new one, and samples of them
        // that fall a hair's breadth elsewhere.
        let mut values = image.as_raw().iter().zip(expected.as_raw());
        assert!(
            values.all(|(value, expected)| value.abs_diff(*expected) <= 1),
            "frame {at}, of {size:?}, came out differently"
        );
    }
    Ok(())
}
