//! A picture in halves of itself, as a browser's graphics keep one: what shows it small draws from a
//! half that is hardly larger than the room it has, so that nothing of it flickers or costs more than
//! what is seen. Each is cut into tiles, which the graphics take one at a time.
use super::decode::Pixels;
use gpui_kit::RenderImage;
use image::RgbaImage;
use rayon::prelude::*;
use smallvec::smallvec;
use std::{
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

/// How long a tile's sides are. Around it lies a pixel of each neighbour, which the graphics mix with
/// its own at the edge, or at the picture's own edge the last one again, and all of it fits a quarter
/// of one of GPUI's textures.
pub const TILE: u32 = 510;
/// The last half is no longer than this.
const SMALLEST: u32 = 32;

/// How long a side is in level `level`: half as long in each as in the one before, and never less
/// than what it covers.
pub fn side(length: u32, level: usize) -> u32 {
    let by = 1u64 << level.min(32);
    (u64::from(length).div_ceil(by) as u32).max(1)
}

/// A piece of a level, as the graphics hold it.
pub struct Tile {
    pub image: Arc<RenderImage>,
    /// Which of the level's columns and rows it is.
    pub columns: Range<u32>,
    pub rows: Range<u32>,
    /// Those `image` holds, with what lies around its own, which begins before the first.
    pub outer: [Range<i32>; 2],
    /// The last frame that drew it (`draw.rs`).
    pub drawn: AtomicU64,
}

/// One half of a picture.
pub struct Level {
    pub width: u32,
    pub height: u32,
    pub tiles: Vec<Tile>,
}

impl Level {
    fn new(pixels: &Pixels) -> Self {
        let (width, height) = (pixels.width, pixels.height);
        let many = width.div_ceil(TILE);
        let count = many * height.div_ceil(TILE);
        let tiles = (0..count)
            .into_par_iter()
            .map(|at| {
                let along = |place: u32, length: u32| {
                    let from = place * TILE;
                    let inner = from..(from + TILE).min(length);
                    let outer = inner.start as i32 - 1..inner.end as i32 + 1;
                    (inner, outer)
                };
                let (columns, across) = along(at % many, width);
                let (rows, down) = along(at / many, height);
                Tile {
                    image: Arc::new(cut(pixels, &across, &down)),
                    columns,
                    rows,
                    outer: [across, down],
                    drawn: AtomicU64::new(0),
                }
            })
            .collect();
        Self {
            width,
            height,
            tiles,
        }
    }

    /// The tile that holds a pixel, and where in its bytes that is.
    fn find(&self, x: u32, y: u32) -> (&Tile, usize) {
        let columns = self.width.div_ceil(TILE);
        let tile = &self.tiles[(y / TILE * columns + x / TILE) as usize];
        let [across, down] = &tile.outer;
        let (x, y) = (x as i32 - across.start, y as i32 - down.start);
        (tile, (y as usize * across.len() + x as usize) * 4)
    }

    /// The pixel at `x`, `y`, blue first.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let (tile, at) = self.find(x, y);
        let bytes = tile.image.as_bytes(0).unwrap_or_default();
        bytes
            .get(at..at + 4)
            .and_then(|pixel| pixel.try_into().ok())
            .unwrap_or_default()
    }

    fn bytes(&self) -> usize {
        self.width as usize * self.height as usize * 4
    }
}

fn rendered(width: u32, height: u32, bgra: Vec<u8>) -> RenderImage {
    let image = RgbaImage::from_raw(width, height, bgra).unwrap_or_default();
    RenderImage::new(smallvec![image::Frame::new(image)])
}

fn cut(pixels: &Pixels, columns: &Range<i32>, rows: &Range<i32>) -> RenderImage {
    let (wide, high) = (pixels.width as i32, pixels.height as i32);
    let source = pixels.bgra.as_chunks::<4>().0;
    let within = columns.start.max(0) as usize..columns.end.min(wide) as usize;
    let mut bgra = Vec::with_capacity(columns.len() * rows.len() * 4);
    for y in rows.clone() {
        let line = &source[(y.clamp(0, high - 1) * wide) as usize..][..wide as usize];
        if columns.start < 0 {
            bgra.extend_from_slice(&line[0]);
        }
        bgra.extend_from_slice(line[within.clone()].as_flattened());
        if columns.end > wide {
            bgra.extend_from_slice(&line[line.len() - 1]);
        }
    }
    rendered(columns.len() as u32, rows.len() as u32, bgra)
}

