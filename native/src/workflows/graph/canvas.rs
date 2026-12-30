//! The canvas a workflow's graph shows and is edited on. The graph arranges itself (lay.rs); the wheel
//! moves it while there is more of it to see and zooms it with Ctrl, a card is dragged aside, a line is
//! pulled from a way out of a step to another card or into the open, and the keyboard reaches every card.
use super::{
    Card, Cards, Opens, View, Went,
    lay::{Laid, Spot, around, lay_out, width},
    map,
    node::{self, Stands},
    routes::{self, Point, Route},
    wires::{Ground, Pens},
};
use crate::{
    kit::{self, El, el, ib, icon, sliding},
    ui::{measure, pointed},
    wheel::LINE,
};
use gpui_kit::{
    AnyElement, App, AppContext as _, AvailableSpace, Bounds, Context, DispatchPhase, Element,
    ElementId, Entity, EventEmitter, FocusHandle, Focusable, Global, GlobalElementId,
    HitboxBehavior, InspectorElementId, InteractiveElement as _, IntoElement, KeyDownEvent,
    LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render,
    ScrollDelta, ScrollEvent, SharedString, Style, Window, point, px, size,
};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

/// How far the pointer goes before what it holds moves.
const DRAG: f32 = 3.;
/// What a card is moved by with an arrow, and with Shift: dragged, it stands at whole ones of the first.
const STEP: f64 = 4.;
const LEAP: f64 = 20.;
/// How near a line the pointer has to be to press it.
const NEAR: f64 = 8.;
/// From how many cards on a map of the graph shows.
const MAPPED: usize = 12;
/// From how many on they are measured once, at their full size, and only those near the canvas are drawn: a
/// smaller graph has every card as high as it is at the size it is drawn, to the pixel.
const MANY: usize = 24;
/// How far beyond the canvas a card is drawn already, and what adds to the graph.
const AROUND: Pixels = px(200.);
const BESIDE: Pixels = px(24.);
/// Drawn smaller than this, its cards are plain boxes, since nobody could read a word of them.
const FAR: f64 = 0.28;
/// The dots of the ground are never nearer to one another than this: of a small graph only some show.
const DOTS: f64 = 11.;
/// How large a graph is taken to be until its cards were measured.
const FIRST: f64 = 0.74;
/// How far below its card a step is added where nothing follows, and beside it past the way's name.
const STUB: f64 = 30.;

/// What of the graph a menu is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum On {
    Card(SharedString),
    Link(SharedString),
}

/// What the user does on a canvas, for the page it is on.
#[derive(Clone, Debug, PartialEq)]
pub enum Told {
    /// A card was chosen, or none any more.
    Select(Option<SharedString>),
    Open(Opens),
    /// A line was pulled from a way out of a step to a card.
    Connect {
        source: SharedString,
        port: SharedString,
        target: SharedString,
    },
    /// A step is to be added, which a menu at `screen` asks for: after a way out of a step, on a line, or
    /// in the open at `at`.
    Add {
        from: Option<(SharedString, SharedString)>,
        line: Option<SharedString>,
        at: Option<Point>,
        screen: gpui_kit::Point<Pixels>,
    },
    /// So far aside do these cards stand now.
    Moved(Vec<(SharedString, (f64, f64))>),
    /// These are to be deleted.
    Remove(Vec<SharedString>),
    Menu {
        on: On,
        screen: gpui_kit::Point<Pixels>,
    },
    /// The approval `question` was answered on its card.
    Answer {
        question: SharedString,
        yes: bool,
    },
    Undo,
    Redo,
    /// Every step goes back to its place.
    Arrange,
}

impl EventEmitter<Told> for Canvas {}

/// What a canvas shows, as its page has it.
#[derive(Clone, Default)]
pub struct Shows {
    pub graph: Rc<Cards>,
    /// Its steps can be connected, moved and deleted.
    pub edits: bool,
    /// It is a run's.
    pub runs: bool,
    pub selected: Option<SharedString>,
    /// The step just added.
    pub fresh: Option<SharedString>,
    /// Whether something can be undone, and done again.
    pub steps: (bool, bool),
}

/// Where each graph was left, for as long as the window is open.
#[derive(Default)]
struct Views(HashMap<SharedString, View>);

impl Global for Views {}

/// What the pointer holds.
#[derive(Clone, Debug)]
enum Held {
    /// The ground, by which it moves the graph.
    Ground {
        from: gpui_kit::Point<Pixels>,
        view: View,
    },
    /// A card, with how far aside those that move with it stood.
    Card {
        id: SharedString,
        from: gpui_kit::Point<Pixels>,
        starts: Vec<(SharedString, (f64, f64))>,
    },
    /// A way out of a step.
    Way {
        node: SharedString,
        port: SharedString,
        from: gpui_kit::Point<Pixels>,
        /// Where the menu of steps opens if it is only pressed.
        opens: gpui_kit::Point<Pixels>,
    },
    /// A corner of the rectangle that chooses the cards in it, in the graph.
    Area(Point),
}

/// A way out of a step nothing follows yet, or that may lead to more.
#[derive(Clone, Debug, PartialEq)]
struct End {
    node: SharedString,
    port: SharedString,
    at: Point,
    /// Where the button that adds a step stands, where nothing follows.
    plus: Option<Point>,
}

/// What everything was laid out from last: while that stays, so does where everything lies.
struct LaidFrom {
    graph: Rc<Cards>,
    /// How often a card came to another height.
    measured: u64,
    moved: HashMap<SharedString, (f64, f64)>,
    wide: f64,
    edits: bool,
}

/// The cards of a graph, each with what it is drawn from as a number.
type Counted = Rc<Vec<(Rc<Card>, u64)>>;

