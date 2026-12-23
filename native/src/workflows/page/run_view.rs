//! A run of a workflow, static or dynamic, as it goes on or went (`WorkflowView.svelte`): its graph,
//! whose cards say what their chats do now, and its history beside it while that is open.
use super::{
    Lies,
    dialogs::{Deletes, Doomed},
    header::{Room, chat_tool, count, header, line, mark, page, title, tool},
    menu::{Item, MenuAt, Opened, menu},
    runs::run_picker,
    side::{beside, side_width, stays},
    trouble::trouble,
};
use crate::{
    format::Millis,
    look::{HasLook, Tokens},
    model::{Clock, HasModel},
    ui::{Button, Kind, PanelWidth, icon, measured, within},
    workflows::{
        canvas::{Canvas, On, Shows, Told},
        cards::{CardKind, Cards, Opens, mission_cards, static_run_cards},
        flows::Following,
        going,
        history::History,
        live::{Live, computer_name},
        words::{run_time, status_name},
    },
};
use agent_studio_core::workflows::model::{CommandKind, Mode, Run, RunStatus};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, Hsla, IntoElement, ParentElement, Pixels,
    Point, Render, SharedString, Size, Styled, Subscription, Window, div, px,
};
use std::{rc::Rc, sync::Arc};

/// The run's graph as it was last worked out, from which copy of the run and in which second.
struct Drawn {
    revision: u64,
    now: Millis,
    graph: Rc<Cards>,
}

struct OpenMenu {
    on: On,
    screen: Point<Pixels>,
    opened: Entity<Opened>,
}

pub struct RunView {
    id: SharedString,
    /// The workflow in whose place it shows, which its Back button leads to.
    workflow: Option<SharedString>,
    lies: Lies,
    _following: Following,
    canvas: Option<Entity<Canvas>>,
    drawn: Option<Drawn>,
    side: Entity<PanelWidth>,
    history: Entity<History>,
    /// Whether its history shows: from its button, a card chosen on the graph, or something new it
    /// waits on the user for.
    open: bool,
    /// How many things waited for the user as it was last looked at.
    waited: u64,
    selected: Option<SharedString>,
    fit: u64,
    menu: Option<OpenMenu>,
    asks: Option<Entity<Deletes>>,
    busy: bool,
    error: Option<SharedString>,
    hears: Vec<Subscription>,
}

/// The chat and the run a card of a run's graph leads to: the run it stands for, and the latest of its
/// rows' where the card has none of its own.
fn leads(graph: &Cards, id: &str) -> (Option<SharedString>, Option<SharedString>) {
    let Some(card) = graph.cards.iter().find(|card| card.id == id) else {
        return (None, None);
    };
    let of_rows = |wanted: fn(&Opens) -> Option<&SharedString>| {
        let mut rows = card.rows.iter().rev();
        rows.find_map(|row| wanted(row.opens.as_ref()?)).cloned()
    };
    let chat = card.chat.clone().or_else(|| {
        of_rows(|opens| match opens {
            Opens::Chat(chat) => Some(chat),
            Opens::Run(_) => None,
        })
    });
    let stands_for = card.stands_for.clone();
    let own = stands_for.filter(|_| card.kind == CardKind::Workflow);
    let run = own.or_else(|| {
        of_rows(|opens| match opens {
            Opens::Run(run) => Some(run),
            Opens::Chat(_) => None,
        })
    });
    (chat, run)
}

fn status_color(status: RunStatus, look: &Tokens) -> Hsla {
    match status {
        RunStatus::Running => look.accent_text,
        RunStatus::Paused => look.warning,
        RunStatus::Completed => look.success,
        RunStatus::Failed => look.danger,
        RunStatus::Stopped => look.text_muted,
    }
}

