//! What elements are worked out with, and where each stands as the window is laid out: what it is in,
//! what stood before it. An element is worked out once for each way it can stand and taken from there
//! with every frame.
use crate::{
    computed::{Computed, Face, Paint, Setting, compute, within as length_in},
    css::{Asked, Asks, Declaration, Sheet},
    draw::Drawn,
    names::Name,
    paint,
    select::{Among, Beside, Combinator, Seen, Sign, States},
    value::Own,
};
use gpui_kit::{App, Bounds, EntityId, Font, Global, Hsla, Pixels, Point, Window, px, size};
use rustc_hash::{FxHashMap, FxHashSet};
use smallvec::SmallVec;
use std::{
    cell::{Cell, RefCell},
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

/// Finds the face of a family as the sheet writes it.
pub type Faces = Rc<dyn Fn(&str, &App) -> Rc<Face>>;

/// More ways to stand than any window has are the leavings of values that changed.
const MOST: usize = 24_000;

/// The sheet, what it goes by now, and what elements came to with both.
pub struct Page {
    sheet: Rc<Sheet>,
    own: Rc<Own>,
    faces: Faces,
    scale: Cell<f32>,
    /// Moves on as anything everything goes by changes.
    revision: Cell<u64>,
    known: Rc<Known>,
    /// The same of what stands apart, which goes by values of its own: they stay as those of the window change.
    apart: Rc<Known>,
    asks: RefCell<FxHashMap<Sign, Rc<Asked>>>,
    /// The widths its rules ask of what they are within, each once.
    bounds: Vec<crate::css::Width>,
    /// Since when what pulses does, all of it together.
    pub(crate) began: std::time::Instant,
}

impl Global for Page {}

/// What elements came to so far.
#[derive(Default)]
pub(crate) struct Known {
    worked: RefCell<FxHashMap<u64, Rc<Worked>>>,
    pub(crate) drawn: Drawn,
    /// How often all of it was let go of.
    cleared: Cell<u64>,
}

impl Known {
    fn clear(&self) {
        self.worked.borrow_mut().clear();
        self.drawn.clear();
        self.cleared.set(self.cleared.get() + 1);
    }
}

/// What an element goes by that stands apart from all that is around it (`El::apart`): the sheet's own values,
/// as a look has them, and a number that tells them from others.
#[derive(Clone, Debug)]
pub struct Apart {
    own: Rc<Own>,
    number: u64,
}

impl Apart {
    pub fn new(values: impl IntoIterator<Item = (Name, Rc<str>)>) -> Self {
        let mut values: Vec<_> = values.into_iter().collect();
        values.sort_by_key(|(name, _)| *name);
        let mut hash = DefaultHasher::new();
        for (name, value) in &values {
            (name.text(), value).hash(&mut hash);
        }
        Self {
            number: hash.finish(),
            own: Rc::new(Own::new(values, None)),
        }
    }

    /// The same for the same values.
    pub fn number(&self) -> u64 {
        self.number
    }
}

/// An element worked out, and what the sheet has stand in it before and after its own children.
pub struct Worked {
    pub own: Rc<Computed>,
    pub before: Option<Rc<Computed>>,
    pub after: Option<Rc<Computed>>,
    pub thumb: Option<Rc<Computed>>,
    pub hint: Option<Rc<Computed>>,
}

/// What a browser gives elements before any sheet does, as far as the window's have it.
const TAGS: &str = "
    div, p, h1, h2, h3, h4, h5, h6, ul, ol, li, dl, dt, dd, pre, header, footer, main, aside, nav,
    section, article, form, fieldset, legend, figure, table, hr, textarea { display: block }
    button, input, select, img, svg, canvas { display: inline-block }
    svg { overflow: hidden }
    button { text-align: center }
    input { white-space: pre }
    textarea { white-space: pre-wrap; overflow-wrap: break-word }
    b, strong { font-weight: 700 }
    i, em { font-style: italic }
    small { font-size: smaller }
    code, kbd, pre { font-family: monospace }
    mark { background: #ffff00; color: #000000 }
    s, del { text-decoration: line-through }
    [hidden] { display: none }
";

impl Page {
    /// Goes by `sheets`, one after another, and `own` from now on.
    pub fn show(sheet: Rc<Sheet>, own: Rc<Own>, faces: Faces, cx: &mut App) {
        let (scale, revision, began, apart) = match cx.try_global::<Self>() {
            Some(page) => {
                let apart = match Rc::ptr_eq(&page.sheet, &sheet) {
                    true => page.apart.clone(),
                    false => Rc::default(),
                };
                let revision = page.revision.get() + 1;
                (page.scale.get(), revision, page.began, apart)
            }
            None => (1., 0, cx.background_executor().now(), Rc::default()),
        };
        let mut bounds: Vec<crate::css::Width> = Vec::new();
        for asked in sheet.rules.iter().filter_map(|rule| rule.within) {
            if !bounds.contains(&asked) {
                bounds.push(asked);
            }
        }
        cx.set_global(Self {
            bounds,
            sheet,
            own,
            faces,
            scale: Cell::new(scale),
            revision: Cell::new(revision),
            known: Rc::default(),
            apart,
            asks: RefCell::default(),
            began,
        });
    }

    /// Reads the sheets of a window, after what its elements have by their tags.
    pub fn read(sources: &[&str]) -> Sheet {
        let mut all = vec![TAGS];
        all.extend_from_slice(sources);
        Sheet::new(&all)
    }

    /// Tells which rules hold in `room`, all there is to it.
    fn holds(&self, room: Room, hash: &mut impl Hasher) {
        for asked in &self.bounds {
            asked.holds(room).hash(hash);
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision.get()
    }

    pub fn sheet(&self) -> &Rc<Sheet> {
        &self.sheet
    }

    /// How many pixels of the display one of the window's is, which lines go by.
    fn follow(&self, scale: f32) {
        if self.scale.replace(scale) != scale {
            self.known.clear();
            self.apart.clear();
            self.revision.set(self.revision.get() + 1);
        }
    }

    /// What elements came to so far that stand as `placed` does, in the window or apart from it.
    pub(crate) fn known(&self, apart: bool) -> &Rc<Known> {
        if apart { &self.apart } else { &self.known }
    }

    /// What the sheet asks of an element of `sign` in `parent`.
    fn asks(&self, sign: &Sign, parent: Option<&Rc<Placed>>) -> Asks {
        let known = self.asks.borrow().get(sign).cloned();
        let asked = known.unwrap_or_else(|| {
            let asked = Rc::new(self.sheet.asks(sign));
            self.asks.borrow_mut().insert(sign.clone(), asked.clone());
            asked
        });
        asked.within(|| {
            let parent = parent.map(|parent| &**parent);
            std::iter::successors(parent, |own| own.parent.as_deref()).map(|own| &*own.sign)
        })
    }
}

/// An element where it stands.
pub struct Placed {
    sign: Rc<Sign>,
    states: States,
    among: Among,
    holds: u128,
    empty: bool,
    parent: Option<Rc<Placed>>,
    before: Option<Rc<Placed>>,
    /// The same for the same element with every frame.
    pub path: u64,
    /// The same for every element that stands alike.
    key: u64,
    pub worked: Rc<Worked>,
    pub asks: Asks,
    /// How wide the nearest box around it is whose rules go by that, and how large its letters are.
    room: Option<Room>,
    /// Something that is no element of the sheet's, such as a view, stands between it and that.
    pub(crate) in_view: bool,
    /// It stands in what is apart from the window.
    apart: bool,
}

impl Placed {
    /// Whether it is the element `path` or stands in that.
    pub(crate) fn stands_in(&self, path: u64) -> bool {
        let mut at = Some(self);
        std::iter::from_fn(|| {
            let own = at?;
            at = own.parent.as_deref();
            Some(own.path)
        })
        .any(|own| own == path)
    }

    pub fn computed(&self) -> &Rc<Computed> {
        &self.worked.own
    }

    pub fn states(&self) -> States {
        self.states
    }

    /// The color it lies on: that of the nearest one around it that is filled with one color alone.
    pub fn ground(&self) -> Option<Hsla> {
        let mut around = self.parent.as_ref();
        while let Some(own) = around {
            let plain = own
                .computed()
                .layers
                .iter()
                .find_map(|layer| match layer.paint {
                    Paint::Plain(color) if color.a >= 1. => Some(color),
                    _ => None,
                });
            if plain.is_some() {
                return plain;
            }
            around = own.parent.as_ref();
        }
        None
    }

    /// How round its corners are, where it lies in a box `high`.
    pub fn round(&self, high: Pixels) -> Pixels {
        length_in(self.computed().radii[0], high)
    }

    /// The same for all that stand alike.
    pub(crate) fn key(&self) -> u64 {
        self.key
    }

    /// Whether it stands in what is apart from the window, or is that itself: nothing there answers or tells
    /// anything.
    pub fn is_apart(&self) -> bool {
        self.apart
    }

    /// The path of the one it stands in.
    #[cfg(feature = "rules")]
    pub(crate) fn around(&self) -> Option<u64> {
        self.parent.as_ref().map(|parent| parent.path)
    }
}

/// How wide a container is, and the size of its letters.
type Room = (f32, f32);

/// An element as it is about to be placed.
struct Standing<'a> {
    sign: &'a Sign,
    states: States,
    among: Among,
    holds: u128,
    empty: bool,
    parent: Option<&'a Rc<Placed>>,
    before: Option<&'a Rc<Placed>>,
}

/// Either, for the selectors: what is placed already or what is being placed.
#[derive(Clone, Copy)]
enum At<'a> {
    Placed(&'a Placed),
    New(&'a Standing<'a>),
}

/// Selectors walk from an element to those around it by reference, so what they are handed holds both.
struct Eye<'a> {
    at: At<'a>,
    parent: std::cell::OnceCell<Option<Box<Eye<'a>>>>,
    before: std::cell::OnceCell<Option<Box<Eye<'a>>>>,
}

impl<'a> Eye<'a> {
    fn new(at: At<'a>) -> Self {
        Self {
            at,
            parent: Default::default(),
            before: Default::default(),
        }
    }
}

impl Seen for Eye<'_> {
    fn sign(&self) -> &Sign {
        match self.at {
            At::Placed(placed) => &placed.sign,
            At::New(new) => new.sign,
        }
    }

    fn states(&self) -> States {
        match self.at {
            At::Placed(placed) => placed.states,
            At::New(new) => new.states,
        }
    }

    fn among(&self) -> Among {
        match self.at {
            At::Placed(placed) => placed.among,
            At::New(new) => new.among,
        }
    }

    fn holds(&self) -> u128 {
        match self.at {
            At::Placed(placed) => placed.holds,
            At::New(new) => new.holds,
        }
    }

    fn is_empty(&self) -> bool {
        match self.at {
            At::Placed(placed) => placed.empty,
            At::New(new) => new.empty,
        }
    }

    fn parent(&self) -> Option<&Self> {
        let parent = self.parent.get_or_init(|| {
            let parent = match self.at {
                At::Placed(placed) => placed.parent.as_deref(),
                At::New(new) => new.parent.map(|parent| parent.as_ref()),
            };
            parent.map(|parent| Box::new(Eye::new(At::Placed(parent))))
        });
        parent.as_deref()
    }

    fn before(&self) -> Option<&Self> {
        let before = self.before.get_or_init(|| {
            let before = match self.at {
                At::Placed(placed) => placed.before.as_deref(),
                At::New(new) => new.before.map(|before| before.as_ref()),
            };
            before.map(|before| Box::new(Eye::new(At::Placed(before))))
        });
        before.as_deref()
    }
}

