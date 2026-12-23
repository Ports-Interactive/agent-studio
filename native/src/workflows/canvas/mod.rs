//! The canvas a workflow's graph is drawn and edited on (`WorkflowCanvas.svelte`, over
//! @xyflow/svelte in 1.x). The pointer moves the view and the cards, the wheel zooms where it points,
//! a connection is dragged from a port to a card or to empty space, and the keyboard reaches every
//! card and connection.
//!
//! The graph is shaped as it changes (scene.rs) and drawn from that at each frame, only what is in
//! sight (plane.rs), so that hundreds of cards move as smoothly as one.
mod assistive;
mod controls;
mod dots;
mod hand;
mod keys;
mod map;
mod march;
mod paint;
mod pen;
mod plane;
mod routes;
mod scene;
mod setter;
mod shape;
#[cfg(test)]
mod tests;
mod view;

use super::cards::{Cards, Opens};
use crate::{
    look::HasLook,
    ui::{Hinted, measured},
    wheel::Taker,
};
use agent_studio_core::workflows::model::Position;
use dots::Dots;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    Global, IntoElement, KeyBinding, KeyDownEvent, ParentElement, Pixels, Point, Render, Role,
    SharedString, Styled, Task, Window, actions, div, prelude::*, px,
};
use hand::{Held, Pointed};
use keys::Stop;
use pen::Pen;
use plane::Plane;
use scene::Scene;
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};
use view::{Flight, View};

actions!(workflow_canvas, [Onward, Back]);

/// What the keys of a canvas are heard under.
const KEYS: &str = "WorkflowCanvas";
/// How often a canvas whose view is held is drawn again for the dashes that go on in it: they go too
/// slowly for more to show.
const MARCHES: Duration = Duration::from_millis(16);
/// How long the view takes to another place it is sent to.
const FLIGHT: Duration = Duration::from_millis(200);
/// How long after a turn of the wheel another may still belong to it.
const TURNS: Duration = Duration::from_millis(150);
/// How many cards a graph has before the map of it shows.
const MAPPED: usize = 8;
/// A canvas that changes size by so many pixels fits its graph again.
const RESIZED: f64 = 40.0;

/// What of the graph a menu opens on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum On {
    Ground,
    Card(SharedString),
    Link(SharedString),
}

/// What the user does on a canvas, for the page it is on.
#[derive(Clone, Debug, PartialEq)]
pub enum Told {
    /// A card was chosen, or none any more.
    Select(Option<SharedString>),
    /// A connection was dragged from a port to a card.
    Connect {
        source: SharedString,
        port: SharedString,
        target: SharedString,
    },
    /// One was dragged from a port to empty space: at `at` in the graph, `screen` in the window.
    Dropped {
        source: SharedString,
        port: SharedString,
        at: Position,
        screen: Point<Pixels>,
    },
    /// Cards were moved to these places.
    Moved(Vec<(SharedString, Position)>),
    /// These are to be deleted.
    Remove {
        cards: Vec<SharedString>,
        links: Vec<SharedString>,
    },
    Open(Opens),
    /// The menu of something was asked for.
    Menu {
        on: On,
        at: Position,
        screen: Point<Pixels>,
    },
}

impl EventEmitter<Told> for Canvas {}

/// What a canvas shows, as its page has it.
#[derive(Clone)]
pub struct Shows {
    pub graph: Rc<Cards>,
    /// Its steps can be connected and deleted, and keep where they are moved.
    pub editable: bool,
    /// The card whose settings or history show.
    pub selected: Option<SharedString>,
    /// Changes when the graph is to be fitted into view, as after a step is added.
    pub fit: u64,
}

struct Flying {
    flight: Flight,
    began: Instant,
    lasts: Duration,
}

