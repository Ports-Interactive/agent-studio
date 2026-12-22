//! What groups that fade look like: drawn on the GPU, and compared with what they should.

use super::*;
use crate::metal_renderer::MetalHeadlessRenderer;
use crate::test_scene::{
    Group, Numbers, Paint, Reference, any_area, any_quad, area, assert_drawn_as_painted, blur,
    distance, draw, group, many_quads, scene,
};
use anyhow::Result;
use gpui::{BackdropBlur, ContentMask, Corners, black, hsla, white};

const SIZE: [u32; 2] = [160, 120];
/// How far a pixel may be off, of 255: every draw rounds it, and some rasterizers round what they
/// blend it by, too.
const ROUNDING: f32 = 3.0;

/// What the groups of these tests begin over.
fn picture() -> Vec<Paint> {
    vec![
        Paint::Quad(area(0., 0., 160., 120.), hsla(0.6, 0.5, 0.2, 1.)),
        Paint::Quad(area(20., 0., 40., 120.), white()),
        Paint::Quad(area(90., 40., 50., 50.), hsla(0.1, 0.9, 0.5, 0.7)),
    ]
}

#[test]
fn a_group_fades_as_one_picture_over_what_it_began_over() -> Result<()> {
    let mut renderer = MetalHeadlessRenderer::new()?;
    for opacity in [0.0, 0.03, 0.3, 0.5, 0.8, 0.99] {
        let mut paints = picture();
        paints.extend([
            Paint::Begin(group(area(10., 10., 100., 90.), opacity)),
            // An opaque quad covers another as if they did not fade, a translucent one shows
            // them, and what reaches out of the group's bounds does not fade there.
            Paint::Quad(area(30., 20., 60., 40.), hsla(0.4, 1., 0.4, 1.)),
            Paint::Quad(area(50., 30., 60., 50.), hsla(0.8, 1., 0.6, 1.)),
            Paint::Quad(area(0., 40., 150., 30.), hsla(0.15, 1., 0.5, 0.5)),
            Paint::End,
            // What is painted over the group later does not fade either.
            Paint::Quad(area(80., 50., 60., 20.), black()),
            Paint::Quad(area(20., 60., 60., 20.), hsla(0.5, 1., 0.5, 0.5)),
        ]);
        assert_drawn_as_painted(&mut renderer, &paints, SIZE, ROUNDING)?;
    }
    Ok(())
}

#[test]
fn groups_beside_each_other_share_a_kept_frame() -> Result<()> {
    let mut renderer = MetalHeadlessRenderer::new()?;
    let mut paints = picture();
    for (index, opacity) in [0.2, 0.5, 0.9].into_iter().enumerate() {
        let left = 50. * index as f32;
        paints.push(Paint::Begin(group(area(left, 10., 50., 100.), opacity)));
        // One more over the other in each, so that the first ends while the last is drawn.
        for depth in 0..=index {
            let color = hsla(0.3 * depth as f32, 1., 0.5, 1. - 0.2 * depth as f32);
            let inset = 5. * depth as f32;
            paints.push(Paint::Quad(
                area(left + inset, 20. + inset, 40., 60.),
                color,
            ));
        }
        paints.push(Paint::End);
    }
    let drawn = scene(&paints, false);
    let (begun, ended) = drawn.group_opacities.split_at(3);
    assert!(begun.iter().all(|edge| edge.opacity.is_none()));
    assert!(ended.iter().all(|edge| edge.opacity.is_some()));
    assert!(drawn.group_opacities.iter().all(|edge| edge.slot == 0));
    // The frame is read once for them all.
    assert_eq!(
        begun_together(&drawn.group_opacities, SIZE),
        [3, 0, 0, 0, 0, 0]
    );
    assert_drawn_as_painted(&mut renderer, &paints, SIZE, ROUNDING)
}

