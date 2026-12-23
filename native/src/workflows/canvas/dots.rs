//! The dotted ground a graph lies on: a dot at every eighteenth pixel of the graph, moving and
//! growing with it. There are thousands of them in sight, tens of thousands once it is zoomed out,
//! so they are drawn once into a small picture that repeats without a seam.
use super::pen::Pen;
use gpui_kit::{Bounds, Corners, Hsla, RenderImage, Rgba, Window, point, px, size};
use image::{Frame, RgbaImage};
use std::sync::Arc;

/// How far apart the dots are in the graph, and how large.
const GAP: f64 = 18.0;
const DOT: f64 = 1.6;
/// The largest side of the picture that repeats, in the display's pixels.
const SIDE: f64 = 256.0;
/// A dot between the display's pixels is drawn at one of so many places along each side of one.
const PLACES: f64 = 4.0;
/// How many of the pictures drawn last are kept, as many as moving at one zoom takes.
const KEPT: usize = 16;

#[derive(Clone, Copy, PartialEq)]
struct Kind {
    gap: f64,
    dot: f64,
    /// Where the dots stand between the pixels, in so many `PLACES`.
    phase: (u8, u8),
    color: Hsla,
}

struct Tile {
    kind: Kind,
    side: u32,
    picture: Arc<RenderImage>,
}

#[derive(Default)]
pub struct Dots {
    tiles: Vec<Tile>,
}

/// How many gaps the picture that repeats holds, and its side in whole pixels: as many as come
/// closest to whole ones.
fn period(gap: f64) -> (u32, u32) {
    let most = (SIDE / gap).floor().max(1.0) as u32;
    let off = |count: &u32| {
        let side = f64::from(*count) * gap;
        ((side - side.round()).abs() * 1e6) as i64
    };
    // The largest of those as close.
    let count = (1..=most).rev().min_by_key(off).unwrap_or(1);
    let side = (f64::from(count) * gap).round().max(1.0) as u32;
    (count, side)
}

/// How much of the pixel at (`x`, `y`) a disk of `radius` around `at` covers, as a browser has it: by
/// how far the pixel's middle is from the disk's edge, which shows small ones a little larger.
fn covered(x: f64, y: f64, at: (f64, f64), radius: f64) -> f64 {
    let away = (x + 0.5 - at.0).hypot(y + 0.5 - at.1);
    (radius + 0.5 - away).clamp(0.0, 1.0)
}

impl Tile {
    fn new(kind: Kind) -> Self {
        let (count, side) = period(kind.gap);
        let spread = f64::from(side) / f64::from(count);
        let radius = kind.dot / 2.0;
        // A dot's own pixels, from the one its middle is in.
        let reach = radius.ceil() as i64 + 1;
        let phase = |place: u8| f64::from(place) / PLACES;
        let mut shares = vec![0.0_f64; (side * side) as usize];
        let wrap = |at: i64| at.rem_euclid(i64::from(side)) as usize;
        for row in 0..count {
            for column in 0..count {
                let at = (
                    f64::from(column) * spread + phase(kind.phase.0),
                    f64::from(row) * spread + phase(kind.phase.1),
                );
                let (x0, y0) = (at.0.floor() as i64, at.1.floor() as i64);
                for y in y0 - reach..=y0 + reach {
                    for x in x0 - reach..=x0 + reach {
                        let share = covered(x as f64, y as f64, at, radius);
                        if share > 0.0 {
                            shares[wrap(y) * side as usize + wrap(x)] += share;
                        }
                    }
                }
            }
        }
        let color = Rgba::from(kind.color);
        let byte = |part: f64| (part.clamp(0.0, 1.0) * 255.0).round() as u8;
        // Blue first, as the window takes pictures.
        let [b, g, r] = [color.b, color.g, color.r].map(|part| byte(f64::from(part)));
        let alpha = f64::from(color.a);
        let bytes = shares
            .iter()
            .flat_map(|share| [b, g, r, byte(share * alpha)]);
        let buffer = RgbaImage::from_raw(side, side, bytes.collect()).unwrap_or_default();
        Self {
            kind,
            side,
            picture: Arc::new(RenderImage::new(smallvec::smallvec![Frame::new(buffer)])),
        }
    }
}

