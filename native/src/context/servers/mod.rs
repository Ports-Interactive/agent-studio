//! The MCPs tab (McpManagement.svelte): the MCP servers the selected CLI profile has, signing in to them
//! and out, adding one, and those of the live session. Reading them starts no sign-in: a sign-in is kept
//! only while its CLI waits for the browser and the tab shows, and its page, codes and answers are held
//! nowhere else.
mod view;

use super::{parts::entered, plugins::arguments};
use crate::{
    client::Host,
    model::{
        HasModel,
        sources::{Selection, Standing},
    },
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, SharedString, Task, Window,
    base::input::{InputState, TextareaState},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;

/// How often a sign-in under way is asked after, and after an answer that failed.
const POLLS: Duration = Duration::from_secs(2);
const TRIES: Duration = Duration::from_secs(3);
/// The server Agent Studio brings itself, which nobody signs in to.
const OWN: &str = "agent_studio";

/// What the CLI answered (`McpResult`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Answer {
    /// `complete`, `pending`, `failed` or `cancelled`.
    status: SharedString,
    message: SharedString,
    operation_id: Option<SharedString>,
    authorization_url: Option<SharedString>,
    callback_allowed: bool,
    servers: Vec<Live>,
}

/// A server as the live session has it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
struct Live {
    name: SharedString,
    #[serde(default)]
    status: Standing,
}

impl Answer {
    fn is_pending(&self) -> bool {
        self.status == "pending"
    }
}

struct Forms {
    name: Entity<InputState>,
    endpoint: Entity<InputState>,
    arguments: Entity<TextareaState>,
    session: Entity<TextareaState>,
    callback: Entity<InputState>,
}

pub struct Servers {
    selection: Selection,
    busy: bool,
    answer: Option<Answer>,
    error: Option<SharedString>,
    adding: bool,
    /// How a server to add is reached: `http`, `sse` or `stdio`.
    transport: SharedString,
    forms: Option<Forms>,
    /// The server whose saved sign-in is about to be cleared.
    leaving: Option<SharedString>,
    callback_open: bool,
    session_open: bool,
    /// The sign-in its CLI waits for, which goes with the tab.
    waits: Option<SharedString>,
    polls: Option<Task<()>>,
}

/// The CLI did what it was asked: the profile has other servers now, or one of them is signed in.
pub struct Done;

impl EventEmitter<Done> for Servers {}

impl Servers {
    pub fn new(selection: Selection, cx: &mut Context<Self>) -> Self {
        // A sign-in nobody sees any more ends with the tab.
        cx.on_release(|servers, cx| {
            if let Some(operation) = servers.waits.take() {
                Self::let_go(&servers.selection, operation, cx);
            }
        })
        .detach();
        Self {
            selection,
            busy: false,
            answer: None,
            error: None,
            adding: false,
            transport: "http".into(),
            forms: None,
            leaving: None,
            callback_open: false,
            session_open: false,
            waits: None,
            polls: None,
        }
    }

    /// Lets go of a sign-in nobody waits for any more. It is asked as it is made.
    fn let_go(selection: &Selection, operation: SharedString, cx: &mut App) {
        let model = cx.model().clone();
        let connection = selection.connection.as_deref();
        let host: Host = model.workspace.read(cx).host_of(connection);
        let cancel = json!({ "kind": "cancel", "operationId": operation });
        let arguments = arguments(selection, cancel);
        drop(model.client.at::<Value>(&host, "manage_mcp", arguments));
    }

    /// Has the CLI do `action`, unless it is one no CLI takes.
    fn act(&mut self, action: Value, cx: &mut Context<Self>) -> Result<(), SharedString> {
        let provider = self.selection.provider.id();
        let known = agent_studio_core::mcp::Action::deserialize(&action);
        let valid = known.map_err(|error| error.to_string());
        valid.and_then(|action| action.validate(provider))?;
        self.polls = None;
        self.busy = true;
        self.error = None;
        let model = cx.model().clone();
        let connection = self.selection.connection.as_deref();
        let host = model.workspace.read(cx).host_of(connection);
        let polling = action["kind"] == "poll";
        let arguments = arguments(&self.selection, action);
        let asked = model.client.at::<Answer>(&host, "manage_mcp", arguments);
        let selection = self.selection.clone();
        cx.spawn(async move |servers, cx| {
            let answer = asked.await;
            let kept = answer.clone();
            let heard = servers.update(cx, |servers, cx| servers.hear(answer, polling, cx));
            // The tab was left meanwhile: what it began goes with it.
            if heard.is_err()
                && let Ok(answer) = kept
                && let Some(operation) = answer.operation_id.clone()
                && answer.is_pending()
            {
                cx.update(|cx| Self::let_go(&selection, operation, cx));
            }
        })
        .detach();
        cx.notify();
        Ok(())
    }

