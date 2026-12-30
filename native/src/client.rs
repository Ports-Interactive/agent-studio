//! The window's connection to the app's one interface API (the core's api.rs): calls by name, each
//! run on the core's runtime and awaited here, and the stream of what the app tells, heard on the
//! window's own thread by whatever subscribes to it (`Events`).
use agent_studio_core::{
    api::{self, Answer, Call, Connection, Input, Sink},
    app, panics, runtime,
};
use futures::{FutureExt, StreamExt, channel::mpsc, future::BoxFuture};
use gpui_kit::{App, AppContext as _, Entity, EventEmitter, SharedString};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, value::RawValue};
use std::sync::Arc;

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

/// Which computer a call goes to: this one, or another of the user's through the relay, by the
/// installation that runs there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Host {
    #[default]
    Here,
    Other(SharedString),
}

/// What the relay calls the calls other computers answer (`localCall` in src/lib/transport.ts).
pub(crate) fn asked_as(name: &str) -> Option<&'static str> {
    Some(match name {
        "list_models" => "models",
        "read_usage" => "usage",
        "manage_account" => "account",
        "generate_title" => "title",
        "generate_folder_icon" => "folderIcon",
        "list_folders" => "folders",
        "read_context" => "context",
        "search_mentions" => "mentions",
        "manage_mcp" => "mcp",
        "manage_plugins" => "plugins",
        "read_native_instructions" => "nativeInstructions",
        "read_live_output" => "liveOutput",
        "read_tool_output" => "toolOutput",
        "read_tool_output_image" => "toolOutputImage",
        "read_tool_output_model" => "toolOutputModel",
        "read_tool_output_model_views" => "toolOutputModelViews",
        "read_tool_output_table" => "toolOutputTable",
        "read_tool_output_document" => "toolOutputDocument",
        "read_tool_output_file" => "toolOutputFile",
        "answer_question" => "answer",
        "manage_elicitation" => "elicitation",
        "steer_run" => "steer",
        "manage_screen" => "screens",
        "manage_repository" => "repository",
        "manage_pulls" => "pulls",
        "manage_memories" => "memories",
        "manage_context_files" => "contextFiles",
        "read_project" => "project",
        "undo_files" => "undoFiles",
        "release_conversation" => "release",
        "stop_background_work" => "stopWork",
        "tell_sub_agent" => "tellAgent",
        "take_back_told" => "untellAgent",
        "sign_in" => "signIn",
        "sign_in_code" => "signInCode",
        _ => return None,
    })
}

/// The connection, for as long as any clone of it lives.
#[derive(Clone)]
pub struct Client {
    behind: Behind,
    events: Entity<Events>,
    /// The only calls it makes, for a check over a copy of the user's data.
    #[cfg(any(test, feature = "checks"))]
    only: Option<&'static [&'static str]>,
    /// Who answers the others.
    #[cfg(any(test, feature = "checks"))]
    others: Option<StandIn>,
}

/// Who answers the calls.
#[derive(Clone)]
enum Behind {
    App(Arc<Connection>),
    #[cfg(any(test, feature = "pictures", feature = "checks"))]
    StandIn(StandIn),
}

/// Answers calls in the app's place, for a test or a picture (model/staged.rs).
#[cfg(any(test, feature = "pictures", feature = "checks"))]
type StandIn = Arc<dyn Fn(Asked) -> BoxFuture<'static, Result<Value, String>> + Send + Sync>;