pub struct Canvas {
    label: SharedString,
    /// What its place is remembered by.
    key: SharedString,
    pub(super) shows: Shows,
    /// How high each card is in the graph, by what it was drawn from.
    heights: HashMap<SharedString, (u64, f64)>,
    measured: u64,
    laid_from: Option<LaidFrom>,
    counted: Option<(Rc<Cards>, Counted)>,
    pub(super) laid: Rc<Laid>,
    /// How often it was laid out.
    times: u64,
    routes: Rc<Vec<(SharedString, Went, Route)>>,
    ends: Rc<Vec<End>>,
    /// The canvas in the window, and whether that is another size than before.
    lies: Bounds<Pixels>,
    resized: bool,
    /// What it shows of the graph now.
    pub(super) shown: View,
    held: Option<Held>,
    dragged: bool,
    /// Where the pointer is while it drags, and how far aside the cards it moves stand.
    pointer: gpui_kit::Point<Pixels>,
    moved: HashMap<SharedString, (f64, f64)>,
    /// The line under the pointer.
    line: Option<SharedString>,
    /// The cards chosen, beside the one its page shows.
    chosen: HashSet<SharedString>,
    focuses: HashMap<SharedString, FocusHandle>,
    /// The card the keyboard was brought into view for.
    seen: Option<SharedString>,
    focus: FocusHandle,
}

fn went(from: gpui_kit::Point<Pixels>, to: gpui_kit::Point<Pixels>) -> bool {
    let away = to - from;
    away.x.as_f32().hypot(away.y.as_f32()) > DRAG
}

impl Canvas {
    pub fn new(
        label: impl Into<SharedString>,
        key: impl Into<SharedString>,
        shows: Shows,
        cx: &mut App,
    ) -> Entity<Self> {
        let (label, key) = (label.into(), key.into());
        cx.new(|cx| Self {
            label,
            key,
            chosen: shows.selected.iter().cloned().collect(),
            shows,
            heights: HashMap::new(),
            measured: 0,
            laid_from: None,
            counted: None,
            laid: Rc::default(),
            times: 0,
            routes: Rc::default(),
            ends: Rc::default(),
            lies: Bounds::default(),
            resized: false,
            shown: View::default(),
            held: None,
            dragged: false,
            pointer: Default::default(),
            moved: HashMap::new(),
            line: None,
            focuses: HashMap::new(),
            seen: None,
            focus: cx.focus_handle(),
        })
    }

    /// Shows this from now on. Its page calls it as it draws itself.
    pub fn show(&mut self, shows: Shows, cx: &mut Context<Self>) {
        let same = Rc::ptr_eq(&self.shows.graph, &shows.graph)
            && self.shows.selected == shows.selected
            && self.shows.fresh == shows.fresh
            && (self.shows.edits, self.shows.steps) == (shows.edits, shows.steps);
        if same {
            return;
        }
        if self.shows.selected != shows.selected {
            self.chosen = shows.selected.iter().cloned().collect();
        }
        if !matches!(self.held, Some(Held::Card { .. })) {
            self.moved.clear();
        }
        let known = |id: &SharedString| shows.graph.card(id).is_some();
        self.chosen.retain(known);
        self.heights.retain(|id, _| known(id));
        self.focuses.retain(|id, _| known(id));
        self.shows = shows;
        cx.notify();
    }

    pub(super) fn size(&self) -> (f64, f64) {
        let size = self.lies.size;
        (f64::from(size.width), f64::from(size.height))
    }

    fn ground(&self) -> Ground {
        Ground {
            origin: self.lies.origin,
            clip: self.lies,
            view: self.shown,
        }
    }

    fn kept(&self, cx: &App) -> Option<View> {
        cx.try_global::<Views>()?.0.get(&self.key).copied()
    }

    /// The box around the graph with what stands beside it.
    pub(super) fn all(&self) -> super::lay::Around {
        let mut all = around(self.laid.at.values());
        let routes = self.routes.iter();
        for (_, _, route) in routes.filter(|(id, ..)| self.laid.back.contains(id)) {
            let far = route.points.iter().map(|point| point.0);
            all.right = far.fold(all.right, |all, x| all.max(x + 4.));
        }
        for end in self.ends.iter() {
            if let Some((x, y)) = end.plus {
                all.right = all.right.max(x + 22.);
                all.foot = all.foot.max(y + 14.);
            }
        }
        all
    }

    pub(super) fn put(&mut self, view: View, cx: &mut Context<Self>) {
        let held = view.held(&self.all(), self.size());
        self.shown = held;
        cx.default_global::<Views>()
            .0
            .insert(self.key.clone(), held);
        cx.notify();
    }

    /// Shows all of it again, and goes on doing so as it changes while that can be read.
    pub fn show_all(&mut self, cx: &mut Context<Self>) {
        let (first, entire) = (self.first(), self.entire());
        cx.default_global::<Views>().0.remove(&self.key);
        // One too large for that is seen whole, and with the next press where it begins again.
        if entire.z + 0.001 < first.z && (self.shown.z - entire.z).abs() > 0.001 {
            self.put(entire, cx);
        }
        cx.notify();
    }

    /// What it shows by itself.
    fn first(&self) -> View {
        let starts = self.laid.at.values().filter(|spot| spot.y <= 0.);
        let starts: Vec<f64> = starts.map(|spot| spot.x).collect();
        let first = starts.iter().sum::<f64>() / starts.len().max(1) as f64;
        View::whole(&self.all(), first, self.size())
    }

    fn entire(&self) -> View {
        View::entire(&self.all(), self.size())
    }

    pub fn zoom(&mut self, by: f64, about: Option<Point>, cx: &mut Context<Self>) {
        let (wide, high) = self.size();
        let about = about.unwrap_or((wide / 2., high / 2.));
        let entire = self.entire().z;
        self.put(self.shown.zoomed(by, about, entire), cx);
    }

    /// Brings the card `id` into sight, as far as that takes.
    pub fn reveal(&mut self, id: &str, cx: &mut Context<Self>) {
        const ROOM: f64 = 24.;
        let Some(spot) = self.laid.at.get(id).copied() else {
            return;
        };
        let (wide, high) = self.size();
        let (left, top) = self.shown.screen((spot.left(), spot.y));
        let (right, foot) = self.shown.screen((spot.right(), spot.foot()));
        let by = |from: f64, to: f64, long: f64| {
            if from < ROOM || to - from > long - 2. * ROOM {
                ROOM - from
            } else if to > long - ROOM {
                long - ROOM - to
            } else {
                0.
            }
        };
        let (x, y) = (by(left, right, wide), by(top, foot, high));
        if x != 0. || y != 0. {
            let view = View {
                x: self.shown.x + x,
                y: self.shown.y + y,
                ..self.shown
            };
            self.put(view, cx);
        }
    }

