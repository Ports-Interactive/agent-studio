//! Workflows (docs/promises/workflows.md): the canvas a static one is made on,
//! its runs, and the dynamic ones an orchestrator drives. The app keeps the store and drives the runs;
//! this shows them, and asks for what the user changes.
mod begin;
mod beside;
mod changes;
#[cfg(test)]
mod fixtures;
mod flows;
mod form;
mod going;
mod graph;
mod live;
mod owned;
mod page;
pub mod pickers;
mod preferences;
mod presets;
mod replies;
mod steps;
#[cfg(test)]
mod tests;
mod timeline;
mod words;

pub use begin::{Binding, Convertible, address, convert, runs_on};
pub use beside::panel_wide;
pub use flows::{Flows, Parts, Tab};
pub use going::{choose_kind, new_chat, open, open_chat, start_preset, within};
pub use preferences::{agent, highest, remember};
pub use presets::Preset;

use crate::{
    chat::ChatPage,
    kit::{self, Child, el, icon, item},
    model::{HasModel, Place, Scratch},
};
use agent_studio_core::workflows::model::{CommandKind, DriverChoice};
use gpui_kit::{AnyElement, AnyView, App, Entity, IntoElement, SharedString, Window};
pub use page::Left;
use page::dialogs;
use std::collections::{HashMap, HashSet};

/// A workflow or a run of one, as the sidebar lists it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listed {
    pub id: SharedString,
    pub title: SharedString,
    pub dynamic: bool,
    /// Of a run, or of a workflow's latest run in progress: its status, what it does now, whether it
    /// asks something, and when it began.
    pub status: SharedString,
    pub detail: SharedString,
    pub asks: bool,
    pub began: Option<i64>,
    /// Of a run: when it ended.
    pub ended: Option<i64>,
    /// Of a run: the saved workflow it runs, the run that started it, and the chat whose agent did.
    pub definition: Option<SharedString>,
    pub parent: Option<SharedString>,
    pub caller: Option<SharedString>,
    /// The chat its row opens: a static workflow's assistant, or a dynamic one's orchestrator.
    pub chat: Option<SharedString>,
    /// The chats it owns, in the order its agents started.
    pub chats: Vec<SharedString>,
    /// It works in the background for the chat that started it.
    pub background: bool,
}

impl Listed {
    /// Whether a run goes on, or waits for its user or for itself.
    pub fn is_on(&self) -> bool {
        self.asks || matches!(self.status.as_ref(), "running" | "paused")
    }

    /// How a run stands, in a few words: what it does now, or what came of it.
    pub fn says(&self) -> SharedString {
        match self.status.as_ref() {
            _ if self.asks => "Waits for you".into(),
            "running" if !self.detail.is_empty() => self.detail.replace(['`', '*'], "").into(),
            "running" => "Running".into(),
            "paused" => "Paused".into(),
            "completed" => "Completed".into(),
            "failed" => "Failed".into(),
            _ => "Stopped".into(),
        }
    }
}

/// The workflows, the newest first.
pub fn listed(cx: &App) -> Vec<Listed> {
    cx.model().flows.read(cx).listed().to_vec()
}

/// The workflow that the chat at `place` makes, whose page shows there.
pub fn made_at(place: &Place, cx: &App) -> Option<SharedString> {
    going::at_chat(place, cx)
}

/// The runs in progress, the oldest first.
pub fn running(cx: &App) -> Vec<Listed> {
    cx.model().flows.read(cx).running().to_vec()
}

/// Every run the store holds, those that ended too.
pub fn all_runs(cx: &App) -> Vec<Listed> {
    let flows = cx.model().flows.read(cx);
    let runs = flows.summaries().filter(|summary| summary.is_run());
    runs.map(|run| flows.row(run, Some(run))).collect()
}

