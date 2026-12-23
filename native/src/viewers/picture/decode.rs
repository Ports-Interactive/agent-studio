//! Pictures out of their files: their pixels as the window draws them, blue first, in sRGB and upright
//! as the file says. All of it works through large pictures on every core, and none of it on the
//! window's thread.
use super::levels::{Picture, side};
use image::{
    AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader,
    codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder},
    metadata::{LoopCount, Orientation},
};
use moxcms::{ColorProfile, Layout, TransformExecutor, TransformOptions};
use rayon::prelude::*;
use std::{io::Cursor, sync::Arc, time::Duration};
use zune_jpeg::{
    JpegDecoder, JpegScale,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

/// Pixels, four bytes each: blue, green, red and how much of them shows.
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    /// Nothing shows through any of it.
    pub opaque: bool,
    pub bgra: Vec<u8>,
}

/// What a file that cannot be read as a picture says, as a model's does.
const UNREADABLE: &str = "This image could not be opened.";
/// How many bytes one thread works through at a time.
const PART: usize = 1 << 18;

/// Which half of a picture of this size is fine enough (`levels.rs`).
pub trait Enough: Fn((u32, u32)) -> usize {}

impl<F: Fn((u32, u32)) -> usize> Enough for F {}

/// Reads a picture, no finer than `enough` says once its size is known.
pub fn read(file: &[u8], enough: impl Enough) -> Result<Picture, String> {
    let format = image::guess_format(file).map_err(|_| UNREADABLE)?;
    let jpeg = (format == ImageFormat::Jpeg).then(|| read_jpeg(file, &enough));
    if let Some(Some(picture)) = jpeg {
        return Ok(picture);
    }
    let whole = read_any(file, format).ok_or(UNREADABLE)?;
    let size = (whole.width, whole.height);
    Ok(Picture::new(size, 0, whole, enough(size)))
}

/// A JPEG, decoded at a half, a quarter or an eighth of its size where no more is asked for.
fn read_jpeg(file: &[u8], enough: &impl Enough) -> Option<Picture> {
    let options = DecoderOptions::default()
        .set_strict_mode(false)
        .set_max_width(usize::MAX)
        .set_max_height(usize::MAX)
        .jpeg_set_out_colorspace(ColorSpace::BGRA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(file), options);
    decoder.decode_headers().ok()?;
    let (width, height) = decoder.dimensions()?;
    let (width, height) = (width as u32, height as u32);
    let profile = decoder.icc_profile();
    let turn = decoder
        .exif()
        .and_then(|exif| Orientation::from_exif_chunk(exif))
        .unwrap_or(Orientation::NoTransforms);
    let size = if is_sideways(turn) {
        (height, width)
    } else {
        (width, height)
    };
    let first = enough(size);
    let level = first.min(3);
    let scale = [JpegScale::Half, JpegScale::Quarter, JpegScale::Eighth];
    let scaled = level.checked_sub(1).map(|at| scale[at]);
    let options = decoder.options().jpeg_set_scale(scaled);
    decoder.set_options(options);
    let mut bgra = decoder.decode().ok()?;
    let (across, down) = (side(width, level), side(height, level));
    if bgra.len() != across as usize * down as usize * 4 {
        return None;
    }
    if let Some(convert) = profile.as_deref().and_then(converter) {
        // The conversion reads red first.
        swap(&mut bgra);
        convert_all(&mut bgra, &*convert);
        swap(&mut bgra);
    }
    let pixels = Pixels {
        width: across,
        height: down,
        opaque: true,
        bgra,
    };
    Some(Picture::new(size, level, turned(pixels, turn), first))
}

fn read_any(file: &[u8], format: ImageFormat) -> Option<Pixels> {
    let mut reader = ImageReader::with_format(Cursor::new(file), format);
    // The library stops at half a gigabyte by itself.
    reader.no_limits();
    let mut decoder = reader.into_decoder().ok()?;
    let profile = decoder.icc_profile().ok().flatten();
    let turn = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let image = DynamicImage::from_decoder(decoder).ok()?;
    let may_show_through = image.color().has_alpha();
    let image = image.into_rgba8();
    let (width, height) = image.dimensions();
    let mut bgra = image.into_raw();
    if let Some(convert) = profile.as_deref().and_then(converter) {
        convert_all(&mut bgra, &*convert);
    }
    swap(&mut bgra);
    let pixels = Pixels {
        width,
        height,
        opaque: !may_show_through || is_opaque(&bgra),
        bgra,
    };
    Some(turned(pixels, turn))
}