    /// Has the card `id` at the top of a small canvas, whose lower part something lies over.
    pub fn raise(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(spot) = self.laid.at.get(id).copied() {
            let view = View {
                y: 46. - spot.y * self.shown.z,
                ..self.shown
            };
            self.shown = view;
            cx.default_global::<Views>()
                .0
                .insert(self.key.clone(), view);
            cx.notify();
        }
    }

    // ---------- the pointer ----------
    /// The pointer took the card `id`.
    pub(super) fn take(
        &mut self,
        id: &SharedString,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(focus) = self.focuses.get(id) {
            focus.focus(window, cx);
        }
        window.prevent_default();
        let opens = self
            .shows
            .graph
            .card(id)
            .and_then(|card| card.opens.clone());
        if let Some(opens) = opens.filter(|_| event.click_count == 2) {
            self.held = None;
            return cx.emit(Told::Open(opens));
        }
        self.hold(
            Held::Card {
                id: id.clone(),
                from: event.position,
                starts: Vec::new(),
            },
            event.position,
            cx,
        );
    }

    fn hold(&mut self, held: Held, at: gpui_kit::Point<Pixels>, cx: &mut Context<Self>) {
        self.held = Some(held);
        self.dragged = false;
        self.pointer = at;
        cx.notify();
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let at = event.position;
        let ground = Held::Ground {
            from: at,
            view: self.shown,
        };
        match event.button {
            MouseButton::Middle => {
                cx.stop_propagation();
                self.hold(ground, at, cx);
            }
            MouseButton::Left => {
                self.focus.focus(window, cx);
                window.prevent_default();
                if event.modifiers.shift && self.shows.edits {
                    let from = self.ground().graph(at);
                    return self.hold(Held::Area(from), at, cx);
                }
                self.hold(ground, at, cx);
            }
            MouseButton::Right if self.shows.edits => {
                let (screen, line) = (pointed(at), self.line.clone());
                cx.emit(match line {
                    Some(line) => Told::Menu {
                        on: On::Link(line),
                        screen,
                    },
                    None => Told::Add {
                        from: None,
                        line: None,
                        at: Some(self.ground().graph(at)),
                        screen,
                    },
                });
            }
            _ => {}
        }
    }

    pub(super) fn ask_menu(
        &mut self,
        id: &SharedString,
        at: gpui_kit::Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        cx.emit(Told::Menu {
            on: On::Card(id.clone()),
            screen: pointed(at),
        });
    }

    pub(super) fn answer(&mut self, question: &SharedString, yes: bool, cx: &mut Context<Self>) {
        cx.emit(Told::Answer {
            question: question.clone(),
            yes,
        });
    }

    fn away(&self, id: &str) -> (f64, f64) {
        let own = self
            .shows
            .graph
            .card(id)
            .map(|card| card.away)
            .unwrap_or_default();
        self.moved.get(id).copied().unwrap_or(own)
    }

    fn drag(&mut self, at: gpui_kit::Point<Pixels>, cx: &mut Context<Self>) {
        let edits = self.shows.edits;
        let Some(held) = &mut self.held else { return };
        self.pointer = at;
        let from = match held {
            Held::Ground { from, .. } | Held::Card { from, .. } | Held::Way { from, .. } => *from,
            Held::Area(_) => {
                self.dragged = true;
                return cx.notify();
            }
        };
        if !self.dragged && !went(from, at) {
            return;
        }
        let begins = !std::mem::replace(&mut self.dragged, true);
        let by = at - from;
        let by = (f64::from(by.x), f64::from(by.y));
        match held {
            Held::Ground { view, .. } => {
                let view = View {
                    x: view.x + by.0,
                    y: view.y + by.1,
                    ..*view
                };
                self.put(view, cx);
            }
            Held::Card { id, starts, .. } if edits => {
                if begins {
                    // It takes the cards chosen with it along, or goes alone.
                    let id = id.clone();
                    if !self.chosen.contains(&id) {
                        self.chosen = [id].into();
                    }
                    let all: Vec<_> = self
                        .chosen
                        .iter()
                        .map(|id| (id.clone(), self.away(id)))
                        .collect();
                    if let Some(Held::Card { starts, .. }) = &mut self.held {
                        starts.clone_from(&all);
                    }
                    self.move_by(&all, by);
                } else {
                    let starts = starts.clone();
                    self.move_by(&starts, by);
                }
                cx.notify();
            }
            Held::Card { .. } => {}
            _ => cx.notify(),
        }
    }

    fn move_by(&mut self, starts: &[(SharedString, (f64, f64))], by: (f64, f64)) {
        let z = self.shown.z;
        let whole = |at: f64| (at / STEP).round() * STEP;
        for (id, from) in starts {
            let to = (whole(from.0 + by.0 / z), whole(from.1 + by.1 / z));
            self.moved.insert(id.clone(), to);
        }
    }

    /// The card under `at` of the window, but for `node`.
    fn over(&self, at: gpui_kit::Point<Pixels>, node: &str) -> Option<SharedString> {
        let (x, y) = self.ground().graph(at);
        let cards = self.shows.graph.cards.iter().rev();
        let mut cards = cards.filter(|card| card.id != node && card.input);
        let over = |card: &&Card| {
            self.laid
                .at
                .get(&card.id)
                .is_some_and(|spot| spot.holds(x, y, 8.))
        };
        cards.find(over).map(|card| card.id.clone())
    }

