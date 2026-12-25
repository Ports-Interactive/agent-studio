//! How a chat becomes a workflow's (`bindWorkflowChat` and `workflowFromChat` in
//! src/routes/+page.svelte). The first message of a new workflow's chat makes the workflow: a static
//! one whose assistant the chat becomes, or a dynamic one whose orchestrator it becomes. A chat of the
//! user's becomes either too, keeping its messages.
use super::{
    Begun, Flows,
    changes::{here, user},
    going::tell,
    preferences,
    steps::new_definition,
};
use crate::{
    format,
    model::{
        ChatSettings, HasModel, Letter, Location, Provider, Role, Row, Scratch, Sent, new_id,
        user_message,
    },
};
use agent_studio_core::{
    sends::places::Place,
    workflows::{
        engine::{NewMission, OrchestratorChat},
        js,
        model::{AgentChoice, Assistant, Definition, DriverChoice},
        prompts,
    },
};
use gpui_kit::{App, AsyncApp, Context, SharedString, Task};
use serde_json::{Value, json};

/// A folder as a workflow's documents name one.
pub fn place(location: &Location) -> Place {
    Place {
        computer_id: location.computer_id.to_string(),
        environment_id: location.environment_id.to_string(),
        execution_environment_id: location
            .execution_environment_id
            .as_ref()
            .map(ToString::to_string),
        path: location.path.to_string(),
    }
}

/// Where a new dynamic workflow runs: where the user chose beside the composer, else here, any other
/// computer going on with it while this one is away.
pub fn runs_on(cx: &App) -> DriverChoice {
    let chosen = cx.model().flows.read(cx).chosen_driver().cloned();
    chosen.unwrap_or_else(|| DriverChoice {
        preferred: here(cx).unwrap_or_default(),
        elsewhere: true,
        continue_on: None,
    })
}

fn orchestrator(settings: &ChatSettings) -> AgentChoice {
    AgentChoice {
        location: None,
        provider: settings.provider.id().into(),
        connection_id: settings.connection_id.clone().unwrap_or_default().into(),
        model: settings.model.to_string(),
        reasoning: settings.reasoning.to_string(),
        persistent: None,
    }
}

/// The name of a workflow its first message describes.
fn name_from(text: &str) -> String {
    let line = js::first_line(text);
    match js::length(line) {
        0 => "New workflow".into(),
        1..=60 => line.into(),
        _ => format!("{}…", js::head(line, 57).trim_end()),
    }
}

/// What writes a workflow or a run to the store.
type Makes = Box<dyn FnOnce(&mut Flows, &mut Context<Flows>) -> Task<Result<(), String>>>;

/// A workflow that is yet to be made, with what is known of it before: its chat can be saved first.
#[must_use = "it is made by `make`"]
pub struct Binding {
    pub begun: Begun,
    makes: Makes,
}

impl Binding {
    /// Its chat stays out of the user's lists from now on.
    fn new(begun: Begun, makes: Makes, cx: &mut App) -> Self {
        if let Some(chat) = &begun.chat {
            let flows = cx.model().flows.clone();
            flows.update(cx, |flows, cx| flows.own(chat, cx));
        }
        Self { begun, makes }
    }

    /// Makes the workflow, whose graph then shows beside its chat.
    pub fn make(self, cx: &mut App) -> Task<Result<(), String>> {
        let Self { begun, makes } = self;
        let flows = cx.model().flows.clone();
        let made = flows.update(cx, |flows, cx| makes(flows, cx));
        let flows = flows.downgrade();
        cx.spawn(async move |cx: &mut AsyncApp| {
            made.await?;
            let _ = flows.update(cx, |flows, cx| flows.binds(begun.chat.as_ref(), cx));
            Ok(())
        })
    }
}

/// See `workflows::bind`.
pub fn bind(scratch: &Scratch, text: &str, cx: &mut App) -> Result<Binding, String> {
    let flow = scratch.flow.clone().ok_or("This chat makes no workflow.")?;
    preferences::remember_kind(flow.mission, cx);
    if flow.mission {
        return Ok(bind_mission(scratch, text, cx));
    }
    let chat = new_id();
    let assistant = Assistant {
        conversation_id: chat.to_string(),
    };
    let (id, makes): (_, Makes) = match flow.id {
        Some(id) => {
            let of = id.clone();
            let change = move |definition: &mut Definition| {
                definition.assistant = Some(assistant.clone());
            };
            let makes = Box::new(move |flows: &mut Flows, cx: &mut Context<Flows>| {
                flows.change_definition(&of, change, cx)
            });
            (id, makes)
        }
        None => {
            let id = new_id();
            let now = format::iso(cx.model().clock.read(cx).now());
            let mut definition = new_definition(&name_from(text), user(cx), &now);
            definition.assistant = Some(assistant);
            let of = id.clone();
            let makes = Box::new(move |flows: &mut Flows, cx: &mut Context<Flows>| {
                flows.save_new(&of, definition, cx)
            });
            (id, makes)
        }
    };
    let begun = Begun {
        chat: Some(chat),
        instructions: prompts::assistant_instructions(&id).into(),
        run: None,
    };
    Ok(Binding::new(begun, makes, cx))
}

