//! The window's connection to the app's one interface API (the core's api.rs): calls by name, each
//! run on the core's runtime and awaited here, and the stream of what the app tells, heard on the
//! window's own thread by whatever subscribes to it (`Events`).
use agent_studio_core::{
    api::{self, Answer, Call, Connection, Input, Sink},
    app, panics, runtime,
};
use futures::{StreamExt, channel::mpsc};
use gpui_kit::{App, AppContext as _, Entity, EventEmitter};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, value::RawValue};
use std::{future::Future, sync::Arc};

/// Something the app told the interfaces that listen (`api::EVENTS`).
#[derive(Clone, Debug)]
pub struct Told {
    pub event: Arc<str>,
    pub payload: Arc<RawValue>,
}

impl Told {
    /// What came with it, or none when it is no `T`.
    pub fn read<T: DeserializeOwned>(&self) -> Option<T> {
        serde_json::from_str(self.payload.get()).ok()
    }
}

/// Where the window's own parts hear what the app tells: `cx.subscribe(&client.events(), …)`.
pub struct Events;

impl EventEmitter<Told> for Events {}

/// The connection, for as long as any clone of it lives.
#[derive(Clone)]
pub struct Client {
    connection: Arc<Connection>,
    events: Entity<Events>,
}

impl Client {
    /// Connects the window, which hears what the app tells from now on.
    pub fn connect(core: &app::App, cx: &mut App) -> Self {
        let (told, mut heard) = mpsc::unbounded::<Told>();
        let connection = api::connect(
            core,
            Arc::new(move |event: &str, payload: &RawValue| {
                let told_now = Told {
                    event: event.into(),
                    payload: payload.to_owned().into(),
                };
                told.unbounded_send(told_now)
                    .map_err(|_| "The window has closed.".into())
            }),
        );
        let events = cx.new(|_| Events);
        let hearing = events.downgrade();
        cx.spawn(async move |cx| {
            while let Some(told) = heard.next().await {
                if hearing.update(cx, |_, cx| cx.emit(told)).is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            connection: Arc::new(connection),
            events,
        }
    }

    pub fn events(&self) -> &Entity<Events> {
        &self.events
    }

    pub fn core(&self) -> &app::App {
        self.connection.app()
    }

    /// Makes the call `name` with `arguments`, named as JavaScript names them, and answers what it
    /// answers. It runs to its end even when nothing awaits the answer any more.
    pub fn call<T: DeserializeOwned + Send + 'static>(
        &self,
        name: &str,
        arguments: impl Serialize,
    ) -> impl Future<Output = Result<T, String>> + Send + 'static {
        self.make(name, arguments, None)
    }

    /// As `call`, with what it reports as it goes told to `sink`.
    pub fn follow<T: DeserializeOwned + Send + 'static>(
        &self,
        name: &str,
        arguments: impl Serialize,
        sink: Sink,
    ) -> impl Future<Output = Result<T, String>> + Send + 'static {
        self.make(name, arguments, Some(sink))
    }

    /// As `call`, for one that answers a file.
    pub fn read(
        &self,
        name: &str,
        arguments: impl Serialize,
    ) -> impl Future<Output = Result<Vec<u8>, String>> + Send + 'static {
        self.run(name, arguments, None, |answer| {
            Ok(match answer {
                Answer::Json(text) => text.into_bytes(),
                Answer::Bytes(bytes) => bytes,
            })
        })
    }

    fn make<T: DeserializeOwned + Send + 'static>(
        &self,
        name: &str,
        arguments: impl Serialize,
        sink: Option<Sink>,
    ) -> impl Future<Output = Result<T, String>> + Send + 'static {
        let named = name.to_owned();
        self.run(name, arguments, sink, move |answer| {
            read(&answer).map_err(|error| format!("{named} answered something else: {error}"))
        })
    }

    fn run<T: Send + 'static>(
        &self,
        name: &str,
        arguments: impl Serialize,
        sink: Option<Sink>,
        // A large answer is read off the window's thread.
        read: impl FnOnce(Answer) -> Result<T, String> + Send + 'static,
    ) -> impl Future<Output = Result<T, String>> + Send + 'static {
        let arguments = serde_json::to_value(arguments).unwrap_or(Value::Null);
        let mut call = Call::new(name, Input::Json(arguments));
        if let Some(sink) = sink {
            call = call.with_sink(sink);
        }
        let connection = self.connection.clone();
        let work = runtime::spawn(panics::caught(
            async move { read(connection.call(call).await?) },
        ));
        async move { work.await.map_err(|error| error.to_string())? }
    }
}

/// An answer as `T`: an answer of nothing reads as JSON's `null`.
fn read<T: DeserializeOwned>(answer: &Answer) -> serde_json::Result<T> {
    match answer {
        Answer::Json(text) => serde_json::from_str(text),
        Answer::Bytes(bytes) => serde_json::from_slice(bytes),
    }
}
