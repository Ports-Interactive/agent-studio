//! Drawing a picture wherever and however large it is asked for. The graphics take new tiles a few at
//! a time, since they do it on the window's thread while a frame is made: until all of them came, the
//! smaller halves stand in, which are there with the first frame.
use super::levels::{self, CRISP, Level, Picture, Tile, crisp};
use gpui_kit::{
    App, AppContext as _, Bounds, ContentMask, Corners, Entity, Global, Hsla, Pixels, Point,
    RenderImage, Window, checkerboard, fill, point, px,
};
use std::{collections::HashMap, ops::Range, sync::Arc};

/// How many tiles the graphics take in one frame, of a megabyte each.
const NEW: usize = 8;
/// From how many of the display's pixels on a picture's own is a plain square each.
const SQUARES: f64 = 64.;
/// How many crisp pieces are kept while nothing draws them.
const SPARE: usize = 64;

/// Where the whole of a picture lies in the window, however far beyond its edges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl From<Bounds<Pixels>> for Area {
    fn from(bounds: Bounds<Pixels>) -> Self {
        Self {
            x: f64::from(bounds.origin.x.as_f32()),
            y: f64::from(bounds.origin.y.as_f32()),
            width: f64::from(bounds.size.width.as_f32()),
            height: f64::from(bounds.size.height.as_f32()),
        }
    }
}

impl Area {
    /// All of it.
    pub fn bounds(&self) -> Bounds<Pixels> {
        self.part([0., 0., 1., 1.])
    }

    /// The part of it between shares of its width and its height.
    fn part(&self, [left, top, right, bottom]: [f64; 4]) -> Bounds<Pixels> {
        let across = |share: f64| px((self.x + self.width * share) as f32);
        let down = |share: f64| px((self.y + self.height * share) as f32);
        Bounds::from_corners(
            point(across(left), down(top)),
            point(across(right), down(bottom)),
        )
    }
}

/// The frame being drawn, by a number, and how many new tiles it still takes.
#[derive(Default)]
struct Pace {
    frame: u64,
    left: usize,
    counts: bool,
}

impl Global for Pace {}

/// The number of the frame being drawn, which begins with this.
fn frame(window: &Window, cx: &mut App) -> u64 {
    let pace = cx.default_global::<Pace>();
    if !std::mem::replace(&mut pace.counts, true) {
        pace.frame += 1;
        pace.left = NEW;
        window.on_next_frame(|_, cx| cx.default_global::<Pace>().counts = false);
    }
    pace.frame
}

/// Whether this frame takes one more tile.
fn takes(cx: &mut App) -> bool {
    let pace = cx.default_global::<Pace>();
    let takes = pace.left > 0;
    pace.left = pace.left.saturating_sub(1);
    takes
}

/// Pieces of a picture whose own pixels show as squares, made as they come into view.
#[derive(Default)]
pub struct Pieces {
    held: HashMap<Cell, Piece>,
}

/// How often each pixel is drawn, and which piece of the picture it is.
type Cell = (u32, (u32, u32));

struct Piece {
    /// Being made without one.
    image: Option<Arc<RenderImage>>,
    drawn: u64,
}

impl Pieces {
    /// Lets go of what nothing has drawn for longest.
    fn trim(&mut self, frame: u64) {
        let mut spare: Vec<_> = self
            .held
            .iter()
            .filter(|(_, piece)| piece.drawn + 1 < frame)
            .map(|(cell, piece)| (piece.drawn, *cell))
            .collect();
        if spare.len() <= SPARE {
            return;
        }
        spare.sort_unstable();
        for (_, cell) in &spare[..spare.len() - SPARE] {
            self.held.remove(cell);
        }
    }
}

/// How a picture is drawn.
pub struct Drawing<'a> {
    pub picture: &'a Arc<Picture>,
    pub area: Area,
    /// Nothing is drawn past it, and its corners are rounded so.
    pub clip: Bounds<Pixels>,
    pub corners: Corners<Pixels>,
    /// Shows its own pixels as squares, as `image-rendering: pixelated` does.
    pub pixelated: Option<&'a Entity<Pieces>>,
}

