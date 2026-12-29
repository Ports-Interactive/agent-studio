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
use gpui_kit::{App, Bounds, Font, Global, Hsla, Pixels, Point, Window, px, size};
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
    worked: RefCell<FxHashMap<u64, Rc<Worked>>>,
    asks: RefCell<FxHashMap<Sign, Rc<Asked>>>,
    /// The widths its rules ask of what they are within, each once.
    bounds: Vec<crate::css::Width>,
    pub(crate) drawn: Drawn,
    /// Since when what pulses does, all of it together.
    pub(crate) began: std::time::Instant,
}

impl Global for Page {}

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
        let (scale, revision, began) = match cx.try_global::<Self>() {
            Some(page) => (page.scale.get(), page.revision.get() + 1, page.began),
            None => (1., 0, cx.background_executor().now()),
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
            worked: RefCell::default(),
            asks: RefCell::default(),
            drawn: Drawn::default(),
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
            self.worked.borrow_mut().clear();
            self.drawn.clear();
            self.revision.set(self.revision.get() + 1);
        }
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

    /// The path of the one it stands in.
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

/// The element that what is drawn now stands in.
pub fn around() -> Option<Rc<Placed>> {
    WALK.with_borrow(|walk| walk.last().map(|step| step.placed.clone()))
}

/// A number for how what is drawn now looks by where it stands, which changes with that: what is kept as
/// it was drawn is drawn again then.
pub fn standing(cx: &App) -> u64 {
    let page = cx.global::<Page>();
    let mut hash = DefaultHasher::new();
    if let Some(around) = around() {
        around.key.hash(&mut hash);
        if let Some(room) = own_room(&around, cx) {
            page.holds(room, &mut hash);
        }
    }
    stirred(page.revision(), hash.finish())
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
    /// What the pointer and the keyboard do to it, by its path, as far as the sheet asks.
    pub touched: &'a mut dyn FnMut(u64, Asks, &mut Window, &mut App) -> States,
}

/// Places the next child of what is laid out now.
pub fn place(new: New, window: &mut Window, cx: &mut App) -> Rc<Placed> {
    let step = WALK.with_borrow(|walk| walk.last().cloned());
    let page = cx.global::<Page>();
    page.follow(window.scale_factor());
    let asks = page.asks(new.sign, step.as_ref().map(|step| &step.placed));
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
    let states = new.states | (new.touched)(path, asks, window, cx);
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
        parent.map_or(0, |parent| parent.key).hash(&mut hash);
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
    let page = cx.global::<Page>();
    let known = page.worked.borrow().get(&key).cloned();
    let worked = known.unwrap_or_else(|| {
        let own = [new.hinted, new.said];
        let worked = Rc::new(work_out(&standing, own, room, window, cx));
        let page = cx.global::<Page>();
        let mut all = page.worked.borrow_mut();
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
}

impl Global for Rooms {}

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
        window.defer(cx, move |_, cx| cx.notify(view));
    }
}

fn work_out(
    standing: &Standing,
    [hinted, said]: [&[Declaration]; 2],
    room: Option<Room>,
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
            // The page itself: what the sheet's own values are.
            let mut root = compute(&[], None, &setting);
            root.own = page.own.clone();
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
    use crate::{
        El, el,
        motion::tests::{passes, window},
        room, standing,
    };
    use gpui_kit::{
        App, AppContext as _, Context, IntoElement, ParentElement as _, Render, RenderOnce,
        StatefulInteractiveElement as _, TestAppContext, Window, div, px,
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