/// A call a stand-in answers.
#[cfg(any(test, feature = "pictures", feature = "checks"))]
pub struct Asked {
    pub name: String,
    pub arguments: Value,
    /// Where what it reports as it goes is told.
    pub sink: Option<Sink>,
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
            behind: Behind::App(Arc::new(connection)),
            events,
            #[cfg(any(test, feature = "checks"))]
            only: None,
            #[cfg(any(test, feature = "checks"))]
            others: None,
        }
    }

    /// A client no app stands behind, whose calls `answers` answers.
    #[cfg(any(test, feature = "pictures", feature = "checks"))]
    pub fn stand_in(
        answers: impl Fn(Asked) -> BoxFuture<'static, Result<Value, String>> + Send + Sync + 'static,
        cx: &mut App,
    ) -> Self {
        Self {
            behind: Behind::StandIn(Arc::new(answers)),
            events: cx.new(|_| Events),
            #[cfg(any(test, feature = "checks"))]
            only: None,
            #[cfg(any(test, feature = "checks"))]
            others: None,
        }
    }

    /// Refuses every call but `calls`. An app over a copy of the user's data would otherwise look at
    /// their accounts, for which it makes profiles that link into the real ones.
    #[cfg(any(test, feature = "checks"))]
    pub fn only(mut self, calls: &'static [&'static str]) -> Self {
        self.only = Some(calls);
        self
    }

    /// Has the stand-in behind `other` answer the calls it refuses.
    #[cfg(any(test, feature = "checks"))]
    pub fn others(mut self, other: &Client) -> Self {
        if let Behind::StandIn(answers) = &other.behind {
            self.others = Some(answers.clone());
        }
        self
    }

    /// Tells the window's parts what an app would.
    #[cfg(any(test, feature = "pictures", feature = "checks"))]
    pub fn tell(&self, event: &str, payload: &Value, cx: &mut App) {
        let payload = RawValue::from_string(payload.to_string()).expect("it is JSON");
        let told = Told {
            event: event.into(),
            payload: payload.into(),
        };
        self.events.update(cx, |_, cx| cx.emit(told));
    }

    pub fn events(&self) -> &Entity<Events> {
        &self.events
    }

    /// The app, but where a stand-in answers.
    pub fn core(&self) -> Option<&app::App> {
        match &self.behind {
            Behind::App(connection) => Some(connection.app()),
            #[cfg(any(test, feature = "pictures", feature = "checks"))]
            Behind::StandIn(_) => None,
        }
    }

    /// Makes the call `name` with `arguments`, named as JavaScript names them, and answers what it
    /// answers. It runs to its end even when nothing awaits the answer any more.
    pub fn call<T: DeserializeOwned + Send + 'static>(
        &self,
        name: &str,
        arguments: impl Serialize,
    ) -> BoxFuture<'static, Result<T, String>> {
        self.make(name, arguments, None)
    }

    /// As `call`, on the computer `host`.
    pub fn at<T: DeserializeOwned + Send + 'static>(
        &self,
        host: &Host,
        name: &str,
        arguments: impl Serialize,
    ) -> BoxFuture<'static, Result<T, String>> {
        let Host::Other(computer) = host else {
            return self.make(name, arguments, None);
        };
        let Some(method) = asked_as(name) else {
            let error = format!("Another computer does not answer {name}.");
            return futures::future::ready(Err(error)).boxed();
        };
        let args = serde_json::to_value(arguments).unwrap_or(Value::Null);
        let asked = serde_json::json!({ "computer": computer, "method": method, "args": args });
        self.make("ask_computer", asked, None)
    }

    /// As `call`, with what it reports as it goes told to `sink`.
    pub fn follow<T: DeserializeOwned + Send + 'static>(
        &self,
        name: &str,
        arguments: impl Serialize,
        sink: Sink,
    ) -> BoxFuture<'static, Result<T, String>> {
        self.make(name, arguments, Some(sink))
    }

    /// As `call`, for one that answers a file.
    pub fn read(
        &self,
        name: &str,
        arguments: impl Serialize,
    ) -> BoxFuture<'static, Result<Vec<u8>, String>> {
        self.run(name, arguments, None, |answer| {
            Ok(match answer {
                // A stand-in answers a file as the list of its bytes.
                #[cfg(any(test, feature = "pictures", feature = "checks"))]
                Answer::Json(text) if text.starts_with('[') => {
                    serde_json::from_str(&text).unwrap_or_else(|_| text.into_bytes())
                }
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
    ) -> BoxFuture<'static, Result<T, String>> {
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
    ) -> BoxFuture<'static, Result<T, String>> {
        let arguments = serde_json::to_value(arguments).unwrap_or(Value::Null);
        self.ask(name, Input::Json(arguments), sink, read)
    }

    /// Makes the call `name` with `bytes` as they are: the JSON of its arguments, or a file.
    pub fn send<T: DeserializeOwned + Send + 'static>(
        &self,
        name: &str,
        bytes: Vec<u8>,
    ) -> BoxFuture<'static, Result<T, String>> {
        let named = name.to_owned();
        self.ask(name, Input::Bytes(bytes), None, move |answer| {
            read(&answer).map_err(|error| format!("{named} answered something else: {error}"))
        })
    }

    fn ask<T: Send + 'static>(
        &self,
        name: &str,
        input: Input,
        sink: Option<Sink>,
        read: impl FnOnce(Answer) -> Result<T, String> + Send + 'static,
    ) -> BoxFuture<'static, Result<T, String>> {
        #[cfg(any(test, feature = "checks"))]
        if self.only.is_some_and(|only| !only.contains(&name)) {
            if let Some(others) = &self.others {
                return ask_stand_in(others, name, input, sink, read);
            }
            let refused = format!("This check makes no call of {name}.");
            return futures::future::ready(Err(refused)).boxed();
        }
        let connection = match &self.behind {
            Behind::App(connection) => connection.clone(),
            #[cfg(any(test, feature = "pictures", feature = "checks"))]
            Behind::StandIn(answers) => return ask_stand_in(answers, name, input, sink, read),
        };
        let mut call = Call::new(name, input);
        if let Some(sink) = sink {
            call = call.with_sink(sink);
        }
        let work = runtime::spawn(panics::caught(
            async move { read(connection.call(call).await?) },
        ));
        async move { work.await.map_err(|error| error.to_string())? }.boxed()
    }
}

#[cfg(any(test, feature = "pictures", feature = "checks"))]
fn ask_stand_in<T: Send + 'static>(
    answers: &StandIn,
    name: &str,
    input: Input,
    sink: Option<Sink>,
    read: impl FnOnce(Answer) -> Result<T, String> + Send + 'static,
) -> BoxFuture<'static, Result<T, String>> {
    let arguments = match input {
        Input::Json(arguments) => arguments,
        // What is no JSON is told by the hash the app keeps an image by.
        Input::Bytes(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            let hash = agent_studio_core::chat_images::hash(&bytes);
            serde_json::json!({ "hash": hash })
        }),
    };
    let answer = answers(Asked {
        name: name.to_owned(),
        arguments,
        sink,
    });
    async move { read(Answer::Json(answer.await?.to_string())) }.boxed()
}

/// An answer as `T`: an answer of nothing reads as JSON's `null`.
fn read<T: DeserializeOwned>(answer: &Answer) -> serde_json::Result<T> {
    match answer {
        Answer::Json(text) => serde_json::from_str(text),
        Answer::Bytes(bytes) => serde_json::from_slice(bytes),
    }
}