pub struct Canvas {
    label: SharedString,
    shows: Shows,
    /// The graph changed since it was shaped.
    changed: bool,
    scene: Scene,
    dots: Dots,
    view: View,
    flying: Option<Flying>,
    /// How large it is, once it was drawn.
    size: Option<(f64, f64)>,
    /// Its size as its graph was fitted for, in steps.
    fitted: Option<(i64, i64)>,
    /// The graph is to be fitted again.
    refit: bool,
    /// The reader moved the view, which stays from then on.
    panned: bool,
    /// The cards chosen on it, beside the one its page shows.
    chosen: HashSet<SharedString>,
    chosen_links: HashSet<SharedString>,
    /// Where the reader dragged cards of a run, which its live updates keep.
    moved: HashMap<SharedString, Position>,
    held: Option<Held>,
    pointed: Pointed,
    /// The secondary button went down here.
    asks: Option<Point<Pixels>>,
    /// Where the pointer that drags in the map was last.
    maps: Option<Point<Pixels>>,
    /// When the wheel zoomed it last.
    turned: Option<Instant>,
    /// Draws the dashes on their way again.
    marching: Option<Task<()>>,
    /// Where it was drawn last.
    pen: Option<Pen>,
    /// When what is held near its edge last moved the view.
    drifted: Option<Instant>,
    /// Where the keyboard is in the graph.
    stop: Option<Stop>,
    /// What assistive technology is told of a card moved with the keyboard.
    said: SharedString,
    focus: FocusHandle,
    taker: Taker,
    began: Instant,
}

/// The keys of canvases are bound.
struct Bound;

impl Global for Bound {}

/// Tab goes through the graph before it leaves it, unlike anywhere else.
fn bind_keys(cx: &mut App) {
    if !cx.has_global::<Bound>() {
        cx.set_global(Bound);
        cx.bind_keys([
            KeyBinding::new("tab", Onward, Some(KEYS)),
            KeyBinding::new("shift-tab", Back, Some(KEYS)),
        ]);
    }
}

impl Canvas {
    pub fn new(
        label: impl Into<SharedString>,
        shows: Shows,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        bind_keys(cx);
        let label = label.into();
        cx.new(|cx| Self::made(label, shows, window, cx))
    }

    fn made(
        label: SharedString,
        shows: Shows,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        cx.on_focus(&focus, window, |canvas, window, cx| {
            if window.last_input_was_keyboard() && canvas.stop.is_none() {
                canvas.enter(window.modifiers().shift, cx);
            }
        })
        .detach();
        cx.on_blur(&focus, window, |canvas, _, cx| {
            canvas.stop = None;
            cx.notify();
        })
        .detach();
        Self {
            label,
            shows,
            changed: true,
            scene: Scene::default(),
            dots: Dots::default(),
            view: View::default(),
            flying: None,
            size: None,
            fitted: None,
            refit: false,
            panned: false,
            chosen: HashSet::new(),
            chosen_links: HashSet::new(),
            moved: HashMap::new(),
            held: None,
            pointed: Pointed::default(),
            asks: None,
            maps: None,
            turned: None,
            marching: None,
            pen: None,
            drifted: None,
            stop: None,
            said: SharedString::default(),
            focus,
            taker: Taker::default(),
            began: cx.background_executor().now(),
        }
    }

    /// Shows this from now on. Its page calls it as it draws itself.
    pub fn show(&mut self, shows: Shows) {
        let before = std::mem::replace(&mut self.shows, shows);
        let graph = &self.shows.graph;
        let same = Rc::ptr_eq(&before.graph, graph) || before.graph == *graph;
        if same && before.selected == self.shows.selected && before.editable == self.shows.editable
        {
            self.refit |= before.fit != self.shows.fit;
            return;
        }
        // A run's graph grows as it works: it stays fitted into view until the reader moves it.
        let (count, known) = (graph.cards.len(), before.graph.cards.len());
        let grew = !self.shows.editable && !self.panned && known > 0 && count > known;
        self.refit |= grew || before.fit != self.shows.fit;
        self.changed |= !same || before.editable != self.shows.editable;
        self.chosen = self.shows.selected.iter().cloned().collect();
        let links: HashSet<&SharedString> = graph.links.iter().map(|link| &link.id).collect();
        self.chosen_links.retain(|id| links.contains(id));
    }

