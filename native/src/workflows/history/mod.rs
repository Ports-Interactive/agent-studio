//! WorkflowRunPanel.svelte: a run beside its graph (docs/WORKFLOWS.md): what it waits for the user to
//! answer, what it set out to do and what came of it, and its history, each step as it ran, in order.
//! A followed history stays at its end as entries arrive, as a followed chat does.
mod entries;
mod long;
mod notes;
mod overview;
mod reads;
mod texts;
mod waiting;

use super::{
    cards::ORCHESTRATOR,
    page::{panel, side::Side},
    timeline::{Entry, dynamic_timeline, static_timeline},
};
use crate::{
    chat::{
        Piece,
        column::{Handle, Lies, Messages, column},
    },
    look::{HasLook, Tokens},
    model::HasModel,
    ui::{Button, TextStyles, bar_room, icon, layered, measured, room_before, spoken},
};
use agent_studio_core::workflows::model::{CommandKind, DriverChoice, Event, Mode, Run};
use entries::Row;
use gpui_kit::{
    AnyElement, App, Context, Div, ElementId, Entity, EventEmitter, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Pixels, Point, Render, Role, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window, base::ScrollbarHandle, div, px,
};
use notes::Editing;
use reads::Reads;
use std::{
    collections::HashSet,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
    sync::Arc,
};
use texts::{Reader, Texts};
use waiting::Deciding;

/// What the user does in a run's history, for the page it is on.
#[derive(Clone, Debug)]
pub enum Told {
    /// Shows an entry's card on the graph.
    Select(Option<SharedString>),
    /// The history of one card is that of the whole run again.
    ShowAll,
    Close,
    Command {
        kind: CommandKind,
        activation: Option<String>,
        driver: Option<DriverChoice>,
    },
}

impl EventEmitter<Told> for History {}

/// The run as its history was last worked out.
struct Read {
    revision: u64,
    count: usize,
    entries: Rc<Vec<Entry>>,
}

pub struct History {
    id: SharedString,
    /// The card whose entries it shows alone.
    filter: Option<SharedString>,
    read: Option<Read>,
    /// The entries that show, by their places among all, once its column was told them.
    shown: Option<Rc<Vec<usize>>>,
    /// The entries opened, and the texts shown whole.
    opened: HashSet<SharedString>,
    whole: HashSet<SharedString>,
    /// The notes show, and the one being written does.
    notes: bool,
    editing: Option<Editing>,
    /// The computers it may run on show.
    drives: bool,
    deciding: Deciding,
    /// What its chats said that nothing else holds.
    texts: Texts,
    column: Handle,
    /// Counts what was opened, closed and written here.
    changes: u64,
    into: Point<Pixels>,
    _hears: [Subscription; 3],
}

impl Side for History {
    fn begins(&mut self) -> &mut Point<Pixels> {
        &mut self.into
    }
}

/// The parts of the column before its entries.
const OVERVIEW: &str = "overview";
const HEAD: &str = "head";
const EMPTY: &str = "empty";
/// How many entries of a run are laid out with the first frame, as a page lays out all of them. Those
/// of a longer one are as they come into view.
const SHORT: usize = 60;

impl History {
    pub fn new(id: &SharedString, cx: &mut Context<Self>) -> Self {
        let model = cx.model();
        let (flows, workspace) = (model.flows.clone(), model.workspace.clone());
        let clock = model.clock.clone();
        // It is drawn as it was while the graph beside it moves, but for what these tell.
        let hears = [
            cx.observe(&flows, |_, _, cx| cx.notify()),
            cx.observe(&workspace, |_, _, cx| cx.notify()),
            cx.observe(&clock, |_, _, cx| cx.notify()),
        ];
        Self {
            id: id.clone(),
            filter: None,
            read: None,
            shown: None,
            opened: HashSet::new(),
            whole: HashSet::new(),
            notes: false,
            editing: None,
            drives: false,
            deciding: Deciding::default(),
            texts: Texts::default(),
            column: Handle::default(),
            changes: 0,
            into: Point::default(),
            _hears: hears,
        }
    }

