//! The requests other devices send this computer through the relay, done by the app (`executeJob`
//! in src/lib/transport.ts, which a window still follows with an app that does not answer other
//! devices itself). The relay hands each over once, so one whose app ends is never done again.
//!
//! A request names an account or an environment of this computer, or it is refused. While it runs,
//! its progress goes to the relay shortly after it comes, and at once where somebody waits for it,
//! and each answer says whether the device that asked cancelled it. A reply is run as any other of
//! this computer's (sends.rs): the app records it in its chat, which that device published before
//! it asked, and a window follows it, so it ends here whatever becomes of the device or the relay.
//!
//! The relay keeps requests in memory alone, so one that started again knows none. The computer that
//! does a request tells it anew what was asked and by whom, with how it goes: whoever asked hears of its
//! end, and can stop it, as if nothing had happened (devices/routed.rs).
use super::{checks, events, presence, Devices, Work, SOURCES};
use crate::{
    background_work::tells,
    context_files, folders, live_output, live_usage, mcp, memories, native_instructions, panics,
    plugins,
    protocol::RunEvent,
    providers::{self, RunRequest},
    relay_sync::{
        json::{get, list, text},
        schema,
    },
    reply_feed::Heard,
    requests, screens,
    sends::{self, places, TakeOver},
    sign_in, worktrees, App,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{
    collections::hash_map::Entry,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard, OnceLock, PoisonError,
    },
    time::Duration,
};
use tokio_util::sync::CancellationToken;

/// How long after an event comes the relay gets it with those that came with it, and how often a
/// request that tells nothing new asks whether it was cancelled.
const UPDATE_EVERY: Duration = Duration::from_millis(700);
/// How long a request waits for an account another device has just added here, which comes with a
/// sync that may be behind it, and how often it looks.
const ACCOUNT_LOOKS: usize = if cfg!(test) { 4 } else { 20 };
const LOOK_EVERY: Duration = Duration::from_millis(500);
/// How long a reply waits for the sync to bring its chat, which the device that asked published
/// first.
const CHAT_WAIT: Duration = Duration::from_secs(10);
/// How long at most until the end of a request is sent again while the relay is away.
const END_AGAIN: Duration = Duration::from_secs(10);

const NOT_HERE: &str = "Remote requests must select a connection owned by this environment.";
const SIGN_IN_ENDED: &str = "This sign-in has ended. Open sign-in to start again.";
const UNSYNCED: &str = "Its computer could not sync with the relay. Try again.";

/// A request as the relay hands it over.
#[derive(Deserialize)]
struct Asked {
    id: String,
    /// The device that asked.
    #[serde(default)]
    source: String,
    method: String,
    #[serde(default)]
    args: Map<String, Value>,
}

impl Asked {
    /// The request as a relay that does not know it hears of it, but for a chat's messages, which the
    /// relay has of the chat itself.
    fn anew(&self) -> Value {
        let mut args = self.args.clone();
        if let Some(Value::Object(request)) = args.get_mut("request") {
            request.remove("messages");
            request.remove("takeOver");
        }
        json!({"source": self.source, "method": self.method, "args": args})
    }
}

/// Whether a request keeps this computer from leaving the relay (`workspaceNoticeRead`): a read's
/// late answer is nobody's loss, a screen's request ends with its page, and a sign-in waits here
/// until it ends, however the device that opened it leaves it.
fn holds(asked: &Asked) -> bool {
    let of = |key: &str, field: &str| asked.args.get(key).and_then(|value| text(value, field));
    !match asked.method.as_str() {
        "screens" | "signIn" | "signInCode" => true,
        "repository" => matches!(of("request", "op"), Some("branches" | "own")),
        "project" => true,
        "memories" => matches!(of("request", "op"), Some("read" | "skills")),
        "contextFiles" => matches!(
            of("request", "op"),
            Some("look" | "open" | "history" | "proposal")
        ),
        "pulls" => matches!(of("request", "op"), Some("list" | "files")),
        "account" => of("input", "action") == Some("workspaceMessages"),
        method => method == "liveOutput" || method.starts_with("toolOutput"),
    }
}

