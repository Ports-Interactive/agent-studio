//! What a workflow's graph and settings read of the app: how things are called, and what the chats of
//! a run do now.
use super::{cards::Chats, words::Names};
use crate::{
    model::{ActivityStatus, Block, HasModel, Message, Tool},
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

    fn title(&self, chat: &str) -> Option<SharedString> {
        let workspace = self.0.model().workspace.read(self.0);
        Some(workspace.row(chat)?.title.clone())
    }
}
