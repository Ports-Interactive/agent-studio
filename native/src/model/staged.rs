//! An app a test or a picture plays: its workspace, answers to its calls, and replies whose events
//! are said by hand. It keeps to what the window sees of the core, whose own tests cover the rest.
use super::Model;
use crate::{
    client::{Asked, Client},
    format,
};
use agent_studio_core::api::Sink;
use futures::{
    FutureExt,
    channel::oneshot,
    future::{BoxFuture, Shared},
};
use gpui_kit::App;
use serde_json::{Map, Value, json, value::RawValue};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard},
};

type Answering = Arc<dyn Fn(&Value) -> Result<Value, String> + Send + Sync>;
type InTime = Arc<dyn Fn(&Value) -> BoxFuture<'static, Result<Value, String>> + Send + Sync>;

#[derive(Default)]
struct Stage {
    /// As an export holds it: the settings beside `conversations`.
    workspace: Value,
    /// How its accounts stand, as `Accounts::stage` reads them.
    accounts: Value,
    calls: Vec<(String, Value)>,
    answers: HashMap<String, Answering>,
    /// Those that may wait for something.
    in_time: HashMap<String, InTime>,
    /// The calls that wait for the test to answer them, by their names.
    held: HashMap<String, VecDeque<Held>>,
    runs: HashMap<String, Run>,
    /// The time its clock stands at, for what it reads by itself.
    now: Option<format::Millis>,
    /// What every call waits for, while the test has the app answer none.
    silence: Option<(oneshot::Sender<()>, Silence)>,
}

type Silence = Shared<oneshot::Receiver<()>>;

struct Held {
    arguments: Value,
    sink: Option<Sink>,
    answer: oneshot::Sender<Result<Value, String>>,
}

struct Run {
    sink: Option<Sink>,
    end: Option<oneshot::Sender<Result<Value, String>>>,
    seq: u64,
}

#[derive(Clone, Default)]
pub struct Staged(Arc<Mutex<Stage>>);

impl Staged {
    /// An app that holds `workspace`.
    pub fn new(workspace: Value) -> Self {
        let staged = Self::default();
        let mut stage = staged.lock();
        stage.accounts = workspace["accounts"].clone();
        stage.workspace = workspace;
        drop(stage);
        staged
    }

    fn lock(&self) -> MutexGuard<'_, Stage> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Answers the call `name` so from now on.
    pub fn answers(
        &self,
        name: &str,
        answer: impl Fn(&Value) -> Result<Value, String> + Send + Sync + 'static,
    ) {
        let mut stage = self.lock();
        stage.held.remove(name);
        stage.answers.insert(name.into(), Arc::new(answer));
    }

    /// Has the other computers of a picture answer as this one does.
    pub fn answers_for_others(&self) {
        // It answers for as long as the app is there, and keeps nothing of it after.
        let stage = Arc::downgrade(&self.0);
        self.answers_in_time("ask_computer", move |asked| {
            let gone = || futures::future::ready(Err("The app is gone.".to_owned())).boxed();
            let Some(stage) = stage.upgrade().map(Self) else {
                return gone();
            };
            let method = asked["method"].as_str().filter(|method| !method.is_empty());
            let is_it = |name: &str| method.is_some() && crate::client::asked_as(name) == method;
            let stage = stage.lock();
            let known = stage.answers.iter().find(|(name, _)| is_it(name));
            let known = known.map(|(_, answer)| answer.clone());
            let timely = stage.in_time.iter().find(|(name, _)| is_it(name));
            let timely = timely.map(|(_, answer)| answer.clone());
            drop(stage);
            let args = &asked["args"];
            match (timely, known) {
                (Some(answer), _) => answer(args),
                (None, Some(answer)) => futures::future::ready(answer(args)).boxed(),
                (None, None) => {
                    let refused = Err("That computer does not answer it.".to_owned());
                    futures::future::ready(refused).boxed()
                }
            }
        });
    }

    /// Answers the call `name` as the stage does by itself again.
    pub fn recovers(&self, name: &str) {
        self.lock().answers.remove(name);
    }