#[test]
fn a_group_in_another_fades_with_it() -> Result<()> {
    let mut renderer = MetalHeadlessRenderer::new()?;
    let mut paints = picture();
    paints.extend([
        Paint::Begin(group(area(5., 5., 150., 110.), 0.6)),
        // This one begins right after the first, over the same.
        Paint::Begin(group(area(10., 60., 60., 50.), 0.5)),
        Paint::Quad(area(10., 60., 60., 50.), hsla(0.9, 1., 0.5, 1.)),
        Paint::End,
        Paint::Quad(area(20., 10., 120., 80.), hsla(0.4, 0.8, 0.6, 1.)),
        Paint::Begin(group(area(40., 20., 80., 60.), 0.5)),
        Paint::Quad(area(30., 30., 60., 40.), hsla(0.7, 1., 0.5, 1.)),
        Paint::Begin(group(area(60., 25., 90., 50.), 0.3)),
        Paint::Quad(area(50., 40., 80., 20.), black()),
        Paint::Quad(area(70., 25., 20., 50.), hsla(0.1, 1., 0.5, 0.8)),
        Paint::End,
        Paint::Quad(area(45., 60., 60., 15.), hsla(0.2, 1., 0.5, 0.6)),
        Paint::End,
        Paint::Quad(area(100., 70., 50., 40.), hsla(0.5, 1., 0.3, 1.)),
    ]);
    let drawn = scene(&paints, false);
    let slots = drawn.group_opacities.iter().map(|edge| edge.slot);
    assert_eq!(slots.max(), Some(2));
    assert_drawn_as_painted(&mut renderer, &paints, SIZE, ROUNDING)
}

#[test]
fn a_blur_reads_a_group_as_it_is_being_drawn() -> Result<()> {
    let mut renderer = MetalHeadlessRenderer::new()?;
    let mut paints = picture();
    paints.extend([
        Paint::Begin(group(area(10., 10., 100., 90.), 0.5)),
        Paint::Quad(area(20., 20., 50., 50.), hsla(0.4, 1., 0.4, 1.)),
        // It blurs that before it fades, and is faded with it ...
        Paint::Blur(BackdropBlur {
            tint: hsla(0., 0., 1., 0.2),
            ..blur(area(30., 30., 70., 60.), 5.0)
        }),
        Paint::Quad(area(50., 50., 30., 20.), black()),
        Paint::End,
        Paint::Quad(area(90., 20., 50., 30.), hsla(0.7, 1., 0.5, 1.)),
        // ... while one painted after the group blurs what is left of it.
        Paint::Blur(BackdropBlur {
            opacity: 0.8,
            ..blur(area(40., 20., 90., 80.), 6.0)
        }),
        Paint::Quad(area(60., 60., 40., 10.), white()),
        // The last to read the frame is a blur of a group in another, and the first thing in it.
        Paint::Begin(group(area(80., 0., 80., 120.), 0.7)),
        Paint::Quad(area(85., 60., 70., 50.), hsla(0.05, 1., 0.5, 1.)),
        Paint::Begin(group(area(80., 50., 70., 60.), 0.4)),
        Paint::Blur(blur(area(85., 55., 60., 50.), 4.0)),
        Paint::Quad(area(100., 70., 20., 20.), hsla(0.3, 1., 0.5, 1.)),
    ]);
    assert_drawn_as_painted(&mut renderer, &paints, SIZE, ROUNDING + 1.0)
}

#[test]
fn a_group_fades_only_where_it_shows_in_the_frame() -> Result<()> {
    let mut renderer = MetalHeadlessRenderer::new()?;
    let bounds = area(20., 20., 100., 70.);
    let clipped = |content_mask| Group {
        content_mask: ContentMask {
            bounds: content_mask,
        },
        ..group(bounds, 0.4)
    };
    for faded in [
        clipped(area(50., 0., 40., 60.)),
        clipped(area(0., 40., 200., 200.)),
        // Partly out of the frame, on every side of it.
        group(area(-30., -20., 90., 70.), 0.4),
        group(area(100., 70., 90., 80.), 0.4),
        group(area(-10., -10., 200., 200.), 0.4),
        // The pixels it only touches fade with it.
        group(area(20.4, 20.6, 50.2, 40.9), 0.4),
        // Nowhere in it, with a frame that is read for others or for none.
        group(area(160., 20., 50., 50.), 0.4),
        group(area(20., -50., 50., 50.), 0.4),
    ] {
        let mut paints = picture();
        paints.extend([
            Paint::Begin(faded),
            Paint::Quad(area(-20., 30., 200., 30.), hsla(0.4, 1., 0.4, 1.)),
            Paint::Quad(area(40., -10., 60., 140.), hsla(0.8, 1., 0.6, 0.7)),
            Paint::End,
            Paint::Begin(group(area(30., 50., 80., 60.), 0.5)),
            Paint::Quad(area(35., 40., 70., 60.), black()),
            Paint::End,
        ]);
        assert_drawn_as_painted(&mut renderer, &paints, SIZE, ROUNDING)?;
    }
    Ok(())
}

