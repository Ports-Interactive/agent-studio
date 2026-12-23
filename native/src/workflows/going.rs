//! Where the window goes with workflows (`openWorkflow`, `openWorkflowChat`, `toggleWorkflowChat`,
//! `newWorkflowChat` and `startPreset` in src/routes/+page.svelte): a workflow opens in its chat, with
//! its graph beside it, a run of a saved workflow in that workflow's place, and any other run as a
//! page of its own.
use super::{Flows, changes::user, preferences, presets::Preset};
use crate::{
    composer, format,
    model::{ChatSettings, Flow, HasModel, Nav, Place, Start, new_id},
};
use agent_studio_core::workflows::model::{Mode, Summary, WORKFLOW_ACCOUNT};
use gpui_kit::{App, AsyncApp, Entity, SharedString, Task};
use std::sync::Arc;

fn flows(cx: &App) -> Entity<Flows> {
    cx.model().flows.clone()
}

fn go(place: Place, cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav: &mut Nav, cx| nav.go(place, cx));
}

/// Whether the window holds the chat `id`.
fn holds(id: &str, cx: &App) -> bool {
    cx.model().workspace.read(cx).row(id).is_some()
}

/// The saved workflow a static run was made from, while it is still there.
fn made_from(run: &Summary, cx: &App) -> Option<Arc<Summary>> {
    let is_static = run.is_run() && run.mode != Some(Mode::Dynamic);
    let id = run.definition_id.as_deref().filter(|_| is_static)?;
    flows(cx).read(cx).summary(id).cloned()
}

/// The chat to open for a workflow: its assistant's or its orchestrator's, where the window holds it.
pub fn chat_of(summary: &Summary, cx: &App) -> Option<SharedString> {
    let chat = summary.chat.as_deref()?;
    holds(chat, cx).then(|| chat.to_owned().into())
}

/// Whether a workflow's own chat is the user's to go to: a static one's assistant, or a dynamic one's
/// orchestrator.
pub fn leads_to_chat(summary: &Summary) -> bool {
    !summary.is_run() || summary.mode == Some(Mode::Dynamic)
}

/// Whether the workflow `id` has a chat here to show beside its graph: a run only when its
/// orchestrator's is, and a saved workflow always, since a new one becomes its assistant
/// (`workflowHasChat`).
pub fn has_chat(id: &str, cx: &App) -> bool {
    let summary = flows(cx).read(cx).summary(id).cloned();
    summary.is_none_or(|summary| !summary.is_run() || chat_of(&summary, cx).is_some())
}

/// The chat that a chat of the workflow `id` leads back to, and what it is there: its assistant, or
/// the orchestrator of a dynamic one the user started (`workflowHome`).
pub fn home(id: &str, cx: &App) -> Option<(&'static str, SharedString)> {
    let model = cx.model();
    let shown = model.nav.read(cx).chat()?;
    let flows = model.flows.read(cx);
    if !flows.read_only(shown) {
        return None;
    }
    let summary = flows.summary(id)?;
    let chat = chat_of(summary, cx).filter(|chat| chat != shown && summary.parent.is_none())?;
    let name = if summary.is_run() {
        "Orchestrator"
    } else {
        "Assistant"
    };
    Some((name, chat))
}

/// Opens a workflow or a run, by its id.
pub fn open(id: &str, cx: &mut App) {
    if id.is_empty() {
        return;
    }
    let summary = flows(cx).read(cx).summary(id).cloned();
    let owner = summary.as_ref().and_then(|summary| made_from(summary, cx));
    let run: Option<SharedString> = owner.is_some().then(|| id.to_owned().into());
    let Some(target) = owner.or(summary) else {
        return go(Place::Workflow(id.to_owned().into()), cx);
    };
    // A dynamic workflow another run started has no chat of the user's: it opens as a page.
    let own_chat =
        !target.is_run() || target.mode == Some(Mode::Dynamic) && target.parent.is_none();
    let chat = chat_of(&target, cx).filter(|_| own_chat);
    let workflow: SharedString = target.id.clone().into();
    if chat.is_none() && target.is_run() {
        return go(Place::Workflow(id.to_owned().into()), cx);
    }
    flows(cx).update(cx, |flows, cx| {
        // It opens on its graph, with its chat as its kind shows it.
        flows.cards.remove(&workflow);
        match run {
            Some(run) => flows.runs.insert(workflow.clone(), run),
            None => flows.runs.remove(&workflow),
        };
        cx.notify();
    });
    match chat {
        Some(chat) => go(Place::Chat(chat), cx),
        None => new_chat_for(false, Some(workflow), cx),
    }
}