/// Begins the requests the relay handed over, each beside the others.
pub(super) fn begin(app: &App, link: u64, work: Vec<Value>) {
    for asked in work {
        let Ok(asked) = serde_json::from_value::<Asked>(asked) else {
            continue;
        };
        let devices = app.state::<Devices>();
        match devices.lock().work.entry(asked.id.clone()) {
            Entry::Occupied(_) => continue,
            Entry::Vacant(free) => {
                let chat = asked
                    .args
                    .get("request")
                    .filter(|_| asked.method == "run")
                    .and_then(|request| text(request, "conversationId"));
                free.insert(Work {
                    id: asked.id.clone(),
                    method: asked.method.clone(),
                    conversation_id: chat.map(str::to_owned),
                    holds: holds(&asked),
                    over: false,
                });
            }
        }
        crate::runtime::spawn(perform(app.clone(), link, asked));
    }
}

/// Does what a request asks and tells the relay how it goes and ends.
async fn perform(app: App, link: u64, asked: Asked) {
    let request = Arc::new(Request::of(&app, link, &asked));
    let telling = crate::runtime::spawn(request.clone().tell());
    // A panic ends this request alone, with its error (panics.rs).
    let end = panics::caught(answer(&app, &request, asked)).await;
    if let Some(work) = app.state::<Devices>().lock().work.get_mut(&request.id) {
        work.over = true;
    }
    request.over.cancel();
    // The update under way goes first, so the end is the last the relay hears.
    let _ = telling.await;
    request.end(end).await;
    app.state::<Devices>().lock().work.remove(&request.id);
}

/// A request under way, as the relay hears of it.
struct Request {
    app: App,
    /// The pairing it came through: what is told after another one is made goes nowhere.
    link: u64,
    id: String,
    method: String,
    /// What was asked, for a relay that does not know it.
    anew: Value,
    /// The chat whose title it writes.
    titles: Option<String>,
    told: Mutex<Told>,
    /// Something somebody waits for came.
    hurry: tokio::sync::Notify,
    over: CancellationToken,
    /// The device that asked cancelled it.
    cancelled: CancellationToken,
    /// The relay does not know it, and does not take it anew, as one of an earlier release.
    gone: AtomicBool,
    /// The sign-in it follows.
    signs_in: OnceLock<String>,
    /// What cut off the reply it ran.
    cut_off: OnceLock<Value>,
}

#[derive(Default)]
struct Told {
    events: Vec<Value>,
    /// Whether the relay holds them all.
    sent: bool,
}

/// Why the relay did not take an update: its refusal, or no status when it was not reached.
struct Refused {
    status: Option<u64>,
    reason: String,
}

impl Request {
    fn of(app: &App, link: u64, asked: &Asked) -> Self {
        Self {
            app: app.clone(),
            link,
            id: asked.id.clone(),
            method: asked.method.clone(),
            anew: asked.anew(),
            titles: asked
                .args
                .get("conversationId")
                .filter(|_| asked.method == "title")
                .and_then(Value::as_str)
                .map(str::to_owned),
            told: Mutex::default(),
            hurry: tokio::sync::Notify::new(),
            over: CancellationToken::new(),
            cancelled: CancellationToken::new(),
            gone: AtomicBool::new(false),
            signs_in: OnceLock::new(),
            cut_off: OnceLock::new(),
        }
    }

    fn told(&self) -> MutexGuard<'_, Told> {
        self.told.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// An event of the reply it runs.
    fn hear(&self, event: &RunEvent) {
        let Ok(event) = serde_json::to_value(event) else {
            return;
        };
        {
            let mut told = self.told();
            events::retain(&mut told.events, &event);
            told.sent = false;
        }
        if events::awaits_answer(&event) {
            self.hurry.notify_one();
        }
    }