    /// Leaves each call of `name` waiting from now on, until `release` answers it.
    pub fn holds(&self, name: &str) {
        self.lock().held.entry(name.into()).or_default();
    }

    /// Answers the call of `name` that has waited longest.
    pub fn release(&self, name: &str, answer: Result<Value, String>) {
        let mut stage = self.lock();
        let held = stage.held.get_mut(name).and_then(VecDeque::pop_front);
        let _ = held.expect("no such call waits").answer.send(answer);
    }

    /// Tells what the call of `name` that has waited longest reports as it goes.
    pub fn reports(&self, name: &str, news: Value) {
        let stage = self.lock();
        let held = stage.held.get(name).and_then(VecDeque::front);
        let sink = held.and_then(|held| held.sink.as_ref());
        let news = RawValue::from_string(news.to_string()).expect("it is JSON");
        sink.expect("nobody follows that call")(news).expect("the window hears it");
    }

    /// Refuses every call that waits. Each holds the app until it is answered, and the app what is to answer it.
    #[cfg(test)]
    pub fn refuses_all(&self) {
        self.speaks();
        let held = std::mem::take(&mut self.lock().held);
        drop(held);
    }

    /// Answers the calls of `name` that wait as `answers` said it does, and leaves none waiting any
    /// more.
    pub fn lets_go(&self, name: &str) {
        let mut stage = self.lock();
        let held = stage.held.remove(name).unwrap_or_default();
        let answering = stage.answers.get(name).cloned();
        drop(stage);
        let answering = answering.expect("the test says what it answers");
        for held in held {
            let _ = held.answer.send(answering(&held.arguments));
        }
    }

    /// Answers `name` as the stage itself does again, the calls of it that wait among them.
    pub fn goes_on(&self, name: &str) {
        let mut stage = self.lock();
        stage.answers.remove(name);
        stage.in_time.remove(name);
        let held = stage.held.remove(name).unwrap_or_default();
        drop(stage);
        for Held {
            arguments,
            sink,
            answer,
        } in held
        {
            let name = name.to_owned();
            let answered = self.itself(Asked {
                name,
                arguments,
                sink,
            });
            let _ = answer.send(answered.now_or_never().expect("it answers at once"));
        }
    }

    /// Answers the call `name` with what `answer` comes to, which may wait for something.
    pub fn answers_in_time(
        &self,
        name: &str,
        answer: impl Fn(&Value) -> BoxFuture<'static, Result<Value, String>> + Send + Sync + 'static,
    ) {
        self.lock().in_time.insert(name.into(), Arc::new(answer));
    }

    /// The arguments of each call of `name` so far.
    pub fn asked(&self, name: &str) -> Vec<Value> {
        let stage = self.lock();
        let calls = stage.calls.iter().filter(|(called, _)| called == name);
        calls.map(|(_, arguments)| arguments.clone()).collect()
    }

    /// The chat `id` as this app holds it.
    pub fn chat(&self, id: &str) -> Option<Value> {
        let stage = self.lock();
        let chats = stage.workspace["conversations"].as_array()?;
        chats.iter().find(|chat| chat["id"] == id).cloned()
    }

    /// The workspace beside its chats, as this app holds it.
    pub fn settings(&self) -> Value {
        self.lock().workspace.clone()
    }

    pub fn client(&self, cx: &mut App) -> Client {
        let staged = self.clone();
        Client::stand_in(move |asked| staged.answer(asked), cx)
    }

    /// The reply of `run` reports these events.
    pub fn says(&self, run: &str, events: Vec<Value>) {
        let mut stage = self.lock();
        let run = stage.runs.get_mut(run).expect("nobody follows that reply");
        run.seq += events.len() as u64;
        let delivery = json!({ "events": events, "seq": run.seq });
        let delivery = RawValue::from_string(delivery.to_string()).expect("it is JSON");
        if let Some(sink) = &run.sink {
            sink(delivery).expect("the window hears it");
        }
    }

