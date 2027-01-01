//! The page of a workflow (flows.js of the design's page): its head, its graph, and the panel beside that
//! (`beside`). A saved workflow is edited here, a run of it shows in its place until one goes back, and
//! one that pursues a goal is its run. A workflow about to be made shows the graph it starts with while
//! its chat is asked for it.
pub mod dialogs;
mod editor;
mod left;
pub mod menus;

pub use editor::{Editor, Failure, Place, start_with_agent};
pub use left::Left;

use super::{
    Tab,
    beside::{self, Side, Stands, word_of},
    changes::{StartRun, user},
    flows::{Body, Following},
    going,
    graph::{
        Canvas, Cards, On, Opens, Shows as Drawn, Told, choice_of, definition_cards, draft_cards,
        mission_cards, run_cards,
    },
    live::{Live, computer_name},
    replies,
    steps::new_definition,
    words::run_time,
};
use crate::{
    chat::ChatPage,
    format,
    frame::{Fit, head_of, leads_out},
    kit::{self, Child, El, el, ib, icon, menu_here},
    model::{HasModel, Place as At},
    ui::typing,
};
use agent_studio_core::workflows::model::{
    AgentChoice, CommandKind, DocKind, Mode, Run, RunStatus,
};
use dialogs::Doomed;
use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Context, Entity, Focusable as _,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, Render, SharedString,
    Subscription, Window,
    base::input::{InputEvent, InputState},
};
use left::{Behind, Kept};
use std::{collections::HashSet, rc::Rc, sync::Arc};

const NAME: &str = "New workflow";
/// What is said over the graph of a workflow that was deleted while somebody had written in it.
const GONE: &str =
    "This workflow was deleted. What you wrote stays here until Agent Studio closes.";

/// What a workflow's page shows.
#[derive(Clone, Debug, PartialEq)]
enum Shows {
    /// A workflow about to be made, by the chat that is asked for it.
    New { dynamic: bool },
    /// A workflow or a run, with its chat beside it where the window is at that.
    Workflow { id: SharedString, chat: bool },
}

impl Shows {
    fn id(&self) -> Option<&SharedString> {
        match self {
            Self::New { .. } => None,
            Self::Workflow { id, .. } => Some(id),
        }
    }

    /// What the page of `place` shows, or none where a chat shows alone.
    fn of(place: &At, cx: &App) -> Option<Self> {
        if let At::Workflow(id) = place {
            return Some(Self::Workflow {
                id: id.clone(),
                chat: false,
            });
        }
        if let Some(id) = going::at_chat(place, cx) {
            return Some(Self::Workflow { id, chat: true });
        }
        if *place != At::NewChat {
            return None;
        }
        let flow = cx.model().next.read(cx).scratch()?.flow.as_ref()?;
        Some(Self::New {
            dynamic: flow.mission,
        })
    }
}

/// The workflow a page holds.
struct Flow {
    id: SharedString,
    _following: Following,
    editor: Option<Entity<Editor>>,
    /// What was left of it, until it is read again.
    left: Option<editor::Kept>,
    /// The run that shows, followed while it does.
    run: Option<(SharedString, Following)>,
    side: Entity<Side>,
    /// Its name as it is written, and as it was given last.
    name: Entity<InputState>,
    named: SharedString,
    _hears: [Subscription; 2],
}

/// The graph of a run as it was last worked out: from which copy of it, in which second, and with how
/// much of what its chats said.
struct Seen {
    of: (SharedString, u64, i64, u64),
    cards: Rc<Cards>,
}

pub struct Page {
    chat: Entity<ChatPage>,
    shows: Shows,
    behind: Behind,
    flow: Option<Flow>,
    canvas: Option<(SharedString, Entity<Canvas>, Subscription)>,
    seen: Option<Seen>,
    /// The graph a workflow about to be made starts with, which is the same one as its reader comes back.
    draft: left::Draft,
    /// The panel of one, which has nothing of its own yet.
    blank: Option<Entity<Side>>,
}