/// Pixels half as wide and half as high, each the mean of the four it stands for.
fn halved(from: &Pixels) -> Pixels {
    let (width, height) = (side(from.width, 1), side(from.height, 1));
    let mut bgra = vec![0; width as usize * height as usize * 4];
    let source = from.bgra.as_chunks::<4>().0;
    let (wide, high) = (from.width as usize, from.height as usize);
    bgra.par_chunks_mut(width as usize * 4)
        .enumerate()
        .for_each(|(y, row)| {
            let above = &source[y * 2 * wide..][..wide];
            let below = &source[(y * 2 + 1).min(high - 1) * wide..][..wide];
            let row = row.as_chunks_mut::<4>().0;
            let pairs = above.chunks(2).zip(below.chunks(2));
            for (pixel, (above, below)) in row.iter_mut().zip(pairs) {
                let four = [
                    above[0],
                    above[above.len() - 1],
                    below[0],
                    below[below.len() - 1],
                ];
                *pixel = if from.opaque {
                    let mean = |channel: usize| {
                        let sum: u32 = four.iter().map(|one| u32::from(one[channel])).sum();
                        ((sum + 2) / 4) as u8
                    };
                    [mean(0), mean(1), mean(2), 255]
                } else {
                    mixed(&four)
                };
            }
        });
    Pixels {
        width,
        height,
        bgra,
        opaque: from.opaque,
    }
}

/// The mean of pixels of which some show through: each color counts as much as it shows.
fn mixed(pixels: &[[u8; 4]]) -> [u8; 4] {
    let shows: u32 = pixels.iter().map(|pixel| u32::from(pixel[3])).sum();
    if shows == 0 {
        return [0; 4];
    }
    let mean = |channel: usize| {
        let sum: u32 = pixels
            .iter()
            .map(|pixel| u32::from(pixel[channel]) * u32::from(pixel[3]))
            .sum();
        ((sum + shows / 2) / shows) as u8
    };
    let count = pixels.len() as u32;
    [
        mean(0),
        mean(1),
        mean(2),
        ((shows + count / 2) / count) as u8,
    ]
}

/// Gives what does not show at all the color of what shows beside it. The graphics mix the colors of
/// neighbours without asking how much of each shows, and would draw a dark line around a picture cut
/// out of its background.
fn bled(pixels: &mut Pixels) {
    if pixels.opaque {
        return;
    }
    let (wide, high) = (pixels.width as usize, pixels.height as usize);
    let from = pixels.bgra.clone();
    let from = from.as_chunks::<4>().0;
    pixels
        .bgra
        .par_chunks_mut(wide * 4)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                if pixel[3] != 0 {
                    continue;
                }
                let rows = y.saturating_sub(1)..=(y + 1).min(high - 1);
                let beside = rows.flat_map(|row| {
                    let columns = x.saturating_sub(1)..=(x + 1).min(wide - 1);
                    columns.map(move |column| from[row * wide + column])
                });
                let beside: smallvec::SmallVec<[[u8; 4]; 9]> = beside.collect();
                let [b, g, r, _] = mixed(&beside);
                *pixel = [b, g, r, 0];
            }
        });
}

/// A picture, or as much of it as something shows.
pub struct Picture {
    size: (u32, u32),
    first: usize,
    opaque: bool,
    levels: Vec<Arc<Level>>,
}

impl Picture {
    /// A picture of `size` from its level `at`, or finer, no finer than `first`. Works for a while:
    /// never on the window's thread.
    pub fn new(size: (u32, u32), at: usize, pixels: Pixels, first: usize) -> Self {
        let last = last(size);
        let first = first.max(at).min(last);
        let opaque = pixels.opaque;
        let mut pixels = pixels;
        for _ in at..first {
            pixels = halved(&pixels);
        }
        let mut levels = Vec::new();
        for level in first..=last {
            if level > first {
                pixels = halved(&pixels);
            }
            bled(&mut pixels);
            levels.push(Arc::new(Level::new(&pixels)));
        }
        Self {
            size,
            first,
            opaque,
            levels,
        }
    }

