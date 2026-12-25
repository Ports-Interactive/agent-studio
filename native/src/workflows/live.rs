//! What a workflow's graph and settings read of the app: how things are called, and what the chats of
//! a run do now.
use super::{
    graph::Chats,
    replies::{Part, said},
    words::Names,
};
use crate::{
    model::{
        ActivityStatus, Block, HasModel, Location, Message, Provider, Tool,
        folder_icons::FolderIcons,
        names::{model_name, selected_model_name},
        places::folder_name,
    },
    screens,
    work::{
        action::{Beside, action},
        outcome::Outcome,
    },
};
use gpui_kit::{App, SharedString};

pub struct Live<'a>(pub &'a App);

/// The computer an environment is on, as the pickers name it (`computerNameOf`).
pub fn computer_name(environment: &str, cx: &App) -> Option<SharedString> {
    let fleet = &cx.model().workspace.read(cx).settings().fleet;
    let place = fleet.environment(environment)?;
    let views = fleet.computer_views();
    let view = views.iter().find(|view| {
        let mut places = view.environments.iter();
        places.any(|place| place.id == environment)
    });
    Some(view.map_or_else(|| place.name.clone(), |view| view.name.clone()))
}

pub fn account_name(connection: &str, cx: &App) -> Option<SharedString> {
    let fleet = &cx.model().workspace.read(cx).settings().fleet;
    Some(fleet.account_of(connection)?.name.clone())
}

/// The folder a workflow's document names, as the window's own places are.
pub fn location(place: &agent_studio_core::sends::places::Place) -> Location {
    Location {
        computer_id: place.computer_id.clone().into(),
        environment_id: place.environment_id.clone().into(),
        execution_environment_id: place.execution_environment_id.clone().map(Into::into),
        path: place.path.clone().into(),
    }
}

impl Names for Live<'_> {
    fn computer(&self, environment: &str) -> Option<String> {
        if environment.is_empty() {
            return None;
        }
        let name = computer_name(environment, self.0);
        Some(name.map_or_else(|| "A computer".into(), Into::into))
    }

    fn account(&self, connection: &str) -> Option<String> {
        account_name(connection, self.0).map(Into::into)
    }

    fn workflow(&self, id: &str) -> Option<String> {
        let flows = self.0.model().flows.read(self.0);
        flows.summary(id).map(|summary| summary.title.clone())
    }

    fn is_here(&self, environment: &str) -> bool {
        let workspace = self.0.model().workspace.read(self.0);
        workspace
            .installation()
            .is_some_and(|here| here.id == environment)
    }

    fn model(&self, provider: Provider, id: &str) -> SharedString {
        if id.is_empty() {
            return provider.name().into();
        }
        let accounts = self.0.model().accounts.read(self.0);
        // What one account's CLI calls it, every other's does.
        let beside = || {
            let fleet = &self.0.model().workspace.read(self.0).settings().fleet;
            let mut connections = fleet.connections.iter();
            connections.find_map(|own| accounts.listed(provider, Some(&own.id)))
        };
        match accounts.listed(provider, None).or_else(beside) {
            Some(catalog) => selected_model_name(id, catalog),
            None => model_name(id),
        }
    }

    fn folder(
        &self,
        place: &agent_studio_core::sends::places::Place,
    ) -> Option<(Option<SharedString>, SharedString)> {
        let location = location(place);
        if !location.has_folder() {
            return None;
        }
        let settings = self.0.model().workspace.read(self.0).settings();
        let icons = FolderIcons::new(&settings.folder_icons);
        let name = folder_name(&location.path).to_owned();
        Some((icons.of(&location).cloned(), name.into()))
    }

    fn chat(&self, id: &str) -> Option<String> {
        let workspace = self.0.model().workspace.read(self.0);
        Some(workspace.row(id)?.title.to_string())
    }

    fn screen(&self, environment: &str, id: &str) -> Option<String> {
        let kept = screens::kept(environment, self.0).into_iter();
        let mut kept = kept.filter(|(own, _)| own == id);
        kept.next().map(|(_, title)| title.to_string())
    }
}

/// What a call that runs does now: its verb and what it acts on.
fn calls(tool: &Tool) -> SharedString {
    let said = action(tool, Outcome::Running, &Beside::default());
    match said.target {
        Some(target) => format!("{} {target}", said.verb).into(),
        None => said.verb,
    }
}

/// What a running reply does now, in a few words (`replyActivity`).
fn doing(reply: &Message) -> SharedString {
    if reply.awaits_answer() {
        return "Waiting for your answer".into();
    }
    for block in reply.blocks.iter().rev() {
        match block {
            Block::Activity(activity) => {
                let tool = activity
                    .tool
                    .as_ref()
                    .filter(|tool| tool.parent_id.is_none());
                let Some(tool) = tool else { continue };
                if tool.status != ActivityStatus::Running {
                    break;
                }
                return calls(tool);
            }
            Block::Reasoning(_) => return "Thinking".into(),
            Block::Markdown { text } if !text.trim().is_empty() => return "Writing".into(),
            Block::Markdown { .. } => {}
        }
    }
    "Working".into()
}

impl Live<'_> {
    /// Reads the newest message of a chat, with its work where the window follows its reply.
    fn newest<T>(&self, chat: &str, read: impl Fn(&Message) -> Option<T>) -> Option<T> {
        let workspace = self.0.model().workspace.read(self.0);
        if let Some(held) = workspace.held(chat)
            && let Some(message) = held.read(self.0).messages.last()
        {
            return read(message);
        }
        read(workspace.row(chat)?.last()?)
    }
}

impl Chats for Live<'_> {
    fn doing(&self, chat: &str) -> Option<SharedString> {
        self.newest(chat, |message| {
            let runs = message.is_reply() && message.is_running();
            runs.then(|| doing(message))
        })
    }

    fn asks(&self, chat: &str) -> bool {
        let asks = self.newest(chat, |message| {
            Some(message.is_reply() && message.awaits_answer())
        });
        asks == Some(true)
    }

    fn said(&self, chat: &str, message: &str) -> Option<String> {
        said(chat, Part::Reply(message.to_owned().into()), self.0)
    }

    fn last(&self, chat: &str) -> Option<String> {
        let last = self.newest(chat, |message| {
            (message.is_reply() && !message.is_running()).then(|| message.text())
        });
        last.filter(|text| !text.trim().is_empty())
    }
}
