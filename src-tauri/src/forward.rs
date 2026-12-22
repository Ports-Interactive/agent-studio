//! The page's calls, through the app's one interface API (core/src/api.rs, docs/RUST-MIGRATION.md
//! ticket 11). The window keeps a command only for what only a window has, and hands every other
//! call the page makes to the API, by the name the page gives it, as the page sent it: its arguments
//! as JSON or the bytes of their JSON (sent.rs), its `onEvent` channel as the sink of what it
//! reports, and its name for the call (calls.rs), so a copy Tauri sends again runs nothing twice.
//! The answer goes back as JSON or as bytes. What the app tells reaches the page as Tauri events of
//! the same names, since the window listens to the API for it (`connect`).
//!
//! The handler runs on the window thread, inside WebView2's request handler: it only spawns the
//! call, whose arguments are copied and read on the app's runtime, where the call runs.
use crate::interface::CoreExt;
use agent_studio_core::api::{self, Answer, Call, Connection, Input, Sink};
use serde_json::{value::RawValue, Value};
use std::{str::FromStr, sync::Arc};
use tauri::{
    ipc::{Channel, Invoke, InvokeBody, InvokeError, InvokeResponseBody, JavaScriptChannelId},
    AppHandle, Emitter, Manager, Runtime, Webview,
};

/// The window's connection to the API, for the app's life: the window rebuilt after WebView2 failed
/// and each reloaded page are the same interface to it, whose pages come and go.
pub struct Window(Connection);

impl Window {
    /// Its page loaded again (api.rs): what the old page followed waits for the new one.
    pub fn reloaded(&self) {
        self.0.reloaded();
    }
}

/// Connects the window to the API: what the app tells reaches its page as Tauri events.
pub fn connect(app: &AppHandle) -> Window {
    let handle = app.clone();
    let listener: agent_studio_core::app::Listener =
        Arc::new(move |event: &str, payload: &RawValue| {
            handle
                .emit(event, payload)
                .map_err(|error| error.to_string())
        });
    Window(api::connect(app.core(), listener))
}

/// The page's calls: those the API takes go to it, and the rest to the window's own commands
/// (`own`), which answer that they know none they do not.
pub fn handler<R: Runtime>(
    own: impl Fn(Invoke<R>) -> bool + Send + Sync + 'static,
) -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    move |invoke| {
        if !api::knows(invoke.message.command()) {
            return own(invoke);
        }
        forward(invoke);
        true
    }
}

/// Hands one call to the API and answers the page with what it answers.
fn forward<R: Runtime>(invoke: Invoke<R>) {
    let Invoke {
        message, resolver, ..
    } = invoke;
    resolver.respond_async_serialized(Box::pin(async move {
        let webview = message.webview();
        let Some(window) = webview.try_state::<Window>() else {
            return Err(InvokeError::from("The window has not started."));
        };
        let name = message.command().to_owned();
        let (input, channel) = match message.payload() {
            InvokeBody::Raw(bytes) => (Input::Bytes(bytes.clone()), None),
            InvokeBody::Json(value) => (Input::Json(value.clone()), channel(value, &webview)),
        };
        let mut call = Call::new(name, input);
        if let Some(id) = message
            .headers()
            .get(crate::calls::HEADER)
            .and_then(|value| value.to_str().ok())
        {
            call = call.named(id);
        }
        if let Some(channel) = &channel {
            call = call.with_sink(sink(channel.clone()));
        }
        let answer = window.0.call(call).await;
        // A copy of a call that reports keeps its own handle on the page's channel, which ends
        // the channel in the page when it goes: each is kept until its call has answered.
        drop(channel);
        match answer {
            Ok(Answer::Json(text)) => Ok(InvokeResponseBody::Json(text)),
            Ok(Answer::Bytes(bytes)) => Ok(InvokeResponseBody::Raw(bytes)),
            Err(error) => Err(InvokeError::from(error)),
        }
    }));
}

/// The page's channel for what a call reports, which it names in `onEvent`.
fn channel<R: Runtime>(
    arguments: &Value,
    webview: &Webview<R>,
) -> Option<Channel<InvokeResponseBody>> {
    let id = arguments.get("onEvent")?.as_str()?;
    let id = JavaScriptChannelId::from_str(id).ok()?;
    Some(id.channel_on(webview.clone()))
}

/// Each message a call reports, sent through the page's channel as the JSON it is.
fn sink(channel: Channel<InvokeResponseBody>) -> Sink {
    Arc::new(move |message: Box<RawValue>| {
        channel
            .send(InvokeResponseBody::Json(message.get().to_owned()))
            .map_err(|error| error.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window's own commands are those `surface.json` beside this file lists, and no call of
    /// the API: a call the page makes goes to one or the other, never both.
    #[test]
    fn the_window_keeps_only_its_own_commands() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let surface: Value =
            serde_json::from_str(&std::fs::read_to_string(folder.join("surface.json")).unwrap())
                .unwrap();
        let declared: Vec<String> = surface["calls"]
            .as_array()
            .unwrap()
            .iter()
            .map(|name| name.as_str().unwrap().to_owned())
            .collect();
        let lib = std::fs::read_to_string(folder.join("lib.rs")).unwrap();
        let list = lib
            .split("tauri::generate_handler![")
            .nth(1)
            .and_then(|rest| rest.split(']').next())
            .unwrap();
        let mut registered: Vec<String> = list
            .split(',')
            .map(|entry| entry.trim().rsplit("::").next().unwrap().to_owned())
            .filter(|name| !name.is_empty())
            .collect();
        registered.sort();
        assert_eq!(registered, declared);
        for name in &registered {
            assert!(!api::knows(name), "{name} is the API's and the window's");
        }
    }
}
