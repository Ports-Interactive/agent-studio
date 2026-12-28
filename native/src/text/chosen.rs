//! What of a window's text is chosen: from one place in it to another, in the order it is read.
//!
//! Every element that draws text tells its runs with each frame (`tell`), and the choice names places
//! in them, so that it stays with its text while that scrolls away, grows or is drawn anew.
use super::{
    choosing::Gathering,
    found::{self, Found, Hit, Lies},
};
use gpui_kit::{
    App, AppContext as _, Bounds, Entity, Global, GlobalElementId, Pixels, Point, SharedString,
    Window, WindowId, point,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ops::Range,
    rc::{Rc, Weak},
    time::Instant,
};
use unicode_segmentation::UnicodeSegmentation;

/// Text an element draws, in runs that are read one after another: a paragraph, a cell, some code.
/// Places are in the display's pixels, from the element's corner.
pub trait Runs {
    fn count(&self) -> usize;
    fn text(&self, run: usize) -> SharedString;
    /// Where a run stands among those of its element.
    fn place(&self, run: usize) -> Place;
    fn joint(&self, run: usize) -> Joint;
    /// The run nearest to a place, and how far off it is, down and across.
    fn nearest(&self, at: Point<f32>) -> Option<(usize, (f32, f32))>;
    /// The place in a run's text nearest to one on the display.
    fn index_at(&self, run: usize, at: Point<f32>, window: &Window) -> usize;
    /// Where some of a run is, as much of it as stands in the line it begins in.
    fn bounds(&self, run: usize, within: Range<usize>, window: &Window) -> Bounds<f32>;
    /// What copying some of a run gives.
    fn copied(&self, run: usize, within: Range<usize>) -> String {
        self.text(run)[within].to_owned()
    }
}

/// Where a run stands in its element: in which of its blocks, in which part of that, and, for a part
/// that holds more, in which part of that one.
pub type Place = (u32, u32, u32);

/// How a run follows the one before it where both are copied.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Joint {
    /// It stands in the same line, as a cell of a table does, and begins none of its own.
    pub goes_on: bool,
    /// How many cells further on in its table.
    pub tabs: u8,
    /// What stands before it, such as a list's mark.
    pub mark: SharedString,
    /// An empty line follows it.
    pub is_paragraph: bool,
}

/// Where a run stands in the order a window is read in: its piece of what scrolls, where in that its
/// element begins, and where it stands in the element.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub struct Order {
    piece: u64,
    top: i64,
    left: i64,
    place: Place,
}

impl Order {
    const LAST: Self = Self {
        piece: u64::MAX,
        top: i64::MAX,
        left: i64::MAX,
        place: (u32::MAX, u32::MAX, u32::MAX),
    };
}

/// A run, by its element and its place there.
#[derive(Clone, PartialEq)]
struct Key {
    element: GlobalElementId,
    run: Place,
}

/// A place in a text.
#[derive(Clone)]
pub struct Spot {
    key: Key,
    /// Where its run stood when it was last drawn.
    order: Order,
    at: usize,
}

/// What stands around the text laid out now.
#[derive(Clone, Default)]
pub struct Around {
    /// The region it is chosen in.
    pub region: Option<GlobalElementId>,
    /// Its piece of the region.
    pub piece: Option<Within>,
}

/// A piece of a region, as its texts are laid out.
#[derive(Clone)]
pub struct Within {
    pub number: u64,
    /// Where it begins.
    pub top: Pixels,
    /// How many texts of it were told so far.
    pub told: Rc<Cell<usize>>,
    /// What is marked in it.
    pub found: Option<Found>,
}

/// The text of one element, as it was last drawn.
pub struct Told {
    element: GlobalElementId,
    now: RefCell<Now>,
}

struct Now {
    region: Option<GlobalElementId>,
    order: Order,
    /// Which of the texts of its piece it is, and what is marked there.
    nth: usize,
    found: Option<Found>,
    runs: Rc<dyn Runs>,
    corner: Point<f32>,
    /// As much of it as is in sight, in the window's pixels.
    sight: Bounds<Pixels>,
    scale: f32,
}

/// What a press chooses at once, and a drag goes on by.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum By {
    #[default]
    Character,
    Word,
    Paragraph,
}

struct Chosen {
    region: Option<GlobalElementId>,
    by: By,
    /// What was chosen first, which stays.
    first: (Spot, Spot),
    now: (Spot, Spot),
    /// All of the region is.
    all: bool,
}

