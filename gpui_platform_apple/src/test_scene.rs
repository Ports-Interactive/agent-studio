//! Scenes to test a renderer with, and what they should look like: painted on the CPU.

use crate::metal_renderer::MetalHeadlessRenderer as Renderer;
use anyhow::Result;
use gpui::{
    BackdropBlur, Bounds, ContentMask, Corners, DevicePixels, GroupOpacity, Hsla,
    PlatformHeadlessRenderer, Quad, Rgba, ScaledPixels, Scene, Shadow, hsla, point, size,
};
use image::RgbaImage;

pub(crate) fn area(x: f32, y: f32, width: f32, height: f32) -> Bounds<ScaledPixels> {
    Bounds {
        origin: point(ScaledPixels::from(x), ScaledPixels::from(y)),
        size: size(ScaledPixels::from(width), ScaledPixels::from(height)),
    }
}

pub(crate) fn blur(bounds: Bounds<ScaledPixels>, sigma: f32) -> BackdropBlur {
    BackdropBlur {
        sigma,
        bounds,
        content_mask: ContentMask { bounds },
        opacity: 1.0,
        ..Default::default()
    }
}

/// What fades to `opacity` as one picture.
#[derive(Clone, Copy)]
pub(crate) struct Group {
    pub(crate) opacity: f32,
    pub(crate) bounds: Bounds<ScaledPixels>,
    pub(crate) content_mask: ContentMask<ScaledPixels>,
}