/// Shows the run `id` of the workflow `workflow` in its place, or the workflow itself again.
pub fn show_run(workflow: &SharedString, id: Option<SharedString>, cx: &mut App) {
    flows(cx).update(cx, |flows, cx| {
        match id {
            Some(id) => flows.runs.insert(workflow.clone(), id),
            None => flows.runs.remove(workflow),
        };
        cx.notify();
    });
}

/// Shows a workflow as a page of its own, without a chat.
pub fn open_page(id: &SharedString, cx: &mut App) {
    go(Place::Workflow(id.clone()), cx);
}

/// Opens a chat of a workflow's in the card beside its graph.
pub fn open_chat(chat: &str, cx: &mut App) {
    if !holds(chat, cx) {
        return;
    }
    let chat: SharedString = chat.to_owned().into();
    go(Place::Chat(chat.clone()), cx);
    flows(cx).update(cx, |flows, cx| {
        if let Some(workflow) = flows.shown_in(&chat).cloned() {
            flows.cards.insert(workflow, true);
            cx.notify();
        }
    });
}

/// Whether the chat card of the workflow `id` is open: as the user left it, else as its kind shows
/// it, a static workflow's closed until it is opened and a dynamic one's open.
pub fn chat_card_open(id: &str, cx: &App) -> bool {
    let flows = flows(cx).read(cx);
    let known = flows.cards.get(id).copied();
    known.unwrap_or_else(|| {
        let summary = flows.summary(id);
        summary.is_some_and(|summary| summary.mode == Some(Mode::Dynamic))
    })
}

fn set_card(id: &SharedString, open: bool, cx: &mut App) {
    flows(cx).update(cx, |flows, cx| {
        flows.cards.insert(id.clone(), open);
        cx.notify();
    });
}

/// Closes the chat card of the workflow `id`.
pub fn close_chat(id: &SharedString, cx: &mut App) {
    set_card(id, false, cx);
}

/// Opens the chat of the workflow `id` in its card, or closes it: a static workflow's assistant, else
/// the chat that becomes it, or a dynamic one's orchestrator. Answers whether it is open now, which
/// then has the keyboard.
pub fn toggle_chat(id: &SharedString, cx: &mut App) -> bool {
    let shows_chat = cx.model().nav.read(cx).shows_chat();
    if shows_chat && chat_card_open(id, cx) {
        close_chat(id, cx);
        return false;
    }
    let summary = flows(cx).read(cx).summary(id).cloned();
    let own = summary.as_ref().and_then(|summary| chat_of(summary, cx));
    match own {
        Some(chat) => go(Place::Chat(chat), cx),
        None if summary.is_some_and(|summary| summary.is_run()) => return false,
        None => {
            let next = cx.model().next.read(cx);
            let becomes = next
                .scratch()
                .and_then(|scratch| scratch.flow.as_ref()?.id.clone());
            let is_new = *cx.model().nav.read(cx).place() == Place::NewChat;
            if !is_new || becomes.as_ref() != Some(id) {
                new_chat_for(false, Some(id.clone()), cx);
            }
        }
    }
    set_card(id, true, cx);
    true
}

/// Opens a chat that makes a new workflow, of the kind chosen last: the one left with something
/// written in it, if there is one.
pub fn new_chat(cx: &mut App) {
    new_chat_for(preferences::starts_dynamic(cx), None, cx);
    composer::focus(cx);
}