/// See `workflows::reads`.
pub fn reads(
    left: &mut Left,
    chat: &Entity<ChatPage>,
    place: &At,
    window: &mut Window,
    cx: &mut App,
) {
    if let At::Workflow(id) = place {
        let shows = Shows::Workflow {
            id: id.clone(),
            chat: false,
        };
        let page = left.page(chat, &shows, cx);
        page.update(cx, |page, cx| {
            page.hold(id, window, cx);
            page.stage(id, cx);
        });
    }
}

/// See `workflows::around`.
pub fn around(
    left: &mut Left,
    chat: &Entity<ChatPage>,
    place: &At,
    cx: &mut App,
) -> Option<AnyView> {
    let Some(shows) = Shows::of(place, cx) else {
        chat.update(cx, |chat, cx| chat.lies_beside(false, cx));
        return None;
    };
    let page = left.page(chat, &shows, cx);
    page.update(cx, |page, _| page.shows = shows);
    Some(page.into())
}

/// What the page has of what it shows.
enum Stage {
    /// Nothing yet, or nothing any more.
    Nothing(&'static str),
    /// A workflow, and whether that was deleted: what was written of it then is saved nowhere, and stays to be seen.
    Edits(Entity<Editor>, bool),
    /// A run: in the place of its workflow, or on its own.
    Ran {
        id: SharedString,
        run: Arc<Run>,
        back: bool,
    },
}

impl Page {
    fn hold(&mut self, id: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if self.flow.as_ref().is_some_and(|flow| flow.id == *id) {
            return;
        }
        self.leaves(cx);
        let flows = cx.model().flows.clone();
        let following = flows.update(cx, |flows, cx| flows.follow(id, cx));
        let kept = self.behind.take(id, cx);
        let side = Side::new(id, kept.side, cx);
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Name"));
        let heard = cx.subscribe_in(&name, window, |page: &mut Self, name, event, _, cx| {
            if !matches!(event, InputEvent::Change) {
                return;
            }
            let written = name.read(cx).value();
            let Some(flow) = &mut page.flow else { return };
            flow.named = written.clone();
            if let Some(editor) = &flow.editor {
                editor.update(cx, |editor, cx| {
                    editor.write("name", |own| own.name = written.to_string(), cx);
                });
            }
        });
        self.flow = Some(Flow {
            id: id.clone(),
            _following: following,
            editor: None,
            left: kept.editor,
            run: None,
            _hears: [heard, cx.observe(&side, |_, _, cx| cx.notify())],
            side,
            name,
            named: SharedString::default(),
        });
    }

    /// Goes from the window, or on to another workflow. What its reader left of this one is kept, and nothing of it is
    /// followed or drawn any more.
    fn leaves(&mut self, cx: &mut Context<Self>) {
        (self.canvas, self.seen, self.blank) = (None, None, None);
        let Some(flow) = self.flow.take() else {
            return;
        };
        let editor = flow
            .editor
            .map(|editor| editor.update(cx, |editor, cx| editor.leaves(cx)));
        let kept = Kept {
            editor: editor.or(flow.left),
            side: Some(flow.side.update(cx, |side, _| side.leaves())),
        };
        self.behind.keep(flow.id, kept, cx);
    }

