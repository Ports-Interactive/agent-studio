//! The wire a message travels along from one chat's row to another's (parts.css, `.wire`), left of the
//! rows. A view of its own draws it over the list, so that a frame of it draws nothing else again.
use super::{
    lines::Line,
    list::Shown,
    mail::Travels,
    rows::Is,
    state::{Lists, lists},
};
use crate::{
    kit::{El, el},
    look::HasLook,
    model::HasModel,
    reservations::{self, Message},
};
use gpui_kit::{
    App, Bounds, Context, Entity, IntoElement, Pixels, Point, Render, SharedString, Window, px,
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};

/// How long a wire is there, as its animation in the sheet takes, and when the message is in, whose
/// envelope then shows.
const LASTS: Duration = Duration::from_millis(3700);
const ARRIVES: Duration = Duration::from_millis(2300);
/// How high a row counts at most, in whose middle a wire begins or ends.
const ROW: f32 = 34.;

/// Where the list lay when it was last drawn.
#[derive(Clone)]
pub struct Laid {
    pub shown: Rc<Shown>,
    pub origin: Point<Pixels>,
    pub view: Bounds<Pixels>,
}

/// What the list tells what is drawn over it and around it.
#[derive(Default)]
pub struct Stage {
    pub laid: Option<Laid>,
    /// Where the prints of the rail lie, by their chats, and the box they show in.
    pub pegs: HashMap<SharedString, Bounds<Pixels>>,
    pub rail: Option<Bounds<Pixels>>,
    /// Where the sidebar itself does.
    pub side: Bounds<Pixels>,
    pub travels: Travels,
    /// How each chat stood as its row was drawn last, and when it came to that before its reader's eyes.
    pub stood: HashMap<SharedString, (Is, Option<Instant>)>,
    /// The chats whose rows showed in the frame before, if the list did.
    pub in_sight: HashSet<SharedString>,
    /// Where the list lay as it was drawn last, and the line that had the pointer once it lay there twice.
    pub went_to: Option<Point<Pixels>>,
    pub pointed: Option<SharedString>,
}

pub type Shared = Rc<RefCell<Stage>>;

/// How far down a row so high its middle is, or that of its first line.
pub fn half_of(height: f32) -> f32 {
    height.min(ROW) / 2.
}

impl Stage {
    /// The box the rows show in, and where the first of them begins.
    fn rows(&self) -> Option<(Bounds<Pixels>, Point<Pixels>)> {
        match (&self.rail, &self.laid) {
            (Some(rail), _) => Some((*rail, rail.origin)),
            (None, Some(laid)) => Some((laid.view, laid.origin)),
            _ => None,
        }
    }

    /// How far down the window the line known by `key` begins and ends, where any of it shows.
    pub fn in_sight_at(&self, key: &str) -> Option<[Pixels; 2]> {
        let laid = self.laid.as_ref()?;
        let within = |at: Pixels| (at - laid.origin.y).as_f32();
        let (top, bottom) = (within(laid.view.top()), within(laid.view.bottom()));
        let lines = &laid.shown.lines;
        let first = lines.partition_point(|placed| placed.bottom() <= top);
        let mut shown = (first..lines.len()).take_while(|at| lines[*at].top < bottom);
        let at = shown.find(|at| laid.shown.is_known_by(*at, key))?;
        Some([lines[at].top, lines[at].bottom()].map(|at| laid.origin.y + px(at)))
    }

    /// How far down the window the row of the chat is, or the heading it is folded away under.
    pub fn row_of(&self, id: &str) -> Option<Pixels> {
        let middle = |top: Pixels, height: f32| top + px(half_of(height));
        if self.rail.is_some() {
            let peg = self.pegs.get(id)?;
            return Some(middle(peg.top(), peg.size.height.as_f32()));
        }
        let laid = self.laid.as_ref()?;
        let board = laid.shown.board.borrow();
        let group = board.group_of(laid.shown.scope);
        let own = |line: &Line| match line {
            Line::Chat { id: own, .. } | Line::Started(own) | Line::Worker(own) => own == id,
            _ => false,
        };
        let holds = |line: &Line| match line {
            Line::Folder(at, place) => {
                let mut chats = group.sections[*at].folders[*place].chats.iter();
                chats.any(|own| own == id)
            }
            Line::Whole(at) => board.past[*at].chats.iter().any(|own| own == id),
            Line::Snoozed => group.is_snoozed(id),
            Line::Pins => group.pinned.iter().any(|own| own.id == id),
            _ => false,
        };
        let lines = &laid.shown.lines;
        let row = lines.iter().find(|placed| own(&placed.line));
        let row = row.or_else(|| lines.iter().find(|placed| holds(&placed.line)))?;
        Some(middle(laid.origin.y + px(row.top), row.height))
    }
}

