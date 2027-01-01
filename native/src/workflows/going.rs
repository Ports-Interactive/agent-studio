//! Where the window goes with workflows. A workflow is a page of its own: its graph, with the panel
//! beside it, whose Chat tab shows the chat that makes it. While that shows, the window is at that chat,
//! as its composer and its keys go by it; at any other of its tabs it is at the workflow. A run of a saved
//! workflow shows in that workflow's place, any other on its own.
use super::{Flows, Tab, changes::user, preferences, presets::Preset};
use crate::{
    composer, format, frame,
    model::{ChatSettings, Flow, HasModel, How, Nav, Place, Start, new_id},
};
use agent_studio_core::workflows::model::{Mode, Summary, WORKFLOW_ACCOUNT};
use gpui_kit::{App, AsyncApp, Entity, SharedString, Task, Window};
use std::{rc::Rc, sync::Arc};

fn flows(cx: &App) -> Entity<Flows> {
    cx.model().flows.clone()
}

fn go(place: Place, cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav: &mut Nav, cx| nav.go(place, cx));
}

/// Shows another face of what the window is at, in the same tab.
fn turn(place: Place, cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav: &mut Nav, cx| nav.turns(place, cx));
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

/// Whether the workflow `id` has a chat here to show beside its graph: a run only when its
/// orchestrator's is, and a saved workflow always, since a new one becomes its assistant
/// (`workflowHasChat`).
pub fn has_chat(id: &str, cx: &App) -> bool {
    let summary = flows(cx).read(cx).summary(id).cloned();
    summary.is_none_or(|summary| {
        // A dynamic workflow another run started has no chat of the user's.
        !summary.is_run() || summary.parent.is_none() && chat_of(&summary, cx).is_some()
    })
}

/// The workflow whose Chat tab shows at `place`, or none where it is no chat that makes one.
pub fn at_chat(place: &Place, cx: &App) -> Option<SharedString> {
    let model = cx.model();
    match place {
        Place::Chat(chat) => {
            let made = model.flows.read(cx).made_in(chat)?;
            Some(made.id.clone().into())
        }
        Place::NewChat => model.next.read(cx).scratch()?.flow.as_ref()?.id.clone(),
        _ => None,
    }
}

/// Opens a workflow or a run, by its id.
pub fn open(id: &str, cx: &mut App) {
    if id.is_empty() {
        return;
    }
    let summary = flows(cx).read(cx).summary(id).cloned();
    let owner = summary.as_ref().and_then(|summary| made_from(summary, cx));
    let run: Option<SharedString> = owner.is_some().then(|| id.to_owned().into());
    let workflow: SharedString = match &owner {
        Some(owner) => owner.id.clone().into(),
        None => id.to_owned().into(),
    };
    let at_run = run.is_some();
    let was_there = is_at(&workflow, cx);
    flows(cx).update(cx, |flows, cx| {
        match run {
            Some(run) => _ = flows.runs.insert(workflow.clone(), run),
            None => _ = flows.runs.remove(&workflow),
        }
        if at_run {
            flows.beside.tab = Tab::Step;
        }
        cx.notify();
    });
    // It opens on the tab one had last.
    let tab = flows(cx).read(cx).beside.tab;
    let chat = summary
        .filter(|_| tab == Tab::Chat)
        .and_then(|own| chat_of(&own, cx));
    match chat.filter(|_| has_chat(id, cx)) {
        Some(chat) => go(Place::Chat(chat), cx),
        None => go(Place::Workflow(workflow), cx),
    }
    if at_run && was_there {
        opens_within(cx);
    }
}

/// Whether the window is at the workflow `id`, or at the chat that makes it.
fn is_at(id: &SharedString, cx: &App) -> bool {
    let place = cx.model().nav.read(cx).place();
    matches!(place, Place::Workflow(own) if own == id) || at_chat(place, cx).as_ref() == Some(id)
}

