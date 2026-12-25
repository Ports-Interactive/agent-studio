//! Image files as the window draws them: their pixels in sRGB, which the renderer then converts for
//! the display. A file that says its colors are others', as a phone's photos and the pictures web
//! views take of themselves do, is converted first, as browsers do.
use agent_studio_markup::clipped;
use gpui_kit::{
    App, Bounds, Corners, IntoElement, Pixels, RenderImage, Styled, Window, canvas, point, px, size,
};
use image::{DynamicImage, Frame, ImageDecoder, ImageReader, RgbaImage, imageops::crop_imm};
use moxcms::{ColorProfile, Layout, TransformOptions};
use std::{io::Cursor, sync::Arc};

/// How high the strips are a picture is drawn in, in its own pixels.
const STRIP: u32 = 64;

/// A picture as the window draws it: in strips, each handed to the graphics only as it comes into
/// view, since a whole one at once takes longer than a frame has.
pub struct Picture {
    height: u32,
    strips: Vec<Arc<RenderImage>>,
}

impl Picture {
    /// Reads a PNG file, or no more than its first `rows`, off the window's thread.
    pub fn read(file: &[u8], rows: Option<u32>) -> Option<Arc<Self>> {
        let mut pixels = in_srgb(file)?;
        // GPUI's images are blue first.
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        let (width, height) = pixels.dimensions();
        let height = rows.map_or(height, |rows| rows.clamp(1, height));
        let strips = (0..height.div_ceil(STRIP))
            .map(|at| {
                let top = at * STRIP;
                let strip = crop_imm(&pixels, 0, top, width, STRIP.min(height - top));
                let frame = Frame::new(strip.to_image());
                Arc::new(RenderImage::new(smallvec::smallvec![frame]))
            })
            .collect();
        Some(Arc::new(Self { height, strips }))
    }

    /// Where strip `at` begins in `bounds`, on a whole pixel of the display, so that it meets the
    /// one before.
    fn edge(&self, at: usize, bounds: &Bounds<Pixels>, scale: f32) -> Pixels {
        let share = (at as u32 * STRIP).min(self.height) as f32 / self.height as f32;
        let down = bounds.origin.y + bounds.size.height * share;
        px((down.as_f32() * scale).round() / scale)
    }

    fn paint(&self, bounds: Bounds<Pixels>, corners: Corners<Pixels>, window: &mut Window) {
        let (scale, shown) = (window.scale_factor(), window.content_mask().bounds);
        let last = self.strips.len().saturating_sub(1);
        for (at, strip) in self.strips.iter().enumerate() {
            let part = Bounds::from_corners(
                point(bounds.left(), self.edge(at, &bounds, scale)),
                point(bounds.right(), self.edge(at + 1, &bounds, scale)),
            );
            if !part.intersects(&shown) {
                continue;
            }
            let (above, below) = (at > 0, at < last);
            let own = |corner: Pixels, within: bool| if within { px(0.) } else { corner };
            let corners = Corners {
                top_left: own(corners.top_left, above),
                top_right: own(corners.top_right, above),
                bottom_right: own(corners.bottom_right, below),
                bottom_left: own(corners.bottom_left, below),
            };
            // One that cannot be drawn leaves its place as it is.
            let _ = window.paint_image(part, part, corners, strip.clone(), 0, false);
        }
    }

    /// Takes it from the graphics, once nothing draws it any more.
    pub fn let_go(&self, cx: &mut App) {
        for strip in &self.strips {
            cx.drop_image(strip.clone(), None);
        }
    }
}

/// Draws a picture over all of what holds it, rounded at the corners.
pub fn picture(picture: &Arc<Picture>, corners: Corners<Pixels>) -> impl IntoElement + use<> {
    let picture = picture.clone();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| picture.paint(bounds, corners, window),
    )
    .size_full()
}