/// When the workflow `id` next starts a run by itself, as one says it: today 19:00. None where no clock
/// starts it, or while it is paused.
pub fn next_start(id: &str, cx: &App) -> Option<String> {
    let flows = cx.model().flows.read(cx);
    let mut all = flows.summaries().filter(|summary| !summary.is_run());
    let own = all.find(|summary| summary.id == id)?;
    let now = cx.now();
    let clocks = own
        .schedules
        .iter()
        .filter(|_| own.automatic != Some(false));
    let next = clocks.filter_map(|clock| {
        let times = beside::next_times(&[clock.schedule()], clock.hours.as_ref(), now, 1);
        times.first().copied()
    });
    Some(beside::next_says(next.min()?, now))
}

/// The run `id`, as the store holds it now.
pub fn run(id: &str, cx: &App) -> Option<Listed> {
    let flows = cx.model().flows.read(cx);
    let mut runs = flows.summaries().filter(|summary| summary.is_run());
    let run = runs.find(|summary| summary.id == id)?;
    Some(flows.row(run, Some(run)))
}

/// The runs the agent of the chat `chat` started, the first one first, for the cards they have there.
pub fn started_by(chat: &str, cx: &App) -> Vec<Listed> {
    let mut runs = all_runs(cx);
    runs.retain(|run| run.caller.as_deref() == Some(chat));
    runs.sort_by_key(|run| run.began);
    runs
}

/// Has a run that is held go on.
pub fn resume(run: &SharedString, cx: &mut App) {
    let flows = cx.model().flows.clone();
    let done = flows.update(cx, |flows, cx| {
        flows.command(run, CommandKind::Resume, None, None, cx)
    });
    cx.spawn(async move |cx| {
        if let Err(error) = done.await {
            cx.update(|cx| going::tell(error, cx));
        }
    })
    .detach();
}

/// Asks before the run `run`, called `title`, and the replies it runs are stopped.
pub fn ask_to_stop(run: &SharedString, title: &SharedString, window: &mut Window, cx: &mut App) {
    let (run, title) = (run.clone(), title.clone());
    dialogs::ask(run, title, dialogs::Doomed::Stops, None, window, cx);
}

/// The workflow or run the chat `chat` is shown in, whose list the sidebar then shows
/// (`chatWorkflow`): the one whose assistant or orchestrator it is or, for a chat a run started, the
/// run's saved workflow, else the run.
pub fn of_chat(chat: &str, cx: &App) -> Option<SharedString> {
    cx.model().flows.read(cx).shown_in(chat).cloned()
}

/// How many of this computer's workflows still have something to do by themselves, which a shutdown
/// once every chat finished waits for (`drivenWorkflows`).
pub fn driven(cx: &App) -> usize {
    cx.model().flows.read(cx).driven()
}

/// Whether a workflow owns the chat `chat`, which then stays out of the user's lists and counts and
/// takes nothing from them.
pub fn owns(chat: &str, cx: &App) -> bool {
    cx.model().flows.read(cx).owns(chat)
}

/// All those that one owns, whether the window has them or not.
pub fn owned(cx: &App) -> &HashSet<SharedString> {
    cx.model().flows.read(cx).owned()
}

/// Whether the chat `chat` is a run's, which alerts for it: it raises no alert of its own.
pub fn isolates(chat: &str, cx: &App) -> bool {
    cx.model().flows.read(cx).isolates(chat)
}

/// Whether the chat `chat` takes nothing from the user, as those a run started: no composer, and none
/// of what changes a chat. A static workflow's assistant and the chat a dynamic one was started in
/// stay the user's to write in.
pub fn read_only(chat: &str, cx: &App) -> bool {
    cx.model().flows.read(cx).read_only(chat)
}

/// Whether the window shows the run or the workflow `id`.
pub fn shows(id: &str, cx: &App) -> bool {
    cx.model().flows.read(cx).shows(id, cx)
}

/// The chats agents started whose starters have yet to hear from them, as the app that follows them
/// tells, each with its reply's run.
pub fn unheard(cx: &App) -> &HashMap<SharedString, SharedString> {
    cx.model().flows.read(cx).unheard()
}