/// The run that shows in the place of its workflow, which that leads back to.
pub fn within(cx: &App) -> Option<frame::Within> {
    let id = match cx.model().nav.read(cx).place() {
        Place::Workflow(id) => id.clone(),
        place => at_chat(place, cx)?,
    };
    flows(cx).read(cx).run_shown(&id)?;
    Some(frame::Within {
        says: "the workflow".into(),
        leaves: Rc::new(move |cx| show_run(&id, None, cx)),
    })
}

/// Shows the run `id` of the workflow `workflow` in its place, or the workflow itself again.
pub fn show_run(workflow: &SharedString, id: Option<SharedString>, cx: &mut App) {
    let to_run = id.is_some();
    let was_there = is_at(workflow, cx);
    flows(cx).update(cx, |flows, cx| {
        match id {
            Some(id) => _ = flows.runs.insert(workflow.clone(), id),
            None => _ = flows.runs.remove(workflow),
        }
        if to_run {
            flows.beside.tab = Tab::Step;
            flows.beside.shut = false;
        }
        cx.notify();
    });
    let shown = Place::Workflow(workflow.clone());
    let place = cx.model().nav.read(cx).place().clone();
    if at_chat(&place, cx).as_ref() == Some(workflow) {
        turn(shown, cx);
    } else if place != shown {
        go(shown, cx);
    }
    if to_run && was_there {
        opens_within(cx);
    }
}

/// A run took the place of its workflow, which showed there.
fn opens_within(cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav: &mut Nav, cx| nav.opens_within(cx));
}

/// Shows a tab of the panel beside the workflow `id`.
pub fn show_tab(id: &SharedString, tab: Tab, cx: &mut App) {
    flows(cx).update(cx, |flows, cx| {
        flows.beside.tab = tab;
        cx.notify();
    });
    let place = cx.model().nav.read(cx).place().clone();
    let at_chat = at_chat(&place, cx).as_ref() == Some(id);
    match tab {
        Tab::Chat if !at_chat => {
            let summary = flows(cx).read(cx).summary(id).cloned();
            match summary.as_ref().and_then(|summary| chat_of(summary, cx)) {
                Some(chat) => turn(Place::Chat(chat), cx),
                None if summary.is_some_and(|summary| summary.is_run()) => return,
                // What is said there makes it the workflow's.
                None => new_chat_for(false, Some(id.clone()), How::Turned, cx),
            }
            composer::focus(cx);
        }
        Tab::Step | Tab::Runs if at_chat => turn(Place::Workflow(id.clone()), cx),
        _ => {}
    }
}

/// Whether the panel shows: as long as nobody closed it beside the graph, and once it is asked for over
/// it, where there is no room for both.
pub fn beside_shows(window: &Window, cx: &App) -> bool {
    let beside = flows(cx).read(cx).beside;
    match frame::Fit::of(window).slim() {
        true => beside.over,
        false => !beside.shut,
    }
}

/// Opens the panel, or closes it.
pub fn show_beside(on: bool, window: &Window, cx: &mut App) {
    let slim = frame::Fit::of(window).slim();
    flows(cx).update(cx, |flows, cx| {
        if !slim {
            flows.beside.shut = !on;
        }
        flows.beside.over = on;
        cx.notify();
    });
}

/// Opens or closes the panel where it stands beside the graph, as its edge does.
pub fn show_beside_wide(on: bool, cx: &mut App) {
    flows(cx).update(cx, |flows, cx| {
        if flows.beside.shut == on {
            flows.beside.shut = !on;
            cx.notify();
        }
    });
}

/// Opens a chat: that of a workflow beside its graph, one a run started on a page of its own.
pub fn open_chat(chat: &str, cx: &mut App) {
    if !holds(chat, cx) {
        return;
    }
    let place = Place::Chat(chat.to_owned().into());
    if at_chat(&place, cx).is_some() {
        flows(cx).update(cx, |flows, cx| {
            flows.beside.tab = Tab::Chat;
            flows.beside.shut = false;
            flows.beside.over = true;
            cx.notify();
        });
    }
    go(place, cx);
}