fn is_opaque(bgra: &[u8]) -> bool {
    bgra.par_chunks(PART)
        .all(|part| part.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255))
}

/// Red and blue change places.
fn swap(pixels: &mut [u8]) {
    pixels.par_chunks_mut(PART).for_each(|part| {
        for pixel in part.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
    });
}

type Convert = Arc<dyn TransformExecutor<u8> + Send + Sync>;

/// What converts the colors of `profile` to sRGB, or none for one nobody can read, which says
/// nothing, and for one that is sRGB itself.
fn converter(profile: &[u8]) -> Option<Convert> {
    let from = ColorProfile::new_from_slice(profile).ok()?;
    let into = ColorProfile::new_srgb();
    let options = TransformOptions::default();
    let convert = from
        .create_transform_8bit(Layout::Rgba, &into, Layout::Rgba, options)
        .ok()?;
    let probe: Vec<u8> = [0, 60, 128, 200, 255]
        .into_iter()
        .flat_map(|value| [[value, 40, 220, 255], [250, value, 10, 255]])
        .flatten()
        .collect();
    let mut converted = vec![0; probe.len()];
    convert.transform(&probe, &mut converted).ok()?;
    let same = probe
        .iter()
        .zip(&converted)
        .all(|(one, other)| one.abs_diff(*other) <= 1);
    (!same).then_some(convert)
}

fn convert_all(rgba: &mut [u8], convert: &(dyn TransformExecutor<u8> + Send + Sync)) {
    rgba.par_chunks_mut(PART).for_each_init(
        || vec![0; PART],
        |converted, part| {
            let converted = &mut converted[..part.len()];
            if convert.transform(part, converted).is_ok() {
                part.copy_from_slice(converted);
            }
        },
    );
}

fn is_sideways(turn: Orientation) -> bool {
    matches!(
        turn,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    )
}

/// `pixels` upright, as a photo's file says it was held.
fn turned(pixels: Pixels, turn: Orientation) -> Pixels {
    if turn == Orientation::NoTransforms {
        return pixels;
    }
    let (wide, high) = (pixels.width as usize, pixels.height as usize);
    let (width, height) = if is_sideways(turn) {
        (high, wide)
    } else {
        (wide, high)
    };
    let from = pixels.bgra.as_chunks::<4>().0;
    let mut bgra = vec![0; pixels.bgra.len()];
    bgra.par_chunks_mut(width.max(1) * 4)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (column, line) = match turn {
                    Orientation::NoTransforms => (x, y),
                    Orientation::Rotate90 => (y, high - 1 - x),
                    Orientation::Rotate180 => (wide - 1 - x, high - 1 - y),
                    Orientation::Rotate270 => (wide - 1 - y, x),
                    Orientation::FlipHorizontal => (wide - 1 - x, y),
                    Orientation::FlipVertical => (x, high - 1 - y),
                    Orientation::Rotate90FlipH => (y, x),
                    Orientation::Rotate270FlipH => (wide - 1 - y, high - 1 - x),
                };
                *pixel = from[line * wide + column];
            }
        });
    Pixels {
        width: width as u32,
        height: height as u32,
        bgra,
        ..pixels
    }
}

/// One frame of a picture that moves, and how long it shows.
pub struct Frame {
    pub picture: Picture,
    pub shows: Duration,
}

/// How often a picture that moves plays, or none for ever.
pub type Plays = Option<u32>;

/// How often a browser plays a GIF: once unless it asks to be repeated, and then as often again.
fn gif_plays(file: &[u8]) -> Plays {
    let names: [&[u8]; 2] = [b"NETSCAPE2.0", b"ANIMEXTS1.0"];
    let asks = file
        .windows(11)
        .position(|name| names.contains(&name))
        .and_then(|at| file.get(at + 11..at + 15));
    match asks {
        Some([3, 1, 0, 0]) => None,
        Some([3, 1, low, high]) => Some(u32::from(u16::from_le_bytes([*low, *high])) + 1),
        _ => Some(1),
    }
}