/// How many of each tag there are.
pub type Kinds = SmallVec<[(Option<Name>, u32); 4]>;

/// A box whose children are being laid out.
struct Step {
    placed: Rc<Placed>,
    children: Cell<u32>,
    /// Which of its children is laid out now, one that no sheet knows, from 1 on.
    inside: Cell<u32>,
    of: u32,
    kinds: Kinds,
    seen: RefCell<Kinds>,
    last: RefCell<Option<Rc<Placed>>>,
}

thread_local!(static WALK: RefCell<Vec<Rc<Step>>> = const { RefCell::new(Vec::new()) });

/// Does `within` while what it lays out stands in `placed`, which has these children.
pub fn within<R>(placed: &Rc<Placed>, kinds: Kinds, within: impl FnOnce() -> R) -> R {
    let of = kinds.iter().map(|(_, count)| count).sum();
    let step = Rc::new(Step {
        placed: placed.clone(),
        children: Cell::new(0),
        inside: Cell::new(0),
        of,
        kinds,
        seen: RefCell::default(),
        last: RefCell::default(),
    });
    WALK.with_borrow_mut(|walk| walk.push(step));
    let result = within();
    WALK.with_borrow_mut(|walk| walk.pop());
    result
}

/// Does `within`, whose elements are only asked for their look: what is laid out next is the same child of what it stands
/// in as without them, and has the same before it.
pub fn aside<R>(within: impl FnOnce() -> R) -> R {
    let Some(step) = WALK.with_borrow(|walk| walk.last().cloned()) else {
        return within();
    };
    let (seen, last) = (step.seen.borrow().clone(), step.last.borrow().clone());
    let children = step.children.get();
    let result = within();
    step.children.set(children);
    step.seen.replace(seen);
    step.last.replace(last);
    result
}