    /// The state of the sign-in it follows, whose latest is all the device needs, and waits for.
    fn shows(&self, view: &sign_in::View) {
        if let Ok(view) = serde_json::to_value(view) {
            *self.told() = Told {
                events: vec![view],
                sent: false,
            };
            self.hurry.notify_one();
        }
    }

    /// Whether nobody hears of it any more: the app left the relay, or the relay let it go.
    fn unheard(&self) -> bool {
        self.gone.load(Ordering::SeqCst) || super::verified(&self.app) != Some(self.link)
    }

    /// Tells the relay how it goes until it is over.
    async fn tell(self: Arc<Self>) {
        let _ = panics::caught(async {
            loop {
                tokio::select! {
                    _ = self.over.cancelled() => return Ok::<(), String>(()),
                    _ = tokio::time::sleep(UPDATE_EVERY) => {}
                    _ = self.hurry.notified() => {}
                }
                if self.unheard() {
                    // The app may be paired with the same relay again before it ends.
                    if self.gone.load(Ordering::SeqCst) {
                        return Ok(());
                    }
                    continue;
                }
                self.update().await;
            }
        })
        .await;
    }

    /// Sends what came since the last update, or else asks whether the request was cancelled, and
    /// stops the work then.
    async fn update(&self) {
        let news = {
            let mut told = self.told();
            (!std::mem::replace(&mut told.sent, true))
                .then(|| json!({"status": "running", "events": told.events}))
        };
        let told = news.is_some();
        let answer = match news {
            Some(news) => self.tells(news).await,
            None => self.ask("GET", None).await,
        };
        match answer {
            Ok(held) => {
                if held.get("cancel") == Some(&Value::Bool(true)) {
                    self.cancelled.cancel();
                    self.stop();
                }
                // The relay gave it up meanwhile, having heard nothing of this computer: it hears all
                // of it again.
                if !matches!(text(&held, "status"), Some("running" | "queued")) {
                    self.told().sent = false;
                }
            }
            Err(refused) => {
                let unknown = refused.status == Some(404);
                if told && unknown {
                    self.gone.store(true, Ordering::SeqCst);
                }
                if told || unknown {
                    self.told().sent = false;
                }
            }
        }
    }

    /// Tells the relay how the request goes, with what was asked where the relay does not know that. A
    /// 404 is one that does not take it anew.
    async fn tells(&self, mut how: Value) -> Result<Value, Refused> {
        let told = self.ask("PUT", Some(&how)).await;
        if !matches!(&told, Err(refused) if refused.status == Some(404)) {
            return told;
        }
        how["request"] = self.anew.clone();
        let told = self.ask("PUT", Some(&how)).await;
        told.map_err(|refused| Refused {
            status: refused.status.map(|_| 404),
            ..refused
        })
    }

    /// Stops the work the device cancelled, each time the relay says so: a reply may not have begun
    /// yet the first time.
    fn stop(&self) {
        match self.method.as_str() {
            "run" => drop(requests::cancel_run(&self.app, &self.id)),
            "title" => {
                if let Some(chat) = &self.titles {
                    requests::cancel_title(&self.app, chat);
                }
            }
            "signIn" => {
                if let Some(id) = self.signs_in.get() {
                    self.app.state::<sign_in::SignIns>().cancel(id);
                }
            }
            _ => {}
        }
    }

    async fn ask(&self, method: &str, body: Option<&Value>) -> Result<Value, Refused> {
        let path = format!("v1/jobs/{}", self.id);
        match presence::ask(&self.app, self.link, method, &path, body).await {
            Ok((200, held)) => Ok(held),
            Ok((status, body)) => Err(Refused {
                status: Some(status),
                reason: presence::reason(status, &body),
            }),
            Err(reason) => Err(Refused {
                status: None,
                reason,
            }),
        }
    }

