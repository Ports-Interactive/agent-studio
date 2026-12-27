//! The app sending messages with no window: each test is the app alone over a data folder of its
//! own, with a stage in the place of the agents' CLIs that answers when the test says so. The
//! opt-in tests at the end do the same with the installed Claude.
use super::*;
use crate::{
    app::{Alert, Config, Interface, Paths},
    protocol::RunEvent,
    providers::take_over,
    relay_sync::json::message_text,
    sends::limits::iso,
    usage::{LimitWindow, UsageSnapshot},
    workspace_file,
};
use serde_json::{json, value::RawValue};
use std::{sync::Mutex, time::Duration};
use tokio::{
    io::AsyncWriteExt,
    sync::{mpsc, oneshot},
};

pub(crate) const CHAT: &str = "a0000000-0000-4000-8000-00000000000a";
pub(crate) const OTHER: &str = "a0000000-0000-4000-8000-00000000000b";
pub(crate) const ACCOUNT: &str = "b0000000-0000-4000-8000-00000000000a";
pub(crate) const ELSEWHERE: &str = "b0000000-0000-4000-8000-00000000000b";
const PHONE: &str = "d0000000-0000-4000-8000-00000000000a";
const SERVER: &str = "d0000000-0000-4000-8000-00000000000b";

/// Runs replies in the place of their CLIs, each until the test ends it or somebody stops it.
pub struct Stage(mpsc::UnboundedSender<Played>);