    /// The app has recorded `fields` of the reply of `run`, as it does what one reports.
    pub fn records(&self, run: &str, fields: Value) {
        let mut stage = self.lock();
        let fields = fields.as_object().cloned().unwrap_or_default();
        for chat in chats(&mut stage.workspace) {
            let messages = chat["messages"].as_array_mut().into_iter().flatten();
            for message in messages.filter(|message| message["runId"] == run) {
                let message = message.as_object_mut().expect("a message has fields");
                message.extend(fields.clone());
            }
        }
    }

    /// The app holds the chat `id` as `chat` from now on, as what another device did of it came here.
    pub fn saves(&self, id: &str, chat: Value) {
        let mut stage = self.lock();
        let mut own = chats(&mut stage.workspace).iter_mut();
        *own.find(|own| own["id"] == id).expect("the app has it") = chat;
    }

    /// The app holds `chat` from now on, whether it had it before or not.
    #[cfg(test)]
    pub fn holds_chat(&self, chat: Value) {
        let mut stage = self.lock();
        let all = chats(&mut stage.workspace);
        match all.iter_mut().find(|own| own["id"] == chat["id"]) {
            Some(own) => *own = chat,
            None => all.push(chat),
        }
    }

    /// The reply of `run` cannot go on, for the reason `why`.
    pub fn fails(&self, run: &str, why: &str) {
        let run = self.lock().runs.remove(run);
        if let Some(end) = run.and_then(|run| run.end) {
            let _ = end.send(Err(why.into()));
        }
    }

    /// The reply of `run` ends, in the chat as this app holds it too.
    pub fn ends(&self, run: &str, status: &str) {
        let mut stage = self.lock();
        let now = stage.now.unwrap_or_else(format::now);
        for chat in chats(&mut stage.workspace) {
            let messages = chat["messages"].as_array_mut().into_iter().flatten();
            for message in messages.filter(|message| message["runId"] == run) {
                message["status"] = status.into();
                // The app saves how long it took with its end (`reply_record::apply::end`).
                if message["durationMs"].is_null() {
                    let began = message["createdAt"].as_str().and_then(format::parse);
                    let took = began.map_or(0, |began| (now - began).max(0));
                    message["durationMs"] = took.into();
                }
            }
        }
        let run = stage.runs.remove(run).expect("nobody follows that reply");
        if let Some(end) = run.end {
            let _ = end.send(Ok(status.into()));
        }
    }

    /// Has the app answer nothing from now on, until `speaks`: what the window shows by then it knew by itself.
    #[cfg(test)]
    pub fn is_silent(&self) {
        let (speaks, silence) = oneshot::channel();
        self.lock().silence = Some((speaks, silence.shared()));
    }

    /// Has it answer again, those calls first that waited.
    #[cfg(test)]
    pub fn speaks(&self) {
        let silence = self.lock().silence.take();
        if let Some((speaks, _)) = silence {
            let _ = speaks.send(());
        }
    }