    /// Shows the entries of one card alone, or of all.
    pub fn show_only(&mut self, card: Option<SharedString>, cx: &mut Context<Self>) {
        self.filter = card;
        self.shown = None;
        self.change(cx);
    }

    fn change(&mut self, cx: &mut Context<Self>) {
        self.changes += 1;
        cx.notify();
    }

    fn flip(of: &mut HashSet<SharedString>, id: &SharedString) {
        if !of.remove(id) {
            of.insert(id.clone());
        }
    }

    /// Opens or closes an entry, whose card stands out on the graph.
    fn open(&mut self, id: &SharedString, card: Option<SharedString>, cx: &mut Context<Self>) {
        Self::flip(&mut self.opened, id);
        cx.emit(Told::Select(card));
        self.change(cx);
    }

    /// Shows a long text whole, or its beginning again.
    fn show_whole(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        Self::flip(&mut self.whole, id);
        self.change(cx);
    }

    /// Takes the run as it is held now, and the entries it comes to.
    fn read(&mut self, cx: &App) -> Option<Arc<Run>> {
        let flows = cx.model().flows.read(cx);
        let doc = flows.doc(&self.id)?;
        let run = doc.body.run()?;
        let events: &[Event] = &doc.events;
        let known = self
            .read
            .as_ref()
            .is_some_and(|read| (read.revision, read.count) == (doc.revision, events.len()));
        if !known {
            let entries = match run.mode {
                Mode::Dynamic => dynamic_timeline(run, events),
                Mode::Static => static_timeline(run, events),
            };
            self.read = Some(Read {
                revision: doc.revision,
                count: events.len(),
                entries: Rc::new(entries),
            });
            self.shown = None;
        }
        Some(run.clone())
    }

    /// The entries of `read` that show. The column is told them as they change, not with each frame:
    /// it looks through all it has.
    fn shown(&mut self) -> Option<Rc<Vec<usize>>> {
        if let Some(shown) = &self.shown {
            return Some(shown.clone());
        }
        let entries = &self.read.as_ref()?.entries;
        let shows = |entry: &Entry| self.filter.is_none() || entry.card == self.filter;
        let shown = entries.iter().enumerate();
        let shown = shown.filter(|(_, entry)| shows(entry)).map(|(at, _)| at);
        let shown: Rc<Vec<usize>> = Rc::new(shown.collect());
        let named = shown.iter().map(|at| entries[*at].id.clone());
        let named = [OVERVIEW.into(), HEAD.into()].into_iter().chain(named);
        let named = named.chain(shown.is_empty().then(|| EMPTY.into()));
        self.column.with(|column| {
            column.lay_out_whole(shown.len() <= SHORT);
            column.set_messages(named.map(|id| (id, entries::HEIGHT)));
        });
        self.shown = Some(shown.clone());
        Some(shown)
    }

    /// What the card whose entries show alone is called.
    fn filter_name(&self, run: &Run) -> Option<String> {
        let card: &str = self.filter.as_ref()?;
        if let Some(node) = run.graph.nodes.iter().find(|node| node.id == card) {
            let name = if node.title.is_empty() {
                &node.key
            } else {
                &node.title
            };
            return Some(name.clone());
        }
        let or = |name: Option<&String>, otherwise: &str| {
            let name = name.filter(|name| !name.is_empty());
            name.cloned().unwrap_or_else(|| otherwise.into())
        };
        Some(match card.split_once(':') {
            None if card == ORCHESTRATOR => "Orchestrator".into(),
            Some(("task", id)) => {
                let task = run.tasks.iter().find(|task| task.id == id);
                or(task.map(|task| &task.title), "Task")
            }
            Some(("agent", id)) => {
                let agent = run.agents.iter().find(|agent| agent.conversation_id == id);
                or(agent.map(|agent| &agent.title), "Agent")
            }
            Some(("workflow", id)) => {
                let child = run.children.iter().find(|child| child.run_id == id);
                or(child.map(|child| &child.title), "Workflow")
            }
            Some(("question", _)) => "Question".into(),
            _ => String::new(),
        })
    }
}