    /// Tells the relay how it ended, again for as long as the relay is away: the heartbeats name it
    /// meanwhile, so whoever asked waits. A result the relay refuses is named so, rather than leave
    /// the device to think that this computer went; a reply ends with its chat instead.
    async fn end(&self, end: Result<Value, String>) {
        let mut end = match end {
            Ok(result) if result == "cancelled" => ("cancelled", Some(result), None),
            Ok(result) => ("complete", Some(result), None),
            Err(error) => ("error", None, Some(error)),
        };
        let mut wait = Duration::from_secs(1);
        while !self.unheard() {
            let (status, result, error) = &end;
            let mut body = json!({"status": status, "events": self.told().events});
            if let Some(result) = result {
                body["result"] = result.clone();
            }
            if let Some(error) = error {
                body["error"] = error.as_str().into();
            }
            // By which it tells phones of the end, before it has the chat perhaps (relay/push.ts).
            if let Some(cut_off) = self.cut_off.get() {
                body["cutOff"] = cut_off.clone();
            }
            match self.tells(body).await {
                Ok(_) => return,
                Err(Refused {
                    status: Some(404), ..
                }) => return,
                Err(Refused {
                    status: Some(status),
                    reason,
                }) => {
                    if self.method == "run" || end.0 == "error" {
                        return;
                    }
                    let error = if status == 413 {
                        "The result is larger than the relay accepts.".into()
                    } else {
                        format!("The result could not be sent through the relay: {reason}")
                    };
                    end = ("error", None, Some(error));
                }
                Err(Refused { status: None, .. }) => {
                    tokio::time::sleep(wait).await;
                    wait = (wait * 2).min(END_AGAIN);
                }
            }
        }
    }
}

fn read<T: DeserializeOwned>(args: Map<String, Value>) -> Result<T, String> {
    serde_json::from_value(Value::Object(args))
        .map_err(|error| format!("This request could not be read: {error}"))
}

fn written<T: Serialize>(answer: T) -> Result<Value, String> {
    serde_json::to_value(answer).map_err(|_| "The answer could not be written.".into())
}

/// Waits until the account or the environment a request names is this computer's, as the saved
/// registry says, or refuses the request.
async fn owned(app: &App, asked: &Asked) -> Result<(), String> {
    let by_environment = matches!(
        asked.method.as_str(),
        "folders" | "screens" | "repository" | "pulls" | "project" | "memories" | "contextFiles"
    );
    let (key, kind) = if by_environment {
        ("environmentId", "environments")
    } else {
        ("connectionId", "connections")
    };
    let Some(named) = asked.args.get(key).and_then(Value::as_str) else {
        return Err(NOT_HERE.into());
    };
    let computer = crate::profiles::installation(app)?.id;
    for look in 0..=ACCOUNT_LOOKS {
        let fleet = presence::fleet(app);
        let here = list(&fleet, kind).iter().any(|item| {
            let environment = if by_environment {
                text(item, "id")
            } else {
                text(item, "environmentId")
            };
            text(item, "id") == Some(named)
                && environment.is_some_and(|id| places::execution_host(&fleet, id) == computer)
        });
        if here {
            return Ok(());
        }
        // An account another device has just added here comes with a sync.
        if by_environment {
            break;
        }
        if look == 0 {
            sync(app);
        }
        if look < ACCOUNT_LOOKS {
            tokio::time::sleep(LOOK_EVERY).await;
        }
    }
    Err(NOT_HERE.into())
}

/// Syncs with the relay now, in a task of its own: a sync cut short would lose what it publishes. Answers
/// whether that went.
fn sync(app: &App) -> tokio::task::JoinHandle<bool> {
    let app = app.clone();
    crate::runtime::spawn(async move {
        let polled = async { crate::relay_sync::poll(&app, false).await.map(drop) };
        panics::caught(polled).await.is_ok()
    })
}

