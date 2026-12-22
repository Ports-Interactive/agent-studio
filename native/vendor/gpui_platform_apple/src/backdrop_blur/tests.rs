//! What blurs look like: drawn on the GPU, and compared with what they should.

use super::*;
use crate::metal_renderer::MetalHeadlessRenderer;
use crate::test_scene::{
    Paint, area, assert_drawn_as_painted, blur, distance, draw, many_quads, over, scene,
};
use anyhow::Result;
use gpui::{Bounds, ContentMask, Corners, ScaledPixels, black, hsla, red, white};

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
    assert_drawn_as_painted(&mut renderer, &paints, [160, 120], 3.0)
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