/// Whether the window holds the chat `id`.
fn holds(id: &str, cx: &App) -> bool {
    cx.model().workspace.read(cx).row(id).is_some()
}

/// What someone wrote, set as a chat's text is (`.prose`).
fn prose(look: &Tokens) -> Div {
    div()
        .font(look.chat.font(FontWeight(400.)))
        .lined(look.chat_size, look.leading_prose, look)
        .text_color(look.text_secondary)
}

/// Why something written or answered here was not taken (`.error`).
fn refused(id: impl Into<ElementId>, error: SharedString, cx: &App) -> AnyElement {
    let look = cx.look();
    div()
        .id(id)
        .role(Role::Alert)
        .aria_label(error.clone())
        .sized(look.text_xs, &look)
        .text_color(look.danger)
        .child(error)
        .into_any_element()
}

/// The history as its column asks for it: what the run set out to do, the name of the history, and
/// each entry.
struct Shown {
    history: Entity<History>,
    run: Arc<Run>,
    entries: Rc<Vec<Entry>>,
    shown: Rc<Vec<usize>>,
    revision: u64,
    /// How many texts came for entries that are closed.
    came: u64,
    /// How far into a pixel of the display the column begins, whose pieces are each laid out by
    /// themselves, from a whole one.
    into: Pixels,
}

impl Shown {
    fn entry(&self, at: usize) -> Option<(usize, &Entry)> {
        let at = *self.shown.get(at.checked_sub(2)?)?;
        Some((at + 1, self.entries.get(at)?))
    }

    /// A number that changes with the run alone, and with what is read of it. A piece that grows while it stays the same was
    /// opened by its reader, who goes on reading where they are, wherever the column was.
    fn version(&self) -> u64 {
        let mut made = DefaultHasher::new();
        (self.revision, self.entries.len(), self.came).hash(&mut made);
        made.finish()
    }
}

impl Messages for Shown {
    fn generation(&self, at: usize, _: &SharedString, cx: &mut App) -> u64 {
        let mut made = DefaultHasher::new();
        let history = self.history.read(cx);
        (self.version(), history.changes).hash(&mut made);
        self.into.as_f32().to_bits().hash(&mut made);
        if let Some((_, entry)) = self.entry(at) {
            let opened = history.opened.contains(&entry.id);
            let reader = Reader::new(&history.texts, cx);
            reads::changes(&self.run, entry, opened, &reader).hash(&mut made);
        }
        made.finish()
    }

    fn arrived(&self, at: usize, _: &SharedString, cx: &mut App) -> u64 {
        let arrived = &self.history.read(cx).texts.arrived;
        let entry = self.entry(at);
        let count = entry.and_then(|(_, entry)| arrived.get(&entry.id));
        count.copied().unwrap_or_default()
    }