    fn release(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        let Some(held) = self.held.take() else { return };
        let (at, dragged) = (event.position, std::mem::take(&mut self.dragged));
        cx.notify();
        match held {
            Held::Ground { .. } if dragged || event.button != MouseButton::Left => {}
            Held::Ground { .. } => {
                if let Some(line) = self.line.clone().filter(|_| self.shows.edits) {
                    return cx.emit(Told::Menu {
                        on: On::Link(line),
                        screen: pointed(at),
                    });
                }
                self.choose(None, cx);
            }
            Held::Card { id, .. } if !dragged => {
                if event.modifiers.secondary(cx) && self.shows.edits {
                    // It joins the cards chosen, or leaves them.
                    if !self.chosen.remove(&id) {
                        self.chosen.insert(id);
                    }
                    return;
                }
                self.choose(Some(id), cx);
            }
            Held::Card { starts, .. } => {
                // Dropped on another, it goes back.
                let others = |id: &str| !self.moved.contains_key(id);
                if starts.iter().any(|(id, _)| self.laid.is_on(id, others)) {
                    self.moved.clear();
                    return;
                }
                let moved = starts.iter().filter_map(|(id, _)| {
                    let to = self.moved.get(id)?;
                    Some((id.clone(), *to))
                });
                let moved: Vec<_> = moved.collect();
                if self.chosen.len() == 1 {
                    self.chosen = self.shows.selected.iter().cloned().collect();
                }
                if !moved.is_empty() {
                    cx.emit(Told::Moved(moved));
                }
            }
            Held::Way {
                node, port, opens, ..
            } => {
                if !dragged {
                    return cx.emit(Told::Add {
                        from: Some((node, port)),
                        line: None,
                        at: None,
                        screen: opens,
                    });
                }
                match self.over(at, &node) {
                    Some(target) => cx.emit(Told::Connect {
                        source: node,
                        port,
                        target,
                    }),
                    None => {
                        let (x, y) = self.ground().graph(at);
                        cx.emit(Told::Add {
                            from: Some((node, port)),
                            line: None,
                            at: Some((x, y - 20.)),
                            screen: pointed(at),
                        });
                    }
                }
            }
            Held::Area(from) => {
                let to = self.ground().graph(at);
                let (left, right) = (from.0.min(to.0), from.0.max(to.0));
                let (top, foot) = (from.1.min(to.1), from.1.max(to.1));
                let within = |spot: &Spot| {
                    spot.left() >= left
                        && spot.right() <= right
                        && spot.y >= top
                        && spot.foot() <= foot
                };
                let all = self.laid.at.iter().filter(|(_, spot)| within(spot));
                self.chosen = all.map(|(id, _)| id.clone()).collect();
            }
        }
    }

    pub(super) fn choose(&mut self, id: Option<SharedString>, cx: &mut Context<Self>) {
        self.chosen = id.iter().cloned().collect();
        cx.emit(Told::Select(id));
        cx.notify();
    }