/// The frames of a picture that moves, once through, or none for one that stands still. Each is made
/// no finer than its level `first` as it is asked for.
pub fn frames(
    file: &Arc<[u8]>,
    first: usize,
) -> Option<(Plays, impl Iterator<Item = Frame> + use<>)> {
    let file = Cursor::new(file.clone());
    let format = image::guess_format(file.get_ref()).ok()?;
    let counted = |count: LoopCount| match count {
        LoopCount::Infinite => None,
        LoopCount::Finite(times) => Some(times.get()),
    };
    let (plays, frames) = match format {
        ImageFormat::Gif => {
            let plays = gif_plays(file.get_ref());
            (plays, GifDecoder::new(file).ok()?.into_frames())
        }
        ImageFormat::WebP => {
            let decoder = WebPDecoder::new(file).ok()?;
            if !decoder.has_animation() {
                return None;
            }
            (counted(decoder.loop_count()), decoder.into_frames())
        }
        ImageFormat::Png => {
            let decoder = PngDecoder::new(file).ok()?;
            if !decoder.is_apng().ok()? {
                return None;
            }
            let decoder = decoder.apng().ok()?;
            (counted(decoder.loop_count()), decoder.into_frames())
        }
        _ => return None,
    };
    // A frame that cannot be read ends it, as a browser stops at one.
    let frames = frames.map_while(Result::ok).map(move |frame| {
        let shows = Duration::from(frame.delay());
        let image = frame.into_buffer();
        let (width, height) = image.dimensions();
        let mut bgra = image.into_raw();
        swap(&mut bgra);
        let whole = Pixels {
            width,
            height,
            opaque: is_opaque(&bgra),
            bgra,
        };
        Frame {
            picture: Picture::new((width, height), 0, whole, first),
            // A browser takes one that asks for next to no time for one that names none.
            shows: match shows {
                shows if shows <= Duration::from_millis(10) => Duration::from_millis(100),
                shows => shows,
            },
        }
    });
    Some((plays, frames))
}