/// Syncs until that goes, for as long as a reply waits for its chat, and answers whether it did.
async fn synced(app: &App) -> bool {
    let tries = async {
        while !sync(app).await.unwrap_or(false) {
            tokio::time::sleep(LOOK_EVERY).await;
        }
    };
    tokio::time::timeout(CHAT_WAIT, tries).await.is_ok()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Output {
    run_id: String,
    tool_id: String,
    #[serde(default)]
    index: usize,
    #[serde(default)]
    sheet: usize,
    #[serde(default)]
    start: usize,
    #[serde(default)]
    count: usize,
    #[serde(default)]
    head: Option<u64>,
    #[serde(default)]
    after: Option<live_output::Place>,
}

/// What a request about a chat's settings names.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Chat {
    #[serde(default)]
    provider: String,
    #[serde(default)]
    model: String,
    connection_id: String,
    #[serde(default)]
    conversation_id: Option<String>,
    #[serde(default)]
    location: Option<folders::ChatLocation>,
    #[serde(default)]
    forked: Option<bool>,
    #[serde(default)]
    force: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Named {
    conversation_id: String,
    provider: String,
    connection_id: String,
    first_message: String,
    #[serde(default)]
    folder: String,
}

/// What a request does with a running reply, or with one that ended.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reply<T> {
    run_id: String,
    connection_id: String,
    #[serde(alias = "answer")]
    input: T,
}

/// What a request does with a profile's plugins or MCP servers.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manage<T> {
    provider: String,
    connection_id: String,
    #[serde(default)]
    conversation_id: Option<String>,
    #[serde(default)]
    location: Option<folders::ChatLocation>,
    action: T,
}

/// What a request asks of an environment of this computer.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct At<T> {
    environment_id: String,
    request: T,
}