    /// Finds the line under the pointer, which is over nothing else.
    fn point(&mut self, at: Option<gpui_kit::Point<Pixels>>, cx: &mut Context<Self>) {
        let line = at
            .filter(|_| self.held.is_none() && self.shows.edits)
            .and_then(|at| {
                let at = self.ground().graph(at);
                let near = |route: &Route| route.distance(at);
                let near = self.routes.iter().map(|(id, _, route)| (id, near(route)));
                let near = near.filter(|(id, away)| *away <= NEAR && !id.starts_with(HOME));
                near.min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(id, _)| id.clone())
            });
        if line != self.line {
            self.line = line;
            cx.notify();
        }
    }

    /// The wheel moves the graph while there is more of it to see, and zooms it with Ctrl. Answers
    /// whether it did something.
    fn wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) -> bool {
        let (x, y) = match event.delta {
            ScrollDelta::Lines(lines) => (f64::from(lines.x * LINE), f64::from(lines.y * LINE)),
            ScrollDelta::Pixels(pixels) => (f64::from(pixels.x), f64::from(pixels.y)),
        };
        let held = event.modifiers;
        if held.control || held.platform {
            let at = event.position - self.lies.origin;
            // A pinch on a Mac's trackpad comes as a turn with Ctrl, in small steps.
            let by = if cfg!(target_os = "macos") {
                0.01
            } else {
                0.0022
            };
            self.zoom((y * by).exp(), Some((f64::from(at.x), f64::from(at.y))), cx);
            return true;
        }
        let (x, y) = if held.shift && x == 0. {
            (y, 0.)
        } else {
            (x, y)
        };
        let was = self.shown;
        let to = View {
            x: was.x + x,
            y: was.y + y,
            ..was
        };
        let to = to.held(&self.all(), self.size());
        if (to.x - was.x).abs() + (to.y - was.y).abs() <= 0.5 {
            return false;
        }
        self.put(to, cx);
        true
    }

    // ---------- the keyboard ----------
    /// A key went down on the card `id`. Answers whether it did something.
    pub(super) fn key(
        &mut self,
        id: &SharedString,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (key, held) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        if crate::ui::asks_menu(event) {
            let spot = self.laid.at.get(id).copied().unwrap_or_default();
            let at = self.ground().place((spot.left(), spot.foot()));
            self.ask_menu(id, at, cx);
            return true;
        }
        if held.control || held.alt || held.platform {
            return false;
        }
        let far = if held.shift { LEAP } else { STEP };
        let mut nudge = |x: f64, y: f64| {
            if !self.shows.edits {
                return false;
            }
            let on = match self.chosen.contains(id) {
                true => self.chosen.iter().cloned().collect(),
                false => vec![id.clone()],
            };
            let moved = on.into_iter().map(|id| {
                let (dx, dy) = self.away(&id);
                (id, (dx + x, dy + y))
            });
            cx.emit(Told::Moved(moved.collect()));
            true
        };
        match key {
            "enter" | "space" => self.choose(Some(id.clone()), cx),
            "escape" if self.chosen.is_empty() => return false,
            "escape" => self.choose(None, cx),
            "up" => return nudge(0., -far),
            "down" => return nudge(0., far),
            "left" => return nudge(-far, 0.),
            "right" => return nudge(far, 0.),
            "delete" | "backspace" if self.shows.edits => {
                let all = match self.chosen.contains(id) {
                    true => self.chosen.iter().cloned().collect(),
                    false => vec![id.clone()],
                };
                self.focus.focus(window, cx);
                cx.emit(Told::Remove(all));
            }
            _ => return false,
        }
        true
    }

    // ---------- laid out ----------
    /// How large it draws its graph at first.
    fn guessed(&self, cx: &App) -> f64 {
        let first = if self.shown == View::default() {
            None
        } else {
            Some(self.shown)
        };
        self.kept(cx).or(first).map_or(FIRST, |view| view.z)
    }

    /// The cards of its graph, which are the same ones for as long as that is.
    fn counted(&mut self) -> Counted {
        let graph = &self.shows.graph;
        if let Some((_, counted)) = self
            .counted
            .as_ref()
            .filter(|(of, _)| Rc::ptr_eq(of, graph))
        {
            return counted.clone();
        }
        let counted = graph
            .cards
            .iter()
            .map(|card| (Rc::new(card.clone()), card.made()));
        let counted: Counted = Rc::new(counted.collect());
        self.counted = Some((graph.clone(), counted.clone()));
        counted
    }

    /// The card `id` is `high` as it is drawn from `made`.
    fn measures(&mut self, id: &SharedString, made: u64, high: f64) {
        let before = self.heights.insert(id.clone(), (made, high));
        if before.is_none_or(|(_, before)| before != high) {
            self.measured += 1;
        }
    }

    /// Works out where everything lies, each card as high as it was drawn. Answers how large the graph
    /// should be.
    fn arrange(&mut self, cx: &App) -> f64 {
        let (wide, _) = self.size();
        let stays = self.laid_from.as_ref().is_some_and(|from| {
            Rc::ptr_eq(&from.graph, &self.shows.graph)
                && (from.measured, from.wide, from.edits) == (self.measured, wide, self.shows.edits)
                && from.moved == self.moved
        });
        if !stays {
            self.lay(wide);
            self.laid_from = Some(LaidFrom {
                graph: self.shows.graph.clone(),
                measured: self.measured,
                moved: self.moved.clone(),
                wide,
                edits: self.shows.edits,
            });
        }
        let resized = std::mem::take(&mut self.resized);
        self.shown = match self.kept(cx) {
            Some(view) if resized => view.held(&self.all(), self.size()),
            Some(view) => view,
            None => self.first(),
        };
        self.shown.z
    }

    fn lay(&mut self, wide: f64) {
        let mut graph = (*self.shows.graph).clone();
        for card in &mut graph.cards {
            if let Some(away) = self.moved.get(&card.id) {
                card.away = *away;
            }
        }
        let high = |id: &str| self.heights.get(id).map_or(90., |(_, high)| *high);
        let held = |id: &str| self.dragged && self.moved.contains_key(id);
        let laid = lay_out(&graph, high, wide, held);
        let routes = graph.links.iter().filter_map(|link| {
            Some((
                link.id.clone(),
                link.went,
                routes::route(&graph, link, &laid)?,
            ))
        });
        let home = routes::homes(&laid).into_iter().map(|(from, own)| {
            let went = match graph.card(&from).map(|card| card.status) {
                _ if !self.shows.runs => Went::Plain,
                Some(super::Status::Idle) | None => Went::Ahead,
                Some(_) => Went::Done,
            };
            (SharedString::from(format!("{HOME}{from}")), went, own)
        });
        let routes: Vec<_> = routes.chain(home).collect();
        let mut ends = Vec::new();
        for card in graph.cards.iter().filter(|_| self.shows.edits) {
            let Some(spot) = laid.at.get(&card.id) else {
                continue;
            };
            for (at, way) in card.ways.iter().enumerate() {
                let mut links = graph.links.iter();
                let leads = links.any(|link| link.source == card.id && link.port == way.port);
                let (at, plus) = match at {
                    0 => ((spot.x, spot.foot()), (spot.x, spot.foot() + STUB)),
                    _ => {
                        let out = way.name.chars().count() as f64 * 2.9 + 27.;
                        let at = (spot.right(), spot.middle());
                        (at, (at.0 + out, at.1))
                    }
                };
                ends.push(End {
                    node: card.id.clone(),
                    port: way.port.clone(),
                    at,
                    plus: (!leads).then_some(plus),
                });
            }
        }
        self.laid = Rc::new(laid);
        self.times += 1;
        self.routes = Rc::new(routes);
        self.ends = Rc::new(ends);
    }

    fn tools(&self, cx: &mut Context<Self>) -> El {
        let does = |act: fn(&mut Self, &mut Context<Self>)| {
            let this = cx.entity();
            move |_: &kit::Press, _: &mut Window, cx: &mut App| {
                this.update(cx, act);
            }
        };
        let (undoes, redoes) = self.shows.steps;
        let edits = self.shows.edits;
        let aside = self
            .shows
            .graph
            .cards
            .iter()
            .any(|card| card.away != (0., 0.));
        let button = |name: &str, title: &'static str| {
            ib(name, title).key(SharedString::from(format!(
                "graph/{}",
                title.to_lowercase()
            )))
        };
        let undo = edits.then(|| {
            button("undo-2", "Undo")
                .class_if(!undoes, "dim")
                .disabled(!undoes)
                .press(does(|_, cx| cx.emit(Told::Undo)))
        });
        let redo = (edits && redoes)
            .then(|| button("rotate-cw", "Redo").press(does(|_, cx| cx.emit(Told::Redo))));
        let arrange = (edits && aside)
            .then(|| button("layers", "Arrange").press(does(|_, cx| cx.emit(Told::Arrange))));
        el("div.cv-tools")
            .key("graph/tools")
            .may_cover("The graph beneath is moved from under it")
            .occlude()
            .child(button("minus", "Smaller").press(does(|canvas, cx| canvas.zoom(0.85, None, cx))))
            .child(
                el("button.w-zoom")
                    .key("graph/all")
                    .title("Show all of it")
                    .says(format!("{}%", (self.shown.z * 100.).round()))
                    .press(does(|canvas, cx| canvas.show_all(cx)))
                    .child(format!("{}%", (self.shown.z * 100.).round())),
            )
            .child(button("plus", "Larger").press(does(|canvas, cx| canvas.zoom(1.18, None, cx))))
            .children(undo)
            .children(redo)
            .children(arrange)
    }
}

/// A graph drawn smaller than this has no buttons on its lines, which would be too small to press: a line
/// has its menu.
const PRESSED: f64 = 0.45;

/// What the lines home to a loop are called by.
const HOME: &str = "home:";

