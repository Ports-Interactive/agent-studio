//! The memories of a computer as a web, by which of them lead to which (picked on 2026-12-28 from ways drawn over
//! the user's own: "2C as part of the full context page (not here) where I can grab the dots like in obsidian
//! graph"). Each is a dot as large as what it says and in the color of when it was read last, those of a project
//! around one place. A dot is taken along and those joined to it come with it; the wheel looks closer; and one
//! that is pressed opens at the side.
mod forces;
mod names;
mod paint;
#[cfg(test)]
mod tests;

use super::{
    data::{Item, Kind, Look},
    map::{Heat, legend},
    shows,
    state::{Beside, Files, View as Shown},
    words::{self, size},
};
use crate::{
    kit::{Child, El, Press, el, ib, kept_but_for, many},
    model::HasModel,
    ui::made_of,
};
use forces::{Before, Dot, Forces, Point, around};
use gpui_kit::{
    App, Bounds, Context, DispatchPhase, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render,
    ScrollDelta, ScrollEvent, SharedString, StatefulInteractiveElement as _, Window, px,
};
use names::{Part, Places, cut, rows};
use paint::{Letters, Sheet, Sides, Written};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

/// How high it is at least and at most, and what of the window stands below it: the edge of the page and that of the
/// sheet it is on, so that the page has nothing to scroll for it.
const HIGH: [f32; 2] = [380., 1400.];
const BENEATH: f32 = 30. + 7.;
/// How far one can look away from it and closer, and how large all of it is shown at most, and one project.
const ZOOMS: [f32; 2] = [0.12, 5.];
const WHOLE: f32 = 1.5;
const CLOSE: f32 = 2.4;
/// How far around it the web has room as all of it shows.
const EDGE: f32 = 34.;
/// How near to a dot the pointer is on it, and how far one is dragged before it is.
const NEAR: f32 = 9.;
const FIRM: f32 = 3.;
/// How many pixels a turn of the wheel by a line is.
const LINE: f32 = 20.;
/// How long a step is, and how many of them a frame makes up for at most.
const STEP: Duration = Duration::from_micros(16_667);
const MOST: u32 = 4;
/// How wide what is told beside a dot is at most, how far from that and from the edges of the room, and about how wide
/// a letter of it is, by how large it is.
const TOLD: f32 = 300.;
const OFF: f32 = 12.;
const FREE: f32 = 4.;
const LETTER: f32 = 0.56;
/// How much of its height is around its lines, how far its parts are from one another, and how high a line is by how
/// large its letters are.
const CARD: [f32; 3] = [17., 3., 1.4];
/// Where the buttons that look closer lie, from the left and the foot, and how large they are.
const TOOLS: [f32; 3] = [12., 92., 34.];
/// How high the name of a project is, how much of its width is none of its letters, how long it is at most, and from how
/// many memories on it has one in any case.
const NAMED: f32 = 22.;
const AROUND: f32 = 16. + 6.;
const LONG: usize = 28;
const MANY: usize = 12;

/// How far to the right and down the web is shown, and how large.
#[derive(Clone, Copy, Debug, PartialEq)]
struct View {
    x: f32,
    y: f32,
    z: f32,
}

impl View {
    /// All of `around` in the middle of a room so wide and high, and no larger than `most`.
    fn of(around: [f32; 4], (wide, high): (f32, f32), most: f32) -> Self {
        let [left, top, right, foot] = around;
        let (w, h) = ((right - left).max(1.), (foot - top).max(1.));
        let z = ((wide - 2. * EDGE) / w).min((high - 2. * EDGE) / h);
        let z = z.clamp(0.01, most);
        Self {
            x: wide / 2. - (left + right) / 2. * z,
            y: high / 2. - (top + foot) / 2. * z,
            z,
        }
    }

    fn place(self, (x, y): Point) -> Point {
        (x * self.z + self.x, y * self.z + self.y)
    }

    /// What stands at a place of the room.
    fn back(self, (x, y): Point) -> Point {
        ((x - self.x) / self.z, (y - self.y) / self.z)
    }

    /// As much larger as `by` says, with what is at `about` staying there. A web so large that all of it is shown
    /// smaller than one can look at others is looked at from no further away.
    fn zoomed(self, by: f32, about: Point) -> Self {
        let z = (self.z * by).clamp(ZOOMS[0].min(self.z), ZOOMS[1]);
        let by = z / self.z;
        Self {
            x: about.0 - (about.0 - self.x) * by,
            y: about.1 - (about.1 - self.y) * by,
            z,
        }
    }
}

/// A memory of the web.
struct Node {
    path: SharedString,
    name: SharedString,
    about: SharedString,
    heat: Heat,
    /// What it takes, and how it was used.
    facts: String,
    /// How many it leads to, and how many lead to it.
    leads: usize,
    named: usize,
}

impl Node {
    fn is_joined(&self) -> bool {
        self.leads + self.named > 0
    }

    /// All that is told of it beside its name.
    fn told(&self) -> String {
        let ways = [("leads to", self.leads), ("named by", self.named)];
        let ways = ways.into_iter().filter(|(_, count)| *count > 0);
        let ways: String = ways
            .map(|(says, count)| format!(", {says} {count}"))
            .collect();
        format!("{}{ways}", self.facts)
    }
}

struct Group {
    name: SharedString,
    /// The folder of its memories, by which it is the same as the files are read again.
    folder: SharedString,
    count: usize,
}

/// The web of a look: everything of it goes by the places its dots have in it.
#[derive(Default)]
struct Made {
    nodes: Rc<Vec<Node>>,
    /// All their names, for whoever is read them.
    names: SharedString,
    groups: Vec<Group>,
    /// Each dot by its path, for it to be where it was as the files are read again.
    places: HashMap<SharedString, usize>,
    links: Rc<Vec<(usize, usize)>>,
    /// The dots, those first that are joined to most.
    order: Rc<Vec<usize>>,
    forces: Forces,
}

/// What a look has for a web, before its dots have their places.
struct Told {
    nodes: Vec<Node>,
    groups: Vec<Group>,
    /// Of each its group, and how large it is.
    dots: Vec<(usize, f32)>,
    links: Vec<(usize, usize)>,
}