/// The element that what is drawn now stands in.
pub fn around() -> Option<Rc<Placed>> {
    WALK.with_borrow(|walk| walk.last().map(|step| step.placed.clone()))
}

/// A number for how what is drawn now looks by where it stands, which changes with that: what is kept as
/// it was drawn is drawn again then.
pub fn standing(cx: &App) -> u64 {
    let page = cx.global::<Page>();
    let mut hash = DefaultHasher::new();
    let around = around();
    if let Some(around) = &around {
        around.key.hash(&mut hash);
        if let Some(room) = own_room(around, cx) {
            page.holds(room, &mut hash);
        }
    }
    // What stands apart stays as it is whatever the window goes by.
    let revision = match around.is_some_and(|around| around.apart) {
        true => stirred(1, page.apart.cleared.get()),
        false => page.revision(),
    };
    stirred(revision, hash.finish())
}

/// How much room the element gives what is in it that what is drawn now stands in, where rules go by that
/// (`container-type`): for what is to be as wide. Where it comes out otherwise, this is drawn again before the frame
/// shows.
pub fn room(cx: &App) -> Option<Pixels> {
    let around = around()?;
    let (wide, _) = own_room(&around, cx)?;
    let rooms = cx.try_global::<Rooms>()?;
    rooms.asked.borrow_mut().insert(around.path);
    Some(px(wide))
}

/// Counts a child that is no element of the sheet's, such as a view, and tells which it is.
pub fn pass_over() -> u32 {
    WALK.with_borrow(|walk| {
        walk.last()
            .map_or(0, |step| step.children.replace(step.children.get() + 1))
    })
}

/// What is laid out next is in the child `at`, which is no element of the sheet's.
pub fn stands_in(at: u32) {
    WALK.with_borrow(|walk| {
        if let Some(step) = walk.last() {
            step.children.set(0);
            step.inside.set(at + 1);
        }
    });
}