/// How a region was last drawn: where, what scrolls it, and whether only some of its pieces were.
pub struct Shown {
    pub sight: Bounds<Pixels>,
    pub scrolls: Option<Scrolls>,
    pub in_part: bool,
}

/// How many regions are kept in mind, of all the chats that were shown.
const REGIONS: usize = 32;

/// Scrolls something down by some pixels, up below zero.
pub type Scrolls = Rc<dyn Fn(Pixels, &mut Window, &mut App)>;

/// The text of one window and what of it is chosen.
#[derive(Default)]
pub struct Choice {
    told: Vec<Weak<Told>>,
    regions: HashMap<GlobalElementId, Shown>,
    around: Vec<Around>,
    chosen: Option<Chosen>,
    /// The pointer is held down and goes on choosing, and where it was last.
    pub drags: bool,
    pub pointer: Point<Pixels>,
    /// Text took the press that is being told now.
    pub taken: bool,
    /// When the region was last scrolled for a drag past its edge, while one is.
    pub scrolled: Option<Instant>,
    pub gathering: Option<Gathering>,
    /// What every view that draws text of the window reads, and so hears of.
    changes: Option<Entity<Changes>>,
}

/// Tells that something else is chosen, or nothing more.
struct Changes;

#[derive(Default)]
struct Choices(HashMap<WindowId, Choice>);

impl Global for Choices {}

/// The choice of `window`.
pub fn of<'a>(window: &Window, cx: &'a mut App) -> &'a mut Choice {
    let id = window.window_handle().window_id();
    cx.default_global::<Choices>().0.entry(id).or_default()
}

/// Has what draws text in `window` drawn again, for something else of it is chosen: a drag does that
/// with each move of the pointer, and nothing beside the text looks otherwise for it.
pub fn changed(window: &Window, cx: &mut App) {
    if let Some(changes) = of(window, cx).changes.clone() {
        changes.update(cx, |_, cx| cx.notify());
    }
}

fn read<'a>(window: &Window, cx: &'a App) -> Option<&'a Choice> {
    let id = window.window_handle().window_id();
    cx.try_global::<Choices>()?.0.get(&id)
}

/// Lays out what `lay` does with what stands around it changed.
pub fn around<R>(
    change: impl FnOnce(&mut Around),
    window: &mut Window,
    cx: &mut App,
    lay: impl FnOnce(&mut Window, &mut App) -> R,
) -> R {
    let choice = of(window, cx);
    let mut own = choice.around.last().cloned().unwrap_or_default();
    change(&mut own);
    choice.around.push(own);
    let answer = lay(window, cx);
    of(window, cx).around.pop();
    answer
}

/// Tells the text of the element `id`, whose corner is `corner`, with every frame it is laid out in.
pub fn tell(
    id: &GlobalElementId,
    runs: Rc<dyn Runs>,
    corner: Point<f32>,
    scale: f32,
    window: &mut Window,
    cx: &mut App,
) -> Rc<Told> {
    let sight = window.sight();
    let around = of(window, cx).around.last().cloned().unwrap_or_default();
    let (piece, top) = match &around.piece {
        Some(piece) => (piece.number, piece.top),
        None => Default::default(),
    };
    let nth = around.piece.as_ref().map_or(0, |piece| {
        let nth = piece.told.get();
        piece.told.set(nth + 1);
        nth
    });
    let whole = |place: f32| (place * 64.).round() as i64;
    let order = Order {
        piece,
        top: whole(corner.y / scale - top.as_f32()),
        left: whole(corner.x / scale),
        place: Place::default(),
    };
    let now = Now {
        region: around.region,
        order,
        nth,
        found: around.piece.and_then(|piece| piece.found),
        runs,
        corner,
        sight,
        scale,
    };
    let (told, is_new) = window.with_element_state(id, |kept: Option<Rc<Told>>, _| {
        let (told, is_new) = match kept {
            Some(kept) => {
                *kept.now.borrow_mut() = now;
                (kept, false)
            }
            None => {
                let element = id.clone();
                let now = RefCell::new(now);
                (Rc::new(Told { element, now }), true)
            }
        };
        ((told.clone(), is_new), told)
    });
    if of(window, cx).changes.is_none() {
        let changes = cx.new(|_| Changes);
        of(window, cx).changes = Some(changes);
    }
    if is_new {
        let choice = of(window, cx);
        choice.told.retain(|told| told.strong_count() > 0);
        choice.told.push(Rc::downgrade(&told));
    }
    told
}