/// What is held with the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Held {
    Dot(usize),
    /// The ground beneath, by what of it is.
    Ground(Point),
}

/// How it is held: from where, and by which button, with which it is let go of.
struct Hold {
    what: Held,
    from: gpui_kit::Point<Pixels>,
    button: MouseButton,
}

/// What has its place in the room as long as nothing of it changes, by all that each goes by.
struct Rests {
    /// Where the dots are that rest.
    dots: Rc<Places>,
    dots_of: u64,
    /// What stands over the web: the buttons, and the name of each project where it is. Those stay where they are while a
    /// dot is taken along.
    over: Rc<Places>,
    names: Rc<Vec<(usize, Part)>>,
    names_of: u64,
}

pub struct Web {
    files: Entity<Files>,
    /// What it is made of, or is being made of, and of which computer.
    of: Option<Rc<Look>>,
    at: Option<SharedString>,
    made: Made,
    /// It is on its way to rest for the first time, which nobody sees.
    comes: bool,
    /// Counts what was asked of its background, whose answers before the last are of another web.
    turn: u64,
    /// Counts what its reader did with it, after which nothing it was on its way to is of any use, and whether that is
    /// worked out now.
    touch: u64,
    settles: bool,
    /// Counts what changed of the dots that rest, which stay as they were drawn until then.
    stands: u64,
    rests: RefCell<Option<Rc<Rests>>>,
    /// What moves does so with a dot that is taken along, and not to make room for others.
    pulled: bool,
    /// Where the dots are shown now, between two steps: as many as there are.
    shown: Rc<Vec<Dot>>,
    /// When the last step was due.
    last: Option<Instant>,
    /// None while all of it shows, however large its room is.
    view: Option<View>,
    /// The project that was brought close by its name, by its folder, until its reader goes elsewhere.
    close: Option<SharedString>,
    lies: Bounds<Pixels>,
    /// How far down in the window it begins while the page is not scrolled, as wide as that is.
    top: Pixels,
    /// The dot the pointer is on, or the keyboard.
    near: Option<usize>,
    by_keys: bool,
    held: Option<Hold>,
    /// What is held was moved.
    moved: bool,
    /// On which side of its dot each name was, whether that of a project was over it, and where beside a dot what is told of
    /// it.
    sides: Sides,
    heads: RefCell<HashMap<usize, bool>>,
    tip: Cell<Option<(usize, Tip)>>,
    written: Written,
    focus: FocusHandle,
}

/// Where what is told of a dot stands: to its right or its left, or over or under it where neither has room; and below
/// or above it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Corner {
    right: Option<bool>,
    down: bool,
}

/// What is told of a dot, at which corner of it and in which part of the room. One that is too long for that begins at
/// the top of the room.
#[derive(Clone, Copy, Debug)]
struct Tip {
    corner: Corner,
    part: Part,
    is_long: bool,
}

/// How large the dot of a memory is that takes so many tokens.
fn radius_of(tokens: u64) -> f32 {
    3.2 + (tokens as f32).sqrt().min(90.) / 13.
}

/// The memories of a look, by the folder each lies in: only those of one lead to one another. Those of all Standalone
/// chats are together, each of which has a folder of its own.
fn memories(look: &Look) -> Vec<(usize, &Item, String)> {
    let all = look.items.iter().enumerate();
    let all = all.filter(|(_, item)| item.kind == Kind::Memory);
    all.map(|(at, item)| {
        let is_alone = look.project_of(item).is_some_and(|own| own.is_alone());
        let folder = agent_studio_core::memories::folder_of(&item.path);
        let folder = folder.filter(|_| !is_alone).unwrap_or_default();
        (at, item, folder.to_owned())
    })
    .collect()
}

impl Told {
    fn of(look: &Look, now: i64) -> Self {
        let all = memories(look);
        // A project may have several folders of them, each of which is a web of its own.
        let mut folders: Vec<&str> = Vec::new();
        let mut groups: Vec<Group> = Vec::new();
        let mut dots: Vec<(usize, f32)> = Vec::new();
        let mut placed: HashMap<usize, usize> = HashMap::new();
        for (at, item, folder) in &all {
            let group = folders.iter().position(|own| own == folder);
            let group = group.unwrap_or_else(|| {
                folders.push(folder);
                groups.push(Group {
                    folder: folder.clone().into(),
                    name: words::of(item, look),
                    count: 0,
                });
                folders.len() - 1
            });
            groups[group].count += 1;
            placed.insert(*at, dots.len());
            dots.push((group, radius_of(item.tokens)));
        }
        let mut links: Vec<(usize, usize)> = Vec::new();
        let mut ways = vec![(0, 0); dots.len()];
        for (at, item, _) in &all {
            for to in &item.leads {
                if let (Some(from), Some(to)) = (placed.get(at), placed.get(to)) {
                    ways[*from].0 += 1;
                    ways[*to].1 += 1;
                    // Two that lead to one another are joined once.
                    links.push((*from.min(to), *from.max(to)));
                }
            }
        }
        links.sort_unstable();
        links.dedup();
        let nodes = all
            .iter()
            .zip(ways)
            .map(|((_, item, _), (leads, named))| Node {
                path: item.path.clone(),
                name: item.name.clone(),
                about: item.about.clone().unwrap_or_default(),
                heat: Heat::of_look(item, look, now),
                facts: format!(
                    "{}, {}",
                    size(item.tokens),
                    words::used_says(item, look.counted, now)
                ),
                leads,
                named,
            });
        Self {
            nodes: nodes.collect(),
            groups,
            dots,
            links,
        }
    }
}

impl Made {
    /// The web of `nodes` whose dots `forces` moves.
    fn new(nodes: Vec<Node>, groups: Vec<Group>, forces: Forces) -> Self {
        let places = nodes.iter().enumerate();
        let places = places.map(|(at, node)| (node.path.clone(), at)).collect();
        let mut order: Vec<usize> = (0..nodes.len()).collect();
        order.sort_by_key(|at| (std::cmp::Reverse(forces.joined[*at]), *at));
        Self {
            names: names_of(&nodes),
            nodes: Rc::new(nodes),
            groups,
            places,
            links: Rc::new(forces.links.clone()),
            order: Rc::new(order),
            forces,
        }
    }