/// Opens a chat that makes a workflow or, with `id`, becomes that workflow's assistant.
fn new_chat_for(mission: bool, id: Option<SharedString>, cx: &mut App) {
    let next = cx.model().next.clone();
    let kept = next.read(cx).scratches().iter().find(|scratch| {
        let Some(flow) = &scratch.flow else {
            return false;
        };
        match &id {
            Some(id) => flow.id.as_ref() == Some(id),
            None => flow.id.is_none() && scratch.filled,
        }
    });
    if let Some(kept) = kept.map(|scratch| scratch.id.clone()) {
        return next.update(cx, |next, cx| next.open(&kept, cx));
    }
    let agent = preferences::agent(None, cx);
    let workspace = cx.model().workspace.read(cx);
    let fleet = workspace.settings().fleet.clone();
    // On this computer, with no folder.
    let here = workspace.installation().and_then(|here| {
        let place = fleet.environment(&here.id)?;
        Some(place.view_id().clone())
    });
    let location = here.as_ref().and_then(|here| fleet.standalone_at(here));
    let start = Start {
        provider: Some(agent.provider),
        computer: here.filter(|_| location.is_none()),
        location: location.clone(),
        flow: Some(Flow { mission, id }),
        ..Start::default()
    };
    next.update(cx, |next, cx| {
        next.start(start, cx);
        let Some(scratch) = next.scratch() else {
            return;
        };
        let (id, now) = (scratch.id.clone(), scratch.settings.clone());
        // The account chosen last, where it is connected.
        let account = Some(agent.connection).filter(|id| !id.is_empty() && *id != WORKFLOW_ACCOUNT);
        let settings = ChatSettings {
            model: if agent.model.is_empty() {
                now.model.clone()
            } else {
                agent.model
            },
            reasoning: agent.reasoning,
            instructions: SharedString::default(),
            connection_id: account.or(now.connection_id.clone()),
            ..now
        };
        let settings = match &location {
            Some(location) => next.settings_at(&settings, location, cx),
            None => settings,
        };
        next.change_scratch(&id, |scratch| scratch.settings = settings, cx);
    });
}

/// Chooses which kind of workflow the new chat makes, which the next one starts with too.
pub fn choose_kind(dynamic: bool, cx: &mut App) {
    let next = cx.model().next.clone();
    let scratch = next.read(cx).scratch().filter(|scratch| {
        let flow = scratch.flow.as_ref();
        flow.is_some_and(|flow| flow.id.is_none())
    });
    let Some(id) = scratch.map(|scratch| scratch.id.clone()) else {
        return;
    };
    let flow = Some(Flow {
        mission: dynamic,
        id: None,
    });
    next.update(cx, |next, cx| {
        next.change_scratch(&id, |scratch| scratch.flow = flow, cx);
    });
    preferences::remember_kind(dynamic, cx);
}

/// Saves a ready-made workflow and opens its graph in place of the new workflow's chat, which goes
/// if nothing is written in it.
pub fn start_preset(preset: Preset, cx: &mut App) -> Task<()> {
    let id = new_id();
    let now = format::iso(cx.model().clock.read(cx).now());
    let definition = preset.definition(user(cx), &now, &local_zone());
    let saved = flows(cx).update(cx, |flows, cx| flows.save_new(&id, definition, cx));
    cx.spawn(async move |cx: &mut AsyncApp| {
        let saved = saved.await;
        cx.update(|cx| match saved {
            Ok(()) => {
                preferences::remember_kind(false, cx);
                open(&id, cx);
            }
            Err(error) => tell(error, cx),
        });
    })
}

/// Where the window goes once what it showed was deleted: to the workflow a run was of, or a new chat.
pub fn closed(workflow: Option<&SharedString>, cx: &mut App) {
    match workflow {
        Some(workflow) => show_run(workflow, None, cx),
        None => crate::composer::new_chat(Start::default(), cx),
    }
}

/// Says what went wrong atop the window.
pub fn tell(error: String, cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.tell(error, cx));
}

/// The name of this computer's time zone.
pub fn local_zone() -> String {
    let zone = agent_studio_core::workflows::js::local_zone();
    zone.iana_name().unwrap_or("UTC").to_owned()
}
