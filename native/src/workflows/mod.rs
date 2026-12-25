//! Workflows (docs/MIGRATION-2.0.md, ticket 15; docs/WORKFLOWS.md): the canvas a static one is made on,
//! its runs, and the dynamic ones an orchestrator drives. The app keeps the store and drives the runs;
//! this shows them, and asks for what the user changes.
mod begin;
mod canvas;
mod cards;
mod changes;
#[cfg(test)]
mod fixtures;
mod flows;
mod form;
mod going;
mod history;
mod inspector;
mod live;
mod owned;
mod page;
mod pickers;
#[cfg(any(test, feature = "pictures", feature = "checks"))]
pub mod pictured;
mod preferences;
mod presets;
mod steps;
#[cfg(test)]
mod tests;
mod timeline;
mod words;

pub use begin::{Binding, Convertible, address, from_chat, place, runs_on};
pub use flows::{Flows, Look, Parts};
pub use going::{
    chat_card_open, choose_kind, close_chat, new_chat, open, open_chat, open_page, start_preset,
    toggle_chat,
};
pub use page::{MenuAt, MenuItem, OpenedMenu, menu};
pub use preferences::{WorkflowAgent, agent, highest, remember};
pub use presets::Preset;
pub use words::run_time;

use crate::{
    chat::ChatPage,
    model::{HasModel, Place, Scratch},
};
use gpui_kit::{AnyElement, AnyView, App, Entity, IntoElement, SharedString, Window};
use std::collections::HashMap;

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

/// The workflows, the newest first.
pub fn listed(cx: &App) -> Vec<Listed> {
    cx.model().flows.read(cx).listed().to_vec()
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

/// Whether the agent of the chat `chat` ever started a run.
pub fn started_any(chat: &str, cx: &App) -> bool {
    let flows = cx.model().flows.read(cx);
    let mut callers = flows
        .summaries()
        .filter_map(|summary| flows.caller(summary));
    callers.any(|caller| caller == chat)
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

/// Asks which kind of workflow the chat that shows is to be made one of, and makes it.
pub fn make_of_shown(window: &mut Window, cx: &mut App) {
    let Some(chat) = cx.model().nav.read(cx).chat().cloned() else {
        return;
    };
    let Some(can) = convertible(&chat, cx).filter(|can| !can.busy) else {
        return;
    };
    let middle = window.viewport_size();
    let at = gpui_kit::point(middle.width / 2., middle.height / 4.);
    crate::kit::menu_here("makeflow", at).label("Make a workflow").open(
        move |_, _| {
            let makes = |dynamic: bool| {
                let chat = chat.clone();
                move |_: &mut Window, cx: &mut App| from_chat(&chat, dynamic, cx)
            };
            vec![
                crate::kit::item("Static")
                    .icon("workflow")
                    .note("The same steps each time")
                    .press(makes(false))
                    .into(),
                crate::kit::item("Dynamic")
                    .icon("target")
                    .note("A goal, worked out as it goes")
                    .off(!can.dynamic)
                    .press(makes(true))
                    .into(),
            ]
        },
        window,
        cx,
    );
}

/// Which computer drives the new dynamic workflow being written, where the composer's other tools begin
/// with Build and Plan (DriverPicker.svelte): none for a static one.
pub fn driver(_: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let flow = cx.model().next.read(cx).scratch()?.flow.clone()?;
    if !flow.mission || flow.id.is_some() {
        return None;
    }
    let chosen = |driver, _: &mut Window, cx: &mut App| {
        let flows = cx.model().flows.clone();
        flows.update(cx, |flows, cx| flows.choose_driver(driver, cx));
    };
    let picker = form::driver_picker("mission-driver", runs_on(cx), chosen);
    Some(picker.compact().into_any_element())
}

/// The workflow's page where `place` is a workflow's: its graph, with the window's chat as a card at
/// its left while the place is a chat of it, or a new one that begins it. None where the chat shows
/// alone. The window asks with every frame it draws, since a chat may become a workflow's while it
/// shows, so the page is kept rather than made again.
pub fn around(
    chat: &Entity<ChatPage>,
    place: &Place,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyView> {
    page::around(chat, place, window, cx)
}

/// What the window calls the chat `chat`, or the new one without one, where a workflow's graph shows
/// around it: as its workflow, or a chat of its runs as itself while its card shows.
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
    let flows = model.flows.read(cx);
    let workflow = flows.shown_in(chat)?;
    let itself = flows.read_only(chat) && going::chat_card_open(workflow, cx);
    (!itself).then(|| name(workflow, cx))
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