    fn hear(&mut self, answer: Result<Answer, String>, polling: bool, cx: &mut Context<Self>) {
        self.busy = false;
        match answer {
            Ok(answer) => {
                self.waits = answer.operation_id.clone().filter(|_| answer.is_pending());
                match self.waits.clone() {
                    Some(operation) => self.poll_in(POLLS, operation, cx),
                    None if answer.status == "complete" => {
                        self.adding = false;
                        self.leaving = None;
                        cx.emit(Done);
                    }
                    None => {}
                }
                self.answer = Some(answer);
            }
            Err(error) => {
                self.error = Some(error.into());
                match self.waits.clone() {
                    Some(operation) if polling => {
                        Self::let_go(&self.selection, operation, cx);
                        self.waits = None;
                        self.answer = None;
                    }
                    Some(operation) => self.poll_in(TRIES, operation, cx),
                    None => {}
                }
            }
        }
        cx.notify();
    }

    fn poll_in(&mut self, after: Duration, operation: SharedString, cx: &mut Context<Self>) {
        self.polls = Some(cx.spawn(async move |servers, cx| {
            cx.background_executor().timer(after).await;
            let _ = servers.update(cx, |servers, cx| {
                // Held here it would end with the answer that sets the next.
                if let Some(polls) = servers.polls.take() {
                    polls.detach();
                }
                servers.ask(json!({ "kind": "poll", "operationId": operation }), cx);
            });
        }));
    }

    /// As `act`, saying what the CLI would not take.
    fn ask(&mut self, action: Value, cx: &mut Context<Self>) {
        if let Err(error) = self.act(action, cx) {
            self.error = Some(error);
            cx.notify();
        }
    }

    fn forms(&mut self, window: &mut Window, cx: &mut Context<Self>) -> &Forms {
        if self.forms.is_none() {
            let area =
                |text: &'static str, more: &'static str, window: &mut Window, cx: &mut App| {
                    cx.new(|cx| {
                        let area = TextareaState::new(window, cx).placeholder(more);
                        area.default_value(text)
                    })
                };
            let adds = |servers: &mut Self, _: &mut Window, cx: &mut Context<Self>| servers.add(cx);
            self.forms = Some(Forms {
                name: entered("", adds, window, cx),
                endpoint: entered("https://example.com/mcp", adds, window, cx),
                arguments: area("", "[\"-y\", \"my-mcp-server\"]", window, cx),
                session: area("{}", "", window, cx),
                callback: entered("", |servers, _, cx| servers.finish(cx), window, cx),
            });
            let callback = self.forms.as_ref().map(|forms| forms.callback.clone());
            if let Some(callback) = callback {
                callback.update(cx, |callback, cx| callback.set_masked(true, window, cx));
            }
        }
        self.forms.as_ref().expect("they were made")
    }

    /// Adds the server the form describes to the profile.
    fn add(&mut self, cx: &mut Context<Self>) {
        let Some(forms) = self.forms.as_ref().filter(|_| !self.is_held(cx)) else {
            return;
        };
        let text = |field: &Entity<InputState>| field.read(cx).value().to_string();
        let (name, endpoint) = (text(&forms.name), text(&forms.endpoint));
        let list = forms.arguments.read(cx).value().to_string();
        let server = match self.transport.as_ref() {
            "stdio" => {
                let list = if list.is_empty() { "[]" } else { &list };
                let list: Value = serde_json::from_str(list).unwrap_or_default();
                json!({ "type": "stdio", "command": endpoint, "args": list })
            }
            transport => json!({ "type": transport, "url": endpoint }),
        };
        let action = json!({ "kind": "add", "name": name, "server": server });
        if self.act(action, cx).is_err() {
            let error = "Enter a server name and valid endpoint, or a command with arguments as a JSON array.";
            self.error = Some(error.into());
            cx.notify();
        }
    }

    /// Gives the live session the servers the form describes.
    fn set_servers(&mut self, cx: &mut Context<Self>) {
        let Some(forms) = &self.forms else { return };
        let text = forms.session.read(cx).value();
        let servers: Value = serde_json::from_str(&text).unwrap_or_default();
        let action = json!({ "kind": "setServers", "servers": servers });
        if self.act(action, cx).is_err() {
            let error = "Enter named HTTP, SSE, or stdio server definitions. The agent_studio name is reserved.";
            self.error = Some(error.into());
            cx.notify();
        }
    }

    /// Ends a sign-in whose page could not come back to this computer by itself.
    fn finish(&mut self, cx: &mut Context<Self>) {
        let (Some(forms), Some(operation)) = (&self.forms, self.waits.clone()) else {
            return;
        };
        let callback = forms.callback.read(cx).value();
        if !self.busy && !callback.is_empty() {
            let action = json!({
                "kind": "callback", "operationId": operation, "callbackUrl": callback,
            });
            self.ask(action, cx);
        }
    }

    fn is_pending(&self) -> bool {
        self.answer.as_ref().is_some_and(Answer::is_pending)
    }

    fn is_running(&self, cx: &App) -> bool {
        super::inspector::is_running(self.selection.chat.as_deref(), cx)
    }

    /// Whether nothing of the servers can be changed now.
    fn is_held(&self, cx: &App) -> bool {
        self.busy || self.is_pending() || self.is_running(cx) || self.selection.connection.is_none()
    }
}