/// Does what a request asks. What it needs beside its arguments, it takes from this computer alone.
async fn answer(app: &App, request: &Arc<Request>, asked: Asked) -> Result<Value, String> {
    uuid::Uuid::parse_str(&asked.id).map_err(|_| "Invalid request")?;
    owned(app, &asked).await?;
    let args = asked.args;
    match asked.method.as_str() {
        "run" => run(app, request, args).await,
        "models" => {
            let chat: Chat = read(args)?;
            let provider = match chat.provider.as_str() {
                "" => "codex",
                provider => provider,
            };
            written(requests::models(app, provider, Some(&chat.connection_id)).await?)
        }
        "usage" => {
            let Chat {
                provider,
                model,
                connection_id: connection,
                force,
                ..
            } = read(args)?;
            let usage =
                requests::usage(app.clone(), &provider, &model, force, Some(&connection)).await;
            if usage.is_err() {
                checks::unread(app, &provider, &connection);
            }
            written(usage?)
        }
        "account" => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Account {
                connection_id: String,
                input: live_usage::Action,
            }
            let account: Account = read(args)?;
            requests::account(app, &account.connection_id, account.input).await
        }
        "title" => {
            let chat: Named = read(args)?;
            let title = requests::title(
                app.clone(),
                chat.conversation_id,
                chat.provider,
                chat.first_message,
                Some(chat.connection_id),
            );
            written(title.await?)
        }
        "folderIcon" => {
            let chat: Named = read(args)?;
            let icon = requests::folder_icon(
                app.clone(),
                chat.conversation_id,
                chat.provider,
                chat.folder,
                chat.first_message,
                Some(chat.connection_id),
            );
            written(icon.await?)
        }
        "folders" => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Folder {
                environment_id: String,
                #[serde(default)]
                path: String,
            }
            let folder: Folder = read(args)?;
            written(folders::list(app.clone(), folder.environment_id, folder.path).await?)
        }
        "context" => {
            let chat: Chat = read(args)?;
            let context = requests::context(
                app.clone(),
                chat.provider,
                chat.model,
                chat.location,
                Some(chat.connection_id),
                chat.conversation_id,
                chat.forked.unwrap_or(false),
                false,
            );
            written(context.await?)
        }
        "mentions" => {
            #[derive(Deserialize)]
            struct Search {
                kind: String,
                query: String,
                #[serde(flatten)]
                chat: Chat,
            }
            let Search { kind, query, chat } = read(args)?;
            let found = requests::mentions(
                app.clone(),
                chat.provider,
                chat.connection_id,
                chat.location,
                chat.conversation_id,
                kind,
                query,
            );
            written(found.await?)
        }
        "nativeInstructions" => {
            let chat: Chat = read(args)?;
            let instructions = native_instructions::read(
                app.clone(),
                chat.conversation_id.unwrap_or_default(),
                chat.provider,
                Some(chat.connection_id),
            );
            written(instructions.await?)
        }
        "mcp" => {
            let Manage::<mcp::Action> {
                provider,
                connection_id,
                conversation_id,
                location,
                action,
            } = read(args)?;
            let managed = mcp::manage(
                app.clone(),
                provider,
                connection_id,
                conversation_id,
                location,
                action,
            );
            written(managed.await?)
        }
        "plugins" => {
            let kind = args.get("action").and_then(|action| text(action, "kind"));
            let reads = matches!(kind, Some("list" | "details" | "eval" | "cancel"));
            let Manage::<plugins::Action> {
                provider,
                connection_id,
                conversation_id,
                location,
                action,
            } = read(args)?;
            let managed = plugins::manage(
                app.clone(),
                provider,
                connection_id,
                conversation_id,
                location,
                action,
            )
            .await;
            // A window shows the sources of this computer's profiles from a copy of its own.
            if !reads {
                let _ = app.emit(SOURCES, ());
            }
            written(managed?)
        }
        "toolOutput" => {
            let output: Output = read(args)?;
            written(requests::output(app, output.run_id, output.tool_id).await?)
        }
        "liveOutput" => {
            let o: Output = read(args)?;
            written(requests::live_output(app, o.run_id, o.tool_id, o.after).await)
        }
        "toolOutputImage" => {
            let o: Output = read(args)?;
            written(requests::output_image(app, o.run_id, o.tool_id, o.index).await?)
        }
        "toolOutputModel" => {
            let o: Output = read(args)?;
            written(requests::output_model(app, o.run_id, o.tool_id, o.index).await?)
        }
        "toolOutputModelViews" => model_views(app, read(args)?).await,
        "toolOutputTable" => {
            let o: Output = read(args)?;
            let rows = requests::Rows {
                sheet: o.sheet,
                start: o.start,
                count: o.count,
            };
            written(requests::output_table(app, o.run_id, o.tool_id, o.index, rows).await?)
        }
        "toolOutputDocument" => {
            let o: Output = read(args)?;
            written(requests::output_document(app, o.run_id, o.tool_id, o.index, o.head).await?)
        }
        "toolOutputFile" => {
            let o: Output = read(args)?;
            written(requests::output_file(app, o.run_id, o.tool_id, o.index).await?)
        }
        "undoFiles" => {
            let undo: requests::Undo = read(args)?;
            let undone = requests::undo_files(app.clone(), undo, crate::chats::By::App).await?;
            if undone.undone || !undone.went.is_empty() {
                crate::reply_record::publish_now(app);
            }
            written(undone)
        }
        "answer" => {
            let reply: Reply<providers::questions::Answer> = read(args)?;
            let questions = app.state::<providers::questions::Questions>();
            let answered = questions.answer(&reply.run_id, Some(&reply.connection_id), reply.input);
            written(answered.await?)
        }
        "elicitation" => {
            let reply: Reply<providers::elicitation::Input> = read(args)?;
            let forms = &app.state::<providers::questions::Questions>().inner().2;
            let managed = forms.manage(&reply.run_id, Some(&reply.connection_id), reply.input);
            written(managed.await?)
        }
        "steer" => {
            let reply: Reply<providers::steering::Message> = read(args)?;
            let connection = Some(reply.connection_id.as_str());
            written(requests::steer(app, &reply.run_id, connection, reply.input).await?)
        }
        "release" => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Release {
                conversation_id: String,
                #[serde(default)]
                closed: bool,
            }
            let release: Release = read(args)?;
            written(requests::release(app, &release.conversation_id, release.closed).await?)
        }
        "stopWork" => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Stop {
                conversation_id: String,
                id: String,
            }
            let stop: Stop = read(args)?;
            let work = crate::background_work::stop(app, &stop.conversation_id, &stop.id);
            written(work.await?)
        }
        "tellAgent" => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Told {
                conversation_id: String,
                agent: String,
                words: tells::Words,
            }
            let told: Told = read(args)?;
            written(tells::tell(app, &told.conversation_id, &told.agent, told.words).await?)
        }
        "untellAgent" => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Back {
                conversation_id: String,
                run_id: String,
                agent: String,
                id: String,
            }
            let own: Back = read(args)?;
            let back =
                tells::take_back(app, &own.conversation_id, &own.run_id, &own.agent, &own.id);
            written(back.await?)
        }
        // Chats a stop cut off go on from there, as an interface here has them.
        "goOn" => {
            #[derive(Deserialize)]
            struct GoOn {
                chats: Vec<sends::after_stop::GoOn>,
            }
            let asked: GoOn = read(args)?;
            // What its user did there last comes first, as that they put away a chat which one of these
            // had started.
            if !synced(app).await {
                return Err(UNSYNCED.into());
            }
            written(sends::after_stop::go_on(app, asked.chats).await)
        }
        "screens" => {
            let at: At<screens::Request> = read(args)?;
            screens::manage_screen(app.clone(), at.request).await
        }
        "repository" => {
            let at: At<worktrees::chats::Request> = read(args)?;
            worktrees::chats::manage(app.clone(), at.environment_id, at.request).await
        }
        "pulls" => {
            let at: At<worktrees::pulls::Request> = read(args)?;
            worktrees::pulls::manage(app.clone(), at.environment_id, at.request).await
        }
        "project" => {
            let at: At<worktrees::files::Request> = read(args)?;
            worktrees::files::manage(app.clone(), at.environment_id, at.request).await
        }
        "memories" => {
            let at: At<memories::files::Request> = read(args)?;
            memories::files::manage(app.clone(), at.environment_id, at.request).await
        }
        "contextFiles" => {
            let at: At<context_files::Request> = read(args)?;
            context_files::manage(app.clone(), at.environment_id, at.request).await
        }
        "signIn" => sign_in(app, request, read(args)?).await,
        "signInCode" => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Code {
                connection_id: String,
                id: String,
                code: String,
            }
            let code: Code = read(args)?;
            let sign_ins = app.state::<sign_in::SignIns>();
            // Only a sign-in still waiting here, for the connection the code was sent for.
            let waits = sign_ins.list().iter().any(|view| {
                view.id == code.id && view.connection_id.as_ref() == Some(&code.connection_id)
            });
            if !waits {
                return Err(SIGN_IN_ENDED.into());
            }
            let notify = sign_in::notifier(app);
            written(sign_ins.code(&code.id, &code.code, &notify).await?)
        }
        _ => {
            Err("This computer’s Agent Studio does not know this request. Update it there.".into())
        }
    }
}