/// Whether a file holds a picture that moves: more than one frame.
pub fn moves(file: &Arc<[u8]>) -> bool {
    // Its second frame tells, seen as small as it can be made.
    frames(file, usize::MAX).is_some_and(|(_, mut frames)| frames.nth(1).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{
        Delay, ExtendedColorType, ImageEncoder, Rgba, RgbaImage,
        codecs::{
            gif::{GifEncoder, Repeat},
            jpeg::JpegEncoder,
            png::PngEncoder,
        },
    };

    fn png(image: &RgbaImage, profile: Option<Vec<u8>>) -> Vec<u8> {
        let mut file = Vec::new();
        let mut encoder = PngEncoder::new(&mut file);
        if let Some(profile) = profile {
            encoder.set_icc_profile(profile).unwrap();
        }
        let (width, height) = image.dimensions();
        encoder
            .write_image(image.as_raw(), width, height, ExtendedColorType::Rgba8)
            .unwrap();
        file
    }

    /// A photo whose left half is red and right half blue, with an orientation, `exif`, or none.
    fn jpeg(width: u32, height: u32, exif: Option<u8>) -> Vec<u8> {
        let image = image::RgbImage::from_fn(width, height, |x, _| {
            image::Rgb(if x < width / 2 {
                [200, 20, 20]
            } else {
                [20, 20, 200]
            })
        });
        let mut file = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(&mut file, 95);
        if let Some(turn) = exif {
            let entry = [0x12, 1, 3, 0, 1, 0, 0, 0, turn, 0, 0, 0];
            let mut chunk = b"II*\0\x08\0\0\0\x01\0".to_vec();
            chunk.extend(entry);
            chunk.extend([0; 4]);
            encoder.set_exif_metadata(chunk).unwrap();
        }
        encoder.encode_image(&image).unwrap();
        file
    }

    /// The color at a share of the picture's width and height, red first.
    fn color(picture: &Picture, across: f32, down: f32) -> [u8; 4] {
        let level = &picture.levels()[0];
        let at = |share: f32, length: u32| ((share * length as f32) as u32).min(length - 1);
        let [b, g, r, a] = level.pixel(at(across, level.width), at(down, level.height));
        [r, g, b, a]
    }

    #[track_caller]
    fn near(got: [u8; 4], want: [u8; 4], by: u8) {
        let close = got
            .iter()
            .zip(want)
            .all(|(got, want)| got.abs_diff(want) <= by);
        assert!(close, "{got:?} for {want:?}");
    }

    #[test]
    fn colors_of_a_wider_kind_come_out_as_srgb() {
        let one = |pixel: [u8; 4], profile: Option<Vec<u8>>| {
            let file = png(&RgbaImage::from_pixel(1, 1, Rgba(pixel)), profile);
            color(&read(&file, |_| 0).unwrap(), 0., 0.)
        };
        let wide = ColorProfile::new_display_p3().encode().unwrap();
        // sRGB's lime, written with Display P3's primaries as a phone writes it.
        near(
            one([203, 231, 150, 255], Some(wide)),
            [196, 232, 140, 255],
            1,
        );
        let own = ColorProfile::new_srgb().encode().unwrap();
        near(
            one([196, 232, 140, 255], Some(own)),
            [196, 232, 140, 255],
            0,
        );
        // What says nothing, or nothing anybody can read, is sRGB.
        near(one([196, 232, 140, 40], None), [196, 232, 140, 40], 0);
        near(
            one([196, 232, 140, 255], Some(vec![1, 2, 3])),
            [196, 232, 140, 255],
            0,
        );
        assert_eq!(
            read(b"no picture", |_| 0).err().as_deref(),
            Some(UNREADABLE)
        );
    }

    #[test]
    fn a_photo_is_read_at_the_size_it_shows_at() {
        let file = jpeg(803, 601, None);
        let sizes = |first| {
            let picture = read(&file, |_| first).unwrap();
            assert_eq!(picture.size(), (803, 601));
            assert_eq!(picture.first(), first.min(picture.last()));
            assert!(picture.is_opaque());
            near(color(&picture, 0.25, 0.5), [200, 20, 20, 255], 8);
            near(color(&picture, 0.75, 0.5), [20, 20, 200, 255], 8);
            let finest = &picture.levels()[0];
            (finest.width, finest.height)
        };
        assert_eq!(sizes(0), (803, 601));
        assert_eq!(sizes(1), (402, 301));
        assert_eq!(sizes(3), (101, 76));
        // What a JPEG cannot be decoded at is made smaller after.
        assert_eq!(sizes(5), (26, 19));
    }

    #[test]
    fn a_photo_stands_as_it_was_held() {
        for (exif, across) in [(1, 0.1), (3, 0.9)] {
            let picture = read(&jpeg(64, 32, Some(exif)), |_| 0).unwrap();
            assert_eq!(picture.size(), (64, 32));
            near(color(&picture, across, 0.5), [200, 20, 20, 255], 10);
        }
        // Held sideways: its left half is above, or below.
        for (exif, down) in [(6, 0.1), (8, 0.9), (5, 0.1), (7, 0.9)] {
            let picture = read(&jpeg(64, 32, Some(exif)), |_| 0).unwrap();
            assert_eq!(picture.size(), (32, 64), "{exif}");
            near(color(&picture, 0.5, down), [200, 20, 20, 255], 10);
        }
    }

    #[test]
    fn every_turn_puts_the_corners_where_it_should() {
        // 1 2 over 3 4 over 5 6.
        let corners = |turn| {
            let bgra = (1..=6u8).flat_map(|at| [at, 0, 0, 255]).collect();
            let pixels = Pixels {
                width: 2,
                height: 3,
                opaque: true,
                bgra,
            };
            let turned = turned(pixels, turn);
            let row = turned.width as usize;
            let read: Vec<u8> = turned.bgra.iter().step_by(4).copied().collect();
            read.chunks(row).map(<[u8]>::to_vec).collect::<Vec<_>>()
        };
        assert_eq!(corners(Orientation::Rotate90), [[5, 3, 1], [6, 4, 2]]);
        assert_eq!(corners(Orientation::Rotate270), [[2, 4, 6], [1, 3, 5]]);
        assert_eq!(corners(Orientation::Rotate180), [[6, 5], [4, 3], [2, 1]]);
        assert_eq!(
            corners(Orientation::FlipHorizontal),
            [[2, 1], [4, 3], [6, 5]]
        );
        assert_eq!(corners(Orientation::FlipVertical), [[5, 6], [3, 4], [1, 2]]);
        assert_eq!(corners(Orientation::Rotate90FlipH), [[1, 3, 5], [2, 4, 6]]);
        assert_eq!(corners(Orientation::Rotate270FlipH), [[6, 4, 2], [5, 3, 1]]);
    }

    fn gif(shows: &[u16], repeat: Option<Repeat>) -> Arc<[u8]> {
        let mut file = Vec::new();
        let mut encoder = GifEncoder::new(&mut file);
        if let Some(repeat) = repeat {
            encoder.set_repeat(repeat).unwrap();
        }
        for (at, shows) in shows.iter().enumerate() {
            let image = RgbaImage::from_pixel(8, 4, Rgba([at as u8 * 100, 0, 0, 255]));
            let delay = Delay::from_numer_denom_ms(u32::from(*shows), 1);
            encoder
                .encode_frame(image::Frame::from_parts(image, 0, 0, delay))
                .unwrap();
        }
        drop(encoder);
        file.into()
    }

    #[test]
    fn a_picture_that_moves_shows_each_frame_for_its_time() {
        let file = gif(&[50, 0, 200], Some(Repeat::Infinite));
        assert!(moves(&file));
        let (plays, frames) = frames(&file, 0).unwrap();
        assert_eq!(plays, None);
        let frames: Vec<Frame> = frames.collect();
        let shows = frames.iter().map(|frame| frame.shows.as_millis());
        assert_eq!(shows.collect::<Vec<_>>(), [50, 100, 200]);
        assert_eq!(color(&frames[2].picture, 0., 0.), [200, 0, 0, 255]);
        let plays = |repeat| super::frames(&gif(&[50, 50], repeat), 0).unwrap().0;
        assert_eq!(plays(Some(Repeat::Finite(2))), Some(3));
        assert_eq!(plays(None), Some(1));
        // One frame stands still, and so does a photo.
        assert!(!moves(&gif(&[50], None)));
        assert!(!moves(&jpeg(8, 8, None).into()));
        let still = png(&RgbaImage::from_pixel(2, 2, Rgba([1, 2, 3, 255])), None);
        assert!(!moves(&still.into()));
    }
}

#[cfg(test)]
mod pace {
    use super::*;
    use image::{ImageEncoder, codecs::jpeg::JpegEncoder};
    use std::time::Instant;

    /// How long a photo of 24 megapixels takes: `cargo test … how_long -- --ignored --nocapture`.
    #[test]
    #[ignore = "it measures"]
    fn how_long_a_photo_of_24_megapixels_takes() {
        let (wide, high) = (6000, 4000);
        let image = image::RgbImage::from_fn(wide, high, |x, y| {
            let wave = ((x as f32 / 37.).sin() + (y as f32 / 53.).cos()) * 60. + 128.;
            image::Rgb([wave as u8, (x * 255 / wide) as u8, ((x ^ y) & 255) as u8])
        });
        let mut file = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(&mut file, 90);
        let wide_colors = ColorProfile::new_display_p3().encode().unwrap();
        encoder.set_icc_profile(wide_colors).unwrap();
        encoder.encode_image(&image).unwrap();
        println!("{} MB as JPEG", file.len() / 1_000_000);
        for first in [0, 1, 3] {
            for _ in 0..3 {
                let began = Instant::now();
                let picture = read(&file, |_| first).unwrap();
                println!(
                    "half {first}: {:?}, {} MB",
                    began.elapsed(),
                    picture.bytes() >> 20
                );
            }
        }
    }
}
