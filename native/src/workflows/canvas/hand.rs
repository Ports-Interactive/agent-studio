//! What the pointer does on a canvas: it moves the view by the ground, and cards by themselves, takes
//! a connection from a port, chooses cards within a rectangle with Shift, and zooms with the wheel.
//! It is asked of the graph where the pointer is, since what is drawn has no elements of its own.
use super::{
    Canvas, FLIGHT, On, Told,
    keys::Stop,
    pen::Pen,
    routes::{Route, Side},
    view::{self, Flight, Rect},
};
use crate::{ui, wheel::LINE};
use agent_studio_core::workflows::model::Position;
use gpui_kit::{
    Context, CursorStyle, Focusable, Modifiers, MouseButton, MouseDownEvent, Pixels, Point,
    ScrollDelta, ScrollEvent, SharedString, Window,
};
use std::time::Duration;

/// How far the pointer goes, in pixels, before what it holds moves.
const DRAG: f32 = 1.0;
/// How often a canvas drifts by as much as `view::drift` says.
const FRAME: f64 = 1.0 / 60.0;

/// What the pointer is over.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pointed {
    pub card: Option<SharedString>,
    /// Which of the card's buttons.
    pub opener: Option<usize>,
    /// A port a connection can be taken from.
    pub port: bool,
    pub link: Option<SharedString>,
}

/// A port of a card: one of its exits, or its entrance.
#[derive(Clone, Debug, PartialEq)]
pub struct End {
    pub card: SharedString,
    pub exit: Option<SharedString>,
}

/// What the pointer holds since its button went down.
#[derive(Clone, Debug)]
pub enum Held {
    /// The ground, by which it moves the view.
    Ground {
        last: Point<Pixels>,
        from: Point<Pixels>,
        moved: bool,
    },
    Card {
        id: SharedString,
        from: Point<Pixels>,
        /// Where in the graph it took hold, and where the cards that move with it were.
        grip: Position,
        starts: Vec<(SharedString, Position)>,
        moved: bool,
    },
    /// A connection, by one of its ends.
    Port {
        end: End,
        from: Point<Pixels>,
        moved: bool,
    },
    /// A rectangle that chooses the cards in it, by two of its corners in the graph.
    Area {
        from: Position,
        to: Position,
    },
    Opener {
        card: SharedString,
        index: usize,
    },
    Link(SharedString),
}

impl Held {
    /// Whether it moves something rather than only pressing it.
    pub fn drags(&self) -> bool {
        match self {
            Self::Ground { moved, .. } | Self::Card { moved, .. } | Self::Port { moved, .. } => {
                *moved
            }
            Self::Area { .. } => true,
            Self::Opener { .. } | Self::Link(_) => false,
        }
    }
}

/// What a connection being dragged is at.
enum Landing {
    In(End),
    /// A port it cannot end in.
    Refused,
    Nowhere,
}

fn went(from: Point<Pixels>, to: Point<Pixels>) -> bool {
    let away = to - from;
    f32::from(away.x).hypot(f32::from(away.y)) > DRAG
}

/// The window's point `at` from the canvas's corner.
fn within(pen: &Pen, at: Point<Pixels>) -> Position {
    let at = at - pen.origin;
    Position {
        x: f64::from(at.x),
        y: f64::from(at.y),
    }
}

impl Canvas {
    /// What lies at the point `at` of the window.
    fn under(&self, pen: &Pen, at: Point<Pixels>) -> Pointed {
        let at = pen.graph(at);
        let card = self.scene.card_at(at);
        let id = |placed: &super::scene::Placed| Some(placed.card.id.clone());
        if let Some(card) = card {
            let inner = card.within(at);
            let mut openers = card.shape.openers.iter();
            let opener = openers.position(|opener| opener.at.contains(&inner));
            if opener.is_some() {
                return Pointed {
                    card: id(card),
                    opener,
                    ..Pointed::default()
                };
            }
        }
        if let Some(end) = self.port_under(at) {
            return Pointed {
                card: Some(end.card),
                port: self.shows.editable,
                ..Pointed::default()
            };
        }
        if let Some(card) = card {
            return Pointed {
                card: id(card),
                ..Pointed::default()
            };
        }
        Pointed {
            link: self.scene.wire_at(at).map(|wire| wire.link.id.clone()),
            ..Pointed::default()
        }
    }