/// Runs a chat's reply for the device that sent its message.
async fn run(
    app: &App,
    request: &Arc<Request>,
    mut args: Map<String, Value>,
) -> Result<Value, String> {
    let connection = args
        .get("connectionId")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let asked = args.remove("request").unwrap_or_default();
    if text(&asked, "runId") != Some(request.id.as_str()) {
        return Err("Remote run identity mismatch.".into());
    }
    let take_over = take_over(&asked);
    let read: RunRequest = serde_json::from_value(asked)
        .map_err(|error| format!("This request could not be read: {error}"))?;
    // The device published the chat, with the message and the reply that answers it, before it
    // asked for the reply, which is recorded there as it goes.
    if let (Some(chat), None) = (&read.conversation_id, &read.take_over) {
        if !holds_run(app, chat, &read.run_id).await {
            let _ = tokio::time::timeout(CHAT_WAIT, sync(app)).await;
        }
    }
    if request.cancelled.is_cancelled() {
        return Ok("cancelled".into());
    }
    let hearing = request.clone();
    let heard: Heard = Arc::new(move |event| hearing.hear(event));
    let (chat, run) = (read.conversation_id.clone(), read.run_id.clone());
    let end = sends::for_device(app.clone(), read, connection, heard, take_over).await;
    if let Some(chat) = chat {
        let mark = cut_off(app, chat, run).await;
        mark.into_iter()
            .for_each(|mark| drop(request.cut_off.set(mark)));
    }
    end.map(Value::from)
}