#[test]
fn a_frame_with_a_group_differs_only_where_the_group_is() -> Result<()> {
    let mut renderer = MetalHeadlessRenderer::new()?;
    // Shadows share the depth of the quad they follow, and must still cover each other.
    let mut numbers = Numbers::new(0);
    let paints: Vec<_> = many_quads(40)
        .into_iter()
        .flat_map(|quad| {
            let shadow = Paint::Shadow(any_area(&mut numbers), hsla(0., 0., 0., 0.3));
            [quad, shadow, shadow]
        })
        .collect();
    let without = draw(&mut renderer, &scene(&paints, false), [200, 120])?;
    let faded = area(60., 40., 50., 30.);
    for at in [0, 1, 50, 110, 120] {
        let mut paints = paints.clone();
        paints.insert((at + 30).min(120), Paint::End);
        paints.insert(at, Paint::Begin(group(faded, 0.5)));
        let with = draw(&mut renderer, &scene(&paints, false), [200, 120])?;
        for (x, y, pixel) in with.enumerate_pixels() {
            if distance(faded, Corners::default(), x, y) > 0.0 {
                assert_eq!(pixel, without.get_pixel(x, y), "({x}, {y}), begun at {at}");
            }
        }
    }
    let after = draw(&mut renderer, &scene(&paints, false), [200, 120])?;
    assert!(after == without, "a group left its mark on the next frame");
    Ok(())
}

#[test]
fn any_groups_quads_and_blurs_are_drawn_as_they_are_painted() -> Result<()> {
    let mut renderer = MetalHeadlessRenderer::new()?;
    for seed in 0..40 {
        let mut numbers = Numbers::new(seed);
        let mut paints = many_quads(5);
        let mut open = 0;
        for _ in 0..40 {
            paints.push(match numbers.below(10) as u32 {
                0..3 => {
                    open += 1;
                    Paint::Begin(group(any_area(&mut numbers), numbers.below(100) / 100.))
                }
                3..6 if open > 0 => {
                    open -= 1;
                    Paint::End
                }
                // So narrow a blur is drawn at full size, and as exactly as the rest.
                6 => Paint::Blur(blur(any_area(&mut numbers), 1.5)),
                _ => any_quad(&mut numbers),
            });
        }
        let expected = Reference::paint(&paints, [200, 120]);
        for layered in [false, true] {
            let image = draw(&mut renderer, &scene(&paints, layered), [200, 120])?;
            let what = format!("seed {seed}, layered: {layered}");
            expected.assert_matches(&image, ROUNDING + 1.0, &what);
        }
    }
    Ok(())
}

#[test]
fn a_renderer_draws_each_frame_as_a_new_one_would() -> Result<()> {
    let mut renderer = MetalHeadlessRenderer::new()?;
    let faded = |groups: &[Group], quads: usize| {
        let mut paints = many_quads(20);
        paints.extend(groups.iter().map(|group| Paint::Begin(*group)));
        paints.extend(many_quads(20 + quads).drain(20..));
        scene(&paints, false)
    };
    let none = faded(&[], 5);
    let one = faded(&[group(area(20., 10., 90., 70.), 0.5)], 5);
    let other = faded(&[group(area(60., 40., 100., 60.), 0.2)], 9);
    let nested = faded(&[group(area(0., 0., 400., 400.), 0.7); 4], 9);
    let usual = [200, 120];
    for (at, (scene, size)) in [
        (&one, usual),
        (&other, usual),
        (&nested, usual),
        (&none, usual),
        (&one, usual),
        // Frames that change size.
        (&nested, [64, 48]),
        (&nested, [320, 200]),
        (&one, [31, 7]),
        (&other, [133, 300]),
        (&none, [21, 11]),
        (&nested, usual),
    ]
    .into_iter()
    .enumerate()
    {
        let expected = draw(&mut MetalHeadlessRenderer::new()?, scene, size)?;
        let image = draw(&mut renderer, scene, size)?;
        assert!(
            image == expected,
            "frame {at}, of {size:?}, came out differently"
        );
    }
    Ok(())
}