impl Focusable for Canvas {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Canvas {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::draws("graph");
        let this = cx.entity();
        let pens = Rc::new(Pens::new(window, cx));
        let (x, y, z) = (self.shown.x, self.shown.y, self.shown.z);
        let mapped = self.shows.graph.cards.len() > MAPPED;
        let field = Field {
            canvas: this.clone(),
            pens,
            z,
            parts: Vec::new(),
        };
        let mut dots = 22. * z;
        while dots < DOTS {
            dots *= 2.;
        }
        let panning = matches!(self.held, Some(Held::Ground { .. })) && self.dragged;
        let lies = this.clone();
        let own = el("div.w-canvas")
            .key(self.label.clone())
            .role("group")
            .says(self.label.clone())
            .class_if(panning, "panning")
            .class_if(self.line.is_some() && self.held.is_none(), "on-a-line")
            .track_focus(&self.focus)
            .lies(move |bounds, _, cx| {
                lies.update(cx, |canvas, cx| {
                    if canvas.lies.size != bounds.size && canvas.lies.size.width > px(0.) {
                        // The ground under it is drawn as it was moved with the last frame.
                        canvas.resized = true;
                        cx.notify();
                    }
                    canvas.lies = bounds;
                });
            })
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::press))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::press))
            .on_scroll(cx.listener(|canvas, event: &ScrollEvent, _, cx| {
                if canvas.wheel(event, cx) {
                    cx.stop_propagation();
                }
            }))
            // By itself, since how everything in an element looks goes by that element's own style.
            .child(el("div.w-ground").key("ground").style(format!(
                "background-position:{x}px {y}px;background-size:{dots}px {dots}px"
            )))
            .put(field);
        let map = mapped.then(|| map::map(&this, self, window, cx));
        own.child(self.tools(cx)).children(map)
    }
}

/// The cards, the lines and what adds to them, laid out as the canvas has its size.
struct Field {
    canvas: Entity<Canvas>,
    pens: Rc<Pens>,
    /// How large the graph is drawn.
    z: f64,
    parts: Vec<(AnyElement, gpui_kit::Point<Pixels>)>,
}

impl Field {
    /// The card `card` as it is drawn, laid out to know how high it is.
    fn card(
        &self,
        (card, made): &(Rc<Card>, u64),
        wide: f64,
        window: &mut Window,
        cx: &mut App,
    ) -> (AnyElement, f64) {
        let z = self.z;
        let (runs, stands, focus) = self.canvas.update(cx, |canvas, cx| {
            let stands = Stands {
                on: canvas.chosen.contains(&card.id),
                moving: canvas.dragged && canvas.moved.contains_key(&card.id),
                fresh: canvas.shows.fresh.as_ref() == Some(&card.id),
                edits: canvas.shows.edits,
            };
            let focus = canvas.focuses.entry(card.id.clone());
            let focus = focus.or_insert_with(|| cx.focus_handle()).clone();
            (canvas.shows.runs, stands, focus)
        });
        let wide = window.pixel_snap(px((wide * z) as f32));
        let made = node::made(*made, runs, stands);
        let (own, canvas) = (card.clone(), self.canvas.clone());
        // The whole graph is as large as this, its letters as well.
        let world = el("div.w-world")
            .key(SharedString::from(format!("world/{}", card.id)))
            .may_stand_out("Each step of a workflow stands where its lines lead")
            .style(format!("zoom:{z};position:relative"))
            .own("--magnified", 1)
            .adjust(move |style| {
                style.size.width = Some(wide.into());
                style.size.height = Some(gpui_kit::Length::Auto);
            });
        let part = InWorld {
            name: SharedString::from(format!("part/{}", card.id)),
            wide,
            made,
            draw: Rc::new(move |_, cx| node::draw(&own, runs, stands, wide, &focus, &canvas, cx)),
        };
        let mut part = world.put(part).into_any_element();
        let room = size(AvailableSpace::Definite(wide), AvailableSpace::MinContent);
        let high = part.layout_as_root(room, window, cx).height;
        (part, f64::from(high) / z)
    }

    /// Works out where everything lies and how large the graph is, by how high its cards are at that size.
    /// Answers the cards drawn for it.
    fn measured(
        &mut self,
        cards: &[(Rc<Card>, u64)],
        window: &mut Window,
        cx: &mut App,
    ) -> HashMap<SharedString, AnyElement> {
        let graph = self.canvas.read(cx).shows.graph.clone();
        let many = cards.len() > MANY;
        let mut drawn = HashMap::new();
        self.z = match many {
            true => 1.,
            false => self.canvas.read(cx).guessed(cx),
        };
        for more in (0..3).rev() {
            let looks = crate::ui::made_of((kit::standing(cx), self.z.to_bits()));
            for (at, own) in cards.iter().enumerate() {
                let (card, made) = own;
                let made = crate::ui::made_of((made, looks));
                let known = self.canvas.read(cx).heights.get(&card.id).copied();
                if many && known.is_some_and(|(known, _)| known == made) {
                    continue;
                }
                let (part, high) = self.card(own, width(&graph, at), window, cx);
                drawn.insert(card.id.clone(), part);
                self.canvas
                    .update(cx, |canvas, _| canvas.measures(&card.id, made, high));
            }
            let wants = self.canvas.update(cx, |canvas, cx| canvas.arrange(cx));
            let same = (wants - self.z).abs() < 0.002;
            if same || more == 0 && !many {
                break;
            }
            self.z = wants;
            drawn.clear();
            if many {
                break;
            }
        }
        drawn
    }