impl Dots {
    /// Paints the dots of what `pen` shows.
    pub fn paint(&mut self, pen: &Pen, color: Hsla, window: &mut Window) {
        let scale = f64::from(window.scale_factor());
        let unit = pen.view.zoom * scale;
        let origin = [pen.origin.x, pen.origin.y].map(|at| f64::from(at) * scale);
        let first = [
            origin[0] + pen.view.x * scale,
            origin[1] + pen.view.y * scale,
        ];
        // Where the graph's own corner lies between the pixels, in the nearest place there is.
        let place = first.map(|at| (at * PLACES).round() / PLACES);
        let whole = place.map(f64::floor);
        let phase = [0, 1].map(|side| ((place[side] - whole[side]) * PLACES) as u8);
        let kind = Kind {
            gap: GAP * unit,
            dot: DOT * unit,
            phase: (phase[0], phase[1]),
            color,
        };
        let known = self.tiles.iter().position(|tile| tile.kind == kind);
        let tile = match known {
            Some(at) => self.tiles.remove(at),
            None => Tile::new(kind),
        };
        let side = f64::from(tile.side);
        let clip = pen.clip;
        let edges = [clip.left(), clip.top()].map(|at| f64::from(at) * scale);
        let ends = [clip.right(), clip.bottom()].map(|at| f64::from(at) * scale);
        // Each picture stands at the pixel its gaps come to, so that no part of a pixel adds up over
        // the ones before it and the dots stay with the graph.
        let along = f64::from(period(kind.gap).0) * kind.gap;
        let places = |axis: usize| {
            let first = ((edges[axis] - whole[axis] - 1.0) / along).floor();
            let from = whole[axis];
            (0..)
                .map(move |step| from + ((first + f64::from(step)) * along).round())
                .take_while(move |at| *at < ends[axis])
        };
        let logical = |at: f64| px((at / scale) as f32);
        for y in places(1) {
            for x in places(0) {
                let extent = size(logical(side), logical(side));
                let bounds = Bounds::new(point(logical(x), logical(y)), extent);
                let picture = tile.picture.clone();
                // Without its picture the ground is plain.
                let _ = window.paint_image(bounds, bounds, Corners::default(), picture, 0, false);
            }
        }
        self.tiles.insert(0, tile);
        for old in self.tiles.drain(KEPT.min(self.tiles.len())..) {
            let _ = window.drop_image(old.picture);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_repeats_without_a_seam() {
        for zoom in [0.15, 0.4337, 0.65, 0.8765, 1.0, 1.149, 1.75] {
            for scale in [1.0, 1.25, 1.5, 2.0] {
                let gap = GAP * zoom * scale;
                let (count, side) = period(gap);
                let off = (f64::from(count) * gap - f64::from(side)).abs();
                assert!(off <= 0.13, "{off} off at {zoom} × {scale}");
                assert!(f64::from(side) <= SIDE + 1.0);
            }
        }
    }

    #[test]
    fn a_dot_covers_as_much_as_it_is_large() {
        let kind = Kind {
            gap: 20.0,
            dot: 3.0,
            phase: (2, 1),
            color: gpui_kit::white(),
        };
        let tile = Tile::new(kind);
        let bytes = tile.picture.as_bytes(0).unwrap();
        let shown: f64 = bytes
            .chunks(4)
            .map(|pixel| f64::from(pixel[3]) / 255.0)
            .sum();
        let (count, _) = period(kind.gap);
        let each = shown / f64::from(count * count);
        let disk = std::f64::consts::PI * 1.5 * 1.5;
        assert!(each > disk && each < disk * 1.1, "{each} of {disk}");
    }
}