    /// What of the workflow `id` can be shown now.
    fn stage(&mut self, id: &SharedString, cx: &mut Context<Self>) -> Stage {
        let flows = cx.model().flows.clone();
        let (kind, read, shown, gone) = {
            let flows = flows.read(cx);
            let doc = flows.doc(id);
            let kind = doc.and_then(|doc| match doc.body {
                Body::Definition(_) => Some(DocKind::Definition),
                Body::Run(_) => Some(DocKind::Run),
                Body::Unread => None,
            });
            let read = kind.is_some();
            let listed = flows.summary(id).map(|summary| summary.kind);
            let gone = kind.or(listed).is_none() && flows.settled();
            (kind.or(listed), read, flows.run_shown(id).cloned(), gone)
        };
        let Some(flow) = &mut self.flow else {
            return Stage::Nothing("");
        };
        let is_run = kind == Some(DocKind::Run);
        // One that was deleted goes with its graph. What was written and could not be saved stays to be seen.
        if gone {
            flow.editor.take_if(|own| !own.read(cx).is_unsaved());
        }
        let unsaved = flow.left.as_ref().and_then(editor::Kept::unsaved).is_some();
        let edits = read && kind == Some(DocKind::Definition) || gone && unsaved;
        if edits && flow.editor.is_none() {
            let editor = Editor::new(id, flow.left.take(), cx);
            cx.observe(&editor, |_, _, cx| cx.notify()).detach();
            flow.editor = Some(editor);
        }
        let run = if is_run { Some(id.clone()) } else { shown };
        if flow.run.as_ref().map(|(run, _)| run) != run.as_ref() {
            flow.run = run.clone().map(|run| {
                let following = flows.update(cx, |flows, cx| flows.follow(&run, cx));
                (run, following)
            });
        }
        flow.side.update(cx, |side, cx| {
            side.show(flow.editor.as_ref(), run.as_ref(), cx)
        });
        if let Some(run) = run {
            let flows = flows.read(cx);
            let body = flows.doc(&run).and_then(|doc| doc.body.run().cloned());
            return match body {
                Some(own) => Stage::Ran {
                    id: run,
                    run: own,
                    back: !is_run,
                },
                None if flows.summary(&run).is_some() || flows.is_loading() => {
                    Stage::Nothing("Opening…")
                }
                None => Stage::Nothing("This run is gone."),
            };
        }
        if let Some(editor) = flow
            .editor
            .clone()
            .filter(|own| own.read(cx).draft().is_some())
        {
            return Stage::Edits(editor, gone);
        }
        let flows = flows.read(cx);
        match flows.summary(id).is_some() || flows.is_loading() {
            true => Stage::Nothing("Opening…"),
            false => Stage::Nothing("This workflow is gone."),
        }
    }

    // ---------- the graph ----------
    /// The graph of a run, worked out anew each second for what its chats do, and as it changes.
    fn cards_of(&mut self, id: &SharedString, run: &Run, cx: &mut Context<Self>) -> Rc<Cards> {
        let now = beside::now(run.status.active(), cx);
        let revision = cx
            .model()
            .flows
            .read(cx)
            .doc(id)
            .map_or(0, |doc| doc.revision);
        let of = (id.clone(), revision, now, replies::came(cx));
        if let Some(seen) = self.seen.as_ref().filter(|seen| seen.of == of) {
            return seen.cards.clone();
        }
        let live = Live(cx);
        let cards = match run.mode {
            Mode::Dynamic => mission_cards(run, &live, &live),
            Mode::Static => run_cards(run, &live, &live),
        };
        let same = self.seen.as_ref().filter(|seen| *seen.cards == cards);
        let cards = same.map_or_else(|| Rc::new(cards), |seen| seen.cards.clone());
        self.seen = Some(Seen {
            of,
            cards: cards.clone(),
        });
        cx.defer(replies::fetch);
        cards
    }

    /// The graph a workflow about to be made starts with.
    fn draft(&mut self, dynamic: bool, cx: &App) -> Rc<Cards> {
        let mut draft = self.draft.borrow_mut();
        if !dynamic && let Some((false, cards)) = &*draft {
            // It keeps the one it was given first, whose step has an id of its own.
            return cards.clone();
        }
        let cards = match dynamic {
            true => {
                let settings = cx.model().next.read(cx).settings(cx);
                let choice = AgentChoice {
                    location: None,
                    provider: settings.provider.id().into(),
                    connection_id: String::new(),
                    model: settings.model.to_string(),
                    reasoning: settings.reasoning.to_string(),
                    persistent: None,
                };
                let place = computer_name(&super::runs_on(cx).preferred, cx);
                let place = place.map(String::from).unwrap_or_default();
                draft_cards(Some(choice_of(&choice, &Live(cx))), place)
            }
            false => {
                let now = format::iso(cx.now());
                let definition = new_definition(NAME, user(cx), &now);
                definition_cards(&definition, &[], &HashSet::new(), &Live(cx))
            }
        };
        let known = draft.as_ref().filter(|(_, own)| **own == cards);
        let cards = known.map_or_else(|| Rc::new(cards), |(_, own)| own.clone());
        *draft = Some((dynamic, cards.clone()));
        cards
    }