/// The chats whose agents wait for the answer of others they did not start, each with those.
pub fn asked(cx: &App) -> &HashMap<SharedString, Vec<SharedString>> {
    cx.model().flows.read(cx).asked()
}

/// The run whose agent the chat `chat` is, as the sidebar lists it.
pub fn run_of(chat: &str, cx: &App) -> Option<Listed> {
    let flows = cx.model().flows.read(cx);
    flows.run_of(chat).map(|run| flows.row(run, Some(run)))
}

/// What a chat is to its workflow, whose tools go with each message of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Role {
    /// A static workflow's assistant.
    Assistant,
    /// The orchestrator of this run of a dynamic one.
    Orchestrator(SharedString),
}

/// What the chat `chat` is to a workflow, or none where it is only the user's, or a run started it.
pub fn role(chat: &str, cx: &App) -> Option<Role> {
    let flows = cx.model().flows.read(cx);
    match flows.mission_of(chat) {
        Some(run) => Some(Role::Orchestrator(run.clone())),
        None => flows.assists(chat).then_some(Role::Assistant),
    }
}

/// What the first message of a new workflow's chat makes (`bindWorkflowChat`).
#[derive(Clone, Debug)]
pub struct Begun {
    /// The chat to be, its assistant or its orchestrator: none where another computer runs a dynamic
    /// one, which starts its chat there while the window shows its graph (`open` with `run`).
    pub chat: Option<SharedString>,
    /// The instructions that chat goes with.
    pub instructions: SharedString,
    /// The dynamic run whose orchestrator it is.
    pub run: Option<SharedString>,
}

/// The workflow `scratch` starts, its first message being `text`: the composer saves its chat with that
/// message, makes the workflow (`Binding::make`), and has the message answered.
pub fn bind(scratch: &Scratch, text: &str, cx: &mut App) -> Result<Binding, String> {
    begin::bind(scratch, text, cx)
}

/// Whether the chat `chat` can become a workflow's, which its toolbar offers (`from_chat`), and
/// which kinds.
pub fn convertible(chat: &str, cx: &App) -> Option<Convertible> {
    begin::convertible(chat, cx)
}

/// Whether a workflow can be made of `chat` now: not while a reply of it runs.
pub fn can_convert(chat: &str, cx: &App) -> bool {
    begin::convertible(chat, cx).is_some_and(|own| !own.busy)
}

/// Asks what the workflow the chat that shows is to be made one of is called, and which kind it is.
pub fn make_of_shown(window: &mut Window, cx: &mut App) {
    if let Some(chat) = cx.model().nav.read(cx).chat().cloned() {
        dialogs::make(Some(chat), window, cx);
    }
}

/// Asks what a new workflow is to do, and has a chat make it.
pub fn new(window: &mut Window, cx: &mut App) {
    dialogs::make(None, window, cx);
}

/// Which computer drives the new dynamic workflow being written, where the composer's other tools begin
/// with Build and Plan: none for a static one.
pub fn driver(_: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let flow = cx.model().next.read(cx).scratch()?.flow.clone()?;
    if !flow.mission || flow.id.is_some() {
        return None;
    }
    let says = pickers::runs_where(&runs_on(cx), &pickers::drivers(cx));
    let button = el("button.quiet.w-more")
        .key("mission-driver")
        .attr("aria-haspopup", "menu")
        .title("Where it runs")
        .says(format!("Runs on {says}"))
        .child(icon("server", 14.))
        .child(el("span").child(says))
        .press(|press, window, cx| {
            kit::menu("driver", press)
                .label("Where it runs")
                .above()
                .open(|_, cx| drivers(cx), window, cx);
        });
    Some(button.into_any_element())
}