impl RunView {
    pub fn new(id: &SharedString, workflow: Option<SharedString>, cx: &mut Context<Self>) -> Self {
        let flows = cx.model().flows.clone();
        let following = flows.update(cx, |flows, cx| flows.follow(id, cx));
        let history = cx.new(|cx| History::new(id, cx));
        let hears = vec![
            cx.observe(&flows, |view: &mut Self, _, cx| {
                view.look_for_waiting(cx);
                cx.notify();
            }),
            cx.subscribe(
                &history,
                |view, _, told: &crate::workflows::history::Told, cx| {
                    view.hear_history(told, cx);
                },
            ),
        ];
        let mut view = Self {
            id: id.clone(),
            workflow,
            lies: Lies::default(),
            _following: following,
            canvas: None,
            drawn: None,
            side: side_width(cx),
            history,
            open: false,
            waited: 0,
            selected: None,
            fit: 0,
            menu: None,
            asks: None,
            busy: false,
            error: None,
            hears,
        };
        view.look_for_waiting(cx);
        view
    }

    pub fn lie(&mut self, lies: Lies, cx: &mut Context<Self>) {
        if self.lies != lies {
            self.lies = lies;
            cx.notify();
        }
    }

    fn waiting(&self, cx: &App) -> u64 {
        let summary = cx.model().flows.read(cx).summary(&self.id);
        summary.map_or(0, |summary| summary.questions)
    }

    /// Opens its history once something more waits for the user there.
    fn look_for_waiting(&mut self, cx: &App) {
        let waiting = self.waiting(cx);
        self.open |= waiting > self.waited;
        self.waited = waiting;
    }

    fn run(&self, cx: &App) -> Option<Arc<Run>> {
        let doc = cx.model().flows.read(cx).doc(&self.id)?;
        doc.body.run().cloned()
    }

    // ---- What the user does --------------------------------------------------------------------

    /// Shows a card on the graph and its entries alone in the history, or neither any more.
    fn choose(&mut self, card: Option<SharedString>, cx: &mut Context<Self>) {
        self.open |= card.is_some();
        self.selected = card.clone();
        self.history
            .update(cx, |history, cx| history.show_only(card, cx));
        cx.notify();
    }

    fn hear_history(&mut self, told: &crate::workflows::history::Told, cx: &mut Context<Self>) {
        use crate::workflows::history::Told;
        match told {
            Told::Select(card) => self.selected.clone_from(card),
            Told::ShowAll => self.choose(None, cx),
            Told::Close => self.open = false,
            Told::Command {
                kind,
                activation,
                driver,
            } => {
                self.command(*kind, activation.clone(), driver.clone(), cx);
            }
        }
        cx.notify();
    }

    fn command(
        &mut self,
        kind: CommandKind,
        activation: Option<String>,
        driver: Option<agent_studio_core::workflows::model::DriverChoice>,
        cx: &mut Context<Self>,
    ) {
        self.busy = true;
        self.error = None;
        cx.notify();
        let flows = cx.model().flows.clone();
        let asked = flows.update(cx, |flows, cx| {
            flows.command(&self.id, kind, activation, driver, cx)
        });
        cx.spawn(async move |view, cx| {
            let asked = asked.await;
            let _ = view.update(cx, |view, cx| {
                view.busy = false;
                view.error = asked.err().map(Into::into);
                cx.notify();
            });
        })
        .detach();
    }

    fn ask(&mut self, doomed: Doomed, name: &SharedString, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let close = move |cx: &mut App| {
            let _ = this.update(cx, |view: &mut Self, cx| {
                view.asks = None;
                cx.notify();
            });
        };
        let (id, name, workflow) = (self.id.clone(), name.clone(), self.workflow.clone());
        self.asks = Some(cx.new(|_| Deletes::new(id, name, doomed, workflow, close)));
        cx.notify();
    }