    fn canvas(
        &mut self,
        key: SharedString,
        label: &'static str,
        shows: Drawn,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Canvas> {
        if let Some((known, canvas, _)) = &self.canvas
            && *known == key
        {
            canvas.update(cx, |canvas, cx| canvas.show(shows, cx));
            return canvas.clone();
        }
        let canvas = Canvas::new(label, key.clone(), shows, cx);
        let hears = cx.subscribe_in(&canvas, window, |page, _, told: &Told, window, cx| {
            page.hear(told, window, cx);
        });
        self.canvas = Some((key, canvas.clone(), hears));
        canvas
    }

    /// What the user did on the graph.
    fn hear(&mut self, told: &Told, window: &mut Window, cx: &mut Context<Self>) {
        let Some(flow) = &self.flow else { return };
        let (id, side) = (flow.id.clone(), flow.side.clone());
        let runs = flow.run.as_ref().map(|(run, _)| run.clone());
        let editor = flow.editor.clone().filter(|_| runs.is_none());
        match told {
            Told::Select(card) => {
                match &editor {
                    Some(editor) => {
                        editor.update(cx, |editor, cx| editor.select(card.clone(), cx));
                    }
                    None => side.update(cx, |side, cx| side.choose(card.clone(), cx)),
                }
                match card {
                    Some(card) => {
                        going::show_tab(&id, Tab::Step, cx);
                        going::show_beside(true, window, cx);
                        // Over the graph the panel leaves its upper part to be seen.
                        if Fit::of(window).phone()
                            && let Some((_, canvas, _)) = &self.canvas
                        {
                            canvas.update(cx, |canvas, cx| canvas.raise(card, cx));
                        }
                    }
                    // A press beside the cards puts away what lies over them.
                    None if Fit::of(window).slim() => going::show_beside(false, window, cx),
                    None => {}
                }
            }
            Told::Open(Opens::Chat(chat)) => going::open_chat(chat, cx),
            Told::Open(Opens::Run(run)) => going::open(run, cx),
            Told::Answer { question, yes } => {
                if let Some(run) = &runs {
                    side.update(cx, |side, cx| side.decide(run, question, *yes, cx));
                }
            }
            Told::Menu {
                on: On::Card(card),
                screen,
            } => match &editor {
                Some(_) => {
                    let at = menu_here("flownode", *screen);
                    menus::of_step(&side, card, at, window, cx);
                }
                None => {
                    let cards = self.seen.as_ref().map(|seen| seen.cards.clone());
                    let opens = cards.and_then(|cards| cards.card(card)?.opens.clone());
                    menus::of_card(&side, card, opens, *screen, window, cx);
                }
            },
            _ => {
                if let Some(editor) = editor {
                    edits(&editor, told, window, cx);
                }
                // Once all is in its place again all of it shows.
                if *told == Told::Arrange
                    && let Some((_, canvas, _)) = &self.canvas
                {
                    canvas.update(cx, |canvas, cx| canvas.show_all(cx));
                }
            }
        }
    }

    // ---------- its head ----------
    fn toggle(&self, window: &mut Window, cx: &mut Context<Self>) -> El {
        let open = going::beside_shows(window, cx);
        ib("panel-right", "Side panel")
            .key("side")
            .class_if(open, "is-on")
            .pressed(open)
            .press(move |_, window, cx| going::show_beside(!open, window, cx))
    }

    /// Pauses, resumes or stops a run that goes on.
    fn run_keys(&self, id: &SharedString, run: &Run, title: &SharedString, cx: &App) -> Vec<El> {
        let Some(flow) = &self.flow else {
            return Vec::new();
        };
        let does = |name: &'static str, glyph: &str, first: bool, kind: CommandKind| {
            let (side, id) = (flow.side.clone(), id.clone());
            let button = if first {
                el("button.go.small")
            } else {
                el("button.soft.small")
            };
            let button = button.key(name).child(icon(glyph, 13.)).child(name);
            kit::asks(button, format!("{name}/{id}"), cx, move |_, cx| {
                side.update(cx, |side, cx| side.command(&id, kind, None, cx))
            })
        };
        let mut all = match run.status {
            // One that waits for its user does nothing that could be held.
            RunStatus::Running if run.questions.iter().any(|asked| asked.pending()) => Vec::new(),
            RunStatus::Running => vec![does("Pause", "pause", false, CommandKind::Pause)],
            RunStatus::Paused => vec![does("Resume", "play", true, CommandKind::Resume)],
            _ => return Vec::new(),
        };
        let (id, title) = (id.clone(), title.clone());
        let stop = el("button.soft.small")
            .key("Stop")
            .child(icon("circle-stop", 13.))
            .child("Stop");
        all.push(stop.press(move |_, window, cx| {
            dialogs::ask(id.clone(), title.clone(), Doomed::Stops, None, window, cx);
        }));
        all
    }