pub(crate) fn group(bounds: Bounds<ScaledPixels>, opacity: f32) -> Group {
    Group {
        opacity,
        bounds,
        content_mask: ContentMask { bounds },
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Paint {
    Quad(Bounds<ScaledPixels>, Hsla),
    /// The shadow of a rectangle, which a [`Reference`] can't paint.
    Shadow(Bounds<ScaledPixels>, Hsla),
    Blur(BackdropBlur),
    Begin(Group),
    /// Ends the last group to begin of those that have not ended. After the last paint, all do.
    End,
}

/// A scene that paints these in order, all in one layer or without any.
pub(crate) fn scene(paints: &[Paint], layered: bool) -> Scene {
    let mut scene = Scene::default();
    if layered {
        scene.push_layer();
    }
    let mut open = Vec::new();
    for paint in paints {
        match *paint {
            Paint::Quad(bounds, color) => scene.insert_primitive(Quad {
                bounds,
                content_mask: ContentMask { bounds },
                background: color.into(),
                ..Default::default()
            }),
            Paint::Shadow(shape_bounds, color) => {
                let bounds = shape_bounds.dilate(ScaledPixels::from(12.0));
                scene.insert_primitive(Shadow {
                    order: 0,
                    blur_radius: ScaledPixels::from(4.0),
                    bounds,
                    corner_radii: Corners::default(),
                    content_mask: ContentMask { bounds },
                    color,
                    shape_bounds,
                    shape_corner_radii: Corners::default(),
                    inset: false.into(),
                    cut: false.into(),
                    cut_bounds: Bounds::default(),
                    cut_corner_radii: Corners::default(),
                });
            }
            Paint::Blur(blur) => scene.insert_primitive(blur),
            Paint::Begin(group) => {
                open.push(group);
                scene.insert_primitive(edge(group, None));
            }
            Paint::End => {
                let group = open.pop().expect("no group to end");
                scene.insert_primitive(edge(group, Some(group.opacity)));
            }
        }
    }
    for group in open.into_iter().rev() {
        scene.insert_primitive(edge(group, Some(group.opacity)));
    }
    if layered {
        scene.pop_layer();
    }
    scene.finish();
    scene
}

/// Where a group begins, or ends if it is given an opacity.
pub(crate) fn edge(group: Group, opacity: Option<f32>) -> GroupOpacity {
    let mut edge = GroupOpacity::for_test(group.bounds, opacity);
    edge.content_mask = group.content_mask;
    edge
}

pub(crate) fn draw(
    renderer: &mut Renderer,
    scene: &Scene,
    [width, height]: [u32; 2],
) -> Result<RgbaImage> {
    renderer.render_scene_to_image(
        scene,
        size(DevicePixels(width as i32), DevicePixels(height as i32)),
    )
}

/// Draws these up to each of them in turn, and fails where a pixel is further than `tolerance` of
/// 255 from what it should look like.
pub(crate) fn assert_drawn_as_painted(
    renderer: &mut Renderer,
    paints: &[Paint],
    size: [u32; 2],
    tolerance: f32,
) -> Result<()> {
    for count in 1..=paints.len() {
        let paints = &paints[..count];
        let expected = Reference::paint(paints, size);
        for layered in [false, true] {
            let image = draw(renderer, &scene(paints, layered), size)?;
            let what = format!("{count} paints, layered: {layered}");
            expected.assert_matches(&image, tolerance, &what);
        }
    }
    Ok(())
}

/// The distance of a pixel's center from the edge of a rounded rectangle, negative inside.
pub(crate) fn distance(
    bounds: Bounds<ScaledPixels>,
    radii: Corners<ScaledPixels>,
    x: u32,
    y: u32,
) -> f32 {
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
pub(crate) struct Reference {
    size: [u32; 2],
    /// Premultiplied colors, from 0 to 1.
    pixels: Vec<[f32; 4]>,
}

impl Reference {
    /// Paints these over black.
    pub(crate) fn paint(paints: &[Paint], size: [u32; 2]) -> Self {
        Self::paint_over([0.0, 0.0, 0.0, 1.0], paints, size)
    }

    /// Paints these over a premultiplied color.
    pub(crate) fn paint_over(color: [f32; 4], paints: &[Paint], size: [u32; 2]) -> Self {
        let mut reference = Self {
            size,
            pixels: vec![color; (size[0] * size[1]) as usize],
        };
        let mut open = Vec::new();
        for paint in paints {
            match *paint {
                Paint::Quad(bounds, color) => reference.paint_quad(bounds, color.into()),
                Paint::Shadow(..) => panic!("there is no reference for a shadow"),
                Paint::Blur(blur) => reference.paint_blur(&blur),
                Paint::Begin(group) => open.push((group, reference.pixels.clone())),
                Paint::End => {
                    let (group, begun_over) = open.pop().expect("no group to end");
                    reference.fade(group, &begun_over);
                }
            }
        }
        for (group, begun_over) in open.into_iter().rev() {
            reference.fade(group, &begun_over);
        }
        reference
    }

    fn paint_quad(&mut self, bounds: Bounds<ScaledPixels>, color: Rgba) {
        for (x, y) in self.pixels_in(bounds) {
            let pixel = self.pixel(x, y);
            *pixel = over(color, *pixel);
        }
    }

    /// Paints a blur of what is there over it. The blur must lie inside the picture.
    fn paint_blur(&mut self, blur: &BackdropBlur) {
        let shown = blur.bounds.intersect(&blur.content_mask.bounds);
        let places: Vec<_> = self.pixels_in(shown).collect();
        let sharp: Vec<_> = places.iter().map(|&(x, y)| *self.pixel(x, y)).collect();
        let (width, height) = (shown.size.width.0 as usize, shown.size.height.0 as usize);
        let turned = blurred_and_turned(&sharp, width, blur.sigma);
        let blurred = blurred_and_turned(&turned, height, blur.sigma);
        for ((x, y), backdrop) in places.into_iter().zip(blurred) {
            let extent = (0.5 - distance(blur.bounds, blur.corner_radii, x, y)).clamp(0.0, 1.0);
            let color = over(blur.tint.into(), backdrop).map(|value| value * extent * blur.opacity);
            let pixel = self.pixel(x, y);
            *pixel = std::array::from_fn(|at| color[at] + pixel[at] * (1.0 - color[3]));
        }
    }

    /// Fades what a group was painted into, back to what it began over.
    fn fade(&mut self, group: Group, begun_over: &[[f32; 4]]) {
        let shown = group.bounds.intersect(&group.content_mask.bounds);
        for (x, y) in self.pixels_in(shown) {
            let before = begun_over[(y * self.size[0] + x) as usize];
            let pixel = self.pixel(x, y);
            *pixel = std::array::from_fn(|at| {
                pixel[at] * group.opacity + before[at] * (1.0 - group.opacity)
            });
        }
    }

    /// The pixels of the picture that `bounds` reaches into, row by row.
    fn pixels_in(&self, bounds: Bounds<ScaledPixels>) -> impl Iterator<Item = (u32, u32)> + use<> {
        let reached = |start: ScaledPixels, end: ScaledPixels, length: u32| {
            let within = |value: f32| value.clamp(0.0, length as f32) as u32;
            within(start.0.floor())..within(end.0.ceil())
        };
        let columns = reached(bounds.left(), bounds.right(), self.size[0]);
        let rows = reached(bounds.top(), bounds.bottom(), self.size[1]);
        rows.flat_map(move |y| columns.clone().map(move |x| (x, y)))
    }

    fn pixel(&mut self, x: u32, y: u32) -> &mut [f32; 4] {
        &mut self.pixels[(y * self.size[0] + x) as usize]
    }

    /// Fails where a pixel is further than `tolerance` of 255 from this picture.
    pub(crate) fn assert_matches(&self, image: &RgbaImage, tolerance: f32, what: &str) {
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
pub(crate) fn over(Rgba { r, g, b, a }: Rgba, below: [f32; 4]) -> [f32; 4] {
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

/// Numbers that look random, and are the same every time.
pub(crate) struct Numbers(u64);

impl Numbers {
    pub(crate) fn new(seed: u64) -> Self {
        Self(0x9E3779B97F4A7C15 ^ seed)
    }

    /// The next whole number from 0 up to `end`.
    pub(crate) fn below(&mut self, end: u64) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % end) as f32
    }
}

/// Quads of many sizes and colors in a frame of 200 by 120, about half of them opaque.
pub(crate) fn many_quads(count: usize) -> Vec<Paint> {
    let mut numbers = Numbers::new(0);
    (0..count).map(|_| any_quad(&mut numbers)).collect()
}

/// A quad of any size and color in a frame of 200 by 120, as often opaque as not.
pub(crate) fn any_quad(numbers: &mut Numbers) -> Paint {
    let bounds = any_area(numbers);
    let alpha = if numbers.below(2) == 0. {
        1.
    } else {
        numbers.below(100) / 100.
    };
    let (hue, lightness) = (numbers.below(100) / 100., numbers.below(100) / 100.);
    Paint::Quad(bounds, hsla(hue, 0.8, lightness, alpha))
}

/// Any part of a frame of 200 by 120.
pub(crate) fn any_area(numbers: &mut Numbers) -> Bounds<ScaledPixels> {
    let (x, y) = (numbers.below(180), numbers.below(100));
    let width = 1. + numbers.below(200 - x as u64);
    let height = 1. + numbers.below(120 - y as u64);
    area(x, y, width, height)
}