    /// How large it is, whole.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The finest half it holds, none halved being the first, and the smallest one.
    pub fn first(&self) -> usize {
        self.first
    }

    pub fn last(&self) -> usize {
        self.first + self.levels.len() - 1
    }

    pub fn is_opaque(&self) -> bool {
        self.opaque
    }

    /// Its halves, the finest first.
    pub fn levels(&self) -> &[Arc<Level>] {
        &self.levels
    }

    /// The half `level`, or the nearest one it holds.
    pub fn level(&self, level: usize) -> &Arc<Level> {
        &self.levels[level.clamp(self.first, self.last()) - self.first]
    }

    /// It without the halves finer than `first`, which nothing shows any more.
    pub fn coarser(&self, first: usize) -> Self {
        let first = first.clamp(self.first, self.last());
        Self {
            size: self.size,
            first,
            opaque: self.opaque,
            levels: self.levels[first - self.first..].to_vec(),
        }
    }

    /// How much memory it takes.
    pub fn bytes(&self) -> usize {
        self.levels.iter().map(|level| level.bytes()).sum()
    }
}

/// The smallest half of a picture of `size`.
pub fn last((width, height): (u32, u32)) -> usize {
    let longest = width.max(height);
    (0..32)
        .find(|level| side(longest, *level) <= SMALLEST)
        .unwrap_or(32)
}

/// The half that shows a picture `size` large in `width` by `height` pixels of the display: the
/// smallest that is no smaller than that, as a browser takes.
pub fn needed(size: (u32, u32), width: f64, height: f64) -> usize {
    let times = (f64::from(size.0) / width.max(1.)).min(f64::from(size.1) / height.max(1.));
    let level = times.max(1.).log2().floor() as usize;
    level.min(last(size))
}

/// How large the pieces are that show a picture's own pixels as squares, in pixels of theirs.
pub const CRISP: u32 = 512;

/// The piece `cell` of a picture whose own pixels show as squares, each drawn `times` wide.
pub fn crisp(level: &Level, times: u32, (column, row): (u32, u32)) -> RenderImage {
    let across = CRISP / times;
    let along = |place: u32, length: u32| {
        let from = place * across;
        from..(from + across).min(length)
    };
    let (columns, rows) = (along(column, level.width), along(row, level.height));
    let width = columns.len() * times as usize;
    let height = rows.len() * times as usize;
    let mut bgra = Vec::with_capacity(width * height * 4);
    for y in rows {
        let start = bgra.len();
        for x in columns.clone() {
            let pixel = level.pixel(x, y);
            for _ in 0..times {
                bgra.extend_from_slice(&pixel);
            }
        }
        for _ in 1..times {
            bgra.extend_from_within(start..start + width * 4);
        }
    }
    rendered(width as u32, height as u32, bgra)
}

impl Tile {
    pub fn was_drawn(&self, frame: u64) -> bool {
        self.drawn.load(Ordering::Relaxed) == frame
    }