    fn head_edits(
        &mut self,
        editor: &Entity<Editor>,
        ends: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<El> {
        let flow = self.flow.as_mut()?;
        let given = SharedString::from(editor.read(cx).draft()?.name.clone());
        if flow.named != given {
            flow.named = given.clone();
            let name = flow.name.clone();
            if name.read(cx).value() != given {
                name.update(cx, |name, cx| name.set_value(given, window, cx));
            }
        }
        let focus = flow.name.clone();
        let name = el("input.named.flow-name")
            .key("flow-name")
            .occlude()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                focus.focus_handle(cx).focus(window, cx);
            })
            .child(crate::kit::typed(&flow.name, "Name"));
        let id = flow.id.clone();
        let small = Fit::of(window).phone();
        let mut acts: Vec<El> = Vec::new();
        let runs = cx
            .model()
            .flows
            .read(cx)
            .runs_of(&id)
            .cloned()
            .unwrap_or_default();
        if !small && !runs.is_empty() {
            acts.push(beside::bars(&runs, 16, None, &id, cx));
        }
        let why = editor
            .read(cx)
            .blocking()
            .next()
            .map(|issue| issue.message.clone());
        let (off, own) = (why.is_some(), editor.clone());
        let run = el("button.go.small")
            .key("run")
            .disabled(off)
            .child(icon("play", 13.))
            .child("Run")
            .press(move |_, window, cx| dialogs::run(&own, window, cx));
        acts.push(match why {
            Some(why) => run.title(why),
            None => run,
        });
        acts.push(self.toggle(window, cx));
        Some(head_of(
            vec![el("div.title").child(name)],
            acts,
            ends,
            window,
            cx,
        ))
    }

    fn head_run(
        &mut self,
        (id, run, back): (&SharedString, &Arc<Run>, bool),
        ends: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<El> {
        let small = Fit::of(window).phone();
        let (_, word) = word_of(run.status);
        let waits = run.status.active() && run.questions.iter().any(|asked| asked.pending());
        let word = if waits { "Waits for you" } else { word };
        let now = beside::now(false, cx);
        let when = run_time(Some(&run.started_at), now);
        let title = SharedString::from(run.title.clone());
        let mut before: Vec<El> = Vec::new();
        if back && !leads_out(window, cx) {
            let of = self.flow.as_ref()?.id.clone();
            before.push(
                ib("arrow-left", "Back to the workflow")
                    .key("back")
                    .occlude()
                    .press(move |_, _, cx| going::show_run(&of, None, cx)),
            );
        }
        let says = if small {
            word.to_owned()
        } else {
            format!("{word}, {when}")
        };
        let name = el("b.named").role("heading").child(title.clone());
        before.push(
            el("div.title")
                .child(name)
                .child(el("em").child("/"))
                .child(el("span").child(says)),
        );
        let mut acts = self.run_keys(id, run, &title, cx);
        let editor = self.flow.as_ref()?.editor.clone();
        if !run.status.active()
            && let Some(editor) = editor.filter(|_| back)
        {
            // What it was given, as it was given: only what a try has is of no use to the whole.
            let start = StartRun {
                inputs: run.inputs.clone(),
                trigger: run.trigger.as_ref().map(|own| own.node_id.clone()),
                ..StartRun::default()
            };
            let tried = run
                .trigger
                .as_ref()
                .is_some_and(|own| own.kind == super::flows::TRY);
            let again = el("button.soft.small")
                .key("again")
                .child(icon("play", 13.))
                .child("Run again");
            acts.extend((!tried).then(|| {
                kit::asks(again, format!("again/{id}"), cx, move |_, cx| {
                    let start = start.clone();
                    let started = editor.update(cx, |editor, cx| editor.start(start, cx));
                    kit::told(started, cx)
                })
            }));
        }
        acts.push(self.toggle(window, cx));
        Some(head_of(before, acts, ends, window, cx))
    }

    // ---------- the whole ----------
    fn lay(
        &mut self,
        head: Option<El>,
        said: Option<SharedString>,
        main: Child,
        side: Option<El>,
        wide: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let said = said.map(|said| el("p.w-trouble").key("trouble").role("alert").child(said));
        let main = el("div.w-main")
            .key("main")
            .children(head)
            .children(said)
            .child(main);
        el("div.w-page")
            .key("workflow-page")
            .class_if(wide, "wide")
            .on_key_down(cx.listener(Self::key))
            .child(main)
            .children(side)
            .into_any_element()
    }

    /// Undo and its opposite reach the graph from anywhere on the page but where one writes.
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let held = key.modifiers.secondary(cx);
        if !held || key.modifiers.alt || typing(window) {
            return;
        }
        let back = match (key.key.as_str(), key.modifiers.shift) {
            ("z", false) => true,
            ("z", true) | ("y", false) => false,
            _ => return,
        };
        let flow = self.flow.as_ref().filter(|flow| flow.run.is_none());
        if let Some(editor) = flow.and_then(|flow| flow.editor.clone()) {
            cx.stop_propagation();
            editor.update(cx, |editor, cx| editor.step_back(back, cx));
        }
    }