fn bind_mission(scratch: &Scratch, text: &str, cx: &mut App) -> Binding {
    let driver = runs_on(cx);
    let here = here(cx).filter(|here| driver.preferred == *here);
    let folder = scratch
        .location
        .as_ref()
        .filter(|location| location.has_folder());
    let mission = NewMission {
        title: String::new(),
        text: text.into(),
        location: folder.map(place),
        orchestrator: orchestrator(&scratch.settings),
        driver,
        actor: user(cx),
    };
    // Another computer starts its orchestrator's chat there.
    let chat = here.map(|here| (new_id(), here));
    let connection = scratch.settings.connection_id.clone();
    let of = chat.clone().map(|(chat, environment)| OrchestratorChat {
        conversation: chat.into(),
        environment,
        connection: connection.map(Into::into),
    });
    let run = new_id();
    let id = run.clone();
    let makes = Box::new(move |flows: &mut Flows, cx: &mut Context<Flows>| {
        flows.start_mission(&id, mission, of, cx)
    });
    let begun = Begun {
        chat: chat.map(|(chat, _)| chat),
        instructions: prompts::orchestrator_instructions().into(),
        run: Some(run.clone()),
    };
    Binding::new(begun, makes, cx)
}

/// Which kinds of workflow the chat `chat` can become, and whether it can now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Convertible {
    /// Its reply runs, or it is being made one.
    pub busy: bool,
    /// It runs on this computer, whose tools an orchestrator answers with.
    pub dynamic: bool,
}

/// See `workflows::convertible`.
pub fn convertible(chat: &str, cx: &App) -> Option<Convertible> {
    let model = cx.model();
    let (workspace, flows) = (model.workspace.read(cx), model.flows.read(cx));
    let row = workspace.row(chat)?;
    let capable = matches!(row.settings.provider, Provider::Claude | Provider::Codex);
    if !capable || flows.owns(chat) || flows.shown_in(chat).is_some() {
        return None;
    }
    let connection = row.settings.connection_id.as_deref();
    Some(Convertible {
        busy: row.running().is_some() || flows.converting(),
        dynamic: connection.is_some() && workspace.runs_here(connection),
    })
}

/// What the chat asked for last in its user's own words, which a dynamic workflow pursues.
fn asked_for(messages: &[crate::model::Message], row: &Row) -> String {
    let mut own = messages.iter().rev();
    let own = own.find(|message| message.role == Role::User && message.sent_by.is_none());
    let text = own.map(|message| message.text()).unwrap_or_default();
    match text.trim() {
        "" => row.title.to_string(),
        text => text.to_owned(),
    }
}

/// See `workflows::from_chat`.
pub fn from_chat(chat: &SharedString, dynamic: bool, cx: &mut App) {
    convert(chat, "", dynamic, cx);
}

/// The same for a static workflow that is called `name`, or as its chat without one.
pub fn convert(chat: &SharedString, name: &str, dynamic: bool, cx: &mut App) {
    if convertible(chat, cx).is_none_or(|can| can.busy || dynamic && !can.dynamic) {
        return;
    }
    let flows = cx.model().flows.clone();
    flows.update(cx, |flows, cx| flows.set_converting(true, cx));
    let made = match dynamic {
        true => orchestrate(chat, cx),
        false => assist(chat, name, cx),
    };
    let chat = chat.clone();
    cx.spawn(async move |cx: &mut AsyncApp| {
        let made = made.await;
        let sent = cx.update(|cx| {
            flows.update(cx, |flows, cx| flows.set_converting(false, cx));
            match made {
                Ok((of, instructions, message)) => {
                    flows.update(cx, |flows, cx| flows.binds(Some(&chat), cx));
                    add_instructions(&chat, &instructions, cx);
                    Some(send(&chat, message, dynamic.then_some(&of), cx))
                }
                Err(error) => {
                    tell(error, cx);
                    None
                }
            }
        });
        if let Some(sent) = sent
            && let Err(error) = sent.await
        {
            cx.update(|cx| tell(error, cx));
        }
    })
    .detach();
}