    fn answer(&self, asked: Asked) -> BoxFuture<'static, Result<Value, String>> {
        let silence = self.lock().silence.as_ref().map(|(_, own)| own.clone());
        match silence {
            None => self.answers_now(asked),
            Some(silence) => {
                let staged = self.clone();
                async move {
                    let _ = silence.await;
                    staged.answers_now(asked).await
                }
                .boxed()
            }
        }
    }

    fn answers_now(&self, asked: Asked) -> BoxFuture<'static, Result<Value, String>> {
        let Asked {
            name,
            arguments,
            sink,
        } = asked;
        let mut stage = self.lock();
        stage.calls.push((name.clone(), arguments.clone()));
        if let Some(answer) = stage.in_time.get(&name).cloned() {
            drop(stage);
            return answer(&arguments);
        }
        if let Some(held) = stage.held.get_mut(&name) {
            let (answer, answered) = oneshot::channel();
            held.push_back(Held {
                arguments,
                sink,
                answer,
            });
            return async move {
                answered
                    .await
                    .unwrap_or_else(|_| Err("It was let go.".into()))
            }
            .boxed();
        }
        if let Some(answer) = stage.answers.get(&name).cloned() {
            drop(stage);
            return futures::future::ready(answer(&arguments)).boxed();
        }
        drop(stage);
        self.itself(Asked {
            name,
            arguments,
            sink,
        })
    }

    /// What the stage answers by itself.
    fn itself(&self, asked: Asked) -> BoxFuture<'static, Result<Value, String>> {
        let Asked {
            name,
            arguments,
            sink,
        } = asked;
        let mut stage = self.lock();
        if name == "follow_run" {
            let (end, ended) = oneshot::channel();
            let run = arguments["runId"].as_str().unwrap_or_default().to_owned();
            let followed = Run {
                sink,
                end: Some(end),
                seq: 0,
            };
            stage.runs.insert(run, followed);
            return async move { ended.await.unwrap_or_else(|_| Err("It was let go.".into())) }
                .boxed();
        }
        let answer = match name.as_str() {
            "change_workspace" => {
                stage.change(&arguments);
                Ok(json!(0))
            }
            "adopt_chats" => Ok(stage.adopt(&arguments)),
            "read_saved_chats" => {
                let ids = arguments["ids"].as_array().cloned().unwrap_or_default();
                let read = ids.iter().map(|id| stage.find(id));
                Ok(read.collect())
            }
            "send_message" => Ok(stage.send(&arguments["ask"])),
            "get_installation" => Ok(stage.workspace["installation"].clone()),
            "live_runs" | "sign_ins" | "background_work" | "work_for_devices" => Ok(json!([])),
            "load_drafts" | "save_drafts" => Ok(Value::Null),
            "detect_providers" => Ok(match &stage.accounts["clis"] {
                Value::Null => json!([]),
                clis => clis.clone(),
            }),
            // One whose models the stage does not name lists none.
            "list_models" => Ok(stage.of_account("models", &arguments).unwrap_or_default()),
            "discover_wsl" => Ok(match &stage.accounts["wsl"] {
                Value::Null => json!({ "distributions": [], "warning": null }),
                found => found.clone(),
            }),
            // Where the stage says nothing of an environment's CLIs, nothing is found out of them.
            "inspect_environment_clis" => {
                let environment = arguments["environmentId"].as_str().unwrap_or_default();
                let known = stage.accounts["inventories"].get(environment);
                known
                    .cloned()
                    .ok_or_else(|| "The stage lists no CLIs there.".into())
            }
            // The other computers as `Accounts::stage` had them, which each look finds again.
            "relay_devices" => {
                let peers = stage.accounts["presence"].as_array().cloned();
                Ok(json!({ "peers": peers.unwrap_or_default(), "work": [] }))
            }
            // A computer that keeps no screens yet.
            "manage_screen" if arguments["request"]["op"] == "list" => {
                Ok(json!({ "screens": [], "groups": [] }))
            }
            "cancel_run" | "cancel_asked" | "change_device_settings" | "relay_resume" => {
                Ok(Value::Null)
            }
            // Nothing it was to run was left behind.
            "end_abandoned_reply" => Ok(json!(false)),
            "detect_connection" => {
                // One the stage says nothing of stands as its CLI's own login does.
                let clis = stage.accounts["clis"].as_array().into_iter().flatten();
                let mut clis = clis.filter(|cli| cli["id"] == arguments["provider"]);
                let known = stage.of_account("statuses", &arguments);
                let status = known.or_else(|| clis.next().cloned());
                status.ok_or_else(|| "The stage has no such account.".into())
            }
            // One whose first reading is under way for good, and one whose readings fail.
            "read_usage" if stage.waits(&arguments) => return futures::future::pending().boxed(),
            "read_usage" => match stage.of_account("fails", &arguments) {
                Some(error) => Err(error.as_str().unwrap_or("It failed.").into()),
                None => Ok(stage.of_account("usage", &arguments).unwrap_or_else(|| {
                    json!({
                        "provider": arguments["provider"],
                        "checkedAt": stage.now.unwrap_or_else(format::now) / 1000,
                        "windows": [], "context": null, "detail": "Fixture",
                    })
                })),
            },
            _ => Err(format!("The stage has no answer to {name}.")),
        };
        futures::future::ready(answer).boxed()
    }
}