/// The chat a look panics over, and how often it did.
struct Trap(&'static str, std::sync::atomic::AtomicUsize);
pub fn fall(app: &App, chat: &str) {
    if let Some(trap) = app.try_state::<Trap>().filter(|trap| trap.0 == chat) {
        trap.1.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        panic!("A test's trap");
    }
}

/// A reply on the stage.
pub(crate) struct Played {
    pub request: RunRequest,
    feed: Arc<Feed>,
    end: oneshot::Sender<Result<String, String>>,
}

impl Stage {
    pub async fn run(
        &self,
        app: &App,
        request: RunRequest,
        feed: &Arc<Feed>,
        cancel: CancellationToken,
    ) -> Result<String, String> {
        let record = crate::reply_record::start(app, &request, feed);
        let (end, ended) = oneshot::channel();
        let _ = self.0.send(Played {
            request,
            feed: feed.clone(),
            end,
        });
        let result = tokio::select! {
            ended = ended => ended.unwrap_or_else(|_| Err("The stage closed.".into())),
            _ = cancel.cancelled() => Ok("cancelled".into()),
        };
        if let Some(record) = record {
            record.end(&result).await;
        }
        result
    }
}

impl Played {
    pub(crate) fn says(&self, text: &str) {
        self.reports(RunEvent::Text { text: text.into() });
    }
    pub(crate) fn reports(&self, event: RunEvent) {
        self.feed.send(event).unwrap();
    }
    pub(crate) fn texts(&self) -> Vec<&str> {
        letter::texts(&self.request.messages)
    }
    pub(crate) fn completes(self) {
        self.end.send(Ok("complete".into())).unwrap();
    }
    pub(crate) fn fails(self, error: &str) {
        self.end.send(Err(error.into())).unwrap();
    }
}

/// What the app told the interface listening to it.
type Told = Arc<Mutex<Vec<(String, Value)>>>;
struct Quiet;
impl Interface for Quiet {
    fn open_url(&self, _url: &str) -> bool {
        false
    }
    fn prepare_alerts(&self) -> Result<(), String> {
        Ok(())
    }
    fn alert(&self, _alert: &Alert) -> Result<(), String> {
        Ok(())
    }
    fn chime(&self) -> Result<(), String> {
        Ok(())
    }
}

/// The app with no window, and the replies it runs on the stage.
pub(crate) struct Theater {
    pub app: App,
    told: Told,
    pub stage: mpsc::UnboundedReceiver<Played>,
    pub computer: String,
    pub data: tempfile::TempDir,
    /// The interface that hears what the app tells, as a window would.
    listening: crate::app::Listening,
}

impl Theater {
    /// A computer whose account is signed in and that knows no workflow.
    pub(crate) fn open() -> Self {
        let theater = Self::with(true);
        workflow_chats(&theater.app, WorkflowChats::default());
        window_started(&theater.app);
        theater
    }
    /// The same over the CLIs installed here, whose replies no test ends.
    pub(crate) fn installed() -> Self {
        let theater = Self::with(false);
        workflow_chats(&theater.app, WorkflowChats::default());
        window_started(&theater.app);
        theater
    }
    /// A computer no window told anything of its workflows.
    fn with(staged: bool) -> Self {
        let data = tempfile::tempdir().unwrap();
        let told = Told::default();
        let app = App::with_paths(
            Config {
                identifier: "com.agentstudio.sends".into(),
                product_name: None,
            },
            Paths::at(data.path(), None),
            Quiet,
        );
        let into = told.clone();
        let listening = app.listen(Arc::new(move |event: &str, payload: &RawValue| {
            let payload = serde_json::from_str(payload.get()).unwrap();
            into.lock().unwrap().push((event.into(), payload));
            Ok(())
        }));
        crate::manage_states(&app);
        let (play, stage) = mpsc::unbounded_channel();
        if staged {
            app.manage(Stage(play));
        }
        let computer = crate::profiles::installation(&app).unwrap().id;
        let sends = app.state::<Sends>();
        sends.accounts.found("claude", Some(ACCOUNT), true);
        Self {
            app,
            told,
            stage,
            computer,
            data,
            listening,
        }
    }
    /// The id of the interface that listens, as the window's calls carry it.
    pub(crate) fn window(&self) -> u64 {
        self.listening.id()
    }
    pub(crate) fn index(&self) -> Value {
        json!({
            "version": 3,
            "preferences": {"lastProvider": "claude", "modelByProvider": {}, "reasoningByProvider": {}},
            "fleet": {
                "computers": [{"id": SERVER, "name": "Desktop"}],
                "environments": [
                    {"id": self.computer, "computerId": SERVER, "name": "Windows", "platform": "windows"},
                    {"id": SERVER, "computerId": SERVER, "name": "Linux", "platform": "linux"},
                ],
                "accounts": [{"id": PHONE, "name": "Work", "provider": "claude", "purpose": "work"}],
                "connections": [
                    {"id": ACCOUNT, "environmentId": self.computer, "accountId": PHONE, "profile": "existing"},
                    {"id": ELSEWHERE, "environmentId": SERVER, "accountId": PHONE, "profile": "existing"},
                ],
            },
        })
    }
    pub(crate) fn save(&self, chats: &[Value], change: impl FnOnce(&mut Value)) {
        let mut workspace = self.index();
        workspace["conversations"] = chats.into();
        change(&mut workspace);
        crate::with_workspace(&self.app, |root, held| {
            workspace_file::save_whole(root, held, workspace)
        })
        .unwrap();
    }
    pub(crate) fn saved(&self) -> Value {
        crate::with_workspace(&self.app, workspace_file::read_whole)
            .unwrap()
            .unwrap()
    }
    pub(crate) fn chat(&self, id: &str) -> Value {
        let saved = self.saved();
        let chats = saved["conversations"].as_array().unwrap();
        chats.iter().find(|chat| chat["id"] == id).unwrap().clone()
    }
    pub(crate) fn messages(&self, id: &str) -> Vec<Value> {
        self.chat(id)["messages"].as_array().unwrap().clone()
    }
    /// Queues messages as a window does while a reply runs.
    async fn queue(&self, messages: Vec<Value>) {
        chats::change_own(
            &self.app,
            None,
            chats::By::Interface(self.window()),
            move |_, index| {
                let mut index = index.clone();
                index.insert("queuedMessages".into(), messages.into());
                Ok((
                    Edited {
                        text: None,
                        index: Some(index),
                    },
                    (),
                ))
            },
        )
        .await
        .unwrap();
        changed(&self.app, &[], true);
    }
    async fn looks(&self) {
        watch::look(&self.app, false).await;
    }
    /// The next reply the app starts.
    pub(crate) async fn next(&mut self) -> Played {
        tokio::time::timeout(Duration::from_secs(20), self.stage.recv())
            .await
            .expect("a reply begins")
            .unwrap()
    }
    /// That the app starts no reply, however often it looks.
    async fn nothing(&mut self) {
        for _ in 0..4 {
            self.looks().await;
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
        assert!(self.stage.try_recv().is_err(), "a reply began");
    }
    pub(crate) async fn until(&self, what: &str, done: impl Fn(&Self) -> bool) {
        for _ in 0..400 {
            if done(self) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("never {what}: {}", self.saved());
    }
    /// That the chat's last reply is saved with this status.
    pub(crate) async fn ends(&self, chat: &str, status: &str) {
        self.until(status, |theater| {
            theater.messages(chat).last().unwrap()["status"] == status
                && theater.app.state::<Runs>().of(chat).is_empty()
        })
        .await;
    }
    pub(crate) fn heard(&self, event: &str) -> Vec<Value> {
        let told = self.told.lock().unwrap();
        told.iter()
            .filter(|(name, _)| name == event)
            .map(|(_, payload)| payload.clone())
            .collect()
    }
}

pub(crate) fn settings() -> Value {
    json!({"provider": "claude", "model": "opus", "reasoning": "high", "instructions": "", "connectionId": ACCOUNT})
}
pub(crate) fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}
pub(crate) fn said(written: &str) -> Value {
    Value::Object(letter::user_message(written, "2026-12-20T14:00:00.000Z"))
}
pub(crate) fn answered(written: &str) -> Value {
    json!({
        "id": id(), "role": "assistant", "status": "complete", "runId": id(),
        "createdAt": "2026-12-20T14:00:00.000Z", "settings": settings(), "modelName": "Opus 5.5",
        "blocks": [{"type": "markdown", "text": written}],
    })
}
pub(crate) fn chat(id: &str, messages: &[Value]) -> Value {
    json!({
        "id": id, "title": "A chat", "settings": settings(), "messages": messages,
        "createdAt": "2026-12-20T13:00:00.000Z", "updatedAt": "2026-12-20T14:00:00.000Z",
    })
}
fn queued(chat: &str, written: &str, second: u32) -> Value {
    json!({
        "id": id(), "conversationId": chat, "text": written, "from": PHONE,
        "at": format!("2026-12-20T14:00:{second:02}.000Z"),
    })
}
fn ask(chat: &str, message: Option<Value>) -> Ask {
    serde_json::from_value(json!({
        "conversationId": chat, "message": message, "replyId": id(), "runId": id(),
        "modelName": "Opus 5.5",
    }))
    .unwrap()
}
fn now() -> i64 {
    crate::diagnostics::now_ms() as i64
}
fn room(used: f64) -> UsageSnapshot {
    UsageSnapshot {
        provider: "claude".into(),
        checked_at: crate::usage::now() + 5,
        windows: vec![LimitWindow {
            checked_at: None,
            id: "five_hour".into(),
            label: "5-hour".into(),
            used_percent: Some(used),
            resets_at: iso(now() + 3_600_000).into(),
            window_minutes: Some(300),
            model: None,
            bucket: "claude".into(),
        }],
        context: None,
        credits: None,
        detail: String::new(),
    }
}

#[tokio::test]
async fn a_message_is_added_to_its_chat_and_answered_with_no_window() {
    let mut theater = Theater::open();
    let mut old = chat(CHAT, &[said("Fix it"), answered("Fixed.")]);
    old["archived"] = true.into();
    theater.save(&[old, chat(OTHER, &[])], |_| {});
    let message = said("And test it");
    let asked = ask(CHAT, Some(message.clone()));
    let (reply_id, run_id) = (asked.reply_id.clone(), asked.run_id.clone());
    let Answer::Sent {
        message: kept,
        reply,
    } = send(&theater.app, theater.window(), asked).await.unwrap()
    else {
        panic!("it was sent");
    };
    // Both are in the chat as the answer gives them, before the reply's CLI starts.
    let messages = theater.messages(CHAT);
    assert_eq!(messages.len(), 4);
    assert_eq!(Some(&messages[2]), kept.as_ref());
    assert_eq!(messages[2]["id"], message["id"]);
    assert_eq!(reply["id"], reply_id.as_str());
    assert_eq!(reply["status"], "running");
    assert_eq!(reply["modelName"], "Opus 5.5");
    assert_eq!(reply["executionLabel"], "Work · Desktop / Windows");
    assert_eq!(theater.chat(CHAT)["archived"], false);
    // A window that reloads now finds the reply among those the app runs.
    let live = theater.app.state::<Runs>().2.live();
    assert_eq!(live[0].run_id, run_id);
    let played = theater.next().await;
    assert_eq!(played.texts(), ["Fix it", "Fixed.", "And test it"]);
    assert_eq!(played.request.run_id, run_id);
    played.says("Tested.");
    played.completes();
    theater.ends(CHAT, "complete").await;
    let saved = theater.messages(CHAT);
    assert_eq!(message_text(&saved[3]), "Tested.");
    assert!(saved[3]["durationMs"].is_u64());
    // The window that asked holds it all, and is told nothing.
    assert!(theater.heard(BEGAN).is_empty());
    assert!(theater.heard(crate::relay_sync::EVENT).is_empty());
}

#[tokio::test]
async fn a_retry_over_a_chat_that_lacks_its_message_sends_nothing() {
    let mut theater = Theater::open();
    theater.save(&[chat(CHAT, &[said("Fix it"), answered("Fixed.")])], |_| {});
    let before = theater.chat(CHAT);
    let sent = send(&theater.app, theater.window(), ask(CHAT, None)).await;
    assert!(sent.is_err());
    assert_eq!(theater.chat(CHAT), before);
    theater.nothing().await;
    // Its place among the running replies is free again.
    let again = ask(CHAT, Some(said("And test it")));
    send(&theater.app, theater.window(), again).await.unwrap();
    assert_eq!(theater.next().await.texts().last(), Some(&"And test it"));
}

#[tokio::test]
async fn one_reply_of_a_chat_runs_at_a_time() {
    let mut theater = Theater::open();
    theater.save(&[chat(CHAT, &[]), chat(OTHER, &[])], |_| {});
    let first = ask(CHAT, Some(said("One")));
    let run = first.run_id.clone();
    send(&theater.app, theater.window(), first).await.unwrap();
    let playing = theater.next().await;
    let before = theater.chat(CHAT);
    assert!(matches!(
        send(&theater.app, theater.window(), ask(CHAT, Some(said("Two")))).await,
        Ok(Answer::Busy)
    ));
    assert_eq!(theater.chat(CHAT), before);
    // Another chat replies beside it.
    send(
        &theater.app,
        theater.window(),
        ask(OTHER, Some(said("Three"))),
    )
    .await
    .unwrap();
    theater.next().await.completes();
    // Once it is stopped, the next message waits for it to let go, and then goes.
    theater.app.state::<Runs>().0.lock().unwrap()[&run]
        .cancel
        .cancel();
    send(&theater.app, theater.window(), ask(CHAT, Some(said("Two"))))
        .await
        .unwrap();
    drop(playing);
    assert_eq!(theater.next().await.texts(), ["One", "Two"]);
    // A chat that is not saved here takes nothing.
    let lost = send(&theater.app, theater.window(), ask(&id(), Some(said("x")))).await;
    assert_eq!(lost.unwrap_err(), NOT_SAVED);
    assert!(theater.app.state::<Runs>().0.lock().unwrap().len() <= 1);
}

#[tokio::test]
async fn a_reply_that_cannot_start_says_why_in_the_chat() {
    let mut theater = Theater::open();
    let mut broken = chat(CHAT, &[]);
    broken["settings"]["model"] = "--dangerous".into();
    theater.save(&[broken], |_| {});
    send(&theater.app, theater.window(), ask(CHAT, Some(said("Go"))))
        .await
        .unwrap();
    theater.ends(CHAT, "error").await;
    let messages = theater.messages(CHAT);
    assert_eq!(messages[1]["error"], "Invalid model name");
    assert!(theater.stage.try_recv().is_err());
}

#[tokio::test]
async fn a_queued_message_is_sent_once_its_reply_ends_with_no_window() {
    let mut theater = Theater::open();
    let (first, second) = (
        queued(CHAT, "And test it", 1),
        queued(CHAT, "Then ship it", 2),
    );
    theater.save(&[chat(CHAT, &[]), chat(OTHER, &[])], |workspace| {
        workspace["queuedMessages"] = json!([second.clone(), first.clone()]);
    });
    // The window that shows the chats holds them as they are now.
    theater
        .app
        .state::<crate::relay_sync::Sync>()
        .views
        .lock()
        .unwrap()
        .of(theater.window())
        .opened();
    send(
        &theater.app,
        theater.window(),
        ask(CHAT, Some(said("Fix it"))),
    )
    .await
    .unwrap();
    // Only now: a queue behind no reply at all is held.
    watch::keep_sending(&theater.app);
    let played = theater.next().await;
    played.says("Fixed.");
    played.completes();
    let played = theater.next().await;
    assert_eq!(played.texts(), ["Fix it", "Fixed.", "And test it"]);
    // It left the queue in the save that put it in the chat.
    let saved = theater.saved();
    assert_eq!(saved["queuedMessages"], json!([second]));
    assert_eq!(theater.messages(CHAT).len(), 4);
    assert_eq!(theater.messages(CHAT)[3]["status"], "running");
    // The window hears of the chat and of the reply it then follows.
    let synced = theater.heard(crate::relay_sync::EVENT);
    assert_eq!(
        synced[0],
        json!({"chats": [CHAT], "removed": [], "meta": true})
    );
    assert_eq!(
        theater.heard(BEGAN),
        [json!({"conversationId": CHAT, "runId": played.request.run_id})]
    );
    // A change it asks for meanwhile, from before the message went, brings the message back to
    // neither the queue nor the chat.
    let mut stale = theater.index();
    stale["queuedMessages"] = json!([first, second]);
    stale.as_object_mut().unwrap().remove("conversations");
    let asked: chats::Asked =
        serde_json::from_value(json!({"index": stale, "order": [CHAT, OTHER]})).unwrap();
    let (sync, records) = (
        theater.app.state::<crate::relay_sync::Sync>(),
        theater.app.state::<crate::reply_record::Records>(),
    );
    crate::with_workspace(&theater.app, |root, held| {
        chats::change(
            root,
            held,
            asked,
            Some((&sync, theater.window())),
            Some(&records),
        )
    })
    .unwrap();
    assert_eq!(theater.saved()["queuedMessages"], json!([second]));
    // The next one goes after this reply, and then none.
    played.says("Tested.");
    played.completes();
    let played = theater.next().await;
    assert_eq!(played.texts().last(), Some(&"Then ship it"));
    played.completes();
    theater.ends(CHAT, "complete").await;
    assert_eq!(theater.saved()["queuedMessages"], json!([]));
    theater.nothing().await;
}

#[tokio::test]
async fn a_start_with_no_window_sends_what_waits_once_none_came() {
    let mut theater = Theater::with(true);
    let done = || chat(CHAT, &[said("Go"), answered("Done.")]);
    let mut idle = chat(OTHER, &[said("Go"), answered("Done.")]);
    idle["messages"][1]["status"] = "error".into();
    idle["messages"][1]["usageLimit"] =
        json!({"revision": 1, "text": "You've hit your session limit"});
    idle["messages"][1]["autoContinue"] =
        json!({"at": iso(now() - 1000), "changedAt": iso(now() - 60_000)});
    theater.save(&[done(), idle], |workspace| {
        workspace["queuedMessages"] = json!([queued(CHAT, "Queued before the restart", 1)]);
    });
    let usage = theater.app.state::<crate::usage::UsageState>();
    usage.read_as(ACCOUNT, "", room(3.0));
    // Nothing wakes it: the app only started, and holds what it saved.
    let started = std::time::Instant::now();
    let window = Duration::from_millis(600);
    watch::keep_looking(&theater.app, Duration::from_millis(50), window);
    let (one, two) = (theater.next().await, theater.next().await);
    assert!(started.elapsed() >= window, "{:?}", started.elapsed());
    let mut last = [one.texts().pop().unwrap(), two.texts().pop().unwrap()];
    last.sort_unstable();
    assert_eq!(last, [limits::CONTINUE, "Queued before the restart"]);
    for played in [one, two] {
        played.completes();
    }
    theater.ends(CHAT, "complete").await;
    theater.ends(OTHER, "complete").await;
    theater.nothing().await;
}

#[tokio::test]
async fn a_start_waits_for_its_window_and_its_workflows() {
    let mut theater = Theater::with(true);
    let waits = |id: &str| chat(id, &[said("Go"), answered("Done.")]);
    theater.save(&[waits(CHAT)], |workspace| {
        workspace["queuedMessages"] = json!([queued(CHAT, "Next", 1)]);
    });
    watch::keep_looking(
        &theater.app,
        Duration::from_millis(20),
        Duration::from_secs(600),
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(theater.stage.try_recv().is_err(), "a reply began");
    // The app's workflows said which chats they drive: the window has yet to start.
    workflow_chats(&theater.app, WorkflowChats::default());
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(theater.stage.try_recv().is_err(), "a reply began");
    window_started(&theater.app);
    assert_eq!(theater.next().await.texts().last(), Some(&"Next"));
}

#[tokio::test]
async fn messages_wait_for_their_writer_once_the_reply_before_them_stops_or_fails() {
    let mut theater = Theater::open();
    let (one, two) = (queued(CHAT, "Next", 1), queued(OTHER, "Next", 2));
    theater.save(&[chat(CHAT, &[]), chat(OTHER, &[])], |workspace| {
        workspace["queuedMessages"] = json!([one, two]);
    });
    for id in [CHAT, OTHER] {
        send(&theater.app, theater.window(), ask(id, Some(said("Go"))))
            .await
            .unwrap();
        let played = theater.next().await;
        if id == CHAT {
            played.fails("Provider overloaded");
            theater.ends(CHAT, "error").await;
        } else {
            played.end.send(Ok("cancelled".into())).unwrap();
            theater.ends(OTHER, "cancelled").await;
        }
    }
    theater.looks().await;
    theater
        .until("held", |theater| {
            let saved = theater.saved();
            let queue = saved["queuedMessages"].as_array().unwrap().clone();
            queue.len() == 2 && queue.iter().all(|message| message["held"] == true)
        })
        .await;
    theater.nothing().await;
}

#[tokio::test]
async fn a_message_queued_elsewhere_goes_once_its_account_can_take_it() {
    let mut theater = Theater::open();
    let done = chat(CHAT, &[said("Go"), answered("Done.")]);
    let mut away = chat(OTHER, &[said("Go"), answered("Done.")]);
    away["settings"]["connectionId"] = ELSEWHERE.into();
    let waiting = queued(CHAT, "From the phone", 1);
    theater.save(&[done, away], |workspace| {
        // One of a chat another computer runs is that computer's to send.
        workspace["queuedMessages"] = json!([waiting, queued(OTHER, "Not here", 2)]);
    });
    let sends = theater.app.state::<Sends>();
    sends.accounts.found("claude", Some(ACCOUNT), false);
    theater.nothing().await;
    assert_eq!(theater.messages(CHAT).len(), 2);
    sends.accounts.found("claude", Some(ACCOUNT), true);
    theater.looks().await;
    let played = theater.next().await;
    assert_eq!(played.texts(), ["Go", "Done.", "From the phone"]);
    assert_eq!(
        theater.saved()["queuedMessages"].as_array().unwrap().len(),
        1
    );
    played.completes();
    theater.ends(CHAT, "complete").await;
    theater.nothing().await;
}

#[tokio::test]
async fn a_reply_waiting_for_background_work_hands_the_next_message_its_process() {
    let mut theater = Theater::open();
    let next = queued(CHAT, "And document it", 1);
    theater.save(&[chat(CHAT, &[])], |_| {});
    send(
        &theater.app,
        theater.window(),
        ask(CHAT, Some(said("Build it"))),
    )
    .await
    .unwrap();
    let waiting = theater.next().await;
    let before = waiting.request.run_id.clone();
    waiting.says("Building in the background.");
    waiting.reports(RunEvent::BackgroundWait { wait: Some(1) });
    theater.looks().await;
    assert!(theater.stage.try_recv().is_err(), "nothing waits yet");
    // Written while it waits, as a window saves it.
    theater.queue(vec![next]).await;
    theater.looks().await;
    let taking = theater.next().await;
    let target = taking.request.take_over.clone().unwrap();
    assert_eq!((target.run_id.as_str(), target.wait), (before.as_str(), 1));
    // Nobody takes back a message on its way.
    let way = theater.saved()["queuedMessages"][0]["id"].clone();
    let asked = vec![way.as_str().unwrap().to_owned()];
    assert!(hold_queued(&theater.app, asked).await.unwrap().is_empty());
    // It reads the waiting reply's text as it stands, though its end is not saved.
    assert_eq!(
        taking.texts(),
        ["Build it", "Building in the background.", "And document it"]
    );
    assert_eq!(theater.messages(CHAT).len(), 2, "it has not joined yet");
    assert!(theater.heard(BEGAN).is_empty());
    let run_id = taking.request.run_id.clone();
    taking.reports(RunEvent::TakeOver);
    taking.says("Documented.");
    waiting.completes();
    theater
        .until("joined", |theater| !theater.heard(BEGAN).is_empty())
        .await;
    let messages = theater.messages(CHAT);
    assert_eq!(messages.len(), 4);
    assert_eq!(messages[1]["status"], "complete");
    assert_eq!(message_text(&messages[2]), "And document it");
    assert_eq!(messages[3]["tookOver"], messages[1]["id"]);
    assert_eq!(messages[3]["runId"], run_id.as_str());
    assert_eq!(theater.saved()["queuedMessages"], json!([]));
    taking.completes();
    theater.ends(CHAT, "complete").await;
    let last = theater.messages(CHAT).pop().unwrap();
    assert_eq!(message_text(&last), "Documented.");
    theater.nothing().await;
}

/// A chat whose reply is over and has yet to be saved, with its CLI, which echoes what it is told here,
/// back with it, and which of the app's processes that is.
async fn resting(theater: &mut Theater) -> (Played, u64) {
    theater.save(&[chat(CHAT, &[])], |_| {});
    watch::keep_sending(&theater.app);
    let asked = ask(CHAT, Some(said("Rest")));
    send(&theater.app, theater.window(), asked).await.unwrap();
    let playing = theater.next().await;
    playing.says("Resting.");
    // On the app's runtime, where nobody waits for it: a test that fails would wait for good for what a
    // program it left behind prints.
    let mut process = {
        let _runtime = crate::runtime::handle().enter();
        crate::pool::tests::process("cli")
    };
    // It takes its time to start on a busy computer, which no step of the test waits for.
    process.stdin.write_all(b"Ready\n").await.unwrap();
    assert!(process.lines.recv().await.is_some());
    let account = Some(ACCOUNT.to_string());
    let adopter = crate::peer_replies::adopter(&theater.app, &playing.request, account);
    process.adopt_turns(adopter);
    let (serial, mut request) = (process.serial, playing.request.clone());
    let over = Ok(("complete".to_string(), String::new()));
    let settled = crate::runner::settle(&theater.app, &mut request, process, over, true);
    settled.await.unwrap();
    (playing, serial)
}

/// The line of a CLI with a message of another chat that begins a turn.
fn reads(message: &str, says: &str) -> Value {
    json!({"type":"user","uuid":message,"parent_tool_use_id":null,"isReplay":true,
        "origin":{"kind":"peer","from":"uds:x","msg_id":message,"name":"Builder","body":says},
        "message":{"role":"user","content":says}})
}

/// The chat's CLI begins a turn by itself for another chat's message, in the lines of Claude Code 2.1.358
/// (probed 2026-12-27).
async fn begins(theater: &mut Theater, message: &str, says: &str) -> Played {
    let lines = [
        json!({"type":"command_lifecycle","command_uuid":message,"state":"started"}),
        json!({"type":"system","subtype":"init","session_id":"s","parent_tool_use_id":null}),
        reads(message, says),
    ];
    let lines: String = lines.iter().map(|line| format!("{line}\n")).collect();
    let pool = theater.app.state::<crate::pool::Pool>();
    assert!(pool.tell(CHAT, &lines).await);
    let played = theater.next().await;
    assert_eq!(played.request.run_id, message);
    played
}

/// Of messages that reach a resting chat at once, its CLI begins the turn for the second right after the
/// one for the first, while the app still saves that reply. Nobody took it, so that the chat had answered
/// both and showed one (2026-12-27).
#[tokio::test]
async fn turns_the_cli_begins_as_replies_end_join_their_chat_one_by_one() {
    let mut theater = Theater::open();
    let (last, _) = resting(&mut theater).await;
    theater.queue(vec![queued(CHAT, "Then ship it", 1)]).await;
    let first = begins(&mut theater, &id(), "First: kiwi?").await;
    first.says("Yes.");
    // The next begins too, and is over before the replies ahead of it are saved.
    let second = begins(&mut theater, &id(), "Second: lime?").await;
    second.says("Lime too.");
    let runs = [first.request.run_id.clone(), second.request.run_id.clone()];
    second.completes();
    theater.nothing().await;
    // Until those are, the chat holds the one that runs, as a sync takes it to, and no window hears of
    // more or finds them, as one that loads again looks.
    let stands = |theater: &Theater| {
        let messages = theater.messages(CHAT);
        let one = |message: &Value| format!("{}: {}", message["status"], message_text(message));
        messages.iter().map(one).collect::<Vec<_>>().join(", ")
    };
    let rests = "\"complete\": Rest, \"running\": Resting.";
    assert_eq!(stands(&theater), rests);
    let told = |theater: &Theater| theater.heard("studio-peer-reply");
    assert!(told(&theater).is_empty());
    assert_eq!(theater.app.state::<Runs>().2.live().len(), 1);
    last.completes();
    theater
        .until("told", |theater| told(theater).len() == 1)
        .await;
    let one =
        "\"complete\": Rest, \"complete\": Resting., \"complete\": First: kiwi?, \"running\": Yes.";
    assert_eq!(stands(&theater), one);
    assert_eq!(theater.messages(CHAT)[2]["fromChat"]["name"], "Builder");
    let found = theater.app.state::<Runs>().2.live();
    let found: Vec<bool> = runs
        .iter()
        .map(|own| found.iter().any(|run| &run.run_id == own))
        .collect();
    assert_eq!(found, [true, false]);
    // What was queued behind the reply that ended waits for them all.
    theater.nothing().await;
    first.completes();
    let next = theater.next().await;
    assert_eq!(next.texts().last(), Some(&"Then ship it"));
    let all = format!(
        "{}, \"complete\": Second: lime?, \"complete\": Lime too., \"complete\": Then ship it, \"running\": ",
        one.replace("running", "complete")
    );
    assert_eq!(stands(&theater), all);
    let heard = told(&theater);
    let heard: Vec<&Value> = heard.iter().map(|turn| &turn["runId"]).collect();
    assert_eq!(heard, [&json!(runs[0]), &json!(runs[1])]);
    next.completes();
    theater.ends(CHAT, "complete").await;
    theater.app.state::<crate::pool::Pool>().shutdown().await;
}

/// What the user queued behind a reply that was stopped waits for them, whether the turn its CLI began
/// since runs on or is over as well by the time the app looks.
#[tokio::test]
async fn a_stop_holds_what_was_queued_whatever_a_turn_the_cli_began_does() {
    for over in [false, true] {
        let mut theater = Theater::open();
        let (stopped, _) = resting(&mut theater).await;
        let before = theater.saved().as_object().unwrap().clone();
        theater.queue(vec![queued(CHAT, "Then ship it", 1)]).await;
        let turn = begins(&mut theater, &id(), "First: kiwi?").await;
        let looks_later = over.then(|| pause(&theater.app));
        stopped.end.send(Ok("cancelled".into())).unwrap();
        let held = |theater: &Theater| theater.saved()["queuedMessages"][0]["held"] == true;
        if !over {
            theater.until("held", held).await;
        }
        turn.completes();
        theater.ends(CHAT, "complete").await;
        if over {
            // As a look that had read the queue before any of this goes on.
            watch::step(&theater.app, CHAT, &before).await;
        }
        assert!(held(&theater));
        drop(looks_later);
        theater.nothing().await;
        theater.app.state::<crate::pool::Pool>().shutdown().await;
    }
}

/// The app notes that a reply ended before its place is free. A look in between decides nothing by it.
#[tokio::test]
async fn an_end_is_for_the_look_that_finds_its_place_free() {
    let mut theater = Theater::open();
    theater.save(&[chat(CHAT, &[])], |_| {});
    let asked = ask(CHAT, Some(said("Go")));
    send(&theater.app, theater.window(), asked).await.unwrap();
    let playing = theater.next().await;
    theater.queue(vec![queued(CHAT, "Then ship it", 1)]).await;
    let index = theater.saved().as_object().unwrap().clone();
    let (app, run) = (theater.app.clone(), playing.request.run_id.clone());
    app.state::<Sends>().watch.ended(CHAT, &run);
    watch::step(&app, CHAT, &index).await;
    let held = |theater: &Theater| theater.saved()["queuedMessages"][0]["held"] == true;
    assert!(!held(&theater) && theater.stage.try_recv().is_err());
    // It is there for the next one.
    assert_eq!(app.state::<Sends>().watch.take_ended(CHAT, &[]), [run]);
    playing.fails("The CLI stopped.");
    theater.ends(CHAT, "error").await;
    watch::step(&theater.app, CHAT, &index).await;
    assert!(held(&theater));
}

#[tokio::test]
async fn an_app_that_quits_takes_no_turn_its_clis_begin() {
    let mut theater = Theater::open();
    let (last, serial) = resting(&mut theater).await;
    let account = Some(ACCOUNT.to_string());
    let adopter = crate::peer_replies::adopter(&theater.app, &last.request, account).unwrap();
    let line = reads(&id(), "First: kiwi?");
    let quits = pause(&theater.app);
    assert!(!adopter(serial, crate::pool::OwnTurn::Peer(&line)));
    assert_eq!(theater.app.state::<Runs>().of(CHAT).len(), 1);
    drop(quits);
    let next = begins(&mut theater, &id(), "Second: lime?").await;
    next.completes();
    last.completes();
    theater.ends(CHAT, "complete").await;
    theater.app.state::<crate::pool::Pool>().shutdown().await;
}

/// One that slips in all the same ends with the rest, or the app would wait for it.
#[tokio::test]
async fn a_turn_that_begins_as_the_app_ends_its_replies_ends_with_them() {
    let theater = Theater::open();
    let app = theater.app.clone();
    let begins = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let (runs, stop) = (app.state::<Runs>(), CancellationToken::new());
        runs.adopt("turn", CHAT, stop.clone()).unwrap();
        stop.cancelled().await;
        runs.forget("turn");
    };
    let ends = async { tokio::join!(crate::release_owned_work(&app), begins) };
    let ended = tokio::time::timeout(Duration::from_secs(20), ends).await;
    ended.expect("the app waits for it");
}

#[tokio::test]
async fn a_message_taken_back_is_held_before_anybody_sends_it() {
    let mut theater = Theater::open();
    let (one, two) = (queued(CHAT, "One", 1), queued(CHAT, "Two", 2));
    theater.save(&[chat(CHAT, &[])], |workspace| {
        workspace["queuedMessages"] = json!([one, two]);
    });
    send(&theater.app, theater.window(), ask(CHAT, Some(said("Go"))))
        .await
        .unwrap();
    let played = theater.next().await;
    let ids = |messages: &[&Value]| -> Vec<String> {
        messages
            .iter()
            .map(|message| message["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let gone = json!({"id": id()});
    let held = hold_queued(&theater.app, ids(&[&one, &gone]))
        .await
        .unwrap();
    assert_eq!(held, ids(&[&one]));
    assert_eq!(theater.saved()["queuedMessages"][0]["held"], true);
    // Held again, as by a second press, it stays so.
    assert_eq!(
        hold_queued(&theater.app, ids(&[&one])).await.unwrap(),
        ids(&[&one])
    );
    played.completes();
    theater.ends(CHAT, "complete").await;
    theater.looks().await;
    assert_eq!(theater.next().await.texts().last(), Some(&"Two"));
}

#[tokio::test]
async fn a_message_its_waiting_reply_refused_stays_queued_for_the_next_stretch() {
    let mut theater = Theater::open();
    let next = queued(CHAT, "And document it", 1);
    theater.save(&[chat(CHAT, &[])], |workspace| {
        workspace["queuedMessages"] = json!([next]);
    });
    send(
        &theater.app,
        theater.window(),
        ask(CHAT, Some(said("Build it"))),
    )
    .await
    .unwrap();
    let waiting = theater.next().await;
    waiting.reports(RunEvent::BackgroundWait { wait: Some(1) });
    theater.looks().await;
    theater.next().await.fails(take_over::CHANGED);
    theater
        .until("told", |theater| !theater.heard(WAITS_ON).is_empty())
        .await;
    assert_eq!(theater.heard(WAITS_ON)[0]["reason"], take_over::CHANGED);
    // Nothing of it reached the chat, and the same stretch is asked once.
    theater.nothing().await;
    assert_eq!(theater.messages(CHAT).len(), 2);
    assert_eq!(theater.saved()["queuedMessages"], json!([next]));
    assert!(theater.heard(BEGAN).is_empty());
    waiting.reports(RunEvent::BackgroundWait { wait: None });
    theater.nothing().await;
    waiting.reports(RunEvent::BackgroundWait { wait: Some(2) });
    theater.looks().await;
    theater.next().await.fails(take_over::BUSY);
    // Once the reply ends, the message goes as after any reply.
    waiting.says("Built.");
    theater
        .until("refused", |theater| {
            theater.app.state::<Runs>().of(CHAT).len() == 1
        })
        .await;
    waiting.completes();
    theater.ends(CHAT, "complete").await;
    theater.looks().await;
    let played = theater.next().await;
    assert!(played.request.take_over.is_none());
    assert_eq!(played.texts(), ["Build it", "Built.", "And document it"]);
}

#[tokio::test]
async fn a_chat_a_usage_limit_stopped_plans_to_go_on_and_does() {
    let mut theater = Theater::open();
    theater.save(&[chat(CHAT, &[])], |_| {});
    send(
        &theater.app,
        theater.window(),
        ask(CHAT, Some(said("Build it"))),
    )
    .await
    .unwrap();
    let played = theater.next().await;
    let line = "You've hit your session limit · resets 11:59pm (UTC)";
    played.says("Half of it.");
    played.reports(RunEvent::UsageLimit {
        usage_limit: crate::protocol::usage_limit::UsageLimit {
            revision: 1,
            text: line.into(),
        },
    });
    played.fails(line);
    theater.ends(CHAT, "error").await;
    theater.looks().await;
    // Its time is the line's, a minute past.
    theater
        .until("planned", |theater| {
            let last = theater.messages(CHAT).pop().unwrap();
            last["autoContinue"]["at"]
                .as_str()
                .is_some_and(|at| at.ends_with("T00:00:00.000Z"))
        })
        .await;
    theater.nothing().await;
    // Its time came, and its account has room again.
    let mut come = theater.chat(CHAT);
    come["messages"][1]["autoContinue"]["at"] = iso(now() - 1000).into();
    come["archived"] = true.into();
    theater.save(&[come], |_| {});
    let usage = theater.app.state::<crate::usage::UsageState>();
    usage.read_as(ACCOUNT, "", room(3.0));
    changed(&theater.app, &[CHAT.into()], false);
    watch::look(&theater.app, true).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    theater.looks().await;
    let played = theater.next().await;
    assert_eq!(played.texts(), ["Build it", limits::CONTINUE]);
    let messages = theater.messages(CHAT);
    assert_eq!(messages[1]["autoContinue"]["off"], true);
    assert_eq!(messages[2]["sentBy"], "limit");
    assert_eq!(theater.chat(CHAT)["archived"], false);
    played.completes();
    theater.ends(CHAT, "complete").await;
    theater.nothing().await;
}

#[tokio::test]
async fn a_plan_moves_on_while_a_limit_is_used_up_and_waits_once_it_is_put_away() {
    let mut theater = Theater::open();
    let stopped = |plan: Value| {
        let mut reply = answered("Half.");
        reply["status"] = "error".into();
        reply["usageLimit"] = json!({"revision": 1, "text": "You've hit your session limit"});
        reply["autoContinue"] = plan;
        reply
    };
    let (past, earlier) = (iso(now() - 1000), iso(now() - 60_000));
    let waiting = json!({"at": past, "changedAt": earlier});
    let held = json!({"at": past, "changedAt": earlier, "held": true});
    theater.save(
        &[
            chat(CHAT, &[said("Go"), stopped(waiting)]),
            chat(OTHER, &[said("Go"), stopped(held.clone())]),
        ],
        |_| {},
    );
    let usage = theater.app.state::<crate::usage::UsageState>();
    usage.read_as(ACCOUNT, "", room(100.0));
    let look = || async {
        watch::look(&theater.app, true).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        watch::look(&theater.app, false).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
    };
    look().await;
    // Both move to the reset of the limit still used up, and the one put away stays so.
    let plan =
        |theater: &Theater, id: &str| theater.messages(id).pop().unwrap()["autoContinue"].clone();
    for id in [CHAT, OTHER] {
        let at = plan(&theater, id)["at"].as_str().unwrap().to_owned();
        assert!(at > iso(now() + 3_000_000), "{id}: {at}");
    }
    assert_eq!(plan(&theater, OTHER)["held"], true);
    // The limit reset: the one put away waits for its user.
    usage.read_as(ACCOUNT, "", room(2.0));
    let mut put_away = theater.chat(OTHER);
    put_away["messages"][1]["autoContinue"] = held;
    theater.save(&[put_away], |_| {});
    changed(&theater.app, &[OTHER.into()], false);
    look().await;
    theater.nothing().await;
    assert_eq!(theater.messages(OTHER).len(), 2);
}

#[tokio::test]
async fn a_workflow_s_chat_waits_for_its_workflow() {
    let mut theater = Theater::open();
    theater.save(&[chat(CHAT, &[]), chat(OTHER, &[])], |_| {});
    let mission = id();
    workflow_chats(
        &theater.app,
        serde_json::from_value(json!({
            "chats": [CHAT, OTHER], "missions": {OTHER: mission}, "assistants": [CHAT],
        }))
        .unwrap(),
    );
    let mut asked = ask(CHAT, Some(said("Go")));
    asked.workflow_assistant = true;
    send(&theater.app, theater.window(), asked).await.unwrap();
    let played = theater.next().await;
    assert!(played.request.workflow_assistant);
    let line = "You've hit your session limit · resets 11:59pm (UTC)";
    played.reports(RunEvent::UsageLimit {
        usage_limit: crate::protocol::usage_limit::UsageLimit {
            revision: 1,
            text: line.into(),
        },
    });
    played.fails(line);
    theater.ends(CHAT, "error").await;
    theater.nothing().await;
    assert!(theater
        .messages(CHAT)
        .pop()
        .unwrap()
        .get("autoContinue")
        .is_none());
    // What is queued for an orchestrator's chat goes with its mission, until that ended.
    let mut asked = ask(OTHER, Some(said("Go")));
    asked.mission = Some(json!({"runId": mission, "role": "orchestrator"}));
    send(&theater.app, theater.window(), asked).await.unwrap();
    let messages = vec![queued(OTHER, "And this", 1), queued(OTHER, "Thanks", 2)];
    theater.queue(messages).await;
    theater.next().await.completes();
    theater.ends(OTHER, "complete").await;
    theater.looks().await;
    let played = theater.next().await;
    assert_eq!(played.request.mission.as_ref().unwrap().run_id, mission);
    workflow_chats(
        &theater.app,
        serde_json::from_value(json!({"chats": [CHAT, OTHER]})).unwrap(),
    );
    played.completes();
    theater.ends(OTHER, "complete").await;
    theater.looks().await;
    let played = theater.next().await;
    assert_eq!(played.texts().last(), Some(&"Thanks"));
    assert!(played.request.mission.is_none());
}

#[tokio::test]
async fn a_chat_that_works_for_the_one_that_started_it_is_left_as_it_is() {
    let mut theater = Theater::open();
    let cached = || {
        let mut reply = answered("Done.");
        reply["usage"] = json!({
            "contextInput": 250_000, "cache": {"at": iso(now() - 55 * 60_000), "ttl": 3600},
        });
        reply
    };
    let asked = || {
        let mut task = said("Review it.");
        task["senders"] = json!([{"chatId": OTHER, "name": "Fix the login"}]);
        task
    };
    let started = |messages: &[Value]| {
        let mut work = chat(CHAT, messages);
        work["startedBy"] = json!({"chatId": OTHER});
        work
    };
    let save = |theater: &Theater, work: Value| {
        theater.save(&[work, chat(OTHER, &[said("Go")])], |workspace| {
            workspace["preferences"]["idleCompactTokens"] = 200_000.into();
        });
        changed(&theater.app, &[CHAT.to_owned()], false);
    };
    // Reads how the changed chats end, then looks at what they want.
    let look = async |theater: &Theater| {
        watch::look(&theater.app, true).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
    };
    // Its last message is its starter's, also once it went on after a usage limit.
    let mut limit = said("Continue where you left off.");
    limit["sentBy"] = "limit".into();
    for messages in [
        vec![asked(), cached()],
        vec![asked(), answered("Half."), limit, cached()],
    ] {
        save(&theater, started(&messages));
        look(&theater).await;
        theater.nothing().await;
        assert_eq!(theater.messages(CHAT).len(), messages.len());
    }
    // One the user goes on with themselves compacts as any chat does.
    let messages = [
        asked(),
        answered("Two bugs."),
        said("And the tests?"),
        cached(),
    ];
    save(&theater, started(&messages));
    look(&theater).await;
    theater.looks().await;
    assert!(theater.next().await.request.compact);
}

#[tokio::test]
async fn an_idle_chat_compacts_before_its_cache_expires() {
    let mut theater = Theater::open();
    let mut reply = answered("Done.");
    reply["usage"] =
        json!({"contextInput": 250_000, "cache": {"at": iso(now() - 55 * 60_000), "ttl": 3600}});
    theater.save(&[chat(CHAT, &[said("Go"), reply])], |_| {});
    let look = || async {
        watch::look(&theater.app, true).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        watch::look(&theater.app, false).await;
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    look().await;
    assert_eq!(theater.messages(CHAT).len(), 2, "Settings left it off");
    let chats = theater.saved()["conversations"].clone();
    theater.save(chats.as_array().unwrap(), |workspace| {
        workspace["preferences"]["idleCompactTokens"] = 200_000.into();
    });
    theater.looks().await;
    let played = theater.next().await;
    assert!(played.request.compact);
    assert_eq!(played.texts().last(), Some(&"/compact"));
    let saved = theater.chat(CHAT);
    assert_eq!(saved["messages"][2]["idleCompact"], true);
    assert_eq!(saved["messages"][3]["idleCompact"], true);
    assert_eq!(saved["messages"][3]["compact"], true);
    assert_eq!(saved["updatedAt"], "2026-12-20T14:00:00.000Z");
    played.completes();
    theater.ends(CHAT, "complete").await;
    assert_eq!(theater.chat(CHAT)["updatedAt"], "2026-12-20T14:00:00.000Z");
    theater.nothing().await;
}

#[tokio::test]
async fn a_comparison_s_next_run_begins_as_the_one_before_it_ends() {
    let mut theater = Theater::open();
    let third = id();
    let task = || said("Try it");
    theater.save(
        &[
            chat(CHAT, &[task()]),
            chat(OTHER, &[task()]),
            chat(&third, &[task()]),
        ],
        |workspace| {
            workspace["comparisons"] = json!([{
                "id": id(), "createdAt": iso(now()), "at": iso(now()), "isolation": "standalone",
                "oneAtATime": true,
                "runs": [{"conversationId": CHAT}, {"conversationId": OTHER}, {"conversationId": third}],
            }]);
        },
    );
    // The task is in each run's chat already, which its reply answers.
    send(&theater.app, theater.window(), ask(CHAT, None))
        .await
        .unwrap();
    let played = theater.next().await;
    assert_eq!(played.texts(), ["Try it"]);
    theater.nothing().await;
    played.fails("Provider overloaded");
    theater.ends(CHAT, "error").await;
    theater.looks().await;
    let played = theater.next().await;
    assert_eq!(played.request.conversation_id.as_deref(), Some(OTHER));
    assert_eq!(theater.messages(OTHER).len(), 2);
    theater.nothing().await;
    played.completes();
    theater.ends(OTHER, "complete").await;
    theater.looks().await;
    let played = theater.next().await;
    assert_eq!(
        played.request.conversation_id.as_deref(),
        Some(third.as_str())
    );
    played.completes();
    theater.ends(&third, "complete").await;
    theater.nothing().await;
}

#[tokio::test]
async fn a_panic_over_one_chat_leaves_the_others_their_messages() {
    let mut theater = Theater::open();
    let trap = Trap(CHAT, Default::default());
    theater.app.manage(trap);
    let waits = |id: &str| chat(id, &[said("Go"), answered("Done.")]);
    theater.save(&[waits(CHAT), waits(OTHER)], |workspace| {
        workspace["queuedMessages"] = json!([queued(CHAT, "One", 1), queued(OTHER, "Two", 2)]);
    });
    theater.looks().await;
    let played = theater.next().await;
    assert_eq!(played.request.conversation_id.as_deref(), Some(OTHER));
    played.completes();
    theater.ends(OTHER, "complete").await;
    // The one that panicked is left alone a while, rather than tried with every look.
    theater.nothing().await;
    let fallen = &theater.app.state::<Trap>().inner().1;
    assert_eq!(fallen.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(theater.messages(CHAT).len(), 2);
    assert_eq!(
        theater.saved()["queuedMessages"].as_array().unwrap().len(),
        1
    );
}

#[tokio::test]
async fn nothing_goes_by_itself_while_the_app_quits() {
    let mut theater = Theater::open();
    theater.save(
        &[chat(CHAT, &[said("Go"), answered("Done.")])],
        |workspace| {
            workspace["queuedMessages"] = json!([queued(CHAT, "Next", 1)]);
        },
    );
    let (one, two) = (pause(&theater.app), pause(&theater.app));
    theater.nothing().await;
    drop(one);
    theater.nothing().await;
    drop(two);
    theater.looks().await;
    assert_eq!(theater.next().await.texts(), ["Go", "Done.", "Next"]);
}

/// Waits until a real reply's chat is as `done` says, and lets its parked CLI go, which a test's
/// runtime would otherwise wait for.
async fn played_out(theater: &Theater, done: impl Fn(&[Value]) -> bool) -> Vec<Value> {
    let mut messages = theater.messages(CHAT);
    for _ in 0..1_500 {
        messages = theater.messages(CHAT);
        let idle = theater.app.state::<Runs>().of(CHAT).is_empty();
        if idle && done(&messages) || messages.iter().any(|message| message["status"] == "error") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    theater.app.state::<crate::pool::Pool>().shutdown().await;
    for message in &messages {
        eprintln!(
            "{} {}: {}",
            message["role"],
            message["status"],
            message_text(message)
        );
    }
    messages
}

/// Opt-in: the installed Claude answers a message and then the one queued behind it, with no window
/// from beginning to end.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_answers_a_queued_message_with_no_window() {
    let theater = Theater::installed();
    let mut fresh = chat(CHAT, &[]);
    fresh["settings"]["model"] = "haiku".into();
    fresh["settings"]["reasoning"] = "".into();
    let next = "Which word did I ask you to remember? Answer with that word alone.";
    theater.save(&[fresh], |workspace| {
        workspace["queuedMessages"] = json!([queued(CHAT, next, 1)]);
    });
    watch::keep_sending(&theater.app);
    let first = "Remember the word marimba. Answer with exactly the word Noted.";
    send(&theater.app, theater.window(), ask(CHAT, Some(said(first))))
        .await
        .unwrap();
    let messages = played_out(&theater, |messages| {
        messages.len() == 4 && messages[3]["status"] == "complete"
    })
    .await;
    assert_eq!(messages.len(), 4);
    assert!(message_text(&messages[1]).contains("Noted"));
    assert_eq!(message_text(&messages[2]), next);
    assert!(message_text(&messages[3])
        .to_lowercase()
        .contains("marimba"));
    assert_eq!(messages[3]["status"], "complete");
    assert!(messages[3]["usage"]["output"].as_u64().is_some());
    assert!(messages[3]["durationMs"].as_u64().is_some());
    // The chat's CLI went on with its session, which its cache tells.
    assert!(messages[3]["usage"]["cachedInput"]
        .as_u64()
        .is_some_and(|read| read > 0));
    for message in &messages {
        assert_eq!(crate::relay_sync::schema::message_problem(message), None);
    }
    assert_eq!(theater.saved()["queuedMessages"], json!([]));
}

/// Opt-in: a message queued while the installed Claude waits for a sub-agent takes that reply's
/// process over, is answered at once and joins the chat, with no window.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_hands_a_waiting_reply_to_a_queued_message_with_no_window() {
    let theater = Theater::installed();
    let mut fresh = chat(CHAT, &[]);
    fresh["settings"]["model"] = "sonnet".into();
    fresh["settings"]["reasoning"] = "".into();
    theater.save(&[fresh], |_| {});
    watch::keep_sending(&theater.app);
    let first = "This is an Agent Studio integration test in a disposable folder. Start exactly one sub-agent in the background with the Agent tool (run_in_background: true) whose task is: run the shell command sleep 40 && echo AGENT_DONE and report its output. Do not wait for it: end your turn right away, saying only that the agent started. When it reports back, reply with its output.";
    let next = "A quick question while the agent works: what is 17 + 25? Answer with the number only, and do not wait for the agent for this answer.";
    send(&theater.app, theater.window(), ask(CHAT, Some(said(first))))
        .await
        .unwrap();
    theater.queue(vec![queued(CHAT, next, 1)]).await;
    let messages = played_out(&theater, |messages| {
        messages.len() == 4 && messages[3]["status"] == "complete"
    })
    .await;
    assert_eq!(messages.len(), 4);
    assert_eq!(messages[1]["status"], "complete");
    assert_eq!(message_text(&messages[2]), next);
    assert_eq!(messages[3]["tookOver"], messages[1]["id"]);
    assert_eq!(messages[3]["status"], "complete");
    let written = messages[3].to_string();
    assert!(written.contains("42"), "{written}");
    assert!(written.contains("AGENT_DONE"), "{written}");
    assert_eq!(theater.heard(BEGAN).len(), 1);
    assert_eq!(theater.saved()["queuedMessages"], json!([]));
    for message in &messages {
        assert_eq!(crate::relay_sync::schema::message_problem(message), None);
    }
}