impl Told {
    pub fn region(&self) -> Option<GlobalElementId> {
        self.now.borrow().region.clone()
    }

    /// Where the run at `place` stands in the order of reading.
    fn order(&self, place: Place) -> Order {
        Order {
            place,
            ..self.now.borrow().order
        }
    }

    fn spot(&self, run: usize, at: usize) -> Spot {
        let place = self.now.borrow().runs.place(run);
        Spot {
            key: Key {
                element: self.element.clone(),
                run: place,
            },
            order: self.order(place),
            at,
        }
    }

    /// What `read` makes of what is marked in its piece, of its runs, and of which of the piece's
    /// texts it is.
    pub fn found<R>(&self, read: impl FnOnce(&Found, &dyn Runs, usize) -> R) -> Option<R> {
        let now = self.now.borrow();
        let found = now.found.as_ref()?;
        Some(read(found, &*now.runs, now.nth))
    }

    #[cfg(test)]
    pub fn runs(&self) -> Vec<String> {
        let now = self.now.borrow();
        let runs = 0..now.runs.count();
        runs.map(|run| now.runs.text(run).to_string()).collect()
    }

    /// Whether it still has text at `within` of its run `run`.
    fn has(now: &Now, run: usize, within: &Range<usize>) -> bool {
        run < now.runs.count() && now.runs.text(run).get(within.clone()).is_some()
    }

    /// Where some of a run lies in the window.
    pub fn lies(&self, run: usize, within: Range<usize>, window: &Window) -> Option<Lies> {
        let now = self.now.borrow();
        Self::has(&now, run, &within).then(|| Lies {
            bounds: found::in_window(now.corner, now.runs.bounds(run, within, window), now.scale),
            sight: now.sight,
        })
    }

    /// The ends of some words in it.
    pub fn ends(&self, hit: &Hit) -> Option<(Spot, Spot)> {
        let has = Self::has(&self.now.borrow(), hit.run, &(hit.from..hit.to));
        has.then(|| (self.spot(hit.run, hit.from), self.spot(hit.run, hit.to)))
    }
}

/// What is chosen, for an element that draws its text: from where to where in the order of reading.
#[derive(Clone, Copy, Debug)]
pub struct Stretch {
    start: (Order, usize),
    end: (Order, usize),
}

impl Stretch {
    /// What of the run `text` is chosen: one byte more than all of it where the choice goes on into the
    /// next, its end included. The text may be another than the one it was chosen of, so either end
    /// goes back to where a letter begins.
    fn of(&self, order: Order, text: &str) -> Option<Range<usize>> {
        if order < self.start.0 || order > self.end.0 {
            return None;
        }
        let from = if order == self.start.0 {
            text.floor_char_boundary(self.start.1)
        } else {
            0
        };
        let to = if order == self.end.0 {
            text.floor_char_boundary(self.end.1)
        } else {
            text.len() + 1
        };
        (from < to).then_some(from..to)
    }

    /// What of the run at `place` of `told` is chosen.
    pub fn within(&self, told: &Told, place: Place, text: &str) -> Option<Range<usize>> {
        self.of(told.order(place), text)
    }
}

/// What the user chose of the region `told` stands in, if anything.
pub fn chosen(told: &Told, window: &Window, cx: &App) -> Option<Stretch> {
    let choice = read(window, cx)?;
    let _ = choice.changes.as_ref().map(|changes| changes.read(cx));
    let region = &choice.chosen.as_ref()?.region;
    (*region == told.now.borrow().region).then(|| choice.range())?
}

/// The run of a text that is nearest to a place so far.
struct Near {
    /// How far below or above the place it lies, then how far beside it.
    far: (f32, f32),
    told: Rc<Told>,
    run: usize,
    /// The place, from the text's own corner.
    off: Point<f32>,
}

impl Choice {
    fn told(&self) -> impl Iterator<Item = Rc<Told>> {
        self.told.iter().filter_map(Weak::upgrade)
    }

    /// Where the run of a spot stands now, or stood when it was last drawn.
    fn order(&self, spot: &Spot) -> Order {
        let told = self.told().find(|told| told.element == spot.key.element);
        told.map_or(spot.order, |told| told.order(spot.key.run))
    }