    /// All cards as they are seen from far away: how each stands, and what family it is of. They are kept
    /// as they were drawn while only the canvas moves.
    fn afar(&self, window: &mut Window, cx: &mut App) -> (AnyElement, gpui_kit::Point<Pixels>) {
        let z = self.z;
        let focuses = self.canvas.update(cx, |canvas, cx| {
            let cards = canvas.shows.graph.cards.iter();
            for card in cards {
                let focus = canvas.focuses.entry(card.id.clone());
                focus.or_insert_with(|| cx.focus_handle());
            }
            canvas.focuses.clone()
        });
        let canvas = self.canvas.read(cx);
        let (graph, laid) = (canvas.shows.graph.clone(), canvas.laid.clone());
        let all = around(laid.at.values());
        let corner = canvas.ground().place((all.left, all.top));
        let runs = canvas.shows.runs;
        let mut chosen: Vec<SharedString> = canvas.chosen.iter().cloned().collect();
        chosen.sort();
        let made =
            crate::ui::made_of((canvas.times, z.to_bits(), runs, &chosen, graph.cards.len()));
        let name = SharedString::from(format!("far/{}", canvas.key));
        let (wide, high) = ((all.right - all.left) * z, (all.foot - all.top) * z);
        let held = self.canvas.clone();
        let draw = move |_: &mut Window, _: &mut App| {
            let cards = graph.cards.iter().filter_map(|card| {
                let spot = laid.at.get(&card.id)?;
                let state = if runs { card.status.class() } else { "" };
                let (taken, asked) = (held.clone(), held.clone());
                let (own, own_menu) = (card.id.clone(), card.id.clone());
                let focus = focuses.get(&card.id)?.clone();
                let part = el("i.w-far")
                    .key(SharedString::from(format!("card/{}", card.id)))
                    .class(card.family.class())
                    .class_if(!state.is_empty(), state)
                    .class_if(chosen.contains(&card.id), "on")
                    .role("button")
                    .title(card.title.clone())
                    .says(card.title.clone())
                    .style(format!(
                        "left:{}px;top:{}px;width:{}px;height:{}px",
                        (spot.left() - all.left) * z,
                        (spot.y - all.top) * z,
                        spot.w * z,
                        spot.h * z
                    ))
                    .focused_by(&focus.tab_stop(true))
                    .block_mouse_except_scroll()
                    .on_key_down(node::keys(&held, &card.id))
                    .on_mouse_down(
                        MouseButton::Left,
                        move |event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            taken.update(cx, |canvas, cx| canvas.take(&own, event, window, cx));
                        },
                    )
                    .on_mouse_down(MouseButton::Right, move |event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        asked.update(cx, |canvas, cx| {
                            canvas.ask_menu(&own_menu, event.position, cx)
                        });
                    });
                Some(part)
            });
            el("div")
                .style(format!("position:relative;width:{wide}px;height:{high}px"))
                .children(cards)
                .into_any_element()
        };
        let part = InWorld {
            name,
            wide: px(wide as f32),
            made,
            draw: Rc::new(draw),
        };
        let mut part = part.into_any_element();
        let room = size(
            AvailableSpace::Definite(px(wide as f32)),
            AvailableSpace::MinContent,
        );
        part.layout_as_root(room, window, cx);
        (part, corner)
    }

    /// The button that adds a step at `at` of the graph.
    fn plus(&self, key: String, line: bool) -> El {
        el("button.edge-add")
            .class_if(line, "on-line")
            .key(SharedString::from(key))
            .title("Add a step")
            .says("Add a step")
            .style("left:0;top:0")
            .child(icon("plus", 12.))
            .block_mouse_except_scroll()
    }

    fn put(&mut self, own: El, at: gpui_kit::Point<Pixels>, window: &mut Window, cx: &mut App) {
        let world = el("div.w-world")
            .style(format!("zoom:{}", self.z))
            .own("--magnified", 1);
        let world = world.child(own);
        let mut own = world.into_any_element();
        let room = size(AvailableSpace::MinContent, AvailableSpace::MinContent);
        own.layout_as_root(room, window, cx);
        self.parts.push((own, at));
    }

    /// The buttons on the lines and at the ways out of the steps, and what a line is pulled from.
    fn adds(&mut self, ground: &Ground, window: &mut Window, cx: &mut App) {
        let (routes, ends, edits) = {
            let canvas = self.canvas.read(cx);
            (
                canvas.routes.clone(),
                canvas.ends.clone(),
                canvas.shows.edits,
            )
        };
        if !edits {
            return;
        }
        let small = self.z < PRESSED;
        let sight = ground.clip.dilate(BESIDE);
        let lines = routes
            .iter()
            .filter(|(id, ..)| !small && !id.starts_with(HOME))
            .filter(|(_, _, route)| sight.contains(&ground.place(route.plus)));
        for (id, _, route) in lines {
            let (canvas, line) = (self.canvas.clone(), id.clone());
            let own = self
                .plus(format!("line/{id}/add"), true)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .press(move |press, _, cx| {
                    let told = Told::Add {
                        from: None,
                        line: Some(line.clone()),
                        at: None,
                        screen: below(press.bounds),
                    };
                    canvas.update(cx, |_, cx| cx.emit(told));
                });
            self.put(own, ground.place(route.plus), window, cx);
        }
        let ends = ends.iter().filter(|end| !small || end.plus.is_some());
        for end in ends.filter(|end| sight.contains(&ground.place(end.plus.unwrap_or(end.at)))) {
            let from = (end.node.clone(), end.port.clone());
            let holds = {
                let (canvas, from) = (self.canvas.clone(), from.clone());
                let opens = ground.place(end.plus.unwrap_or(end.at)) + point(px(-11.), px(17.));
                move |event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                    cx.stop_propagation();
                    window.prevent_default();
                    let held = Held::Way {
                        node: from.0.clone(),
                        port: from.1.clone(),
                        from: event.position,
                        opens,
                    };
                    canvas.update(cx, |canvas, cx| canvas.hold(held, event.position, cx));
                }
            };
            let name = format!("way/{}/{}", end.node, end.port);
            match end.plus {
                Some(plus) => {
                    let canvas = self.canvas.clone();
                    let own = self
                        .plus(format!("{name}/add"), false)
                        .on_mouse_down(MouseButton::Left, holds)
                        .press(move |press, _, cx| {
                            // The pointer's press is heard as it lets go, since it may pull a line.
                            if press.by_keys() {
                                let told = Told::Add {
                                    from: Some(from.clone()),
                                    line: None,
                                    at: None,
                                    screen: below(press.bounds),
                                };
                                canvas.update(cx, |_, cx| cx.emit(told));
                            }
                        });
                    self.put(own, ground.place(plus), window, cx);
                }
                None => {
                    let own = el("i.port")
                        .key(SharedString::from(name))
                        .style("left:0;top:0")
                        .title("Drag to another step")
                        .block_mouse_except_scroll()
                        .on_mouse_down(MouseButton::Left, holds);
                    self.put(own, ground.place(end.at), window, cx);
                }
            }
        }
    }

    /// The rectangle that chooses the cards in it.
    fn area(&mut self, ground: &Ground, window: &mut Window, cx: &mut App) {
        let canvas = self.canvas.read(cx);
        let Some(Held::Area(from)) = canvas.held.as_ref().filter(|_| canvas.dragged) else {
            return;
        };
        let (from, to) = (ground.place(*from), canvas.pointer);
        let corner = point(from.x.min(to.x), from.y.min(to.y));
        let extent = size((from.x - to.x).abs(), (from.y - to.y).abs());
        let mut own = el("div.w-area")
            .adjust(move |style| {
                style.size.width = Some(extent.width.into());
                style.size.height = Some(extent.height.into());
            })
            .into_any_element();
        own.layout_as_root(extent.map(AvailableSpace::Definite), window, cx);
        self.parts.push((own, corner));
    }

    fn hears(&self, hitbox: gpui_kit::Hitbox, window: &mut Window, cx: &App) {
        let held = self.canvas.read(cx).held.is_some();
        let canvas = self.canvas.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble && !held {
                return;
            }
            canvas.update(cx, |canvas, cx| match canvas.held.is_some() {
                true => canvas.drag(event.position, cx),
                false => {
                    let over = hitbox.is_hovered(window).then_some(event.position);
                    canvas.point(over, cx);
                }
            });
        });
        if !held {
            return;
        }
        let canvas = self.canvas.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture {
                canvas.update(cx, |canvas, cx| canvas.release(event, cx));
            }
        });
    }
}