/// The workflow or run made, the instructions its chat gets, and the message it is sent first.
type Made = Task<Result<(SharedString, String, &'static str), String>>;

fn assist(chat: &SharedString, name: &str, cx: &mut App) -> Made {
    let title = cx.model().workspace.read(cx).row(chat);
    let title = title
        .map(|row| row.title.trim().to_owned())
        .unwrap_or_default();
    let mut names = [name.trim(), &*title].into_iter();
    let name = names.find(|name| !name.is_empty()).unwrap_or("New workflow");
    let now = format::iso(cx.model().clock.read(cx).now());
    let mut definition = new_definition(name, user(cx), &now);
    definition.assistant = Some(Assistant {
        conversation_id: chat.to_string(),
    });
    let id = new_id();
    let flows = cx.model().flows.clone();
    let saved = flows.update(cx, |flows, cx| flows.save_new(&id, definition, cx));
    cx.spawn(async move |_: &mut AsyncApp| {
        saved.await?;
        let instructions = prompts::assistant_instructions(&id);
        Ok((id, instructions, prompts::static_from_chat()))
    })
}

fn orchestrate(chat: &SharedString, cx: &mut App) -> Made {
    let model = cx.model().clone();
    let whole = model
        .workspace
        .update(cx, |workspace, cx| workspace.hold(chat, cx));
    let workspace = model.workspace.read(cx);
    let (Some(whole), Some(row)) = (whole, workspace.row(chat).cloned()) else {
        return Task::ready(Err("This chat is gone.".into()));
    };
    let Some(here) = here(cx) else {
        return Task::ready(Err("This computer is not known yet.".into()));
    };
    let settings = row.settings.clone();
    let folder = row
        .location
        .as_ref()
        .filter(|location| location.has_folder());
    let mission = NewMission {
        title: row.title.to_string(),
        text: asked_for(&whole.read(cx).messages, &row),
        location: folder.map(place),
        orchestrator: orchestrator(&settings),
        driver: DriverChoice {
            preferred: here.clone(),
            elsewhere: true,
            continue_on: None,
        },
        actor: user(cx),
    };
    let of = OrchestratorChat {
        conversation: chat.to_string(),
        environment: here,
        connection: settings.connection_id.map(Into::into),
    };
    let run = new_id();
    let started = model.flows.update(cx, |flows, cx| {
        flows.start_mission(&run, mission, Some(of), cx)
    });
    cx.spawn(async move |_: &mut AsyncApp| {
        started.await?;
        let instructions = prompts::orchestrator_instructions().to_owned();
        Ok((run, instructions, prompts::dynamic_from_chat()))
    })
}

fn add_instructions(chat: &SharedString, more: &str, cx: &mut App) {
    let workspace = cx.model().workspace.clone();
    workspace.update(cx, |workspace, cx| {
        workspace.change_chat(
            chat,
            |raw| {
                let settings = raw.entry("settings").or_insert_with(|| json!({}));
                let own = settings["instructions"].as_str().unwrap_or_default();
                let all: Vec<&str> = [own.trim(), more]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect();
                settings["instructions"] = all.join("\n\n").into();
            },
            cx,
        );
    });
}

/// Sends the chat a message the workflow writes: to the orchestrator of `run`, or to an assistant.
fn send(
    chat: &SharedString,
    text: &str,
    run: Option<&SharedString>,
    cx: &mut App,
) -> Task<Result<(), String>> {
    let model = cx.model().clone();
    let settings = model.workspace.read(cx).row(chat);
    let settings = settings.map(|row| row.settings.clone()).unwrap_or_default();
    let mut message = user_message(text);
    message.insert("sentBy".into(), "workflow".into());
    let letter = Letter {
        message: Some(Value::Object(message)),
        model_name: model_name(&settings, cx),
        mission: run.map(drives),
        assistant: run.is_none(),
        ..Letter::default()
    };
    let sent = model
        .replies
        .update(cx, |replies, cx| replies.send(chat, letter, cx));
    cx.spawn(async move |_: &mut AsyncApp| match sent.await? {
        Sent::Unkept { why } => Err(why),
        _ => Ok(()),
    })
}

/// What the picker calls a chat's model.
fn model_name(settings: &ChatSettings, cx: &mut App) -> SharedString {
    let accounts = cx.model().accounts.clone();
    let models = accounts.update(cx, |accounts, cx| {
        accounts.models(settings.provider, settings.connection_id.as_ref(), cx)
    });
    let chosen = models.iter().find(|model| model.id == settings.model);
    chosen.map_or_else(|| settings.model.clone(), |model| model.name.clone())
}

/// What a message to the orchestrator of `run` says it is.
fn drives(run: &SharedString) -> Value {
    json!({ "runId": run, "role": "orchestrator" })
}

/// Says in a message to a workflow's chat which run it drives or that it is a workflow's assistant,
/// for the tools its reply gets.
pub fn address(letter: &mut Letter, chat: &str, cx: &App) {
    let flows = cx.model().flows.read(cx);
    if letter.mission.is_none() {
        letter.mission = flows.mission_of(chat).map(drives);
    }
    letter.assistant |= flows.assists(chat);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_workflow_is_named_by_the_first_line_that_describes_it() {
        assert_eq!(
            name_from("\n  Review my pull requests \nevery hour"),
            "Review my pull requests"
        );
        assert_eq!(name_from("  \n "), "New workflow");
        let long = "a".repeat(80);
        assert_eq!(name_from(&long), format!("{}…", "a".repeat(57)));
    }
}