    pub fn draws(&self, frame: u64) {
        self.drawn.store(frame, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pixels whose blue says where they are across and green where they are down.
    fn plain(width: u32, height: u32) -> Pixels {
        let bgra = (0..height)
            .flat_map(|y| (0..width).flat_map(move |x| [x as u8, y as u8, (x >> 8) as u8, 255]))
            .collect();
        Pixels {
            width,
            height,
            opaque: true,
            bgra,
        }
    }

    #[test]
    fn a_picture_is_halved_until_it_is_small() {
        assert_eq!([side(803, 0), side(803, 1), side(803, 3)], [803, 402, 101]);
        assert_eq!([side(1, 5), side(5, 40)], [1, 1]);
        assert_eq!(
            [last((6000, 4000)), last((16, 16)), last((33, 5))],
            [8, 0, 1]
        );
        let picture = Picture::new((1200, 700), 0, plain(1200, 700), 1);
        assert_eq!((picture.first(), picture.last()), (1, 6));
        let sizes = picture
            .levels()
            .iter()
            .map(|level| (level.width, level.height));
        assert_eq!(
            sizes.collect::<Vec<_>>(),
            [
                (600, 350),
                (300, 175),
                (150, 88),
                (75, 44),
                (38, 22),
                (19, 11)
            ]
        );
        let less = picture.coarser(3);
        assert_eq!(
            (less.first(), less.last(), less.size()),
            (3, 6, (1200, 700))
        );
        assert!(less.bytes() * 10 < picture.bytes());
        assert_eq!(less.level(0).width, 150, "the finest it holds");
        assert_eq!(less.level(9).width, 19);
    }

    #[test]
    fn what_shows_it_takes_the_half_that_is_no_smaller() {
        let photo = (6000, 4000);
        assert_eq!(needed(photo, 6000., 4000.), 0);
        assert_eq!(needed(photo, 9000., 6000.), 0);
        assert_eq!(needed(photo, 3001., 2001.), 0);
        assert_eq!(needed(photo, 3000., 2000.), 1);
        assert_eq!(needed(photo, 720., 480.), 3);
        assert_eq!(needed(photo, 0., 0.), 8);
    }

    #[test]
    fn tiles_cover_a_level_and_hold_a_pixel_of_their_neighbours() {
        let pixels = plain(1100, 520);
        let level = Level::new(&pixels);
        assert_eq!(level.tiles.len(), 3 * 2);
        let middle = &level.tiles[1];
        assert_eq!(
            (middle.columns.clone(), middle.rows.clone()),
            (510..1020, 0..510)
        );
        assert_eq!(middle.outer, [509..1021, -1..511]);
        assert_eq!(middle.image.size(0).width.0, 512);
        let last = &level.tiles[5];
        assert_eq!(last.outer, [1019..1101, 509..521]);
        // Beside the picture's own edges lies its last pixel again.
        let corner = last.image.as_bytes(0).unwrap();
        assert_eq!(
            corner[corner.len() - 4..],
            [1099u32 as u8, 519u32 as u8, 4, 255]
        );
        for (x, y) in [(0, 0), (509, 509), (510, 0), (1020, 510), (1099, 519)] {
            let want = [x as u8, y as u8, (x >> 8) as u8, 255];
            assert_eq!(level.pixel(x, y), want, "{x}, {y}");
        }
    }

    #[test]
    fn a_half_is_the_mean_of_what_it_stands_for() {
        let row = |pixels: &[[u8; 4]]| Pixels {
            width: pixels.len() as u32,
            height: 1,
            opaque: pixels.iter().all(|pixel| pixel[3] == 255),
            bgra: pixels.concat(),
        };
        let gray = |value| [value, value, value, 255];
        let half = halved(&row(&[gray(10), gray(20), gray(41)]));
        assert_eq!(half.bgra, [gray(15), gray(41)].concat());
        // What does not show lends its color to nothing.
        let half = halved(&row(&[[200, 100, 0, 255], [0, 0, 0, 0]]));
        assert_eq!(half.bgra, [200, 100, 0, 128]);
    }

    #[test]
    fn what_does_not_show_takes_the_color_of_what_shows_beside_it() {
        let mut pixels = Pixels {
            width: 3,
            height: 1,
            opaque: false,
            bgra: vec![200, 100, 50, 255, 0, 0, 0, 0, 0, 0, 0, 0],
        };
        bled(&mut pixels);
        assert_eq!(
            pixels.bgra,
            [200, 100, 50, 255, 200, 100, 50, 0, 0, 0, 0, 0]
        );
    }

    #[test]
    fn a_crisp_piece_draws_each_pixel_as_a_square() {
        let level = Level::new(&plain(600, 300));
        let piece = crisp(&level, 128, (2, 1));
        // Four pixels to a side: 8 to 11 across, 4 to 7 down.
        let bytes = piece.as_bytes(0).unwrap();
        assert_eq!(piece.size(0).width.0, 512);
        let at = |x: usize, y: usize| &bytes[(y * 512 + x) * 4..][..4];
        assert_eq!(at(0, 0), [8, 4, 0, 255]);
        assert_eq!(at(127, 127), [8, 4, 0, 255]);
        assert_eq!(at(128, 128), [9, 5, 0, 255]);
        // The last column of pieces is as wide as what is left.
        assert_eq!(crisp(&level, 4, (4, 2)).size(0).width.0, 88 * 4);
    }
}