impl Drawing<'_> {
    pub fn paint(self, window: &mut Window, cx: &mut App) {
        let clip = self.clip.intersect(&window.content_mask().bounds);
        if clip.is_empty() || self.area.width <= 0. || self.area.height <= 0. {
            return;
        }
        // A mask takes in every pixel it touches, and an edge between two of them may lie a hair past it.
        let mask = ContentMask {
            bounds: clip.dilate(px(-0.01)),
        };
        window.with_content_mask(Some(mask), |window| {
            let done = match self.pixelated {
                Some(pieces) => self.paint_squares(pieces, &clip, window, cx),
                None => self.paint_tiles(&clip, window, cx),
            };
            if !done {
                window.request_animation_frame();
            }
        });
    }

    /// The corners of the clip a part of the picture reaches: one that lies within them is whole.
    fn corners(&self, part: &Bounds<Pixels>) -> Corners<Pixels> {
        let own = |corner: Pixels, is: bool| if is { corner } else { px(0.) };
        let hair = px(0.01);
        let (first, last) = (
            part.left() <= self.clip.left() + hair,
            part.right() >= self.clip.right() - hair,
        );
        let (above, below) = (
            part.top() <= self.clip.top() + hair,
            part.bottom() >= self.clip.bottom() - hair,
        );
        Corners {
            top_left: own(self.corners.top_left, first && above),
            top_right: own(self.corners.top_right, last && above),
            bottom_right: own(self.corners.bottom_right, last && below),
            bottom_left: own(self.corners.bottom_left, first && below),
        }
    }

    /// Which share of the whole picture some of a level's pixels cover.
    fn share(&self, level: usize, columns: [f64; 2], rows: [f64; 2]) -> [f64; 4] {
        let (width, height) = self.picture.size();
        let by = (1u64 << level) as f64;
        let across = |at: f64| (at * by / f64::from(width)).min(1.);
        let down = |at: f64| (at * by / f64::from(height)).min(1.);
        [
            across(columns[0]),
            down(rows[0]),
            across(columns[1]),
            down(rows[1]),
        ]
    }

    /// Draws a tile of the half `level` where it belongs, or no more of it than lies in `within`.
    fn paint_tile(
        &self,
        level: usize,
        tile: &Tile,
        within: Option<Bounds<Pixels>>,
        window: &mut Window,
    ) {
        let share = self.share(level, ends(&tile.columns), ends(&tile.rows));
        let part = self.area.part(share);
        let outer = {
            // Its own size, whatever of its last pixels lies past the picture's edge.
            let [across, down] = &tile.outer;
            let (width, height) = self.picture.size();
            let by = (1u64 << level) as f64;
            let across = ends(across).map(|at| at * by / f64::from(width));
            let down = ends(down).map(|at| at * by / f64::from(height));
            self.area.part([across[0], down[0], across[1], down[1]])
        };
        let part = within.map_or(part, |within| part.intersect(&within));
        let corners = match within {
            Some(_) => Corners::default(),
            None => self.corners(&part),
        };
        let _ = window.paint_image(part, outer, corners, tile.image.clone(), 0, false);
    }

    /// Draws the picture from its halves. Answers whether all of it is as fine as it gets.
    fn paint_tiles(&self, clip: &Bounds<Pixels>, window: &mut Window, cx: &mut App) -> bool {
        let scale = f64::from(window.scale_factor());
        let size = (self.area.width * scale, self.area.height * scale);
        let wanted = levels::needed(self.picture.size(), size.0, size.1);
        let level = wanted.clamp(self.picture.first(), self.picture.last());
        self.paint_level(level, clip, window, cx)
    }

    fn paint_level(
        &self,
        at: usize,
        clip: &Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let now = frame(window, cx);
        let level: &Level = self.picture.level(at);
        let mut done = true;
        for tile in &level.tiles {
            let share = self.share(at, ends(&tile.columns), ends(&tile.rows));
            let part = self.area.part(share);
            if !part.intersects(clip) {
                continue;
            }
            // One the last frame drew is with the graphics, and a small picture is one tile.
            let is_there = tile.was_drawn(now) || tile.was_drawn(now - 1);
            if is_there || level.tiles.len() == 1 || takes(cx) {
                tile.draws(now);
                self.paint_tile(at, tile, None, window);
                continue;
            }
            done = false;
            self.stand_in(at, part, now, window);
        }
        done
    }

    /// Draws a part of the picture from the finest half after `level` the graphics hold, or the
    /// first that is one tile.
    fn stand_in(&self, level: usize, part: Bounds<Pixels>, now: u64, window: &mut Window) {
        let last = self.picture.last();
        let there = |level: &usize| {
            let tiles = &self.picture.level(*level).tiles;
            let drawn = |tile: &Tile| tile.was_drawn(now) || tile.was_drawn(now - 1);
            tiles.len() == 1 || tiles.iter().all(drawn)
        };
        let level = (level + 1..=last).find(there).unwrap_or(last);
        for tile in &self.picture.level(level).tiles {
            tile.draws(now);
            self.paint_tile(level, tile, Some(part), window);
        }
    }

    /// Draws the picture's own pixels as squares. Answers whether all of them were.
    fn paint_squares(
        &self,
        pieces: &Entity<Pieces>,
        clip: &Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let (width, height) = self.picture.size();
        let by = self.area.width / f64::from(width) * f64::from(window.scale_factor());
        // Until its finest half is there, or where its pixels are hardly larger than the display's.
        if self.picture.first() > 0 || by <= 1. {
            return self.paint_tiles(clip, window, cx);
        }
        let level = self.picture.level(0).clone();
        // The picture's own pixels in view.
        let within = |from: f64, to: f64, start: f64, long: f64, count: u32| {
            let at = |edge: f64| (edge - start) / long * f64::from(count);
            let first = at(from).floor().clamp(0., f64::from(count)) as u32;
            let last = at(to).ceil().clamp(0., f64::from(count)) as u32;
            first..last
        };
        let edge = |at: Pixels| f64::from(at.as_f32());
        let area = self.area;
        let columns = within(
            edge(clip.left()),
            edge(clip.right()),
            area.x,
            area.width,
            width,
        );
        let rows = within(
            edge(clip.top()),
            edge(clip.bottom()),
            area.y,
            area.height,
            height,
        );
        if by >= SQUARES {
            for y in rows {
                for x in columns.clone() {
                    let share = self.share(0, [x, x + 1].map(f64::from), [y, y + 1].map(f64::from));
                    let [b, g, r, a] = level.pixel(x, y).map(|part| f32::from(part) / 255.);
                    let color = gpui_kit::Rgba { r, g, b, a };
                    window.paint_quad(fill(self.area.part(share), color));
                }
            }
            return true;
        }
        let now = frame(window, cx);
        // A whole number of the display's pixels each, as at 200%, or the next power of two, which
        // serves a while as the reader goes on zooming.
        let whole = (by - by.round()).abs() < 1e-3;
        let times = if whole {
            by.round()
        } else {
            by.log2().ceil().exp2()
        } as u32;
        let across = CRISP / times;
        let cells = |range: &Range<u32>| range.start / across..range.end.div_ceil(across);
        let mut done = true;
        let mut wanted = Vec::new();
        for row in cells(&rows) {
            for column in cells(&columns) {
                let cell = (times, (column, row));
                let span = |at: u32| [at, at + 1].map(|at| f64::from(at * across));
                let share = self.share(0, span(column), span(row));
                let part = self.area.part(share);
                let held = pieces.update(cx, |pieces, _| {
                    let piece = pieces.held.get_mut(&cell)?;
                    let there = piece.drawn + 1 >= now;
                    piece.drawn = now;
                    Some((piece.image.clone(), there))
                });
                match held {
                    Some((Some(image), there)) if there || takes(cx) => {
                        let _ =
                            window.paint_image(part, part, self.corners(&part), image, 0, false);
                    }
                    held => {
                        done &= held.as_ref().is_none_or(|(image, _)| image.is_none());
                        if held.is_none() {
                            wanted.push(cell);
                        }
                        // Smooth until its squares are made.
                        window.with_content_mask(Some(ContentMask { bounds: part }), |window| {
                            self.paint_level(0, &part, window, cx);
                        });
                    }
                }
            }
        }
        self.make(pieces, wanted, &level, now, window, cx);
        done
    }

    /// Makes the pieces that came into view, away from the window's thread.
    fn make(
        &self,
        pieces: &Entity<Pieces>,
        wanted: Vec<Cell>,
        level: &Arc<Level>,
        now: u64,
        window: &Window,
        cx: &mut App,
    ) {
        let shows = window.current_view();
        pieces.update(cx, |pieces, cx| {
            pieces.trim(now);
            for cell in wanted {
                let waits = Piece {
                    image: None,
                    drawn: now,
                };
                pieces.held.insert(cell, waits);
                let level = level.clone();
                let making =
                    cx.background_spawn(async move { Arc::new(crisp(&level, cell.0, cell.1)) });
                cx.spawn(async move |pieces, cx| {
                    let image = making.await;
                    let _ = pieces.update(cx, |pieces, cx| {
                        if let Some(piece) = pieces.held.get_mut(&cell) {
                            piece.image = Some(image);
                            cx.defer(move |cx| cx.notify(shows));
                        }
                    });
                })
                .detach();
            }
        });
    }
}