/// One number of two, unlike that of any other two.
pub fn stirred(one: u64, other: u64) -> u64 {
    const FAR: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut own = (one ^ other.wrapping_mul(FAR)).wrapping_add(FAR);
    own = (own ^ (own >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    own = (own ^ (own >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    own ^ (own >> 31)
}

/// What an element is placed with.
pub struct New<'a> {
    pub sign: &'a Rc<Sign>,
    pub states: States,
    pub key: Option<u64>,
    pub empty: bool,
    /// What it asks for by its attributes, which any rule outweighs.
    pub hinted: &'a [Declaration],
    /// The declarations of its own (`style="…"`).
    pub said: &'a [Declaration],
    /// Which of the `:has()` it is asked for hold.
    pub holds: &'a dyn Fn(u128, &Sheet) -> u128,
    /// It goes by this and by nothing that is around it.
    pub apart: Option<&'a Apart>,
    /// What the pointer and the keyboard do to it, by its path, as far as the sheet asks.
    pub touched: &'a mut dyn FnMut(u64, Asks, &mut Window, &mut App) -> States,
}

/// Places the next child of what is laid out now.
pub fn place(new: New, window: &mut Window, cx: &mut App) -> Rc<Placed> {
    let step = WALK.with_borrow(|walk| walk.last().cloned());
    let page = cx.global::<Page>();
    page.follow(window.scale_factor());
    // Selectors look no further than what stands apart, and it takes nothing from what that is in.
    let around = step.as_ref().map(|step| &step.placed);
    let within = around.filter(|_| new.apart.is_none());
    let is_apart = new.apart.is_some() || around.is_some_and(|around| around.apart);
    let asks = page.asks(new.sign, within);
    let sheet = page.sheet.clone();
    let holds = match asks.holds {
        0 => 0,
        asked => (new.holds)(asked, &sheet),
    };
    let tag = new.sign.tag;
    let (at, inside, parent, before) = match &step {
        Some(step) => {
            let at = step.children.replace(step.children.get() + 1);
            let before = step.last.borrow().clone();
            match step.inside.get() {
                0 => (at, 0, Some(&step.placed), before),
                // Of what it stands beside only the place among them is known.
                inside => (inside - 1, inside + (at << 16), Some(&step.placed), None),
            }
        }
        None => (0, 0, None, None),
    };
    let among = step.as_ref().map_or(
        Among {
            at: 0,
            of: 1,
            at_kind: 0,
            of_kind: 1,
        },
        |step| {
            let mut seen = step.seen.borrow_mut();
            let known = seen.iter().position(|(kind, _)| *kind == tag);
            let index = known.unwrap_or_else(|| {
                seen.push((tag, 0));
                seen.len() - 1
            });
            let at_kind = seen[index].1;
            seen[index].1 += 1;
            let of_kind = step.kinds.iter().find(|(kind, _)| *kind == tag);
            Among {
                at,
                of: step.of.max(at + 1),
                at_kind,
                of_kind: of_kind.map_or(at_kind + 1, |(_, count)| *count),
            }
        },
    );
    let path = {
        // A view is laid out by itself, whichever of those it stands among that is.
        let view = window.current_view().as_u64();
        let around = parent.map_or(view, |parent| stirred(parent.path, view));
        match (new.key, inside) {
            (Some(key), _) => stirred(stirred(around, 1), key),
            (None, 0) => stirred(around, u64::from(at) << 1),
            (None, inside) => stirred(stirred(around, 3), u64::from(inside)),
        }
    };
    let states = match is_apart {
        true => new.states,
        false => new.states | (new.touched)(path, asks, window, cx),
    };
    let (parent, before) = match new.apart {
        Some(_) => (None, None),
        None => (parent, before),
    };
    let room = parent.and_then(|parent| match parent.worked.own.contains {
        true => own_room(parent, cx),
        false => parent.room,
    });
    let standing = Standing {
        sign: new.sign,
        states,
        among,
        holds,
        empty: new.empty,
        parent,
        before: before.as_ref().filter(|_| asks.before),
    };
    let key = {
        let mut hash = DefaultHasher::new();
        let around = new.apart.map(|apart| apart.number);
        let around = around.or(parent.map(|parent| parent.key));
        around.unwrap_or(0).hash(&mut hash);
        new.sign.hash(&mut hash);
        states.0.hash(&mut hash);
        holds.hash(&mut hash);
        if asks.among {
            among.hash(&mut hash);
        }
        if asks.empty {
            new.empty.hash(&mut hash);
        }
        if let Some(before) = standing.before {
            before.key.hash(&mut hash);
        }
        for own in new.hinted.iter().chain(new.said) {
            own.value.hash(&mut hash);
            format!("{:?}", own.what).hash(&mut hash);
        }
        if let Some(room) = room {
            cx.global::<Page>().holds(room, &mut hash);
        }
        hash.finish()
    };
    let known = cx.global::<Page>().known(is_apart).clone();
    let worked = known.worked.borrow().get(&key).cloned();
    let worked = worked.unwrap_or_else(|| {
        let own = [new.hinted, new.said];
        let values = new.apart.map(|apart| &apart.own);
        let worked = Rc::new(work_out(&standing, own, room, values, window, cx));
        let mut all = known.worked.borrow_mut();
        if all.len() >= MOST {
            all.clear();
        }
        all.insert(key, worked.clone());
        worked
    });
    let placed = Rc::new(Placed {
        sign: new.sign.clone(),
        states,
        among,
        holds,
        empty: new.empty,
        parent: parent.cloned(),
        before: standing.before.cloned(),
        path,
        key,
        worked,
        asks,
        room,
        in_view: inside != 0,
        apart: is_apart,
    });
    if let Some(step) = &step {
        *step.last.borrow_mut() = Some(placed.clone());
    }
    placed
}

/// How wide the boxes are whose rules go by that, as they were laid out last: each by its path, and the last
/// of those of a kind. And how wide some said that they would come out, and those with something in them that is as
/// wide as they are.
#[derive(Default)]
struct Rooms {
    own: RefCell<FxHashMap<u64, f32>>,
    kinds: RefCell<FxHashMap<u64, f32>>,
    said: RefCell<FxHashMap<u64, Pixels>>,
    asked: RefCell<FxHashSet<u64>>,
    /// The views that stay as they were drawn whatever is told of, and whether a room in them changed since.
    watched: RefCell<FxHashMap<EntityId, bool>>,
}

impl Global for Rooms {}

/// Has it noted for `view`, which stays as it was drawn though it is told of, that the rules of a room in it are
/// others than those it was drawn by.
pub fn watch_rooms(view: EntityId, cx: &mut App) {
    let rooms = cx.default_global::<Rooms>();
    rooms.watched.borrow_mut().insert(view, false);
}

/// Forgets a view that is gone.
pub fn leave_rooms(view: EntityId, cx: &App) {
    if let Some(rooms) = cx.try_global::<Rooms>() {
        rooms.watched.borrow_mut().remove(&view);
    }
}

/// Whether such a room of `view` changed since this was asked last.
pub fn rooms_changed(view: EntityId, cx: &App) -> bool {
    let rooms = cx.try_global::<Rooms>();
    let changed = rooms.and_then(|rooms| {
        let mut watched = rooms.watched.borrow_mut();
        watched.get_mut(&view).map(std::mem::take)
    });
    changed.unwrap_or(false)
}

/// A number for what `placed` is, whichever of those like it: its tag and classes, and those of what it stands
/// in.
fn kind_of(placed: &Placed) -> u64 {
    let mut hash = DefaultHasher::new();
    let mut at = Some(placed);
    for _ in 0..3 {
        let Some(own) = at else { break };
        (own.sign.tag, &own.sign.classes).hash(&mut hash);
        at = own.parent.as_deref();
    }
    hash.finish()
}

/// The room `placed` gives what is in it, where rules go by that: what it had as it was laid out before. One
/// that comes for the first time is taken to be as wide as the last of its kind, as each row of a chat is, so
/// that it is not drawn once without its rules and then again.
fn own_room(placed: &Placed, cx: &App) -> Option<Room> {
    if !placed.worked.own.contains {
        return None;
    }
    let rooms = cx.try_global::<Rooms>()?;
    let mut own = rooms.own.borrow_mut();
    let wide = match own.get(&placed.path) {
        Some(wide) => *wide,
        None => {
            let wide = *rooms.kinds.borrow().get(&kind_of(placed))?;
            own.insert(placed.path, wide);
            wide
        }
    };
    Some((wide, placed.worked.own.letters.size))
}

/// Has `placed` give what is in it the room of a box `wide` before it is laid out. One that came out otherwise
/// than it said keeps what it came to until it says something else: told so each time it would be drawn anew
/// without end.
pub fn know_room(placed: &Placed, wide: Pixels, window: &Window, cx: &mut App) {
    let computed = placed.computed();
    if !computed.contains {
        return;
    }
    let rooms = cx.default_global::<Rooms>();
    if rooms.said.borrow_mut().insert(placed.path, wide) != Some(wide) {
        let whole = Bounds::new(Point::default(), size(wide, px(0.)));
        let inside = paint::inside(computed, whole, window).size.width;
        rooms.own.borrow_mut().insert(placed.path, inside.as_f32());
    }
}

/// Notes how wide a box came out whose rules go by that. Where that changes them, the view it is of is
/// drawn again before the frame shows, and with it what is kept in it (`standing`).
pub fn note_room(placed: &Placed, width: f32, em: f32, window: &mut Window, cx: &mut App) {
    let rooms = cx.default_global::<Rooms>();
    let before = rooms.own.borrow_mut().insert(placed.path, width);
    if before != Some(width) {
        rooms.kinds.borrow_mut().insert(kind_of(placed), width);
    }
    let is_asked = rooms.asked.borrow().contains(&placed.path);
    let page = cx.global::<Page>();
    let holds = |width: f32| {
        let asked = page.bounds.iter();
        asked
            .map(|asked| asked.holds((width, em)))
            .collect::<Vec<_>>()
    };
    let changes = match before {
        Some(before) => before != width && (is_asked || holds(before) != holds(width)),
        None => holds(width).contains(&true),
    };
    if changes {
        let view = window.current_view();
        let rooms = cx.global::<Rooms>();
        if let Some(changed) = rooms.watched.borrow_mut().get_mut(&view) {
            *changed = true;
        }
        window.defer(cx, move |_, cx| cx.notify(view));
    }
}

fn work_out(
    standing: &Standing,
    [hinted, said]: [&[Declaration]; 2],
    room: Option<Room>,
    values: Option<&Rc<Own>>,
    window: &mut Window,
    cx: &App,
) -> Worked {
    let page = cx.global::<Page>();
    let eye = Eye::new(At::New(standing));
    let sheet = &page.sheet;
    let mut matched: Vec<(u32, u32, Option<Beside>, &Declaration)> = Vec::new();
    for at in sheet.candidates(standing.sign) {
        let rule = &sheet.rules[at as usize];
        let fits = rule
            .within
            .is_none_or(|asked| room.is_some_and(|room| asked.holds(room)));
        if fits && rule.selector.matches(&eye) {
            for declaration in rule.block.iter() {
                let weight = rule.selector.weight + if declaration.important { 1 << 28 } else { 0 };
                matched.push((weight, rule.order, rule.selector.beside, declaration));
            }
        }
    }
    // Before every rule, whatever that weighs.
    matched.extend(hinted.iter().map(|declaration| (0, 0, None, declaration)));
    for declaration in said {
        // What an element says of itself weighs more than any rule that is not important.
        let weight = (1 << 27) + if declaration.important { 1 << 28 } else { 0 };
        matched.push((weight, u32::MAX, None, declaration));
    }
    matched.sort_by_key(|(weight, order, ..)| (*weight, *order));
    let text = window.text_system().clone();
    let zero = |font: &Font, size: f32| {
        let id = text.resolve_font(font);
        text.advance(id, px(size), '0')
            .map_or(size * 0.6, |advance| advance.width.as_f32())
    };
    let in_block =
        |parent: &Rc<Placed>| parent.computed().style.display == Some(gpui_kit::Display::Block);
    let is_button = standing.sign.tag.map(Name::text) == Some("button");
    let setting = Setting {
        shrinks: is_button && standing.parent.is_some_and(in_block),
        scale: page.scale.get(),
        face: &|family| (page.faces)(family, cx),
        zero: &zero,
    };
    let of = |beside: Option<Beside>, around: Option<&Computed>| {
        let said: Vec<&Declaration> = matched
            .iter()
            .filter(|(.., own, _)| *own == beside)
            .map(|(.., declaration)| *declaration)
            .collect();
        let shows = beside.is_none() || !said.is_empty();
        shows.then(|| compute(&said, around, &setting))
    };
    let first;
    let around = match standing.parent {
        Some(parent) => parent.computed().as_ref(),
        None => {
            // The page itself, or one apart from it: what the sheet's own values are there.
            let mut root = compute(&[], None, &setting);
            root.own = values.unwrap_or(&page.own).clone();
            first = root;
            &first
        }
    };
    let own = Rc::new(of(None, Some(around)).expect("an element comes to something"));
    let beside = |beside: Beside| {
        let mut computed = of(Some(beside), Some(&own))?;
        // `counter()` is only ever one of an element's own kind here.
        if computed
            .content
            .as_ref()
            .is_some_and(|text| text.starts_with("counter("))
        {
            computed.content = Some((standing.among.at_kind + 1).to_string().into());
        }
        let needs_content = matches!(beside, Beside::Before | Beside::After);
        let shows = !needs_content || computed.content.is_some();
        (shows && computed.kind != crate::computed::Kind::None).then(|| Rc::new(computed))
    };
    Worked {
        before: beside(Beside::Before),
        after: beside(Beside::After),
        thumb: beside(Beside::Thumb),
        hint: beside(Beside::Placeholder),
        own,
    }
}

impl crate::css::Width {
    fn holds(self, (width, em): Room) -> bool {
        let least = self.least.is_none_or(|least| width >= least.px(em));
        least && self.most.is_none_or(|most| width <= most.px(em))
    }
}

/// Something in an element, for its `:has()`.
pub trait Inside {
    fn sign(&self) -> &Sign;
    /// How it is by itself, whatever the pointer does.
    fn states(&self) -> States;
    fn each_child(&self, each: &mut dyn FnMut(&dyn Inside, Among));
}

/// Which of the sheet's `:has()` in `asked` hold for `element`. Only what is there as it is placed
/// counts: elements, not views, whose states nobody knows yet.
pub fn held(asked: u128, sheet: &Sheet, element: &dyn Inside) -> u128 {
    let mut holds = 0;
    for (at, holding) in sheet.holdings.iter().enumerate() {
        if asked & (1 << at) == 0 {
            continue;
        }
        let any = holding.any.iter().any(|(combinator, selector)| {
            let mut found = false;
            look_for(element, *combinator, selector, None, &mut found);
            found
        });
        if any {
            holds |= 1 << at;
        }
    }
    holds
}

/// Something in an element as the selectors of its `:has()` see it.
struct Within<'a> {
    element: &'a dyn Inside,
    among: Among,
    around: Option<&'a Within<'a>>,
}

impl Seen for Within<'_> {
    fn sign(&self) -> &Sign {
        self.element.sign()
    }
    fn states(&self) -> States {
        self.element.states()
    }
    fn among(&self) -> Among {
        self.among
    }
    fn holds(&self) -> u128 {
        0
    }
    fn is_empty(&self) -> bool {
        false
    }
    fn parent(&self) -> Option<&Self> {
        self.around
    }
    fn before(&self) -> Option<&Self> {
        None
    }
}

fn look_for(
    element: &dyn Inside,
    combinator: Combinator,
    selector: &crate::select::Selector,
    around: Option<&Within>,
    found: &mut bool,
) {
    element.each_child(&mut |child, among| {
        if *found {
            return;
        }
        let own = Within {
            element: child,
            among,
            around,
        };
        if selector.matches(&own) {
            *found = true;
        } else if combinator == Combinator::Within {
            look_for(child, combinator, selector, Some(&own), found);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{Apart, Page};
    use crate::{
        El, Name, el,
        motion::tests::{passes, window},
        notes, room, standing, stands_as,
    };
    use gpui_kit::{
        App, AppContext as _, Context, IntoElement, ParentElement as _, Render, RenderOnce,
        StatefulInteractiveElement as _, TestAppContext, VisualTestContext, Window, div, px,
    };
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    /// Notes how much room it is told there is around it as it is made.
    #[derive(IntoElement)]
    struct Fills(Rc<RefCell<Vec<Option<f32>>>>);

    impl RenderOnce for Fills {
        fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
            let wide = room(cx).map(|wide| wide.as_f32());
            self.0.borrow_mut().push(wide);
            div()
        }
    }

    /// What is as wide as the room it stands in is put right before the frame shows where that came out otherwise than
    /// it said, though no rule goes by the difference.
    #[gpui_kit::test]
    fn what_fills_a_room_is_as_wide_as_that_came_out(cx: &mut TestAppContext) {
        let (says, told) = (Rc::new(Cell::new(0_f32)), Rc::new(RefCell::new(Vec::new())));
        let (off, fills) = (says.clone(), told.clone());
        let cx = window(
            move || {
                let room = el("div.room").style("width: 300px;padding: 0 20px");
                let room = room.comes_out(px(300. + off.get()));
                room.child(Fills(fills.clone()).into_any_element())
            },
            cx,
        );
        for (off, by) in [
            (0., vec![Some(260.)]),
            (3., vec![Some(263.), Some(260.)]),
            // It says no more than it did.
            (3., vec![Some(260.)]),
        ] {
            says.set(off);
            told.borrow_mut().clear();
            passes(cx, 0);
            assert_eq!(*told.borrow(), by, "off by {off}");
        }
    }

    /// Asks for the look of so many others before it draws its own.
    #[derive(IntoElement)]
    struct Asks(usize);

    impl RenderOnce for Asks {
        fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
            for _ in 0..self.0 {
                stands_as(&["p.asked", "b"], window, cx);
            }
            el("p").child(el("i").child("One"))
        }
    }

    /// What a view only asks for the look of is not there. Whatever it asks, what it draws is the same element with every
    /// frame, by which the pointer, the keyboard and a hint that waits know it.
    #[gpui_kit::test]
    fn what_is_only_asked_for_its_look_leaves_no_trace(cx: &mut TestAppContext) {
        let asks = Rc::new(Cell::new(0));
        let own = asks.clone();
        let cx = window(
            move || el("div").child(el("b").child("Two")).put(Asks(own.get())),
            cx,
        );
        let drawn = |cx: &mut VisualTestContext| {
            notes::watch();
            passes(cx, 0);
            let seen = notes::seen().into_iter();
            seen.map(|own| (own.sign, own.path)).collect::<Vec<_>>()
        };
        let before = drawn(cx);
        assert!(before.iter().any(|(sign, _)| sign == "i"), "{before:?}");
        for count in 1..3 {
            asks.set(count);
            assert_eq!(drawn(cx), before, "as {count} were asked for");
        }
    }

    #[test]
    fn an_element_made_again_to_the_same_shows_the_same() {
        let row = || {
            let row = el("button.row").key("a").title("Go").press(|_, _, _| {});
            row.child(el("b").child("One")).child("now")
        };
        let shows = |own: El| own.shows(false).unwrap();
        let is = shows(row());
        assert_eq!(is, shows(row()));
        let others = [
            row().class("on"),
            row().key("b"),
            row().title("Come"),
            row().says("The first"),
            row().style("left: 1px"),
            row().disabled(true),
            row().attr("data-at", "1"),
            row().leads("there"),
            row().child("more"),
            row().child(el("i")),
            el("button.row").key("a").title("Go").child("One"),
        ];
        for other in others {
            assert_ne!(is, shows(other));
        }
        // What stands in another is no sibling of that.
        let within = el("p").child(el("b").child(el("i")));
        assert_ne!(shows(within), shows(el("p").child(el("b")).child(el("i"))));
        // Only who listens hears of more.
        let told = || row().aria_description("It leads on");
        assert_eq!(shows(told()), is);
        assert_ne!(told().shows(true), row().shows(true));
        assert_eq!(told().shows(true), told().shows(true));
        // Nothing is known of what draws itself, however far within.
        let drawn = el("p").child(el("b").put(div().child("One")));
        assert_eq!(drawn.shows(false), None);
    }

    /// A room of another width is drawn by the rules of the one it was, and then again by its own. One that
    /// says how wide it comes out is by its own at once, and is put right where that was wrong.
    #[gpui_kit::test]
    fn a_width_that_is_known_has_its_rules_from_the_first_drawing(cx: &mut TestAppContext) {
        let (wide, says) = (Rc::new(Cell::new(300_f32)), Rc::new(Cell::new(None::<f32>)));
        let drawn = Rc::new(RefCell::new(Vec::new()));
        let (own, known, told) = (wide.clone(), says.clone(), drawn.clone());
        let cx = window(
            move || {
                let told = told.clone();
                let high = move |high: gpui_kit::Pixels| told.borrow_mut().push(high.as_f32());
                let room = el("div.room").style(format!("width: {}px", own.get()));
                let room = match known.get() {
                    Some(off) => room.comes_out(px(own.get() + off)),
                    None => room,
                };
                room.child(el("i").lies(move |bounds, _, _| high(bounds.size.height)))
            },
            cx,
        );
        for (known, by) in [
            (None, vec![10., 30.]),
            (Some(0.), vec![30.]),
            (Some(100.), vec![10., 30.]),
        ] {
            says.set(known);
            wide.set(300.);
            passes(cx, 0);
            drawn.borrow_mut().clear();
            wide.set(90.);
            passes(cx, 0);
            passes(cx, 0);
            let mut drawn = drawn.borrow().clone();
            drawn.dedup();
            assert_eq!(drawn, by, "it says {known:?} more");
        }
    }

    /// What the sheet puts before an element has a ring of its own, as an element has.
    #[gpui_kit::test]
    fn what_stands_before_an_element_has_its_ring(cx: &mut TestAppContext) {
        let cx = window(|| el("div.ringed"), cx);
        cx.update(|window, _| window.set_scale_factor(1.));
        passes(cx, 0);
        // A line is drawn in parts, nothing else is.
        let ring = cx.update(|window, _| {
            let parts = window.rendered_scene().quads.iter();
            let parts = parts.map(|part| part.bounds.intersect(&part.content_mask.bounds));
            parts.reduce(|all, part| all.union(&part))
        });
        let ring = ring.expect("no ring").map(|side| side.as_f32());
        // Around the 30 pixels in the middle, one pixel off and two wide.
        let gpui_kit::Bounds { origin, size } = ring;
        assert_eq!(
            [origin.x, origin.y, size.width, size.height],
            [5., 2., 36., 36.]
        );
    }

    /// An element that is drawn in parts has what runs down its side in each of them, from the top of that part
    /// to its foot, so that no part leaves a gap in it, and what stands at one of its own ends there alone.
    #[gpui_kit::test]
    fn what_runs_along_an_element_is_in_every_part_of_it(cx: &mut TestAppContext) {
        let part = |high: f32, above: bool, below: bool| {
            let holds = el("b").style(format!("display: block; height: {high}px"));
            el("div.lined").child(holds).goes_on(above, below)
        };
        let cx = window(
            move || {
                el("div")
                    .child(part(20., false, true))
                    .child(part(30., true, true))
                    .child(part(40., true, false))
            },
            cx,
        );
        cx.update(|window, _| window.set_scale_factor(1.));
        passes(cx, 0);
        let mut drawn = |color: gpui_kit::Hsla| -> Vec<[f32; 2]> {
            cx.update(|window, _| {
                let quads = window.rendered_scene().quads.iter();
                let quads = quads.filter(|quad| quad.background.as_solid() == Some(color));
                let sides = quads.map(|quad| [quad.bounds.top(), quad.bounds.bottom()]);
                sides.map(|own| own.map(|side| side.as_f32())).collect()
            })
        };
        // Its own room is at its two ends alone.
        assert_eq!(drawn(gpui_kit::red()), [[0., 25.], [25., 55.], [55., 100.]]);
        assert_eq!(drawn(gpui_kit::blue()), [[98., 100.]]);
    }

    /// A sample in a look of its own goes by that alone: rules that look for the window's find nothing of it
    /// there, its values are not the window's, and what it is in answers in its place.
    #[gpui_kit::test]
    fn what_stands_apart_goes_by_its_own_look(cx: &mut TestAppContext) {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let pressed = Rc::new(Cell::new(0));
        let (told, presses) = (seen.clone(), pressed.clone());
        let look = |high: &str, words: &'static str| {
            let values = [("--high", high)].map(|(name, value)| (Name::of(name), Rc::from(value)));
            let root = el("div.as").attr("data-ways", words);
            root.apart(Apart::new(values))
        };
        let cx = window(
            move || {
                let (told, presses) = (told.clone(), presses.clone());
                let line = move |of: &'static str| {
                    let (told, presses) = (told.clone(), presses.clone());
                    let high = move |bounds: gpui_kit::Bounds<gpui_kit::Pixels>| {
                        told.borrow_mut().push((of, bounds.size.height.as_f32()));
                    };
                    let line = el("div.tall")
                        .key(of)
                        .lies(move |bounds, _, _| high(bounds));
                    line.press(move |_, _, _| presses.set(presses.get() + 1))
                };
                let window = el("div.as")
                    .attr("data-ways", "one two")
                    .own("--high", "12px");
                let samples = [look("7px", "two"), look("9px", "none")];
                let [first, second] = samples;
                window
                    .child(line("window"))
                    .child(first.child(line("first")))
                    .child(second.child(line("second")))
            },
            cx,
        );
        passes(cx, 0);
        let mut drawn = seen.borrow().clone();
        drawn.dedup();
        // Those of a window with the word `one` are twice as high.
        assert_eq!(drawn[..3], [("window", 24.), ("first", 7.), ("second", 9.)]);
        let at = |y: f32| gpui_kit::point(px(5.), px(y));
        for (y, count) in [(5., 1), (27., 1), (35., 1)] {
            cx.simulate_click(at(y), gpui_kit::Modifiers::default());
            assert_eq!(pressed.get(), count, "at {y}");
        }
    }

    /// What was worked out for a sample stays as the window gets another look, for which all else is worked out
    /// again: what is kept in it is not drawn anew.
    #[gpui_kit::test]
    fn what_stands_apart_stays_as_the_window_changes(cx: &mut TestAppContext) {
        let told = Rc::new(Cell::new((0, 0)));
        let own = told.clone();
        let cx = window(
            move || {
                let own = own.clone();
                let at = |which: usize| {
                    let own = own.clone();
                    gpui_kit::canvas(
                        move |_, _, cx| {
                            let mut both = own.get();
                            match which {
                                0 => both.0 = standing(cx),
                                _ => both.1 = standing(cx),
                            }
                            own.set(both);
                        },
                        |_, _, _, _| {},
                    )
                };
                let sample = el("div.as").apart(Apart::new([]));
                el("div").put(at(0)).child(sample.put(at(1)))
            },
            cx,
        );
        passes(cx, 0);
        let before = told.get();
        cx.update(|_, cx| {
            let page = cx.global::<Page>();
            let (sheet, own, faces) = (page.sheet.clone(), page.own.clone(), page.faces.clone());
            Page::show(sheet, own, faces, cx);
        });
        passes(cx, 0);
        let after = told.get();
        assert_ne!(before.0, after.0);
        assert_eq!(before.1, after.1);
    }

    /// What stands in a grid is as wide as its place there without its margins, and so is what it holds.
    #[gpui_kit::test]
    fn an_item_of_a_grid_keeps_its_margins(cx: &mut TestAppContext) {
        let told = Rc::new(RefCell::new(Vec::new()));
        let own = told.clone();
        let cx = window(
            move || {
                let within = |own: &Rc<RefCell<Vec<(f32, f32)>>>| {
                    let own = own.clone();
                    let lies = move |bounds: gpui_kit::Bounds<gpui_kit::Pixels>,
                                     _: &mut Window,
                                     _: &mut gpui_kit::App| {
                        own.borrow_mut()
                            .push((bounds.left().as_f32(), bounds.size.width.as_f32()));
                    };
                    el("i").style("flex: 1 1 0; min-width: 0").lies(lies)
                };
                let grid = "display: grid; width: 300px; height: 100px; \
                            grid-template: auto minmax(0, 1fr) / 100px minmax(0, 1fr)";
                el("div")
                    .style(grid)
                    .child(el("div").style("grid-column: 1 / 3; height: 20px"))
                    .child(el("div").style("height: 10px"))
                    .child(
                        el("div")
                            .style("display: flex; min-width: 0; margin: 0 7px 7px 0")
                            .child(within(&own)),
                    )
            },
            cx,
        );
        passes(cx, 0);
        assert_eq!(told.borrow().last(), Some(&(100., 193.)));
    }

    /// Whether a box is a grid is told by what it is now: what stands freely in one that comes where a grid was
    /// before does not go by that one's columns.
    #[gpui_kit::test]
    fn what_was_a_grid_is_none_to_what_comes_there(cx: &mut TestAppContext) {
        let (is_grid, told) = (Rc::new(Cell::new(true)), Rc::new(RefCell::new(Vec::new())));
        let (turns, own) = (is_grid.clone(), told.clone());
        let cx = window(
            move || {
                let look = match turns.get() {
                    true => "display: grid; grid-template-columns: 60px 40px",
                    false => "display: block",
                };
                let own = own.clone();
                let part = el("b")
                    .style("position: absolute; left: 0; width: 50%; height: 9px; grid-area: 1 / 2")
                    .lies(move |bounds, _, _| {
                        let lies = (bounds.left().as_f32(), bounds.size.width.as_f32());
                        own.borrow_mut().push(lies);
                    });
                el("div")
                    .style(format!(
                        "position: relative; width: 100px; height: 10px; {look}"
                    ))
                    .child(part)
            },
            cx,
        );
        passes(cx, 0);
        assert_eq!(told.borrow().last(), Some(&(60., 20.)));
        is_grid.set(false);
        passes(cx, 0);
        assert_eq!(told.borrow().last(), Some(&(0., 50.)));
    }

    /// What is kept as it was drawn goes by the room it is in as anything else does.
    #[gpui_kit::test]
    fn what_is_kept_is_drawn_again_as_its_room_changes(cx: &mut TestAppContext) {
        struct Kept(Rc<Cell<f32>>);
        impl Render for Kept {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let high = self.0.clone();
                el("i").lies(move |bounds, _, _| high.set(bounds.size.height.as_f32()))
            }
        }
        #[derive(IntoElement)]
        struct Asks(gpui_kit::Entity<Kept>);
        impl gpui_kit::RenderOnce for Asks {
            fn render(self, _: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
                self.0.kept(px(80.), standing(cx))
            }
        }
        let wide = Rc::new(Cell::new(300));
        let high = Rc::new(Cell::new(0.));
        let view = cx.new(|_| Kept(high.clone()));
        let own = wide.clone();
        let cx = window(
            move || {
                let view = view.clone();
                let room = el("div.room").style(format!("width: {}px", own.get()));
                room.put(Asks(view))
            },
            cx,
        );
        passes(cx, 0);
        assert_eq!(high.get(), 10.);
        wide.set(90);
        passes(cx, 0);
        assert_eq!(high.get(), 30.);
        wide.set(300);
        passes(cx, 0);
        assert_eq!(high.get(), 10.);
    }
}