    fn hear(&mut self, told: &Told, window: &mut Window, cx: &mut Context<Self>) {
        match told {
            Told::Select(card) => self.choose(card.clone(), cx),
            Told::Open(Opens::Chat(chat)) => going::open_chat(chat, cx),
            Told::Open(Opens::Run(run)) => going::open(run, cx),
            Told::Menu { on, screen, .. } => {
                let on = match on {
                    On::Card(id) => On::Card(id.clone()),
                    On::Ground | On::Link(_) => On::Ground,
                };
                let items = self.items(&on, cx);
                self.menu = Some(OpenMenu {
                    on,
                    screen: *screen,
                    opened: cx.new(|cx| Opened::new(&items, window, cx)),
                });
                cx.notify();
            }
            // A run's graph is not edited.
            Told::Connect { .. } | Told::Dropped { .. } | Told::Moved(_) | Told::Remove { .. } => {}
        }
    }

    fn items(&self, on: &On, cx: &mut Context<Self>) -> Vec<Item> {
        let this = cx.weak_entity();
        let On::Card(id) = on else {
            return vec![Item::new("Fit to view", "maximize-2", move |_, cx| {
                let _ = this.update(cx, |view, cx| {
                    view.fit += 1;
                    cx.notify();
                });
            })];
        };
        let graph = self.drawn.as_ref().map(|drawn| drawn.graph.clone());
        let (chat, run) = graph.map(|graph| leads(&graph, id)).unwrap_or_default();
        let mut items = Vec::new();
        if let Some(chat) = chat {
            items.push(Item::new("Open chat", "message-square", move |_, cx| {
                going::open_chat(&chat, cx);
            }));
        }
        let card = id.clone();
        items.push(Item::new(
            "Show its history",
            "rotate-ccw-clock",
            move |_, cx| {
                let _ = this.update(cx, |view, cx| view.choose(Some(card.clone()), cx));
            },
        ));
        if let Some(run) = run {
            items.push(Item::new(
                "Open run",
                "square-arrow-out-up-right",
                move |_, cx| {
                    going::open(&run, cx);
                },
            ));
        }
        items
    }

    // ---- How it looks --------------------------------------------------------------------------

    /// Its graph, worked out anew each second for what its chats do, and as the run changes.
    fn graph(&mut self, run: &Run, now: Millis, cx: &App) -> Rc<Cards> {
        let revision = cx
            .model()
            .flows
            .read(cx)
            .doc(&self.id)
            .map_or(0, |doc| doc.revision);
        if let Some(drawn) = &self.drawn
            && (drawn.revision, drawn.now) == (revision, now)
        {
            return drawn.graph.clone();
        }
        let live = Live(cx);
        let graph = match run.mode {
            Mode::Dynamic => mission_cards(run, &live, &live),
            Mode::Static => static_run_cards(run, &live, &live),
        };
        let known = self.drawn.as_ref().map(|drawn| drawn.graph.clone());
        let graph = known
            .filter(|known| **known == graph)
            .unwrap_or_else(|| Rc::new(graph));
        self.drawn = Some(Drawn {
            revision,
            now,
            graph: graph.clone(),
        });
        graph
    }