    /// Whether the same memories stand together and lead to the same.
    fn is_of(&self, told: &Told) -> bool {
        let pairs = told.nodes.iter().zip(&*self.nodes);
        let dots = told.dots.iter().zip(&self.forces.dots);
        told.links == *self.links
            && told.nodes.len() == self.nodes.len()
            && pairs.into_iter().all(|(one, other)| one.path == other.path)
            && dots
                .into_iter()
                .all(|((group, _), dot)| *group == dot.group)
    }
}

fn names_of(nodes: &[Node]) -> SharedString {
    let names: Vec<&str> = nodes.iter().map(|node| node.name.as_ref()).collect();
    names.join(", ").into()
}

impl Web {
    pub fn new(files: &Entity<Files>, cx: &mut Context<Self>) -> Self {
        cx.observe(files, |web: &mut Self, _, cx| {
            web.looks(cx);
            cx.notify();
        })
        .detach();
        let (nav, frame) = (cx.model().nav.clone(), cx.model().frame.clone());
        cx.observe(&nav, |web, _, cx| web.looks(cx)).detach();
        cx.observe(&frame, |web, _, cx| web.looks(cx)).detach();
        let mut own = Self {
            files: files.clone(),
            of: None,
            at: None,
            made: Made::default(),
            comes: false,
            turn: 0,
            touch: 0,
            settles: false,
            stands: 0,
            rests: RefCell::default(),
            pulled: false,
            shown: Rc::default(),
            last: None,
            view: None,
            close: None,
            lies: Bounds::default(),
            top: px(0.),
            near: None,
            by_keys: false,
            held: None,
            moved: false,
            sides: Sides::default(),
            heads: RefCell::default(),
            tip: Cell::default(),
            written: Written::default(),
            focus: cx.focus_handle(),
        };
        own.reads(cx);
        #[cfg(test)]
        {
            let own = Last(cx.entity());
            cx.set_global(own);
        }
        own
    }

    /// What is new is worked out while the page shows, and as it shows again.
    fn looks(&mut self, cx: &mut Context<Self>) {
        if shows("context", cx) {
            self.reads(cx);
        }
        self.follows(cx);
    }

    /// Whoever goes elsewhere lets go of what they hold here, which nothing here hears of.
    fn follows(&mut self, cx: &mut Context<Self>) {
        let files = self.files.read(cx);
        let is_here = shows("context", cx) && files.view == Shown::Web && !files.tidies;
        if !is_here && self.held.is_some() {
            self.lets_go(false, cx);
        }
    }

    /// Shows nothing, as before a computer's memories are there: none of the ones before can be pressed any more.
    fn begins_anew(&mut self) {
        (self.made, self.shown, self.comes) = (Made::default(), Rc::default(), true);
        (self.view, self.near, self.held) = (None, None, None);
        self.close = None;
        self.moved = false;
        self.changed();
    }

    /// The dots are others by now.
    fn changed(&mut self) {
        (self.touch, self.stands) = (self.touch + 1, self.stands + 1);
        self.pulled = false;
        self.sides.borrow_mut().clear();
        self.heads.borrow_mut().clear();
        self.tip.set(None);
    }