/// A message on its way.
struct Flight {
    message: Message,
    began: Instant,
    landed: bool,
}

pub struct Flights {
    stage: Shared,
    lists: Entity<Lists>,
    flights: Vec<Flight>,
}

impl Flights {
    pub fn new(stage: &Shared, cx: &mut Context<Self>) -> Self {
        Self {
            stage: stage.clone(),
            lists: lists(cx),
            flights: Vec::new(),
        }
    }

    /// Sends off the messages this window has not shown yet.
    fn launch(&mut self, cx: &mut Context<Self>) {
        let messages = reservations::messages(cx);
        let now = cx.now();
        let fresh = self.stage.borrow_mut().travels.take(&messages, now);
        if fresh.is_empty() {
            return;
        }
        let (moves, began) = (moves(cx), cx.background_executor().now());
        for message in fresh {
            match moves && self.ends(&message).is_some() {
                true => self.flights.push(Flight {
                    message,
                    began,
                    landed: false,
                }),
                false => self.land(message.id, cx),
            }
        }
    }

    /// Its envelope shows from now on.
    fn land(&self, message: u64, cx: &mut Context<Self>) {
        self.stage.borrow_mut().travels.land(message);
        let lists = self.lists.clone();
        cx.defer(move |cx| lists.update(cx, |_, cx| cx.notify()));
    }

    /// Where a message sets off and where it goes: nowhere one could see where either has no row, or both
    /// are under one heading.
    fn ends(&self, message: &Message) -> Option<[Pixels; 2]> {
        const TOGETHER: Pixels = px(4.);
        let stage = self.stage.borrow();
        let ends = [stage.row_of(&message.from)?, stage.row_of(&message.to)?];
        ((ends[0] - ends[1]).abs() >= TOGETHER).then_some(ends)
    }

    fn wire(&self, message: &Message, top: Pixels) -> Option<El> {
        let [from, to] = self.ends(message)?;
        let height = (from - to).abs().as_f32();
        let place = format!("top:{}px;height:{height}px;", (from.min(to) - top).as_f32());
        Some(
            el("i.wire")
                .key(SharedString::from(format!("wire/{}", message.id)))
                .class_if(to < from, "up")
                .style(place)
                .own("--h", format!("{height}px"))
                .own("--t", "0")
                .child(el("b").key(SharedString::from(format!("wire/{}/spark", message.id)))),
        )
    }
}

/// Whether messages are seen on their way.
fn moves(cx: &App) -> bool {
    cx.own().row.wire && !cx.reduce_motion()
}

impl Render for Flights {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.launch(cx);
        let now = cx.background_executor().now();
        let passed = |flight: &Flight| now.saturating_duration_since(flight.began);
        let mut landed = Vec::new();
        for flight in &mut self.flights {
            if !flight.landed && passed(flight) >= ARRIVES {
                flight.landed = true;
                landed.push(flight.message.id);
            }
        }
        for message in landed {
            self.land(message, cx);
        }
        self.flights.retain(|flight| passed(flight) < LASTS);
        let whole = el("div")
            .key("wires")
            .style("position:absolute;inset:0;pointer-events:none");
        if self.flights.is_empty() || !moves(cx) {
            return whole;
        }
        window.request_animation_frame();
        let Some((view, rows)) = self.stage.borrow().rows() else {
            return whole;
        };
        let side = self.stage.borrow().side.origin;
        let wires = self
            .flights
            .iter()
            .filter_map(|flight| self.wire(&flight.message, view.top()));
        let wires: Vec<El> = wires.collect();
        let at = view.origin - side;
        // What the list shows of them, as if they were scrolled with its rows.
        let room = el("div").style(format!(
            "position:absolute;overflow:hidden;left:{}px;top:{}px;width:{}px;height:{}px",
            at.x.as_f32(),
            at.y.as_f32(),
            view.size.width.as_f32(),
            view.size.height.as_f32(),
        ));
        let left = (rows.x - view.left()).as_f32();
        let own = el("div.wires")
            .style(format!("left:{left}px"))
            .children(wires);
        whole.child(room.child(own))
    }
}