type Draw = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// A card kept as it was drawn, which is made once it is known what it stands in.
#[derive(gpui_kit::IntoElement)]
struct InWorld {
    name: SharedString,
    wide: Pixels,
    made: u64,
    draw: Draw,
}

impl gpui_kit::RenderOnce for InWorld {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let draw = self.draw;
        let part = sliding(
            "flow card",
            self.name,
            self.wide,
            self.made,
            move |window, cx| draw(window, cx),
            window,
            cx,
        );
        match part {
            kit::Child::Any(part) => part,
            _ => unreachable!("a kept part is drawn by the window"),
        }
    }
}

/// Where a menu opens under what lies at `bounds`.
fn below(bounds: Bounds<Pixels>) -> gpui_kit::Point<Pixels> {
    bounds.bottom_left() + point(px(0.), px(6.))
}

impl Element for Field {
    type RequestLayoutState = ();
    type PrepaintState = (Ground, gpui_kit::Hitbox);

    fn id(&self) -> Option<ElementId> {
        Some("field".into())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            position: gpui_kit::Position::Absolute,
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> (Ground, gpui_kit::Hitbox) {
        let graph = self.canvas.read(cx).shows.graph.clone();
        let cards = self.canvas.update(cx, |canvas, _| canvas.counted());
        let mut drawn = self.measured(&cards, window, cx);
        let z = self.z;
        let ground = self.canvas.update(cx, |canvas, _| {
            // Its middle stays where it was found, at the size it is drawn.
            let (wide, high) = canvas.size();
            let by = z / canvas.shown.z;
            if by != 1. {
                let middle = (wide / 2., high / 2.);
                let kept = canvas.shown.graph(middle);
                canvas.shown = View {
                    x: middle.0 - kept.0 * z,
                    y: middle.1 - kept.1 * z,
                    z,
                };
            }
            Ground {
                clip: canvas.lies.intersect(&window.content_mask().bounds),
                ..canvas.ground()
            }
        });
        let laid = self.canvas.read(cx).laid.clone();
        // What lies near the canvas, those the pointer moves over the others.
        let near = ground.clip.dilate(AROUND.min(ground.clip.size.height));
        let mut order: Vec<(usize, &(Rc<Card>, u64))> = cards.iter().enumerate().collect();
        order.sort_by_key(|(_, (card, _))| self.canvas.read(cx).moved.contains_key(&card.id));
        let far = z < FAR;
        if far {
            let part = self.afar(window, cx);
            self.parts.push(part);
        }
        for (at, own) in order {
            let card = &own.0;
            let Some(spot) = laid.at.get(&card.id) else {
                continue;
            };
            let corner = ground.place((spot.left(), spot.y));
            let extent = size(px((spot.w * z) as f32), px((spot.h * z) as f32));
            let bounds = Bounds::new(corner, extent);
            if far {
                measure(|| format!("card/{}", card.id), bounds, cx);
                continue;
            }
            let part = match drawn.remove(&card.id) {
                Some(part) => part,
                None if near.intersects(&bounds) => self.card(own, width(&graph, at), window, cx).0,
                None => continue,
            };
            measure(|| format!("card/{}", card.id), bounds, cx);
            self.parts.push((part, window.pixel_snap_point(corner)));
        }
        self.adds(&ground, window, cx);
        self.area(&ground, window, cx);
        for (part, at) in &mut self.parts {
            part.prepaint_at(*at, window, cx);
        }
        // The card the keyboard came to comes into sight.
        let by_keys = window.last_input_was_keyboard();
        self.canvas.update(cx, |canvas, cx| {
            let on = canvas
                .focuses
                .iter()
                .find(|(_, focus)| focus.is_focused(window));
            let on = on.map(|(id, _)| id.clone());
            if on != canvas.seen {
                canvas.seen.clone_from(&on);
                if let Some(id) = on.filter(|_| by_keys) {
                    canvas.reveal(&id, cx);
                }
            }
        });
        let hitbox = window.insert_hitbox(ground.clip, HitboxBehavior::Normal);
        (ground, hitbox)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (ground, hitbox): &mut (Ground, gpui_kit::Hitbox),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.hears(hitbox.clone(), window, cx);
        {
            let canvas = self.canvas.read(cx);
            for (id, went, route) in canvas.routes.iter() {
                let pointed = canvas.line.as_ref() == Some(id);
                let pen = self.pens.of(*went, pointed, id.starts_with(HOME));
                ground.route(route, &pen, window);
            }
            for end in canvas.ends.iter() {
                let Some(plus) = end.plus else { continue };
                // Up to the button that adds a step.
                let to = match plus.0 == end.at.0 {
                    true => (plus.0, plus.1 - 10.),
                    false => (plus.0 - 11., plus.1),
                };
                ground.line(&[end.at, to], &self.pens.stub, window);
            }
            if let (Some(Held::Way { node, port, .. }), true) = (&canvas.held, canvas.dragged) {
                let mut ends = canvas.ends.iter();
                if let Some(end) = ends.find(|end| end.node == *node && end.port == *port) {
                    let to = ground.graph(canvas.pointer);
                    ground.line(&[end.at, to], &self.pens.new, window);
                }
            }
        }
        for (part, _) in &mut self.parts {
            part.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_becomes_a_drag_once_it_went_a_little() {
        let at = |x: f32, y: f32| point(px(x), px(y));
        assert!(!went(at(0., 0.), at(2., 2.)));
        assert!(went(at(0., 0.), at(0., 4.)));
        assert_eq!(
            below(Bounds::new(at(10., 20.), size(px(22.), px(22.)))),
            at(10., 48.)
        );
    }
}