    /// The window's chat, laid out as what stands in the panel.
    fn chat(&self, cx: &mut Context<Self>) -> AnyElement {
        self.chat.update(cx, |chat, cx| chat.lies_beside(true, cx));
        self.chat.clone().into_any_element()
    }

    fn new_one(
        &mut self,
        dynamic: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.flow.is_some() {
            self.leaves(cx);
        }
        let shows = Drawn {
            graph: self.draft(dynamic, cx),
            ..Drawn::default()
        };
        let key = SharedString::from(if dynamic { "new/goal" } else { "new" });
        let canvas = self.canvas(key, NAME, shows, window, cx);
        let wide = !Fit::of(window).slim();
        let title = el("div.title")
            .child(icon(if dynamic { "target" } else { "workflow" }, 15.))
            .child(el("b.named").role("heading").child(NAME));
        // Its chat is what there is to do here: it cannot be put away.
        let head = head_of(vec![title], Vec::new(), !wide, window, cx);
        let chat = self.chat(cx);
        let side = self
            .blank
            .get_or_insert_with(|| Side::new(&SharedString::default(), None, cx))
            .clone();
        let stands = Stands {
            wide,
            tab: Tab::Chat,
            dynamic,
            chat: true,
            new: true,
        };
        let side = beside::draw(&side, stands, Some(chat), window, cx);
        let main = Child::Any(canvas.into_any_element());
        self.lay(Some(head), None, main, Some(side), wide, cx)
    }
}

/// Chooses the step `id` of the workflow that shows, as a press on its card does, wherever that lies.
#[cfg(test)]
pub fn choose(id: &SharedString, window: &mut Window, cx: &mut App) {
    let place = cx.model().nav.read(cx).place().clone();
    let shown = CHOOSES.with_borrow(|page| page.as_ref().and_then(gpui_kit::WeakEntity::upgrade));
    let (Some(page), At::Workflow(_)) = (shown, place) else {
        return;
    };
    page.update(cx, |page, cx| {
        page.hear(&Told::Select(Some(id.clone())), window, cx)
    });
}

#[cfg(test)]
thread_local! {
    /// The page that was drawn last.
    static CHOOSES: std::cell::RefCell<Option<gpui_kit::WeakEntity<Page>>> =
        const { std::cell::RefCell::new(None) };
}