    fn pieces(&self, at: usize, id: &SharedString, _: &mut Window, cx: &mut App) -> Vec<Piece> {
        let version = self.version();
        let (history, run) = (self.history.clone(), self.run.clone());
        let last = at + 1 == self.shown.len() + 2;
        let into = self.into;
        let placed = move |piece: AnyElement| div().pl(into).child(piece).into_any_element();
        let piece = match (at, self.entry(at)) {
            (0, _) => {
                let reads = overview::Reads::new(&run);
                Piece::new(OVERVIEW, version, move |window, cx| {
                    placed(overview::draw(&history, &run, &reads, window, cx))
                })
            }
            (1, _) => Piece::new(HEAD, version, move |_, cx| placed(head(&history, &run, cx))),
            (_, Some((number, entry))) => {
                let own = history.read(cx);
                let opened = own.opened.contains(&entry.id);
                let reader = Reader::new(&own.texts, cx);
                let reads = Reads::new(&run, entry, opened, &reader);
                let wants = reader.wants();
                history.update(cx, |history, cx| {
                    history.look_up(wants, opened.then_some(&entry.id), cx);
                });
                let entry = entry.clone();
                Piece::new(id.clone(), version, move |window, cx| {
                    let row = Row {
                        history: &history,
                        run: &run,
                        entry: &entry,
                        reads: &reads,
                        number,
                    };
                    // Entries stand 2px apart, and the last 10 from the end.
                    let row = div()
                        .px(px(8.))
                        .pb(px(if last { 10. } else { 2. }))
                        .child(row.draw(window, cx));
                    placed(row.into_any_element())
                })
            }
            _ => Piece::new(EMPTY, version, move |_, cx| placed(entries::nothing(cx))),
        };
        vec![piece]
    }
}

/// The name of the card whose entries show alone, and the way back to all of them.
fn head(history: &Entity<History>, run: &Run, cx: &App) -> AnyElement {
    let look = cx.look();
    let name = history.read(cx).filter_name(run);
    let history = history.clone();
    let chip = name.map(|name| {
        let all = Button::icon("show-all", icon("x", 12.), "Show the whole history")
            .hint("Show all")
            .side(look.control_px(20.))
            .colored(look.accent_text)
            .on_click(move |_, _, cx| history.update(cx, |_, cx| cx.emit(Told::ShowAll)));
        spoken("of-card", name.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .pl(px(8.))
            .pr(px(2.))
            .rounded_full()
            .bg(look.accent_soft)
            .text_color(look.accent_text)
            .text_size(look.text_xs)
            .line_height(look.line(look.text_xs))
            .child(name)
            .child(all)
    });
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(14.))
        .pt(px(10.))
        .pb(px(6.))
        .children(chip)
        .into_any_element()
}

impl Render for History {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let Some(run) = self.read(cx) else {
            return div().into_any_element();
        };
        let this = cx.entity();
        let closes = this.clone();
        let close = Button::icon("close-history", icon("x", 16.), "Close the history")
            .hint("Close")
            .on_click(move |_, _, cx| closes.update(cx, |_, cx| cx.emit(Told::Close)));
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .py(px(8.))
            .pl(px(14.))
            .pr(px(8.))
            .border_b_1()
            .border_color(look.border)
            .child(panel::heading("History", &look))
            .child(close);
        let waiting = waiting::waiting(&this, self, &run, window, cx);
        let shown = self.shown();
        let (Some(shown), Some(read)) = (shown, &self.read) else {
            return div().into_any_element();
        };
        let messages = Rc::new(Shown {
            history: this,
            run: run.clone(),
            entries: read.entries.clone(),
            shown,
            revision: read.revision,
            came: self.texts.came,
            into: self.into.x,
        });
        let lies = Lies {
            widest: px(f32::MAX),
            aside: px(0.),
            above: px(0.),
            below: px(0.),
        };
        let handle = &self.column;
        // No reply runs in it whose work folds away as it goes: once it is shorter, it shows its end.
        let live = false;
        // The scrollbar takes room of its own only while there is one.
        let fits = handle.content_size().height <= handle.viewport_bounds().size.height;
        let id = SharedString::from(format!("history/{}", self.id));
        let entries = div()
            .flex_1()
            .min_h(px(0.))
            .ml(-self.into.x)
            .mr(if fits { -bar_room(window) } else { px(0.) })
            .child(column(id, handle, messages, lies, live));
        let whole = panel::boxed(&look)
            .text_size(look.text_sm)
            .line_height(look.line(look.text_sm))
            .text_color(look.text)
            .child(header)
            .children(waiting)
            .child(layered(entries));
        let panel = measured("history", panel::panel("Run").child(whole));
        room_before(self.into).child(panel).into_any_element()
    }
}