    /// What is chosen, unless that is nothing.
    pub fn range(&self) -> Option<Stretch> {
        let chosen = self.chosen.as_ref()?;
        if chosen.all {
            return Some(Stretch {
                start: (Order::default(), 0),
                end: (Order::LAST, usize::MAX),
            });
        }
        let (from, to) = &chosen.now;
        let place = |spot: &Spot| (self.order(spot), spot.at);
        let (start, end) = (place(from), place(to));
        (start < end).then_some(Stretch { start, end })
    }

    /// The region that is laid out now.
    pub fn within(&self) -> Option<GlobalElementId> {
        self.around.last()?.region.clone()
    }

    pub fn region(&self) -> Option<&GlobalElementId> {
        self.chosen.as_ref()?.region.as_ref()
    }

    /// Whether something was chosen in `region`, or a place there pressed, from which more can be.
    pub fn has_begun(&self, region: Option<&GlobalElementId>) -> bool {
        let chosen = self.chosen.as_ref();
        chosen.is_some_and(|chosen| chosen.region.as_ref() == region)
    }

    /// Tells how a region is drawn, with each frame.
    pub fn stands(&mut self, region: &GlobalElementId, shown: Shown) {
        if self.regions.len() == REGIONS && !self.regions.contains_key(region) {
            self.regions.clear();
        }
        self.regions.insert(region.clone(), shown);
    }

    /// Where the region of what is chosen shows, and what scrolls it.
    pub fn edge(&self) -> Option<(Bounds<Pixels>, Scrolls)> {
        let shown = self.regions.get(self.region()?)?;
        Some((shown.sight, shown.scrolls.clone()?))
    }

    /// The place in the text of `region` nearest to `at`.
    fn spot(
        &self,
        at: Point<Pixels>,
        region: Option<&GlobalElementId>,
        window: &Window,
    ) -> Option<(Rc<Told>, usize, usize)> {
        let mut best: Option<Near> = None;
        for told in self.told() {
            let now = told.now.borrow();
            let sight = now.sight;
            if now.region.as_ref() != region || sight.is_empty() {
                continue;
            }
            // What stands out of sight is reached as it scrolls into it.
            let own = point(
                at.x.clamp(sight.left(), sight.right()),
                at.y.clamp(sight.top(), sight.bottom()),
            );
            let off = own.map(|own| own.as_f32() * now.scale) - now.corner;
            let Some((run, (down, across))) = now.runs.nearest(off) else {
                continue;
            };
            let past = |own: Pixels, at: Pixels| (own - at).abs().as_f32() * now.scale;
            let far = (down + past(own.y, at.y), across + past(own.x, at.x));
            if best.as_ref().is_none_or(|best| far < best.far) {
                drop(now);
                best = Some(Near {
                    far,
                    told,
                    run,
                    off,
                });
            }
        }
        let Near { told, run, off, .. } = best?;
        let at = told.now.borrow().runs.index_at(run, off, window);
        Some((told, run, at))
    }

    /// Begins to choose at `at`, in a region that has text there or anywhere.
    pub fn begin(
        &mut self,
        at: Point<Pixels>,
        region: Option<GlobalElementId>,
        by: By,
        window: &Window,
    ) {
        self.chosen = self
            .unit(at, region.as_ref(), by, window)
            .map(|first| Chosen {
                region,
                by,
                now: first.clone(),
                first,
                all: false,
            });
        self.drags = self.chosen.is_some();
    }

    /// The character, word or paragraph at a place.
    fn unit(
        &self,
        at: Point<Pixels>,
        region: Option<&GlobalElementId>,
        by: By,
        window: &Window,
    ) -> Option<(Spot, Spot)> {
        let (told, run, at) = self.spot(at, region, window)?;
        let text = told.now.borrow().runs.text(run);
        let within = unit(&text, at, by);
        Some((told.spot(run, within.start), told.spot(run, within.end)))
    }

    /// Goes on to `at`: from what was chosen first, whichever way that is. Answers whether that
    /// changed anything.
    pub fn go_on(&mut self, at: Point<Pixels>, window: &Window) -> bool {
        let Some(chosen) = &self.chosen else {
            return false;
        };
        let Some((from, to)) = self.unit(at, chosen.region.as_ref(), chosen.by, window) else {
            return false;
        };
        let place = |spot: &Spot| (self.order(spot), spot.at);
        let (first, last) = &chosen.first;
        let now = (
            if place(&from) < place(first) {
                from
            } else {
                first.clone()
            },
            if place(&to) > place(last) {
                to
            } else {
                last.clone()
            },
        );
        let is_same = |one: &Spot, other: &Spot| one.key == other.key && one.at == other.at;
        if is_same(&now.0, &chosen.now.0) && is_same(&now.1, &chosen.now.1) {
            return false;
        }
        if let Some(chosen) = &mut self.chosen {
            (chosen.now, chosen.all) = (now, false);
        }
        true
    }