    /// Takes the memories of the computer that shows, as they were read last.
    fn reads(&mut self, cx: &mut Context<Self>) {
        let (look, at) = {
            let files = self.files.read(cx);
            (files.look(cx), files.at(cx))
        };
        let is_other = self.at != at;
        let same = match (&self.of, &look) {
            (Some(own), Some(look)) => Rc::ptr_eq(own, look),
            (None, None) => true,
            _ => false,
        };
        if same && !is_other {
            return;
        }
        (self.of, self.at) = (look.clone(), at);
        // What is still being made is of the files as they were.
        self.turn += 1;
        if is_other {
            self.begins_anew();
        }
        let Some(look) = look else { return };
        let told = Told::of(&look, cx.now() / 1000);
        if !self.comes && self.made.is_of(&told) {
            self.made.names = names_of(&told.nodes);
            (self.made.nodes, self.made.groups) = (Rc::new(told.nodes), told.groups);
            let shown = Rc::make_mut(&mut self.shown);
            for (dot, (_, radius)) in told.dots.into_iter().enumerate() {
                self.made.forces.grows(dot, radius);
                shown[dot].radius = radius;
            }
            (self.stands, self.touch) = (self.stands + 1, self.touch + 1);
            return;
        }
        let Told {
            nodes,
            groups,
            dots,
            links,
        } = told;
        let was = |node: &Node| self.made.places.get(&node.path).copied();
        let was: Vec<Option<usize>> = nodes.iter().map(was).collect();
        let group = |own: &Group| {
            let mut before = self.made.groups.iter();
            before.position(|before| before.folder == own.folder)
        };
        let known: Vec<Option<usize>> = groups.iter().map(group).collect();
        let before = was.iter().chain(&known).any(Option::is_some);
        let before = before.then(|| self.made.forces.clone());
        if before.is_none() {
            self.begins_anew();
        }
        let looked_at = self.looked_at();
        let turn = self.turn;
        let makes = cx.background_executor().spawn(async move {
            if let Some(web) = &before {
                let before = Before {
                    web,
                    was: &was,
                    groups: &known,
                    looked_at,
                };
                return Forces::after(before, &dots, links);
            }
            let mut forces = Forces::new(&dots, links);
            forces.settles();
            forces
        });
        cx.spawn(async move |web, cx| {
            let forces = makes.await;
            let _ = web.update(cx, |web, cx| {
                if web.turn != turn {
                    return;
                }
                if web.looked_at() != looked_at {
                    // Its reader looks at another project by now, which is the one to keep its place.
                    web.of = None;
                    return web.reads(cx);
                }
                web.takes(Made::new(nodes, groups, forces));
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows another web, in which whatever this one has goes on from where it is by now: others make room for what
    /// came, in sight.
    fn takes(&mut self, mut made: Made) {
        let was = std::mem::take(&mut self.made);
        let now = |at: usize| made.places.get(&was.nodes.get(at)?.path).copied();
        self.near = self.near.and_then(now);
        self.held = self.held.take().and_then(|held| {
            let what = match held.what {
                Held::Dot(dot) => Held::Dot(now(dot)?),
                held => held,
            };
            Some(Hold { what, ..held })
        });
        self.moved &= self.held.is_some();
        for (path, from) in &was.places {
            if let Some(to) = made.places.get(path) {
                made.forces.takes(*to, &was.forces, *from);
            }
        }
        let held = self.held.as_ref().map(|held| held.what);
        if let Some(Held::Dot(dot)) = held.filter(|_| self.moved) {
            made.forces.holds(dot, made.forces.dots[dot].at);
        }
        (self.made, self.comes) = (made, false);
        self.shown = Rc::new(self.made.forces.shown(1.));
        self.changed();
    }

    fn room(&self) -> (f32, f32) {
        let own = self.lies.size;
        (own.width.as_f32(), own.height.as_f32())
    }

    fn view(&self) -> View {
        self.view.unwrap_or_else(|| {
            let all = around(&*self.shown).unwrap_or([0., 0., 1., 1.]);
            View::of(all, self.room(), WHOLE)
        })
    }

    /// The project whoever looks closer has before them, which keeps its place: the one they brought close, or whichever has a
    /// dot nearest to the middle.
    fn looked_at(&self) -> Option<usize> {
        let mut groups = self.made.groups.iter();
        let close = self.close.as_ref();
        let close = close.and_then(|close| groups.position(|own| own.folder == *close));
        if close.is_some() {
            return close;
        }
        let (wide, high) = self.room();
        let (x, y) = self.view?.back((wide / 2., high / 2.));
        let far = |dot: &Dot| (dot.at.0 - x).hypot(dot.at.1 - y) - dot.radius;
        let nearest = self.shown.iter().min_by(|a, b| far(a).total_cmp(&far(b)));
        nearest.map(|dot| dot.group)
    }

    /// Where the pointer is in the room.
    fn inside(&self, at: gpui_kit::Point<Pixels>) -> Point {
        let at = at - self.lies.origin;
        (at.x.as_f32(), at.y.as_f32())
    }

    /// The dot at a place of the room.
    fn dot_at(&self, at: Point) -> Option<usize> {
        let view = self.view();
        let far = self.shown.iter().enumerate().map(|(place, dot)| {
            let (x, y) = view.place(dot.at);
            (place, (x - at.0).hypot(y - at.1) - dot.radius * view.z)
        });
        let near = far.filter(|(_, far)| *far < NEAR);
        near.min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(place, _)| place)
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        window.prevent_default();
        // Another button changes nothing of what is held.
        if self.held.is_some() {
            return;
        }
        self.focus.focus(window, cx);
        let at = self.inside(event.position);
        let dot = self
            .dot_at(at)
            .filter(|_| event.button == MouseButton::Left);
        self.held = Some(Hold {
            what: dot.map_or_else(|| Held::Ground(self.view().back(at)), Held::Dot),
            from: event.position,
            button: event.button,
        });
        self.moved = false;
        self.near = dot;
        cx.notify();
    }

    fn drag(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(held) = &self.held else {
            return;
        };
        if event.pressed_button != Some(held.button) {
            // It was let go of where nobody told of it.
            return self.lets_go(false, cx);
        }
        let by = event.position - held.from;
        if !self.moved && by.x.as_f32().hypot(by.y.as_f32()) < FIRM {
            return;
        }
        (self.moved, self.touch) = (true, self.touch + 1);
        self.leads(event.position);
        cx.notify();
    }

    /// Has what is held be where the pointer is. The view stays as it is from here on, whatever the web comes to.
    fn leads(&mut self, pointer: gpui_kit::Point<Pixels>) {
        let Some(what) = self.held.as_ref().map(|held| held.what) else {
            return;
        };
        let (view, at) = (self.view(), self.inside(pointer));
        self.view = Some(view);
        match what {
            Held::Dot(dot) => {
                self.pulled |= self.made.forces.rests();
                self.made.forces.holds(dot, view.back(at));
            }
            Held::Ground(on) => {
                self.close = None;
                self.view = Some(View {
                    x: at.0 - on.0 * view.z,
                    y: at.1 - on.1 * view.z,
                    ..view
                });
            }
        }
    }

    /// The pointer, which rests, is on a dot no more that went from beneath it.
    fn leaves(&mut self, pointer: gpui_kit::Point<Pixels>) {
        if self.held.is_none() && !self.by_keys && self.near.is_some() {
            let on = self.dot_at(self.inside(pointer));
            self.near = self.near.filter(|near| on == Some(*near));
        }
    }

    /// It lies there in the window. Where that is elsewhere what is held stays beneath the pointer, which hears nothing of
    /// it. Answers whether it looks another way by that.
    fn lies_at(&mut self, bounds: Bounds<Pixels>, pointer: gpui_kit::Point<Pixels>) -> bool {
        // Scrolled, the page has it further up.
        let top = match self.lies.size.width == bounds.size.width {
            true => self.top.max(bounds.top()),
            false => bounds.top(),
        };
        let is_other = self.lies.size != bounds.size || self.top != top;
        let is_elsewhere = self.lies.origin != bounds.origin;
        (self.lies, self.top) = (bounds, top);
        if !is_elsewhere {
            return is_other;
        }
        if self.moved && self.held.is_some() {
            self.leads(pointer);
            return true;
        }
        // Whether the pointer is on a dot still is looked at as that is drawn.
        is_other || self.near.is_some()
    }

    /// What was held is let go of: a dot that was only pressed opens.
    fn lets_go(&mut self, pressed: bool, cx: &mut Context<Self>) {
        let Some(held) = self.held.take() else {
            return;
        };
        self.made.forces.lets_go();
        self.touch += 1;
        if let (Held::Dot(dot), false, true) = (held.what, self.moved, pressed) {
            self.opens(dot, cx);
        }
        // One that was taken along goes back, from beneath a pointer that rests.
        self.near = self.near.filter(|_| !self.moved);
        self.moved = false;
        cx.notify();
    }

    fn opens(&mut self, dot: usize, cx: &mut Context<Self>) {
        let Some(path) = self.made.nodes.get(dot).map(|node| node.path.clone()) else {
            return;
        };
        self.files
            .update(cx, |files, cx| files.opens(&path, None, cx));
    }

    /// Looks closer, or from further away, where the wheel turns. Answers whether that did anything: the page is
    /// scrolled by what this has no use for.
    fn wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) -> bool {
        // What is held would go from beneath the pointer.
        if self.held.is_some() {
            return true;
        }
        let by = match event.delta {
            ScrollDelta::Lines(lines) => lines.y * LINE,
            ScrollDelta::Pixels(pixels) => pixels.y.as_f32(),
        };
        let at = self.inside(event.position);
        let (was, view) = (self.view(), self.view().zoomed((by * 0.0045).exp(), at));
        if view.z == was.z {
            return false;
        }
        (self.view, self.close) = (Some(view), None);
        self.near = self.dot_at(at);
        cx.notify();
        true
    }

    fn zooms(&mut self, by: f32, cx: &mut Context<Self>) {
        if self.held.is_some() {
            return;
        }
        let (wide, high) = self.room();
        self.view = Some(self.view().zoomed(by, (wide / 2., high / 2.)));
        self.close = None;
        cx.notify();
    }

    /// Shows the project `group` as large as all of it has room.
    fn shows(&mut self, group: usize, cx: &mut Context<Self>) {
        // What is held would go from beneath the pointer.
        if self.held.is_some() {
            return;
        }
        let own = self.shown.iter().filter(|dot| dot.group == group);
        self.view = around(own).map(|around| View::of(around, self.room(), CLOSE));
        self.close = self.made.groups.get(group).map(|own| own.folder.clone());
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let held = event.keystroke.modifiers;
        if held.control || held.alt || held.platform || self.held.is_some() {
            return;
        }
        let next = match event.keystroke.key.as_str() {
            "left" => self.next((-1., 0.)),
            "right" => self.next((1., 0.)),
            "up" => self.next((0., -1.)),
            "down" => self.next((0., 1.)),
            // One after another, those first that are joined to most: no way may lead to one by its side alone.
            "pagedown" => self.after(1),
            "pageup" => self.after(-1),
            "home" => self.made.order.first().copied(),
            "end" => self.made.order.last().copied(),
            "enter" | "space" => {
                if let Some(near) = self.near {
                    self.opens(near, cx);
                    cx.stop_propagation();
                }
                return;
            }
            "+" | "=" => return self.zooms(1.25, cx),
            "-" => return self.zooms(0.8, cx),
            "0" => {
                (self.view, self.close) = (None, None);
                return cx.notify();
            }
            _ => return,
        };
        cx.stop_propagation();
        (self.near, self.by_keys) = (next, true);
        // It comes into sight as the keyboard reaches it.
        if let Some(near) = self.near {
            let (view, (wide, high)) = (self.view(), self.room());
            let (x, y) = view.place(self.shown[near].at);
            let into = |at: f32, most: f32| at.clamp(EDGE, (most - EDGE).max(EDGE)) - at;
            let (dx, dy) = (into(x, wide), into(y, high));
            if dx != 0. || dy != 0. {
                self.close = None;
                self.view = Some(View {
                    x: view.x + dx,
                    y: view.y + dy,
                    ..view
                });
            }
        }
        cx.notify();
    }

    /// The next dot from the one the keyboard is on that way, or the one joined to most.
    fn next(&self, (x, y): Point) -> Option<usize> {
        let Some(from) = self.near else {
            return self.made.order.first().copied();
        };
        let at = self.shown[from].at;
        let others = self.shown.iter().enumerate().filter_map(|(place, dot)| {
            let (dx, dy) = (dot.at.0 - at.0, dot.at.1 - at.1);
            let (along, aside) = (dx * x + dy * y, (dx * y - dy * x).abs());
            (place != from && along > 0.5).then_some((place, along + 2.2 * aside))
        });
        let next = others.min_by(|a, b| a.1.total_cmp(&b.1));
        next.map(|(place, _)| place).or(Some(from))
    }

    /// The dot so many after the one the keyboard is on, around which it goes on.
    fn after(&self, by: isize) -> Option<usize> {
        let order = &self.made.order;
        let count = order.len();
        let at = self
            .near
            .and_then(|near| order.iter().position(|own| *own == near));
        let next = match at {
            Some(at) => at.checked_add_signed(by).unwrap_or(count.max(1) - 1) % count.max(1),
            None if by < 0 => count.checked_sub(1)?,
            None => 0,
        };
        order.get(next).copied()
    }

    /// The groups that move now.
    fn moving(&self) -> Vec<bool> {
        let groups = 0..self.made.groups.len();
        groups.map(|group| self.made.forces.moves(group)).collect()
    }

    /// The dot of the memory that is opened at the side.
    fn opened(&self, cx: &App) -> Option<usize> {
        match &self.files.read(cx).beside {
            Some(Beside::File(path)) => self.made.places.get(path).copied(),
            _ => None,
        }
    }

    /// Has the dots come to where they rest at once, for whoever wants no motion. A thousand of them take longer for
    /// that than a frame may.
    fn settles(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.settles, true) {
            return;
        }
        let (mut forces, touch) = (self.made.forces.clone(), self.touch);
        let settles = cx.background_executor().spawn(async move {
            forces.settles();
            forces
        });
        cx.spawn(async move |web, cx| {
            let forces = settles.await;
            let _ = web.update(cx, |web, cx| {
                web.settles = false;
                // Its reader took one along meanwhile, or it is another web.
                if web.touch == touch {
                    web.made.forces = forces;
                    web.shown = Rc::new(web.made.forces.shown(1.));
                    (web.stands, web.pulled) = (web.stands + 1, false);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Takes the steps that are due by now, has the dots between the last two of them, as many frames as a display
    /// shows meanwhile, and asks for the next frame until all rest.
    fn moves(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let forces = &mut self.made.forces;
        if forces.rests() {
            if self.last.take().is_some() {
                self.shown = Rc::new(forces.shown(1.));
                if self.held.is_none() {
                    (self.stands, self.pulled) = (self.stands + 1, false);
                }
            }
            return;
        }
        if cx.reduce_motion() && self.held.is_none() {
            self.last = None;
            return self.settles(cx);
        }
        let now = cx.background_executor().now();
        let last = self.last.unwrap_or(now - STEP);
        let since = now.saturating_duration_since(last);
        let due = (since.as_secs_f32() / STEP.as_secs_f32()) as u32;
        (0..due.min(MOST)).for_each(|_| forces.steps());
        // One that was not drawn for long makes up for nothing.
        let last = if due > MOST { now } else { last + due * STEP };
        self.last = Some(last);
        let along = now.saturating_duration_since(last).as_secs_f32() / STEP.as_secs_f32();
        self.shown = Rc::new(forces.shown(along.min(1.)));
        if !self.pulled {
            // The names of the projects go with them.
            self.stands += 1;
        }
        window.request_animation_frame();
    }

    /// The dots joined to `near`, itself among them, those first that are joined to most.
    fn beside(&self, near: usize) -> Vec<usize> {
        let links = self.made.links.iter();
        let own = links.filter_map(|(a, b)| match (*a == near, *b == near) {
            (true, _) => Some(*b),
            (_, true) => Some(*a),
            _ => None,
        });
        let mut own: Vec<usize> = own.chain([near]).collect();
        own.sort_by_key(|at| (std::cmp::Reverse(self.made.forces.joined[*at]), *at));
        own
    }

    fn tools(&self, cx: &mut Context<Self>) -> El {
        let does = |act: fn(&mut Self, &mut Context<Self>)| {
            let own = cx.entity();
            move |_: &Press, _: &mut Window, cx: &mut App| own.update(cx, act)
        };
        let button = |name: &str, title: &'static str, key: &'static str| ib(name, title).key(key);
        el("div.cv-tools")
            .key("web/tools")
            .occlude()
            .child(
                button("minus", "Smaller", "web/smaller").press(does(|web, cx| web.zooms(0.8, cx))),
            )
            .child(
                button("maximize", "Show all of it", "web/all")
                    .disabled(self.view.is_none() && self.close.is_none())
                    .press(does(|web, cx| {
                        (web.view, web.close) = (None, None);
                        cx.notify();
                    })),
            )
            .child(
                button("plus", "Larger", "web/larger").press(does(|web, cx| web.zooms(1.25, cx))),
            )
    }

    /// Where what is told of the dot `near` lies in letters of this size, and how wide it may be: at the corner of it where
    /// that hides the least of what it is joined to, and at the same as long as the pointer is on it. In a room with no
    /// side wide enough it lies over or under the dot.
    fn tip(&self, near: usize, letters: f32) -> Tip {
        let [around, gap, line] = CARD;
        let (view, (wide, high)) = (self.view(), self.room());
        let place = |at: usize| view.place(self.shown[at].at);
        let ((x, y), by) = (place(near), self.shown[near].radius * view.z + OFF);
        let node = &self.made.nodes[near];
        let w = TOLD.min(wide - 2. * FREE).max(1.);
        let most = ((w - 24.).max(40.) / (letters * LETTER)) as usize;
        // Its name, and what follows that with a gap before each.
        let more = [&*node.about, &node.told()].map(|text| rows(text, most) as f32);
        let gaps = more.iter().filter(|rows| **rows > 0.).count() as f32 * gap;
        let h = around + gaps + (1. + more[0] + more[1]) * (letters * line).ceil();
        let part = |corner: Corner| {
            let (left, off) = match corner.right {
                Some(true) => (x + by, OFF),
                Some(false) => (x - by - w, OFF),
                None => ((x - w / 2.).clamp(FREE, (wide - w - FREE).max(FREE)), by),
            };
            let top = if corner.down { y + off } else { y - off - h };
            [left, top, left + w, top + h]
        };
        // How far it is out of the room at its sides, and whether above or below. One that is too high for its corner
        // begins at the top of the room, but nothing makes it less wide.
        let out = |[left, top, right, foot]: Part| {
            let aside = (-left).max(right - wide).max(0.);
            (aside, top < 0. || foot > high)
        };
        let settled = |own: Part| match out(own) {
            (_, true) => [own[0], FREE, own[2], (FREE + h).min(high - FREE)],
            _ => own,
        };
        let was = self.tip.get().filter(|(of, _)| *of == near);
        let was = was.map(|(_, tip)| tip.corner);
        let corner = was.filter(|corner| out(part(*corner)) == (0., false));
        let corner = corner.unwrap_or_else(|| {
            let mut beside = self.beside(near);
            beside.retain(|at| *at != near);
            let joined: Vec<Point> = beside.into_iter().map(place).collect();
            let hides = |[left, top, right, foot]: Part| {
                let is_in = |(x, y): &&Point| {
                    *x > left - 6. && *x < right + 6. && *y > top - 6. && *y < foot + 6.
                };
                joined.iter().filter(is_in).count()
            };
            let sides = [Some(true), Some(false), None];
            let corners = sides.map(|right| [true, false].map(|down| Corner { right, down }));
            let best = corners.into_iter().flatten().min_by(|a, b| {
                let of = |corner: &Corner| {
                    let own = part(*corner);
                    let (aside, is_long) = out(own);
                    (
                        aside,
                        (is_long, corner.right.is_none(), hides(settled(own))),
                    )
                };
                let (a, b) = (of(a), of(b));
                a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))
            });
            best.expect("one of six")
        });
        let own = part(corner);
        let tip = Tip {
            corner,
            part: settled(own),
            is_long: out(own).1,
        };
        self.tip.set(Some((near, tip)));
        tip
    }

    /// What is told of the dot the pointer or the keyboard is on, or as much of it as there is room for.
    fn told(&self, near: usize, tip: Tip) -> El {
        let (corner, [left, _, right, _]) = (tip.corner, tip.part);
        let node = &self.made.nodes[near];
        let (view, (wide, high)) = (self.view(), self.room());
        let own = &self.shown[near];
        let ((x, y), by) = (view.place(own.at), own.radius * view.z + OFF);
        let (side, off) = match corner.right {
            Some(true) => (format!("left:{}px", x + by), OFF),
            Some(false) => (format!("right:{}px", wide - x + by), OFF),
            None => (format!("left:{left}px"), by),
        };
        let down = match corner.down {
            _ if tip.is_long => format!("top:{FREE}px"),
            true => format!("top:{}px", y + off),
            false => format!("bottom:{}px", high - y + off),
        };
        let most = format!(
            "max-width:{}px;max-height:{}px;overflow:hidden",
            right - left,
            high - 2. * FREE
        );
        let about = (!node.about.is_empty()).then(|| el("p").child(node.about.clone()));
        el("div.cx-dot")
            .key("web/told")
            .style(format!("{side};{down};{most}"))
            .child(el("b").child(node.name.clone()))
            .children(about)
            .child(el("small").child(node.told()))
    }

    /// Where the dots of these projects are in the room.
    fn places(&self, sheet: &Sheet, of: impl Fn(usize) -> bool) -> Places {
        let (wide, high) = self.room();
        let mut places = Places::new(wide, high);
        let own = self.shown.iter().enumerate();
        let own = own.filter(|(_, dot)| of(dot.group));
        for (at, part) in own.filter_map(|(at, _)| Some((at, sheet.part(at)?))) {
            places.takes(part, Some(at));
        }
        places
    }

    /// What has its place in the room, of which each is worked out anew only as something of it is another.
    fn rests(
        &self,
        sheet: &Sheet,
        moving: &[bool],
        window: &mut Window,
        cx: &mut App,
    ) -> Rc<Rests> {
        let (view, (wide, high)) = (self.view(), self.room());
        let at = [wide, high, view.x, view.y, view.z].map(f32::to_bits);
        let names_of = made_of((self.stands, at, sheet.size().to_bits()));
        let dots_of = made_of((names_of, moving));
        let known = self.rests.borrow().clone();
        if let Some(own) = known.as_ref().filter(|own| own.dots_of == dots_of) {
            return own.clone();
        }
        let dots = Rc::new(self.places(sheet, |group| !moving[group]));
        let known = known.filter(|own| own.names_of == names_of);
        let (over, names) = match known {
            Some(own) => (own.over.clone(), own.names.clone()),
            None => {
                let moves = Rc::new(self.places(sheet, |group| moving[group]));
                let all = Places::over(vec![dots.clone(), moves]);
                let (over, names) = self.heads(&all, window, cx);
                (Rc::new(over), Rc::new(names))
            }
        };
        let own = Rc::new(Rests {
            dots,
            dots_of,
            over,
            names,
            names_of,
        });
        self.rests.replace(Some(own.clone()));
        own
    }

    /// How far each project reaches in the room.
    fn reach(&self) -> Vec<Option<Part>> {
        let view = self.view();
        let mut parts: Vec<Option<Part>> = vec![None; self.made.groups.len()];
        for dot in self.shown.iter() {
            let ((x, y), r) = (view.place(dot.at), dot.radius * view.z);
            let own = &mut parts[dot.group];
            let [left, top, right, foot] = own.unwrap_or([x, y, x, y]);
            *own = Some([
                left.min(x - r),
                top.min(y - r),
                right.max(x + r),
                foot.max(y + r),
            ]);
        }
        parts
    }

    /// Where the names of the projects are, over what is theirs: those of the largest first, and below that where another
    /// project has the room over it, as far as they have any beside the `dots` and the buttons. Each keeps to the side
    /// it had.
    fn heads(
        &self,
        dots: &Places,
        window: &mut Window,
        cx: &mut App,
    ) -> (Places, Vec<(usize, Part)>) {
        let (parts, (wide, high)) = (self.reach(), self.room());
        let letters = [
            Letters::of(&["button.cx-web-name"], window, cx),
            Letters::of(&["button.cx-web-name", "small"], window, cx),
        ];
        let mut over = Places::new(wide, high);
        let [aside, long, tall] = TOOLS;
        over.takes(
            [aside, high - aside - tall, aside + long, high - aside],
            None,
        );
        let mut order: Vec<usize> = (0..parts.len()).collect();
        order.sort_by_key(|at| std::cmp::Reverse(self.made.groups[*at].count));
        let mut heads = self.heads.borrow_mut();
        let mut names = Vec::new();
        for at in order {
            let (group, Some([left, top, right, foot])) = (&self.made.groups[at], parts[at]) else {
                continue;
            };
            if right < 0. || left > wide || foot < NAMED || top > high {
                continue;
            }
            let said = [cut(&group.name, LONG), group.count.to_string()];
            let long = said.iter().zip(&letters);
            let long = long.map(|(text, own)| own.line(text.clone(), window).width().as_f32());
            let half = (long.sum::<f32>() + AROUND) / 2.;
            let x = ((left + right) / 2.).clamp(half, (wide - half).max(half));
            // One that reaches past the top has its name there.
            let part = |is_over: bool| {
                let top = if is_over {
                    (top - NAMED - 2.).max(2.)
                } else {
                    foot + 2.
                };
                [x - half, top, x + half, top + NAMED]
            };
            let (had, is_large) = (heads.get(&at).copied(), group.count >= MANY);
            let has_room = |is_over: bool| over.has_room(part(is_over), &|_| false);
            let is_free = |is_over: &bool| {
                let own = |dot: usize| self.shown[dot].group == at;
                // One that had no place but among the dots of others keeps that.
                let is_clear =
                    is_large && had == Some(*is_over) || dots.has_room(part(*is_over), &own);
                has_room(*is_over) && is_clear && (*is_over || part(false)[3] <= high)
            };
            let side = had.into_iter().chain([true, false]).find(is_free);
            let Some(side) = side.or_else(|| (is_large && has_room(true)).then_some(true)) else {
                continue;
            };
            let own = part(side);
            over.takes(own, None);
            heads.insert(at, side);
            names.push((at, own));
        }
        (over, names)
    }

    /// The names of the projects, each of which shows that as large as it has room. They stay as they were drawn, and so
    /// each lies where the pointer finds it, whatever moves beneath.
    fn names(&self, rests: &Rests, window: &mut Window, cx: &mut Context<Self>) -> Child {
        let (wide, high) = self.room();
        let own = rests.names.iter().map(|(at, part)| {
            let group = &self.made.groups[*at];
            (*at, *part, group.name.clone(), group.count)
        });
        let own: Rc<Vec<_>> = Rc::new(own.collect());
        // What is held goes over them, and they answer nothing meanwhile.
        let (web, passed) = (cx.entity(), self.held.is_some());
        let draw = move |_: &mut Window, _: &mut App| {
            let each = own.iter().map(|(at, [left, top, right, _], name, count)| {
                let (at, web) = (*at, web.clone());
                let title = many(*count, "memory", "memories");
                let own = el("button.cx-web-name")
                    .key(SharedString::from(format!("web/group/{at}")))
                    .class_if(passed, "passed")
                    .style(format!("left:{}px;top:{top}px", (left + right) / 2.))
                    .says(format!("{name}, {title}"))
                    .child(cut(name, LONG))
                    .child(el("small").child(count.to_string()))
                    .press(move |_, _, cx| web.update(cx, |web, cx| web.shows(at, cx)));
                match passed {
                    true => own,
                    // A press on it is none on a dot beneath it, and the wheel goes through.
                    false => own
                        .block_mouse_except_scroll()
                        .title(format!("{name}\n{title}")),
                }
            });
            let own = el("div").style(format!("position:relative;height:{high}px"));
            own.children(each).into_any_element()
        };
        let of = (rests.names_of, rests.over.told(), passed);
        let of = (made_of(of), &[][..]);
        let own = kept_but_for(
            "usage/context/web/names",
            "web/names",
            px(wide),
            of,
            draw,
            window,
            cx,
        );
        Child::from(el("div").style("position:absolute;left:0;top:0").child(own))
    }
}

/// Hears the pointer over the web, on the dots that stand out as well, and, while something is held, wherever it goes.
fn hears(
    web: &Entity<Web>,
    hitbox: &gpui_kit::Hitbox,
    over: Rc<[gpui_kit::Hitbox]>,
    window: &mut Window,
) {
    let has_pointer = {
        let area = hitbox.clone();
        move |window: &Window| {
            area.is_hovered(window) || over.iter().any(|own| own.is_hovered(window))
        }
    };
    let (own, area, is_over) = (web.clone(), hitbox.clone(), has_pointer.clone());
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        let is_own = matches!(event.button, MouseButton::Left | MouseButton::Middle);
        if phase.bubble() && is_own && is_over(window) {
            let at = area.current_bounds(window).origin;
            own.update(cx, |web, cx| {
                web.lies.origin = at;
                web.press(event, window, cx);
            });
        }
    });
    let (own, area) = (web.clone(), hitbox.clone());
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if phase != DispatchPhase::Capture {
            return;
        }
        let over = has_pointer(window);
        // A page that scrolls has it elsewhere before it is laid out there.
        let at = area.current_bounds(window).origin;
        own.update(cx, |web, cx| {
            web.lies.origin = at;
            if web.held.is_some() {
                return web.drag(event, cx);
            }
            let near = web.dot_at(web.inside(event.position)).filter(|_| over);
            // The keyboard's stays until the pointer comes back.
            web.by_keys &= !over;
            if web.near != near && !web.by_keys {
                web.near = near;
                cx.notify();
            }
        });
    });
    let own = web.clone();
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        let held = own.read(cx).held.as_ref();
        let is_own = held.is_some_and(|held| held.button == event.button);
        if phase == DispatchPhase::Capture && is_own {
            own.update(cx, |web, cx| web.lets_go(true, cx));
        }
    });
}