/// The computers a workflow can run on, and those that go on with it while that one is off.
fn drivers(cx: &mut App) -> Vec<Child> {
    let (now, known) = (runs_on(cx), pickers::drivers(cx));
    let next = pickers::continuing(&now, &known);
    let note = |own: &pickers::Driver| if own.offline { "Offline" } else { "" };
    let puts = |to: DriverChoice| {
        move |_: &mut Window, cx: &mut App| {
            let flows = cx.model().flows.clone();
            flows.update(cx, |flows, cx| flows.choose_driver(to.clone(), cx));
        }
    };
    let mut all: Vec<Child> = vec![el("h5").child("Runs on").into()];
    all.extend(known.iter().map(|own| {
        let to = pickers::moved(&now, &own.id, &known);
        let entry = item(own.name.clone())
            .on(own.id == now.preferred)
            .note(note(own))
            .stays();
        Child::from(entry.press(puts(to)))
    }));
    let others: Vec<_> = known.iter().filter(|own| own.id != now.preferred).collect();
    if !others.is_empty() {
        all.push(el("h5").child("Goes on while that is off").into());
    }
    all.extend(others.into_iter().map(|own| {
        let on = next.contains(&own.id);
        let to = pickers::joined(&now, &own.id, !on, &known);
        let entry = item(own.name.clone()).on(on).note(note(own)).stays();
        Child::from(entry.press(puts(to)))
    }));
    all
}

/// The workflow's page where `place` is a workflow's: its graph with the panel beside it, which has the
/// window's chat in it while the place is the one that makes it. None where a chat shows alone. The window asks with every
/// frame it draws, since a chat may become a workflow's while it shows, so the page is `left` rather than made again.
pub fn around(
    left: &mut Left,
    chat: &Entity<ChatPage>,
    place: &Place,
    cx: &mut App,
) -> Option<AnyView> {
    page::around(left, chat, place, cx)
}

/// Has the workflow or run `place` is read, before its page shows. As `place` shows `Left::rests` lets go of the others.
pub fn reads(
    left: &mut Left,
    chat: &Entity<ChatPage>,
    place: &Place,
    window: &mut Window,
    cx: &mut App,
) {
    page::reads(left, chat, place, window, cx);
}

/// Whether the workflow or run `place` is, with the run that shows in its place, is on its way.
pub fn awaits(place: &Place, cx: &App) -> bool {
    let Place::Workflow(id) = place else {
        return false;
    };
    let flows = cx.model().flows.read(cx);
    let unread = |id: &SharedString| flows.summary(id).is_some() && flows.doc(id).is_none();
    unread(id) || flows.run_shown(id).is_some_and(unread)
}

/// What the window calls the chat `chat`, or the new one without one, where a workflow's graph shows
/// around it: as its workflow.
pub fn title_around(chat: Option<&SharedString>, cx: &App) -> Option<SharedString> {
    let model = cx.model();
    let Some(chat) = chat else {
        let flow = model.next.read(cx).scratch()?.flow.clone()?;
        return Some(match flow.id {
            Some(id) => name(&id, cx),
            None if flow.mission => "New dynamic workflow".into(),
            None => "New workflow".into(),
        });
    };
    let made = model.flows.read(cx).made_in(chat)?;
    Some(name(&made.id, cx))
}

/// The title of the workflow or run `id`, empty while the store does not list it.
pub fn title(id: &str, cx: &App) -> SharedString {
    let summary = cx.model().flows.read(cx).summary(id);
    let title = summary.map(|summary| summary.title.clone());
    title.unwrap_or_default().into()
}

/// The icon of the workflow or run `id`: a target for one that works a goal out as it goes.
pub fn icon_of(id: &str, cx: &App) -> &'static str {
    let known = listed(cx).into_iter().chain(running(cx));
    match { known }.any(|own| own.id == id && own.dynamic) {
        true => "target",
        false => "workflow",
    }
}

/// What the window calls the workflow or run `id`.
pub fn name(id: &str, cx: &App) -> SharedString {
    Some(title(id, cx))
        .filter(|title| !title.is_empty())
        .unwrap_or("Workflow".into())
}