/// What the user did to the graph of a workflow that is edited.
fn edits(editor: &Entity<Editor>, told: &Told, window: &mut Window, cx: &mut App) {
    let does = |cx: &mut App, act: &dyn Fn(&mut Editor, &mut Context<Editor>)| {
        editor.update(cx, |editor, cx| act(editor, cx));
    };
    match told {
        Told::Connect {
            source,
            port,
            target,
        } => {
            does(cx, &|editor, cx| editor.connect(source, port, target, cx));
        }
        Told::Moved(moved) => does(cx, &|editor, cx| editor.put_aside(moved, cx)),
        Told::Remove(steps) => menus::remove(editor, steps, cx),
        Told::Undo => does(cx, &|editor, cx| editor.step_back(true, cx)),
        Told::Redo => does(cx, &|editor, cx| editor.step_back(false, cx)),
        Told::Arrange => does(cx, &|editor, cx| editor.arrange(cx)),
        Told::Menu {
            on: On::Link(line),
            screen,
        } => {
            menus::of_line(editor, line, *screen, window, cx);
        }
        Told::Add {
            from, line, screen, ..
        } => {
            let place = Place {
                from: from.clone(),
                line: line.clone(),
            };
            menus::steps(editor, place, menu_here("steps", *screen), window, cx);
        }
        Told::Select(_) | Told::Open(_) | Told::Answer { .. } | Told::Menu { .. } => {}
    }
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::draws("workflow");
        #[cfg(test)]
        CHOOSES.set(Some(cx.weak_entity()));
        // What it shows is told as it changes: the store, and the names in it.
        let _ = cx.model().flows.clone().read(cx);
        let (id, at_chat) = match self.shows.clone() {
            Shows::New { dynamic } => return self.new_one(dynamic, window, cx),
            Shows::Workflow { id, chat } => (id, chat),
        };
        self.hold(&id, window, cx);
        let stage = self.stage(&id, cx);
        let wide = !Fit::of(window).slim();
        let open = going::beside_shows(window, cx);
        let ends = !(wide && open);
        let tab = match at_chat {
            true => Tab::Chat,
            // Its chat is not here to show.
            false if cx.model().flows.read(cx).beside.tab == Tab::Chat => Tab::Step,
            false => cx.model().flows.read(cx).beside.tab,
        };
        let trouble = cx.model().flows.read(cx).trouble().cloned();
        let has_chat = going::has_chat(&id, cx);
        let (head, said, main, dynamic) = match stage {
            Stage::Nothing(says) => {
                let name = super::name(&id, cx);
                let title = el("div.title").child(el("b.named").role("heading").child(name));
                let head = head_of(vec![title], Vec::new(), ends, window, cx);
                let says = el("p.none").role("status").child(says);
                (
                    Some(head),
                    trouble,
                    Child::from(el("div.page").child(says)),
                    false,
                )
            }
            Stage::Edits(editor, gone) => {
                let head = self.head_edits(&editor, ends, window, cx);
                let cards = editor
                    .update(cx, |editor, cx| editor.cards(cx))
                    .unwrap_or_default();
                let own = editor.read(cx);
                let shows = Drawn {
                    graph: cards,
                    edits: true,
                    runs: false,
                    selected: own.selected().cloned(),
                    fresh: own.fresh().cloned(),
                    steps: own.steps(),
                };
                let gone = gone.then_some(SharedString::new_static(GONE));
                let said = gone.or_else(|| own.error().cloned()).or(trouble);
                let canvas = self.canvas(id.clone(), "The graph", shows, window, cx);
                (head, said, Child::Any(canvas.into_any_element()), false)
            }
            Stage::Ran {
                id: run_id,
                run,
                back,
            } => {
                let head = self.head_run((&run_id, &run, back), ends, window, cx);
                let dynamic = run.mode == Mode::Dynamic;
                let selected = self
                    .flow
                    .as_ref()
                    .and_then(|flow| flow.side.read(cx).selected().cloned());
                let shows = Drawn {
                    graph: self.cards_of(&run_id, &run, cx),
                    runs: true,
                    selected,
                    ..Drawn::default()
                };
                let key = SharedString::from(format!("{id}/{run_id}"));
                let canvas = self.canvas(key, "What the run did", shows, window, cx);
                (
                    head,
                    trouble,
                    Child::Any(canvas.into_any_element()),
                    dynamic,
                )
            }
        };
        let side = self
            .flow
            .as_ref()
            .filter(|_| open)
            .map(|flow| flow.side.clone());
        let side = side.map(|side| {
            let stands = Stands {
                wide,
                tab,
                dynamic,
                chat: has_chat,
                new: false,
            };
            let chat = (tab == Tab::Chat).then(|| self.chat(cx));
            beside::draw(&side, stands, chat, window, cx)
        });
        self.lay(head, said, main, side, wide, cx)
    }
}