fn ends<T: Copy + Into<f64>>(range: &Range<T>) -> [f64; 2] {
    [range.start.into(), range.end.into()]
}

/// How the squares lie that show through a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Check {
    /// 8 pixels each, from the middle of its box.
    Middle,
    /// This large, from the corner here, growing with a picture that is zoomed.
    Grown(f64, Point<Pixels>),
}

/// What shows through a picture in `area`: `repeating-conic-gradient(var(--hover) 0% 25%, transparent
/// 0% 50%)` in tiles of 16 pixels.
pub fn paint_check(area: Bounds<Pixels>, check: Check, color: Hsla, window: &mut Window) {
    let square = match check {
        Check::Middle => px(8.),
        Check::Grown(square, _) => px(square as f32),
    };
    // Squares smaller than the display can show are one even tone.
    if square * window.scale_factor() < px(1.) {
        return window.paint_quad(fill(area, color.opacity(0.5)));
    }
    let two = square.as_f32() * 2.;
    // Where the first tile begins, before the area does.
    let before = |at: Pixels| px(at.as_f32().rem_euclid(two) - two);
    let begins = match check {
        Check::Middle => area.size.map(|length| (length - px(two)) / 2.).into(),
        Check::Grown(_, corner) => corner - area.origin,
    };
    let from = area.origin + point(before(begins.x), before(begins.y));
    let size = square.as_f32() * window.scale_factor();
    window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
        let whole = Bounds::from_corners(from, area.bottom_right());
        window.paint_quad(fill(whole, checkerboard(color, size)));
    });
}