    /// Draws the canvas again in a moment, while dashes go on in a view that is held.
    fn march(&mut self, cx: &mut Context<Self>) {
        if self.marching.is_none() {
            self.marching = Some(cx.spawn(async move |canvas, cx| {
                cx.background_executor().timer(MARCHES).await;
                let _ = canvas.update(cx, |canvas: &mut Self, cx| {
                    canvas.marching = None;
                    cx.notify();
                });
            }));
        }
    }

    /// Whether the view or something on it moves now, which changes nothing beside the canvas.
    pub fn is_moving(&self, cx: &App) -> bool {
        let now = cx.background_executor().now();
        let turned = self
            .turned
            .is_some_and(|at| now.saturating_duration_since(at) < TURNS);
        let drags = self.held.as_ref().is_some_and(Held::drags) || self.maps.is_some();
        drags || turned || self.flying.is_some()
    }

    /// The cards that stand out as chosen.
    fn is_chosen(&self, id: &str) -> bool {
        self.chosen.contains(id)
    }

    fn most_zoom(cx: &App) -> f64 {
        view::max_zoom(f64::from(cx.look().text_scale))
    }

    /// Sends the view to `to` over `lasts`, or at once.
    fn fly(&mut self, to: View, lasts: Duration, cx: &mut Context<Self>) {
        let (width, height) = self.size.unwrap_or_default();
        self.fly_by(Flight::new(self.view, to, width, height), lasts, cx);
    }

    fn fly_by(&mut self, flight: Flight, lasts: Duration, cx: &mut Context<Self>) {
        if lasts.is_zero() || cx.reduce_motion() {
            self.view = flight.to();
            self.flying = None;
        } else {
            self.flying = Some(Flying {
                flight,
                began: cx.background_executor().now(),
                lasts,
            });
        }
        cx.notify();
    }

    /// Where the view is now. Answers whether it is still on its way.
    fn follow_flight(&mut self, now: Instant) -> bool {
        let Some(flying) = &self.flying else {
            return false;
        };
        let passed = now.saturating_duration_since(flying.began);
        let share = passed.as_secs_f64() / flying.lasts.as_secs_f64();
        self.view = flying.flight.at(view::eased(share.min(1.0)));
        if share >= 1.0 {
            self.flying = None;
        }
        self.flying.is_some()
    }

    /// Takes the size it is drawn at, and fits its graph: as it first shows at once, and later as
    /// its page asks or as its size changes, unless the reader moved it.
    fn measure(&mut self, width: f64, height: f64, cx: &mut Context<Self>) {
        // In whole pixels, as a page measures itself.
        let (width, height) = (width.round(), height.round());
        self.size = Some((width, height));
        let steps = (
            (width / RESIZED).round() as i64,
            (height / RESIZED).round() as i64,
        );
        let look = cx.look();
        let tools = 24.0 + 32.0 * f64::from(look.control_scale);
        let fitted = |scene: &Scene| {
            let scale = f64::from(look.text_scale);
            view::fitted(&scene.rects(), width, height, scale, tools)
        };
        match self.fitted {
            None => {
                if let Some(view) = fitted(&self.scene) {
                    self.view = view;
                    self.fitted = Some(steps);
                    self.refit = false;
                }
            }
            Some(before) => {
                self.refit |= before != steps && !self.panned;
                self.fitted = Some(steps);
                if std::mem::take(&mut self.refit)
                    && let Some(view) = fitted(&self.scene)
                {
                    self.fly(view, FLIGHT, cx);
                }
            }
        }
    }

    /// Zooms by `times` about the middle of the canvas.
    fn zoom_by(&mut self, times: f64, cx: &mut Context<Self>) {
        let (width, height) = self.size.unwrap_or_default();
        let middle = Position {
            x: width / 2.0,
            y: height / 2.0,
        };
        self.zoom_to(self.view.zoom * times, middle, cx);
    }