    fn canvas(
        &mut self,
        run: &Run,
        now: Millis,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Canvas> {
        let shows = Shows {
            graph: self.graph(run, now, cx),
            editable: false,
            selected: self.selected.clone(),
            fit: self.fit,
        };
        if let Some(canvas) = &self.canvas {
            canvas.update(cx, |canvas, _| canvas.show(shows));
            return canvas.clone();
        }
        let label = match run.mode {
            Mode::Dynamic => "Dynamic workflow graph",
            Mode::Static => "Run steps",
        };
        let canvas = Canvas::new(label, shows, window, cx);
        self.hears.push(
            cx.subscribe_in(&canvas, window, |view, _, told: &Told, window, cx| {
                view.hear(told, window, cx)
            }),
        );
        self.canvas = Some(canvas.clone());
        canvas
    }

    /// What the page calls it: its time in the place of its workflow, whose name stands there, else
    /// its own name.
    fn name(&self, run: &Run, now: Millis) -> SharedString {
        match (&self.workflow, run.mode) {
            (Some(_), Mode::Static) => {
                format!("Run · {}", run_time(Some(&run.created_at), now)).into()
            }
            _ => run.title.clone().into(),
        }
    }

    /// The computer that runs it now.
    fn driver(&self, run: &Run, cx: &App) -> Option<String> {
        let flows = cx.model().flows.read(cx);
        let lease = flows.lease(&self.id).filter(|_| run.status.active())?;
        if lease.expires_at <= flows.now(cx) {
            return None;
        }
        let name = computer_name(&lease.holder, cx);
        Some(name.map_or_else(|| "A computer".into(), String::from))
    }

    fn header(
        &self,
        run: &Run,
        now: Millis,
        room: &Room,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let name = self.name(run, now);
        let sign = match &self.workflow {
            Some(workflow) => {
                let workflow = workflow.clone();
                let back = Button::icon("back", icon("arrow-left", 16.), "Back to the workflow")
                    .hint("Workflow")
                    .on_click(move |_, _, cx| going::show_run(&workflow, None, cx));
                div().flex_none().ml(px(-6.)).child(back).into_any_element()
            }
            None if run.mode == Mode::Dynamic => mark("target", &look),
            None => mark("workflow", &look),
        };
        let driver = self.driver(run, cx);
        let driver = driver.map(|name| format!("on {name}")).unwrap_or_default();
        let more: String = [run.detail.as_str(), driver.as_str()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .map(|part| format!(" · {part}"))
            .collect();
        let color = status_color(run.status, &look);
        let stands = status_name(run.status);
        let said = line(format!("{stands}{more}"), &look)
            .child(div().flex_none().text_color(color).child(stands))
            .child(
                div()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(more),
            );
        let tools = self.tools(run, &name, room, window, cx);
        header(
            sign,
            title(name, &look),
            Some(said.into_any_element()),
            tools,
            &look,
        )
        .into_any_element()
    }

    fn tools(
        &self,
        run: &Run,
        name: &SharedString,
        room: &Room,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut tools = Vec::new();
        if let Some(workflow) = &self.workflow {
            tools.extend(run_picker(workflow, Some(&self.id), window, cx));
        } else if let Some(made) = &run.definition {
            let id = made.id.clone();
            let opens = Button::icon("open-workflow", icon("workflow", 16.), "Open the workflow")
                .on_click(move |_, _, cx| going::open(&id, cx));
            tools.push(opens.into_any_element());
        }
        let commands = |id, name, glyph, kind: CommandKind, cx: &mut Context<Self>| {
            tool(id, name, glyph, Kind::Secondary, room)
                .disabled(self.busy)
                .on_click(cx.listener(move |view, _, _, cx| view.command(kind, None, None, cx)))
                .into_any_element()
        };
        match run.status {
            RunStatus::Running => {
                tools.push(commands(
                    "pause",
                    "Pause",
                    "circle-pause",
                    CommandKind::Pause,
                    cx,
                ));
            }
            RunStatus::Paused => {
                tools.push(commands(
                    "resume",
                    "Resume",
                    "circle-play",
                    CommandKind::Resume,
                    cx,
                ));
            }
            _ => {}
        }
        let named = name.clone();
        if run.status.active() {
            let stops = tool("stop", "Stop", "circle-stop", Kind::Secondary, room)
                .disabled(self.busy)
                .on_click(cx.listener(move |view, _, _, cx| view.ask(Doomed::Stops, &named, cx)));
            tools.push(stops.into_any_element());
        } else {
            let own = run.agents.iter().filter(|agent| run.owns_chat(agent));
            let chats: Vec<SharedString> = own
                .map(|agent| agent.conversation_id.clone().into())
                .collect();
            let deletes = Button::icon("delete-run", icon("trash", 16.), "Delete this run")
                .hint("Delete run")
                .on_click(cx.listener(move |view, _, _, cx| {
                    let chats = chats.clone();
                    view.ask(Doomed::Run { chats }, &named, cx);
                }));
            tools.push(deletes.into_any_element());
        }
        let waiting = self.waiting(cx);
        let open = self.open;
        let history = tool(
            "history-tool",
            "History",
            "rotate-ccw-clock",
            Kind::Secondary,
            room,
        )
        .pressed(open)
        .accent()
        .on_click(cx.listener(move |view, _, _, cx| {
            view.open = !open;
            cx.notify();
        }));
        let history = match waiting {
            0 => history,
            waiting => history.after(count(waiting, cx)),
        };
        tools.push(history.into_any_element());
        let owner = self.workflow.as_ref().unwrap_or(&self.id);
        tools.extend(chat_tool(owner, self.lies, room));
        tools
    }

    fn menu(&self, open: &OpenMenu, cx: &mut Context<Self>) -> AnyElement {
        let items = self.items(&open.on, cx);
        let label = match open.on {
            On::Card(_) => "Step",
            On::Ground | On::Link(_) => "Graph",
        };
        let this = cx.weak_entity();
        let close = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |view, cx| {
                view.menu = None;
                cx.notify();
            });
        };
        menu(
            "graph-menu",
            label,
            &open.opened,
            items,
            1,
            MenuAt::Place(open.screen),
            close,
        )
        .into_any_element()
    }