/// The chats of a workspace, made a list when they are none.
fn chats(workspace: &mut Value) -> &mut Vec<Value> {
    if !workspace.is_object() {
        *workspace = json!({});
    }
    let chats = &mut workspace["conversations"];
    if !chats.is_array() {
        *chats = json!([]);
    }
    chats.as_array_mut().expect("it was made a list")
}

impl Stage {
    /// What `part` of the accounts says of the one a call asks about.
    fn of_account(&self, part: &str, asked: &Value) -> Option<Value> {
        let held = self.accounts[part].get(asked["connectionId"].as_str()?);
        held.cloned()
    }

    /// Whether the account a call asks about never answers.
    fn waits(&self, asked: &Value) -> bool {
        let waits = self.accounts["waits"].as_array();
        waits.is_some_and(|waits| waits.contains(&asked["connectionId"]))
    }

    fn find(&mut self, id: &Value) -> Value {
        let mut chats = chats(&mut self.workspace).iter();
        let found = chats.find(|chat| chat["id"] == *id);
        found.cloned().unwrap_or_default()
    }

    fn change(&mut self, asked: &Value) {
        let mut held = std::mem::take(chats(&mut self.workspace));
        for change in asked["changes"].as_array().into_iter().flatten() {
            let id = &change["id"];
            if let Some(whole) = change.get("whole") {
                held.retain(|chat| chat["id"] != *id);
                held.push(whole.clone());
                continue;
            }
            let Some(chat) = held.iter_mut().find(|chat| chat["id"] == *id) else {
                continue;
            };
            let mut messages = chat["messages"].as_array().cloned().unwrap_or_default();
            if let Some(head) = change.get("head") {
                *chat = head.clone();
            }
            for put in change["put"].as_array().into_iter().flatten() {
                // One it has stays where it is.
                match messages
                    .iter_mut()
                    .find(|message| message["id"] == put["id"])
                {
                    Some(message) => *message = put.clone(),
                    None => messages.push(put.clone()),
                }
            }
            if let Some(order) = change["messages"].as_array() {
                let found = order.iter().filter_map(|id| {
                    let mut messages = messages.iter();
                    messages.find(|message| message["id"] == *id).cloned()
                });
                messages = found.collect();
            }
            chat["messages"] = messages.into();
        }
        let order = asked["order"].as_array().cloned().unwrap_or_default();
        let ordered = order
            .iter()
            .filter_map(|id| held.iter().find(|chat| chat["id"] == *id).cloned())
            .collect::<Vec<_>>();
        let installation = self.workspace["installation"].clone();
        self.workspace = asked["index"].clone();
        self.workspace["installation"] = installation;
        *chats(&mut self.workspace) = ordered;
    }

    fn adopt(&mut self, asked: &Value) -> Value {
        let ids = ["whole", "light"]
            .into_iter()
            .flat_map(|kind| asked[kind].as_array().cloned().unwrap_or_default());
        let taken: Vec<Value> = ids
            .map(|id| {
                let chat = self.find(&id);
                json!({ "id": id, "file": "staged", "chat": chat, "kept": [] })
            })
            .collect();
        let mut answer = json!({ "chats": taken });
        if asked["meta"] == true {
            let mut index = self.workspace.clone();
            if let Some(index) = index.as_object_mut() {
                index.remove("conversations");
                index.remove("installation");
            }
            answer["index"] = index;
        }
        answer
    }

    fn send(&mut self, ask: &Value) -> Value {
        let reply = json!({
            "id": ask["replyId"], "role": "assistant", "status": "running", "blocks": [],
            "runId": ask["runId"], "createdAt": ask["at"], "settings": ask["settings"],
            "modelName": ask["modelName"], "executionLabel": "Staged",
        });
        let mut chats = chats(&mut self.workspace).iter_mut();
        if let Some(chat) = chats.find(|chat| chat["id"] == ask["conversationId"]) {
            let messages = chat["messages"].as_array_mut();
            if let Some(messages) = messages {
                // One the chat holds already is not added again, as the core has it.
                let message = ask.get("message").filter(|message| {
                    let mut held = messages.iter();
                    !held.any(|held| held["id"] == message["id"])
                });
                messages.extend(message.cloned());
                messages.push(reply.clone());
            }
            chat["updatedAt"] = json!(format::iso(format::now()));
        }
        json!({ "kind": "sent", "message": ask["message"], "reply": reply })
    }
}