    fn zoom_to(&mut self, zoom: f64, about: Position, cx: &mut Context<Self>) {
        self.flying = None;
        let zoom = zoom.clamp(view::MIN_ZOOM, Self::most_zoom(cx));
        self.view = self.view.zoomed(zoom, about);
        cx.notify();
    }

    /// Shows the whole graph, as close as it goes.
    pub fn fit_all(&mut self, cx: &mut Context<Self>) {
        let Some((width, height)) = self.size else {
            return;
        };
        if let Some(graph) = view::bounds(&self.scene.rects()) {
            self.view = view::whole(&graph, width, height, 0.1, Self::most_zoom(cx));
            self.flying = None;
            cx.notify();
        }
    }

    /// What the card under the pointer says once the pointer rests on it.
    fn hint(&self) -> Option<AnyElement> {
        let (pen, held) = (self.pen?, self.held.is_some());
        let placed = self.scene.card(self.pointed.card.as_ref()?)?;
        let opener = self.pointed.opener;
        let opener = opener.and_then(|index| placed.shape.openers.get(index));
        let card = &placed.card;
        let text = match opener {
            Some(opener) => opener.hint.clone(),
            None if !card.issue.is_empty() => card.issue.clone(),
            None if card.unreached => "Not reached".into(),
            None => card.status_text.clone(),
        };
        if held || text.is_empty() {
            return None;
        }
        let corner = pen.place(placed.at) - pen.origin;
        let rect = placed.rect();
        let zoom = pen.zoom();
        let rests = div()
            .id(SharedString::from(format!(
                "{}/{:?}",
                card.id, self.pointed.opener
            )))
            .absolute()
            .left(corner.x)
            .top(corner.y)
            .w(px(rect.width as f32 * zoom))
            .h(px(rect.height as f32 * zoom))
            .hint(text);
        Some(rests.into_any_element())
    }
}

impl Focusable for Canvas {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Canvas {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        if self.scene.is_of_another_scale(window) && !self.panned {
            // On another display its cards are another part of a pixel high: it is fitted anew.
            self.fitted = None;
        }
        if std::mem::take(&mut self.changed) || self.scene.is_stale(&look, window) {
            let graph = self.shows.graph.clone();
            // An editor's steps lie where the workflow says once it has taken in a move.
            if self.shows.editable && !matches!(self.held, Some(Held::Card { .. })) {
                self.moved.clear();
            }
            self.scene.take(&graph, &self.moved, &look, window);
        }
        let told = self.tells(window);
        let mapped = self.scene.cards.len() > MAPPED;
        let entity = cx.entity();
        let plane = Plane::new(entity.clone(), self.focus.clone());
        let onward = cx.listener(|canvas, _: &Onward, window, cx| canvas.next(false, window, cx));
        let back = cx.listener(|canvas, _: &Back, window, cx| canvas.next(true, window, cx));
        let keys = cx.listener(|canvas, event: &KeyDownEvent, _, cx| {
            if canvas.key(event, cx) {
                cx.stop_propagation();
            }
        });
        div()
            .relative()
            .size_full()
            .child(
                div()
                    .id("graph")
                    .role(Role::Application)
                    .aria_label(self.label.clone())
                    .when_some(told, |graph, told| {
                        graph.a11y_synthetic_children(move |builder| told.tell(builder))
                    })
                    .size_full()
                    .track_focus(&self.focus)
                    .key_context(KEYS)
                    .on_action(onward)
                    .on_action(back)
                    .on_key_down(keys)
                    .child(measured(self.label.clone(), plane)),
            )
            .children(self.hint())
            .child(controls::controls(&entity, self.view.zoom, cx))
            .children(mapped.then(|| map::map(&entity, cx)))
            .child(
                div()
                    .id("told")
                    .role(Role::Status)
                    .aria_label(self.said.clone())
                    .absolute()
                    .size_0(),
            )
    }
}