    /// The port at `at` of the graph, of those that show.
    fn port_under(&self, at: Position) -> Option<End> {
        let (placed, exit) = self.scene.port_at(at)?;
        let card = placed.card.id.clone();
        let Some(exit) = exit.map(|index| &placed.shape.exits[index]) else {
            return Some(End { card, exit: None });
        };
        if exit.unused && !self.shows_unused(&card) {
            return None;
        }
        Some(End {
            card,
            exit: Some(exit.id.clone()),
        })
    }

    /// Whether the error port of the card `id` shows though nothing leaves it: while the pointer is
    /// over the card, or it is chosen, in an editor.
    pub(super) fn shows_unused(&self, id: &str) -> bool {
        let pointed = self.pointed.card.as_deref() == Some(id);
        let holds = matches!(&self.held, Some(Held::Port { end, .. }) if end.card == id);
        self.shows.editable && (pointed || holds || self.is_chosen(id))
    }

    pub(super) fn press(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pen) = self.pen else { return };
        let (at, shift) = (event.position, event.modifiers.shift);
        if event.button == MouseButton::Right {
            self.asks = Some(at);
            return;
        }
        let grip = pen.graph(at);
        let ground = Held::Ground {
            last: at,
            from: at,
            moved: false,
        };
        match event.button {
            MouseButton::Left => {}
            // The wheel's moves the view from anywhere, a card included, and scrolls no box around it.
            MouseButton::Middle => {
                cx.stop_propagation();
                return self.hold(ground, cx);
            }
            _ => return,
        }
        let pointed = self.under(&pen, at);
        window.focus(&self.focus_handle(cx), cx);
        window.prevent_default();
        // The keyboard goes on from what was pressed.
        self.stop = match (&pointed.card, pointed.opener, &pointed.link) {
            (Some(card), Some(index), _) => Some(Stop::Opener(card.clone(), index)),
            (Some(card), None, _) => Some(Stop::Card(card.clone())),
            (None, _, link) => link.clone().map(Stop::Link),
        };
        self.flying = None;
        let port = self.shows.editable && pointed.port;
        if let Some(end) = port.then(|| self.port_under(grip)).flatten() {
            let held = Held::Port {
                end,
                from: at,
                moved: false,
            };
            return self.hold(held, cx);
        }
        let held = match (pointed.card, pointed.opener, pointed.link) {
            (Some(card), Some(index), _) => Held::Opener { card, index },
            (Some(id), None, _) => Held::Card {
                id,
                from: at,
                grip,
                starts: Vec::new(),
                moved: false,
            },
            (None, _, Some(link)) => Held::Link(link),
            _ if event.click_count == 2 => {
                self.leap(within(&pen, at), shift, cx);
                ground
            }
            _ if shift => Held::Area {
                from: grip,
                to: grip,
            },
            _ => ground,
        };
        self.hold(held, cx);
    }

    /// Twice on the ground goes twice as close there, or as far with Shift.
    fn leap(&mut self, about: Position, back: bool, cx: &mut Context<Self>) {
        const LASTS: Duration = Duration::from_millis(250);
        let zoom = self.view.zoom * if back { 0.5 } else { 2.0 };
        let zoom = zoom.clamp(view::MIN_ZOOM, Self::most_zoom(cx));
        let (width, height) = self.size.unwrap_or_default();
        let to = self.view.zoomed(zoom, about);
        let flight = Flight::about(self.view, to, width, height, about);
        self.panned = true;
        self.fly_by(flight, LASTS, cx);
    }

    fn hold(&mut self, held: Held, cx: &mut Context<Self>) {
        self.held = Some(held);
        self.drifted = None;
        cx.notify();
    }

    /// The pointer moved to `at`; `over` while it is over the canvas.
    pub(super) fn drag(&mut self, at: Point<Pixels>, over: bool, cx: &mut Context<Self>) {
        let Some(pen) = self.pen else { return };
        let Some(held) = &mut self.held else {
            let pointed = match over {
                true => self.under(&pen, at),
                false => Pointed::default(),
            };
            if pointed != self.pointed {
                self.pointed = pointed;
                cx.notify();
            }
            return;
        };
        match held {
            Held::Ground { last, from, moved } => {
                if !*moved && !went(*from, at) {
                    return;
                }
                *moved = true;
                let by = at - *last;
                *last = at;
                self.flying = None;
                self.panned = true;
                self.view = self.view.moved(f64::from(by.x), f64::from(by.y));
            }
            Held::Card {
                id,
                from,
                starts,
                moved,
                ..
            } => {
                if !*moved && !went(*from, at) {
                    return;
                }
                if !*moved {
                    *moved = true;
                    // It takes the cards chosen with it along, or stands out alone.
                    if !self.chosen.contains(id) {
                        self.chosen = [id.clone()].into();
                        self.chosen_links.clear();
                    }
                    let cards = self.scene.cards.iter();
                    *starts = cards
                        .filter(|placed| self.chosen.contains(&placed.card.id))
                        .map(|placed| (placed.card.id.clone(), placed.at))
                        .collect();
                }
                self.carry(&pen, at);
            }
            Held::Port { from, moved, .. } => {
                if !*moved && !went(*from, at) {
                    return;
                }
                *moved = true;
            }
            Held::Area { to, .. } => *to = pen.graph(at),
            Held::Opener { .. } | Held::Link(_) => return,
        }
        cx.notify();
    }

    /// Moves the cards held to where the pointer, at `at`, has them.
    fn carry(&mut self, pen: &Pen, at: Point<Pixels>) {
        let Some(Held::Card { grip, starts, .. }) = &self.held else {
            return;
        };
        let now = Pen {
            view: self.view,
            ..*pen
        };
        let now = now.graph(at);
        let (dx, dy) = (now.x - grip.x, now.y - grip.y);
        let places = starts.iter().map(|(id, start)| {
            let at = Position {
                x: start.x + dx,
                y: start.y + dy,
            };
            (id.clone(), at)
        });
        let places: Vec<(SharedString, Position)> = places.collect();
        self.scene.place(&places);
        self.moved.extend(places);
    }

    /// Moves the view on while a card or a connection is held near an edge of the canvas. Answers
    /// whether it goes on.
    pub(super) fn drift(&mut self, window: &Window, cx: &Context<Self>) -> bool {
        let (Some(pen), Some((width, height))) = (self.pen, self.size) else {
            return false;
        };
        let carries = matches!(
            self.held,
            Some(Held::Card { moved: true, .. } | Held::Port { moved: true, .. })
        );
        let at = window.mouse_position();
        let (dx, dy) = view::drift(within(&pen, at), width, height);
        if !carries || dx == 0.0 && dy == 0.0 {
            self.drifted = None;
            return false;
        }
        let now = cx.background_executor().now();
        let last = self.drifted.replace(now);
        let passed = last.map_or(Duration::ZERO, |last| now.saturating_duration_since(last));
        // A window that was not drawn for a while does not leap.
        let frames = (passed.as_secs_f64() / FRAME).min(4.0);
        self.view = self.view.moved(dx * frames, dy * frames);
        self.carry(&pen, at);
        true
    }

    /// Where a connection held by `end` lands with the pointer at `at`.
    fn lands(&self, end: &End, pen: &Pen, at: Point<Pixels>) -> Landing {
        let at = pen.graph(at);
        let Some((placed, enters)) = self.scene.nearest_port(at, &end.card) else {
            return Landing::Nowhere;
        };
        // From an exit to a card's entrance, or from an entrance back to an exit, of another card.
        if end.exit.is_some() != enters || placed.card.id == end.card {
            return Landing::Refused;
        }
        let near = |id: &SharedString| {
            let (port, _) = placed.shape.leaves(placed.at, id);
            (port.x - at.x).hypot(port.y - at.y)
        };
        let exits = placed.shape.exits.iter().filter(|_| !enters);
        let exits = exits.map(|exit| exit.id.clone());
        Landing::In(End {
            card: placed.card.id.clone(),
            exit: exits.min_by(|a, b| near(a).total_cmp(&near(b))),
        })
    }

    /// Where the port `end` is in the graph, and the side of its card it is at.
    fn port(&self, end: &End) -> Option<(Position, Side)> {
        let placed = self.scene.card(&end.card)?;
        let Some(exit) = &end.exit else {
            return Some((placed.shape.entrance(placed.at), Side::Bottom));
        };
        let exit = placed.shape.exits.iter().find(|known| known.id == *exit)?;
        let at = Position {
            x: placed.at.x + exit.at.x,
            y: placed.at.y + exit.at.y,
        };
        Some((at, exit.side))
    }

    /// The way of the connection the pointer, at `at`, drags now.
    pub(super) fn dragged(&self, pen: &Pen, at: Point<Pixels>) -> Option<Route> {
        let Some(Held::Port {
            end, moved: true, ..
        }) = &self.held
        else {
            return None;
        };
        let (from, side) = self.port(end)?;
        let landing = match self.lands(end, pen, at) {
            Landing::In(landing) => self.port(&landing),
            _ => None,
        };
        let to = landing.map_or_else(|| pen.graph(at), |(at, _)| at);
        Some(match end.exit {
            Some(_) => Route::dragged(from, side, to, landing.is_some()),
            // One taken by the end it enters by comes into it from above.
            None => Route::dragged(to, Side::Bottom, from, true),
        })
    }

    pub(super) fn release(
        &mut self,
        button: MouseButton,
        at: Point<Pixels>,
        modifiers: Modifiers,
        cx: &mut Context<Self>,
    ) {
        let Some(pen) = self.pen else { return };
        if button == MouseButton::Right {
            let asked = self.asks.take();
            if asked.is_some_and(|from| !went(from, at)) {
                self.ask_menu(&pen, at, cx);
            }
            return;
        }
        let Some(held) = self.held.take() else {
            return;
        };
        match held {
            Held::Ground { moved, .. } => {
                if !moved && button == MouseButton::Left {
                    self.choose(None, cx);
                }
            }
            Held::Card {
                id, moved: false, ..
            } => {
                if modifiers.secondary(cx) {
                    // It joins the cards chosen, or leaves them.
                    if !self.chosen.remove(&id) {
                        self.chosen.insert(id);
                    }
                } else {
                    self.choose(Some(id), cx);
                }
            }
            Held::Card { starts, .. } => {
                let ids = starts.iter().map(|(id, _)| id);
                let places = ids.filter_map(|id| Some((id.clone(), *self.moved.get(id)?)));
                let places: Vec<_> = places.collect();
                if self.chosen.len() == 1 {
                    self.chosen = self.shows.selected.iter().cloned().collect();
                }
                if self.shows.editable {
                    cx.emit(Told::Moved(places));
                }
            }
            Held::Port { end, moved, .. } => {
                if moved && self.shows.editable {
                    self.connect(end, &pen, at, cx);
                }
            }
            Held::Area { from, to } => self.choose_within(&Rect::between(from, to)),
            Held::Opener { card, index } => {
                let still = self.under(&pen, at);
                let placed = self.scene.card(&card);
                let opener = placed.and_then(|placed| placed.shape.openers.get(index));
                if still.card.as_ref() == Some(&card)
                    && still.opener == Some(index)
                    && let Some(opener) = opener
                {
                    cx.emit(Told::Open(opener.opens.clone()));
                }
            }
            Held::Link(id) => {
                if self.under(&pen, at).link.as_ref() == Some(&id) {
                    self.chosen.clear();
                    self.chosen_links = [id].into();
                }
            }
        }
        self.pointed = self.under(&pen, at);
        cx.notify();
    }

    /// Shows the card `id` as the one chosen, or none, and tells the page.
    pub(super) fn choose(&mut self, id: Option<SharedString>, cx: &mut Context<Self>) {
        self.chosen = id.iter().cloned().collect();
        self.chosen_links.clear();
        cx.emit(Told::Select(id));
        cx.notify();
    }

    /// Chooses the cards that lie within `area`, with their connections.
    fn choose_within(&mut self, area: &Rect) {
        let cards = self.scene.cards.iter();
        let inside = cards.filter(|placed| area.holds(&placed.rect()));
        self.chosen = inside.map(|placed| placed.card.id.clone()).collect();
        let links = self.scene.wires.iter().map(|wire| &wire.link);
        let theirs = links.filter(|link| {
            self.chosen.contains(&link.source) || self.chosen.contains(&link.target)
        });
        self.chosen_links = theirs.map(|link| link.id.clone()).collect();
    }

    fn connect(&mut self, end: End, pen: &Pen, at: Point<Pixels>, cx: &mut Context<Self>) {
        match (self.lands(&end, pen, at), end) {
            (Landing::In(landing), end) => {
                let (from, to) = match end.exit {
                    Some(_) => (end, landing),
                    None => (landing, end),
                };
                cx.emit(Told::Connect {
                    source: from.card,
                    port: from.exit.unwrap_or_else(|| "out".into()),
                    target: to.card,
                });
            }
            (
                Landing::Nowhere,
                End {
                    card,
                    exit: Some(port),
                },
            ) => cx.emit(Told::Dropped {
                source: card,
                port,
                at: pen.graph(at),
                screen: ui::pointed(at),
            }),
            _ => {}
        }
    }

    fn ask_menu(&mut self, pen: &Pen, at: Point<Pixels>, cx: &mut Context<Self>) {
        let pointed = self.under(pen, at);
        let on = match (pointed.card, pointed.link) {
            (Some(card), _) => On::Card(card),
            (None, Some(link)) => On::Link(link),
            (None, None) => On::Ground,
        };
        cx.emit(Told::Menu {
            on,
            at: pen.graph(at),
            screen: ui::pointed(at),
        });
    }

    /// The wheel zooms at the pointer.
    pub(super) fn wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(pen) = self.pen else { return };
        let now = cx.background_executor().now();
        if !self.taker.takes(event.position, now, || true) {
            return;
        }
        let by = match event.delta {
            ScrollDelta::Lines(lines) => f64::from(lines.y * LINE),
            ScrollDelta::Pixels(pixels) => f64::from(pixels.y),
        };
        if by == 0.0 {
            return;
        }
        // A pinch on a Mac's trackpad comes as a turn with Ctrl, in small steps.
        let pinch = cfg!(target_os = "macos") && event.modifiers.control;
        let times = 2f64.powf(by * 0.002 * if pinch { 10.0 } else { 1.0 });
        self.turned = Some(now);
        self.panned = true;
        self.zoom_to(self.view.zoom * times, within(&pen, event.position), cx);
    }

    pub(super) fn cursor(&self) -> CursorStyle {
        match &self.held {
            Some(Held::Ground { .. } | Held::Card { moved: true, .. }) => CursorStyle::ClosedHand,
            Some(Held::Area { .. }) => CursorStyle::PointingHand,
            Some(Held::Port { .. }) => CursorStyle::Crosshair,
            _ if self.pointed.port => CursorStyle::Crosshair,
            _ if self.pointed.opener.is_some() || self.pointed.link.is_some() => {
                CursorStyle::PointingHand
            }
            _ => CursorStyle::OpenHand,
        }
    }

    /// Brings the card `id` into the middle, unless some of it is in sight already.
    pub(super) fn reveal(&mut self, id: &str, cx: &mut Context<Self>) {
        let (Some(placed), Some((width, height))) = (self.scene.card(id), self.size) else {
            return;
        };
        let rect = placed.rect();
        if self.view.shown(width, height).meets(&rect) {
            return;
        }
        let (middle, zoom) = (rect.center(), self.view.zoom);
        let to = view::View {
            x: width / 2.0 - middle.x * zoom,
            y: height / 2.0 - middle.y * zoom,
            zoom,
        };
        self.fly(to, FLIGHT, cx);
    }
}