/// Whether what is asked says all that `wanted` does.
fn holds(asked: &Value, wanted: &Value) -> bool {
    match wanted.as_object() {
        Some(wanted) => wanted.iter().all(|(name, own)| holds(&asked[name], own)),
        None => asked == wanted,
    }
}

impl Model {
    /// A model over an app that is played, holding `workspace` as an export does: its settings beside
    /// `conversations`, the app's `installation`, what `Accounts::stage` reads of `accounts`, the
    /// `device`'s own settings, and `answers` to other calls by their names.
    /// `now` is the time its clock stands at.
    pub fn stage(mut workspace: Value, now: format::Millis, cx: &mut App) -> Staged {
        // A sample world is megabytes, of which each part is copied for who holds it alone.
        let answers = workspace["answers"].take();
        let answers = match answers {
            Value::Object(answers) => answers,
            _ => Map::new(),
        };
        let staged = Staged::new(workspace.clone());
        staged.lock().now = Some(now);
        // What the app answers to other calls, by their names, as both sides of a picture have it:
        // some fail, saying why, some are not answered, and some answer by what they are asked.
        for (name, answer) in answers {
            let name = name.as_str();
            if answer["$waits"] == true {
                staged.holds(name);
                continue;
            }
            if let Some(answers) = answer["$by"].as_array().cloned() {
                staged.answers(name, move |asked| {
                    let own = answers.iter().find(|own| holds(asked, &own[0]));
                    let own = own.ok_or("The scene does not answer this.")?;
                    Ok(own[1].clone())
                });
                continue;
            }
            // Files are answered one by one, whichever are asked for, by their paths or their names.
            if let Some(files) = answer["$files"].as_object() {
                let slashed = |path: &str| path.replace('\\', "/");
                let files = files
                    .iter()
                    .map(|(path, file)| (slashed(path), file.clone()));
                let files: HashMap<String, Value> = files.collect();
                staged.answers(name, move |asked| {
                    let request = &asked["request"];
                    let named = ["paths", "names"]
                        .iter()
                        .find_map(|own| request[own].as_array());
                    let own = |name: &Value| {
                        let own = name.as_str().and_then(|name| files.get(&slashed(name)));
                        let gone =
                            || json!({ "path": name, "error": "This file is not there any more." });
                        own.cloned().unwrap_or_else(gone)
                    };
                    Ok(named.into_iter().flatten().map(own).collect())
                });
                continue;
            }
            let answer = match answer["$fails"].as_str() {
                Some(why) => Err(why.to_owned()),
                None => Ok(answer),
            };
            // Some tell another thing for each of what one of their arguments names.
            if let Some(by) = answer.as_ref().ok().and_then(|own| own["$by"].as_str()) {
                let (by, all) = (by.to_owned(), answer.unwrap_or_default());
                staged.answers(name, move |asked| {
                    let own = asked[&by].as_str().and_then(|of| all.get(of));
                    own.cloned().ok_or_else(|| "It is not kept.".to_owned())
                });
                continue;
            }
            staged.answers(name, move |_| answer.clone());
        }
        let client = staged.client(cx);
        let kept = serde_json::from_value(workspace["device"].clone()).unwrap_or_default();
        let model = Self::over(client, super::Clock::still(now, cx), kept, cx);
        let known = workspace["accounts"].clone();
        model
            .workspace
            .update(cx, |held, cx| held.stage(workspace, cx));
        model
            .accounts
            .update(cx, |accounts, cx| accounts.stage(&known, cx));
        cx.set_global(model);
        staged
    }
}