/// What cut the reply `run` of a chat off, as that is saved, or as the app keeps it where the disk did not
/// take it.
async fn cut_off(app: &App, chat: String, run: String) -> Option<Value> {
    let records = app.try_state::<crate::reply_record::Records>();
    if let Some(kept) = records.and_then(|records| records.cut_off(&run)) {
        return Some(kept);
    }
    let root = app.path().app_local_data_dir().ok()?;
    panics::spawn_blocking(move || {
        let chat = crate::chat_files::WORKSPACE.find(&root, &chat).ok()??;
        let reply = crate::reply_record::reply_in(&chat, &run)?;
        crate::cut_off::of(&Value::Object(reply)).cloned()
    })
    .await
    .ok()?
}

/// Whether a chat is saved here with the reply of this run.
async fn holds_run(app: &App, chat: &str, run: &str) -> bool {
    crate::saved_conversation(app, chat)
        .await
        .and_then(|chat| chat.messages)
        .is_some_and(|messages| messages.iter().any(|message| message.run_id == run))
}

/// The message and the reply a take-over adds to its chat, which the device that asks for it made
/// and adds to its own copy of the chat as this computer confirms it (`joinTakeOver` in
/// src/routes/+page.svelte).
fn take_over(asked: &Value) -> Option<TakeOver> {
    let [message, reply] = list(get(asked, "takeOver")?, "messages") else {
        return None;
    };
    let (message, reply) = (schema::message(message)?, schema::message(reply)?);
    let fits = text(&message, "role") == Some("user")
        && text(&reply, "role") == Some("assistant")
        && text(&reply, "id") == text(asked, "assistantId")
        && text(&reply, "runId") == text(asked, "runId");
    let at = text(&reply, "createdAt")?.to_owned();
    fits.then_some(TakeOver { message, reply, at })
}

/// Views of a model this computer keeps: a window draws them, unless those of an earlier drawing
/// are all there is to send.
async fn model_views(app: &App, output: Output) -> Result<Value, String> {
    let (run, tool, index) = (output.run_id, output.tool_id, output.index);
    let drawings = &app.state::<Devices>().inner().drawings;
    match drawings.draw(app, &run, &tool, index).await {
        Ok(views) => Ok(views),
        Err(error) => {
            let kept = requests::output_model_views(app, run, tool, index).await?;
            if kept.views.is_empty() {
                return Err(error);
            }
            Ok(json!({ "views": written(kept.views)? }))
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SignIn {
    provider: String,
    connection_id: String,
}

/// A sign-in another device opened on this computer: its CLI waits here, opening nothing, while
/// that device shows its page and code, which hears of each state until the sign-in ends.
async fn sign_in(app: &App, request: &Arc<Request>, asked: SignIn) -> Result<Value, String> {
    // Heard from before it starts, since it can end before its first state is here.
    let mut views = app.state::<Devices>().sign_ins.0.subscribe();
    let first = requests::sign_in(app.clone(), asked.provider, Some(asked.connection_id), true)
        .await?
        .ok_or("This agent signs in on its own computer.")?;
    let _ = request.signs_in.set(first.id.clone());
    request.shows(&first);
    loop {
        match views.recv().await {
            Ok(view) if view.id == first.id => {
                request.shows(&view);
                if view.phase != sign_in::Phase::Waiting {
                    return written(view);
                }
            }
            Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
            Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                return Err(SIGN_IN_ENDED.into())
            }
        }
    }
}