impl Render for Web {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::draws("usage/context/web");
        // The computer it is of may be gone, whose memories nobody else has.
        if self.files.read(cx).at(cx) != self.at {
            self.reads(cx);
        }
        self.moves(window, cx);
        self.leaves(window.mouse_position());
        let high = (window.viewport_size().height - self.top).as_f32() - BENEATH;
        let high = high.clamp(HIGH[0], HIGH[1]);
        let own = cx.entity();
        let whole = el("div.cx-web")
            .key("web")
            .style(format!("height:{high}px"))
            .role("group")
            .lies(move |bounds, window, cx| {
                let pointer = window.mouse_position();
                if own.update(cx, |web, _| web.lies_at(bounds, pointer)) {
                    // What is told of while a window is drawn asks for no other frame.
                    let own = own.clone();
                    cx.defer(move |cx| own.update(cx, |_, cx| cx.notify()));
                }
            });
        let nodes = self.made.nodes.clone();
        // Before it was laid out once nobody knows how large it can be drawn.
        if nodes.is_empty() || self.lies.size.width <= px(0.) {
            let none = nodes.is_empty() && !self.comes && self.of.is_some();
            return whole
                .says("Web of memories")
                .children(none.then(|| el("p.none").child("No memory yet.")));
        }
        let (sheet, moving) = (Sheet::new(self, window, cx), self.moving());
        let rests = self.rests(&sheet, &moving, window, cx);
        let moves = moving.contains(&true);
        let moves = moves.then(|| self.places(&sheet, |group| moving[group]));
        let names = self.names(&rests, window, cx);
        // Nothing is told of what is on its way.
        let told = self.near.filter(|_| !self.moved);
        let letters = Letters::of(&["div.cx-dot"], window, cx).size();
        let told = told.map(|near| (near, self.tip(near, letters)));
        let lies = told.as_ref().map(|(_, tip)| tip.part);
        let (painted, over) = self.painted((&sheet, &rests), moves, lies, window, cx);
        let told = told.map(|(near, tip)| self.told(near, tip));
        let says = match self.near.and_then(|near| nodes.get(near)) {
            Some(node) => format!("{}, {}", node.name, node.told()),
            None => format!("Web of {}", many(nodes.len(), "memory", "memories")),
        };
        whole
            .says(says)
            .aria_value(self.made.names.clone())
            .tab(true)
            .focused_by(&self.focus)
            .on_key_down(cx.listener(|web, event: &KeyDownEvent, _, cx| web.key(event, cx)))
            .on_scroll(cx.listener(|web, event: &ScrollEvent, _, cx| {
                if web.wheel(event, cx) {
                    cx.stop_propagation();
                }
            }))
            .children(painted)
            .children([names])
            .children(over)
            .child(self.tools(cx))
            .children(told)
    }
}

/// The web that was made last, for the tests.
#[cfg(test)]
struct Last(Entity<Web>);

#[cfg(test)]
impl gpui_kit::Global for Last {}

/// The web with what its colors mean.
pub fn draw(web: &Entity<Web>) -> Vec<El> {
    vec![legend(), el("div").key("web/box").put(web.clone())]
}