    /// Chooses what lies between two places of `region`.
    pub fn choose(&mut self, region: GlobalElementId, ends: (Spot, Spot)) {
        self.drags = false;
        self.chosen = Some(Chosen {
            region: Some(region),
            by: By::Character,
            first: ends.clone(),
            now: ends,
            all: false,
        });
    }

    /// The text `nth` of the piece `piece` of `region`, if that is drawn.
    pub fn text(&self, region: &GlobalElementId, piece: u64, nth: usize) -> Option<Rc<Told>> {
        self.told().find(|told| {
            let now = told.now.borrow();
            now.region.as_ref() == Some(region) && (now.order.piece, now.nth) == (piece, nth)
        })
    }

    /// Which place of its piece, and of which piece, is in a text at a byte of a run.
    fn hit(told: &Told, run: usize, at: usize) -> (u64, Hit) {
        let now = told.now.borrow();
        let hit = Hit {
            text: now.nth,
            run,
            from: at,
            to: at,
        };
        (now.order.piece, hit)
    }

    /// The place in the text of `region` nearest to `at`.
    pub fn nearest(
        &self,
        region: &GlobalElementId,
        at: Point<Pixels>,
        window: &Window,
    ) -> Option<(u64, Hit)> {
        let (told, run, at) = self.spot(at, Some(region), window)?;
        Some(Self::hit(&told, run, at))
    }

    /// Where the reader pressed last in `region`, or what they chose there as far as it stands in the
    /// run it begins in, while that is drawn.
    pub fn begun(&self, region: &GlobalElementId) -> Option<(u64, Hit)> {
        let chosen = self.chosen.as_ref()?;
        if chosen.region.as_ref() != Some(region) {
            return None;
        }
        let (from, to) = &chosen.now;
        let told = self.told().find(|told| told.element == from.key.element)?;
        let run = {
            let runs = &told.now.borrow().runs;
            (0..runs.count()).find(|run| runs.place(*run) == from.key.run)?
        };
        let (piece, mut hit) = Self::hit(&told, run, from.at);
        if to.key == from.key {
            hit.to = to.at;
        }
        Some((piece, hit))
    }

    /// The words chosen in `region`, where they stand in one line of one text.
    pub fn words(&self, region: &GlobalElementId) -> Option<String> {
        if self.region() != Some(region) || self.chosen.as_ref()?.all {
            return None;
        }
        let mut copied = self.copied(None);
        let words = copied.pop().filter(|_| copied.is_empty())?.text;
        let words = words.trim();
        (!words.is_empty() && !words.contains('\n')).then(|| words.to_owned())
    }

    /// Chooses all the text of the region a press was in last, drawn or not.
    pub fn all(&mut self) -> bool {
        if let Some(chosen) = &mut self.chosen {
            chosen.all = true;
        }
        self.chosen.is_some()
    }

    pub fn clear(&mut self) -> bool {
        self.drags = false;
        self.chosen.take().is_some()
    }

    /// The first and the last piece of its region the choice reaches over.
    pub fn pieces(&self) -> Option<(u64, u64)> {
        let range = self.range()?;
        Some((range.start.0.piece, range.end.0.piece))
    }

    /// Whether the region of what is chosen draws only some of its pieces.
    pub fn is_drawn_in_part(&self) -> bool {
        let region = self.region().and_then(|region| self.regions.get(region));
        region.is_some_and(|region| region.in_part)
    }

    /// Whether the piece `number` of `region` is drawn now.
    pub fn is_drawn(&self, region: &GlobalElementId, number: u64) -> bool {
        self.told().any(|told| {
            let now = told.now.borrow();
            now.region.as_ref() == Some(region) && now.order.piece == number
        })
    }