/// Covers all of what holds it with an image, whose middle shows where the two are shaped otherwise, cut by
/// the round corners of the boxes around it.
pub fn covers(image: &Arc<RenderImage>) -> impl IntoElement + use<> {
    let image = image.clone();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let own = image.size(0);
            let [wide, high] = [own.width, own.height].map(|length| length.0.max(1) as f32);
            let (across, down) = (bounds.size.width / wide, bounds.size.height / high);
            let times = across.max(down);
            let whole = size(times * wide, times * high);
            let whole = Bounds::centered_at(bounds.center(), whole);
            let (seen, corners) = clipped(bounds, Corners::default());
            // One that cannot be drawn leaves its place as it is.
            let _ = window.paint_image(seen, whole, corners, image.clone(), 0, false);
        },
    )
    .size_full()
}

/// The pixels of an image file of any size, upright.
pub fn in_srgb(file: &[u8]) -> Option<RgbaImage> {
    let reader = ImageReader::new(Cursor::new(file));
    let mut reader = reader.with_guessed_format().ok()?;
    reader.no_limits();
    let mut decoder = reader.into_decoder().ok()?;
    let profile = decoder.icc_profile().ok().flatten();
    // How the camera was held.
    let turned = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(turned) = turned {
        image.apply_orientation(turned);
    }
    let pixels = image.into_rgba8();
    // One nobody can read says nothing.
    let converted = profile.and_then(|profile| {
        let from = ColorProfile::new_from_slice(&profile).ok()?;
        let into = ColorProfile::new_srgb();
        let options = TransformOptions::default();
        let transform = from
            .create_transform_8bit(Layout::Rgba, &into, Layout::Rgba, options)
            .ok()?;
        let mut converted = vec![0; pixels.len()];
        transform.transform(&pixels, &mut converted).ok()?;
        RgbaImage::from_raw(pixels.width(), pixels.height(), converted)
    });
    Some(converted.unwrap_or(pixels))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};

    fn png(pixel: [u8; 4], profile: Option<Vec<u8>>) -> Vec<u8> {
        let mut file = Vec::new();
        let mut encoder = PngEncoder::new(&mut file);
        if let Some(profile) = profile {
            encoder.set_icc_profile(profile).unwrap();
        }
        encoder
            .write_image(&pixel, 1, 1, ExtendedColorType::Rgba8)
            .unwrap();
        file
    }

    #[test]
    fn strips_meet_and_cover_the_whole() {
        let mut file = Vec::new();
        let (wide, high) = (3, 150);
        PngEncoder::new(&mut file)
            .write_image(
                &vec![200; 3 * 150 * 4],
                wide,
                high,
                ExtendedColorType::Rgba8,
            )
            .unwrap();
        let picture = Picture::read(&file, Some(100)).unwrap();
        assert_eq!((picture.height, picture.strips.len()), (100, 2));
        let picture = Picture::read(&file, Some(1000)).unwrap();
        assert_eq!((picture.height, picture.strips.len()), (150, 3));
        let bounds = Bounds::new(point(px(10.), px(20.3)), size(px(3.), px(101.)));
        let edges: Vec<f32> = (0..4)
            .map(|at| picture.edge(at, &bounds, 1.5).as_f32() * 1.5)
            .collect();
        assert_eq!(edges, [30., 95., 160., 182.]);
    }

    #[test]
    fn colors_of_a_wider_kind_come_out_as_srgb() {
        let is_near = |file: Vec<u8>, want: [u8; 4]| {
            let got = in_srgb(&file).unwrap().get_pixel(0, 0).0;
            let near = got
                .iter()
                .zip(want)
                .all(|(got, want)| got.abs_diff(want) <= 1);
            assert!(near, "{got:?} for {want:?}");
        };
        let wide = ColorProfile::new_display_p3().encode().unwrap();
        // sRGB's lime, written with Display P3's primaries as a phone writes it.
        is_near(
            png([203, 231, 150, 255], Some(wide.clone())),
            [196, 232, 140, 255],
        );
        is_near(png([128, 128, 128, 40], Some(wide)), [128, 128, 128, 40]);
        // What says nothing, or nothing anybody can read, is sRGB.
        is_near(png([196, 232, 140, 255], None), [196, 232, 140, 255]);
        is_near(
            png([196, 232, 140, 255], Some(vec![1, 2, 3])),
            [196, 232, 140, 255],
        );
        assert!(in_srgb(b"no picture").is_none());
    }
}