    fn lay(
        &mut self,
        size: Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(run) = self.run(cx) else {
            return page("Run", self.lies.open).into_any_element();
        };
        let look = cx.look();
        let room = Room::of(size.width, self.lies.open, &look);
        let clock = cx.model().clock.clone();
        // What its chats do is told each second, not with every word they write.
        let now = Clock::read(&clock, cx);
        let header = self.header(&run, now, &room, window, cx);
        let said = self.error.clone();
        let said = said.or_else(|| cx.model().flows.read(cx).trouble().cloned());
        let canvas = self.canvas(&run, now, window, cx);
        let mut body = div().relative().flex().flex_1().min_h(px(0.)).child(
            div()
                .relative()
                .flex_1()
                .min_w(px(0.))
                .h_full()
                .child(canvas.clone()),
        );
        if self.open {
            let history = stays(&self.history, &canvas, cx).into_any_element();
            body = beside(body, history, &self.side.clone(), &room, false, cx);
        }
        let pressed = self.menu.as_ref().map(|menu| self.menu(menu, cx));
        let page = page(self.name(&run, now), self.lies.open)
            .child(header)
            .children(said.map(|said| trouble(said, cx)))
            .child(body)
            .children(pressed)
            .children(self.asks.clone());
        measured("workflow", page).into_any_element()
    }
}

impl Render for RunView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        within(move |size, window, cx| this.update(cx, |view, cx| view.lay(size, window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::cards::{Card, CardRow, CardStatus};

    #[test]
    fn a_card_leads_to_its_latest_chat_and_run() {
        let row = |id: &'static str, opens: Option<Opens>| CardRow {
            id: id.into(),
            label: id.into(),
            status: CardStatus::Done,
            detail: SharedString::default(),
            opens,
        };
        let card = Card {
            id: "step".into(),
            rows: vec![
                row("first", Some(Opens::Chat("a".into()))),
                row("again", Some(Opens::Chat("b".into()))),
                row("run", Some(Opens::Run("r".into()))),
                row("nothing", None),
            ],
            ..Card::default()
        };
        let own = Card {
            id: "own".into(),
            chat: Some("c".into()),
            ..card.clone()
        };
        let stands = |id: &'static str, kind: CardKind| Card {
            id: id.into(),
            kind,
            stands_for: Some("below".into()),
            ..Card::default()
        };
        let graph = Cards {
            cards: vec![
                card,
                own,
                stands("child", CardKind::Workflow),
                stands("question", CardKind::Question),
            ],
            links: Vec::new(),
        };
        assert_eq!(leads(&graph, "step"), (Some("b".into()), Some("r".into())));
        assert_eq!(leads(&graph, "own").0, Some("c".into()));
        assert_eq!(leads(&graph, "child"), (None, Some("below".into())));
        assert_eq!(leads(&graph, "question"), (None, None));
        assert_eq!(leads(&graph, "gone"), (None, None));
    }
}