/// Opens a chat that makes a new workflow, of the kind chosen last: the one left with something
/// written in it, if there is one.
pub fn new_chat(cx: &mut App) {
    new_chat_for(preferences::starts_dynamic(cx), None, How::Here, cx);
    composer::focus(cx);
}

/// Has a new chat make a workflow of what is `asked`, which goes as its first message.
pub fn make(asked: &str, dynamic: bool, cx: &mut App) {
    preferences::remember_kind(dynamic, cx);
    let next = cx.model().next.clone();
    // One that was left with something written in it stays as it is.
    next.update(cx, |next, cx| next.start(started(dynamic, None, cx), cx));
    settle(cx);
    flows(cx).update(cx, |flows, cx| {
        flows.beside.tab = Tab::Chat;
        flows.beside.shut = false;
        flows.beside.over = true;
        cx.notify();
    });
    composer::insert(asked, cx);
    composer::send(cx);
}

/// Opens a chat that makes a workflow or, with `id`, becomes that workflow's assistant.
fn new_chat_for(mission: bool, id: Option<SharedString>, how: How, cx: &mut App) {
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
        return next.update(cx, |next, cx| next.open(&kept, how, cx));
    }
    let start = Start {
        how,
        ..started(mission, id, cx)
    };
    next.update(cx, |next, cx| next.start(start, cx));
    settle(cx);
}

/// How a chat that makes a workflow begins: with the agent chosen last for those, on this computer and
/// with no folder.
fn started(mission: bool, id: Option<SharedString>, cx: &App) -> Start {
    let agent = preferences::agent(None, cx);
    let workspace = cx.model().workspace.read(cx);
    let fleet = &workspace.settings().fleet;
    let here = workspace.installation().and_then(|here| {
        let place = fleet.environment(&here.id)?;
        Some(place.view_id().clone())
    });
    let location = here.as_ref().and_then(|here| fleet.standalone_at(here));
    Start {
        provider: Some(agent.provider),
        computer: here.filter(|_| location.is_none()),
        location,
        flow: Some(Flow { mission, id }),
        ..Start::default()
    }
}

/// Has the chat that just began go with the model, the reasoning and the account chosen last for
/// workflows.
fn settle(cx: &mut App) {
    let agent = preferences::agent(None, cx);
    let next = cx.model().next.clone();
    next.update(cx, |next, cx| {
        let Some(scratch) = next.scratch() else {
            return;
        };
        let location = scratch.location.clone();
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
    let now = format::iso(cx.now());
    let definition = preset.definition(user(cx), &now, &local_zone());
    let saved = flows(cx).update(cx, |flows, cx| flows.save_new(&id, definition, cx));
    cx.spawn(async move |cx: &mut AsyncApp| {
        let saved = saved.await;
        cx.update(|cx| match saved {
            Ok(()) => {
                preferences::remember_kind(false, cx);
                flows(cx).update(cx, |flows, _| flows.beside.tab = Tab::Step);
                open(&id, cx);
            }
            Err(error) => tell(error, cx),
        });
    })
}

/// Where the window goes once `id` was deleted: to the workflow a run was of, or to Now.
pub fn closed(id: &SharedString, workflow: Option<&SharedString>, cx: &mut App) {
    if let Some(workflow) = workflow {
        if flows(cx).read(cx).run_shown(workflow) == Some(id) {
            show_run(workflow, None, cx);
        }
        return;
    }
    let nav = cx.model().nav.clone();
    let place = nav.read(cx).place().clone();
    let gone = match at_chat(&place, cx).as_ref() == Some(id) {
        true => place,
        false => Place::Workflow(id.clone()),
    };
    nav.update(cx, |nav, cx| nav.replace(&gone, Place::Now, cx));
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