    /// What copying gives of the text drawn now, only that of one piece if it is given.
    pub fn copied(&self, piece: Option<u64>) -> Vec<Copied> {
        let (Some(range), Some(chosen)) = (self.range(), &self.chosen) else {
            return Vec::new();
        };
        let mut copied = Vec::new();
        for told in self.told() {
            let now = told.now.borrow();
            let is_other = piece.is_some_and(|piece| piece != now.order.piece);
            if now.region != chosen.region || is_other {
                continue;
            }
            for run in 0..now.runs.count() {
                let order = Order {
                    place: now.runs.place(run),
                    ..now.order
                };
                let text = now.runs.text(run);
                let Some(within) = range.of(order, &text) else {
                    continue;
                };
                let len = text.len();
                let within = within.start.min(len)..within.end.min(len);
                let mut joint = now.runs.joint(run);
                if within.start > 0 {
                    joint.mark = SharedString::default();
                }
                copied.push(Copied {
                    order,
                    joint,
                    text: now.runs.copied(run, within),
                });
            }
        }
        copied.sort_by_key(|copied| copied.order);
        copied
    }
}

/// Some of a run, as it is copied.
pub struct Copied {
    order: Order,
    joint: Joint,
    text: String,
}

/// The text of what was copied, as it goes to the clipboard.
pub fn joined(copied: Vec<Copied>) -> String {
    let mut text = String::new();
    let mut after_paragraph = None;
    for own in copied {
        let Joint {
            goes_on,
            tabs,
            mark,
            is_paragraph,
        } = own.joint;
        if let Some(after_paragraph) = after_paragraph.replace(is_paragraph) {
            text.push_str(match (goes_on, after_paragraph) {
                (true, _) => "",
                (false, true) => "\n\n",
                (false, false) => "\n",
            });
            text.extend(std::iter::repeat_n('\t', tabs.into()));
        }
        text.push_str(&mark);
        text.push_str(&own.text);
    }
    text
}

/// The character, word or paragraph of a text at a place.
fn unit(text: &str, at: usize, by: By) -> Range<usize> {
    match by {
        By::Character => at..at,
        By::Word => {
            let words = text.split_word_bound_indices();
            let mut words = words.map(|(from, word)| from..from + word.len());
            let own = words.find(|word| word.end > at);
            own.unwrap_or_else(|| {
                let last = text.split_word_bound_indices().next_back();
                last.map_or(at..at, |(from, word)| from..from + word.len())
            })
        }
        By::Paragraph => {
            let from = text[..at].rfind('\n').map_or(0, |end| end + 1);
            let to = text[at..].find('\n').map_or(text.len(), |end| at + end);
            from..to
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_double_click_takes_a_word_and_a_triple_one_its_paragraph() {
        let text = "let don't = a.b(c);\nnext line";
        let taken = |at: usize, by: By| &text[unit(text, at, by)];
        assert_eq!(taken(0, By::Word), "let");
        assert_eq!(taken(6, By::Word), "don't");
        assert_eq!(taken(12, By::Word), "a.b");
        assert_eq!(taken(3, By::Word), " ");
        assert_eq!(taken(text.len(), By::Word), "line");
        assert_eq!(taken(4, By::Paragraph), "let don't = a.b(c);");
        assert_eq!(taken(text.len(), By::Paragraph), "next line");
        assert_eq!(taken(4, By::Character), "");
    }

    #[test]
    fn runs_are_read_by_their_piece_then_where_they_stand() {
        let order = |piece, top, place| Order {
            piece,
            top,
            left: 0,
            place,
        };
        let mut read = vec![
            order(2, 0, (0, 0, 0)),
            order(1, 40, (0, 0, 0)),
            order(1, 0, (3, 0, 0)),
            order(1, 0, (2, 1, 0)),
            order(1, 0, (2, 0, 7)),
        ];
        let sorted = [read[4], read[3], read[2], read[1], read[0]];
        read.sort();
        assert_eq!(read, sorted);
    }

    #[test]
    fn only_what_lies_between_the_two_ends_is_chosen() {
        let order = |block| Order {
            place: (block, 0, 0),
            ..Order::default()
        };
        let range = Stretch {
            start: (order(1), 4),
            end: (order(3), 2),
        };
        let text = "nine long";
        assert_eq!(range.of(order(0), text), None);
        assert_eq!(range.of(order(1), text), Some(4..10));
        assert_eq!(range.of(order(2), text), Some(0..10));
        assert_eq!(range.of(order(3), text), Some(0..2));
        assert_eq!(range.of(order(4), text), None);
        // Its end was drawn with less text since, or with another, of letters that take several bytes.
        assert_eq!(range.of(order(1), "two"), Some(3..4));
        assert_eq!(range.of(order(1), "caf\u{e9}"), Some(3..6));
        assert_eq!(range.of(order(3), "\u{e9}t\u{e9}"), Some(0..2));
        assert_eq!(range.of(order(3), "\u{2026}"), None);
    }
}
