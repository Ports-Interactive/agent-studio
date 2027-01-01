//! The app starts every reply this computer runs (docs/decisions/one-core.md): the messages
//! the user sends, the ones queued behind a running reply (queue.rs), and the chats it goes on with
//! by itself, after a usage limit (limits.rs), before a prompt cache expires (idle.rs) and as a
//! comparison's run before it ends.
//!
//! The window did all of it: it added the message to the chat, made the run request from its copy of
//! the chat, and kept the timers, so a queued message waited for good with no window open. Now the
//! app adds the message and the reply that answers it to the chat as it is saved, in one save with
//! the queue it leaves, makes the request from that chat (letter.rs, request.rs) and runs the reply,
//! which it records as it goes (reply_record.rs). An interface asks for a send (`send`), which
//! answers at once, and follows the reply like any other it finds in the chat (reply_feed.rs). Of one
//! the app sends by itself it hears as of a chat the sync saved, and then that a reply began
//! (`BEGAN`).
//!
//! What another device asks for through the relay comes as a request it made itself of a chat it
//! changed and published first (`for_device`, devices/jobs.rs).
pub mod accounts;
pub mod after_stop;
pub mod idle;
pub mod letter;
pub mod limits;
pub mod places;
pub mod queue;
mod remote;
pub mod request;
mod watch;

#[cfg(test)]
mod differential_tests;
#[cfg(test)]
pub(crate) mod tests;

pub use watch::{keep_sending, pause, paused, queues_wait, Pause, Waits, WorkflowChats};

use crate::{
    chats,
    providers::{sessions::STALE_HISTORY, RunRequest},
    reply_feed::{Feed, Heard, Window},
    runner::{Runs, BUSY},
    workspace_file::Edited,
    App,
};
use letter::{Composed, Letter, Standing};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// Workspace-wide instructions Claude chats have until Settings changes them
/// (`defaultClaudeInstructions` in src/lib/claude-instructions.ts, whose test compares the two).
pub const CLAUDE_INSTRUCTIONS: &str = include_str!("sends/claude-instructions.txt");
/// What the window hears as the app begins a reply by itself: the chat and the reply's run.
pub const BEGAN: &str = "studio-reply";
/// What it hears when a queued message waits although the reply before it is idle, and why.
const WAITS_ON: &str = "studio-queued-waits";
const NOT_SAVED: &str = "This chat is not saved on this computer.";

/// What the app keeps of the messages it sends, for its life.
#[derive(Default)]
pub struct Sends {
    pub accounts: accounts::Accounts,
    watch: watch::Watch,
}

impl Sends {
    /// Looks now at what waits to be sent.
    pub fn wake(&self) {
        self.watch.wake();
    }

    /// Whether a workflow drives this chat, and so sends it on by itself.
    pub fn is_driven(&self, chat: &str) -> bool {
        self.watch.driven(chat)
    }
}

/// A message an interface asks the app to send.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    pub conversation_id: String,
    /// The user's message as the chat keeps it: none answers the chat's last message again.
    #[serde(default)]
    pub message: Option<Value>,
    /// The ids the reply takes, which the interface shows it by until the app has it.
    pub reply_id: String,
    pub run_id: String,
    #[serde(default)]
    pub at: Option<String>,
    /// The model's name as the interface shows it.
    #[serde(default)]
    pub model_name: Option<String>,
    #[serde(default)]
    pub compact: bool,
    #[serde(default)]
    pub goal: Option<Value>,
    #[serde(default)]
    pub review: Option<Value>,
    #[serde(default)]
    pub mission: Option<Value>,
    #[serde(default)]
    pub workflow_assistant: bool,
    #[serde(default)]
    pub rewound: bool,
    /// The settings the reply runs with, as the interface held them when its user sent the message.
    #[serde(default)]
    pub settings: Option<Value>,
}

/// What became of it.
#[derive(Clone, Debug, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Answer {
    /// The chat holds it, and its reply runs.
    Sent {
        /// The message as the chat keeps it, when the ask brought one the chat lacked.
        #[serde(skip_serializing_if = "Option::is_none")]
        message: Option<Value>,
        reply: Value,
    },
    /// Another reply of the chat runs, which the app may have begun itself: nothing was sent.
    Busy,
}

/// Why a send did not go.
#[derive(Debug, PartialEq)]
enum Unsent {
    Busy,
    /// The chat is no longer as it was when the app decided to send by itself.
    Changed,
    Failed(String),
}

/// Whether what the app decided from a chat holds for the chat as it ends now, and the workspace
/// beside it.
pub(crate) type Still = Box<dyn FnOnce(&Standing, &Map<String, Value>) -> bool + Send>;

/// What a send of the app's own depends on, checked again as the chat is saved.
struct Own {
    /// The queued message it is, which leaves the queue in the same save.
    queued: Option<String>,
    still: Still,
}

fn now_iso() -> String {
    crate::diagnostics::rfc3339(crate::diagnostics::now_ms())
}

/// Sends a message the interface `interface` asks for: adds it and its reply to the chat, starts the
/// reply and answers, while the reply runs on. The interface follows it by its run, and the others
/// hear of the chat and of the reply as of those the app sends by itself.
pub async fn send(app: &App, interface: u64, ask: Ask) -> Result<Answer, String> {
    for id in [&ask.conversation_id, &ask.reply_id, &ask.run_id] {
        uuid::Uuid::parse_str(id).map_err(|_| "This message could not be read.")?;
    }
    let letter = Letter {
        message: ask.message,
        reply_id: ask.reply_id,
        run_id: ask.run_id,
        at: ask.at.unwrap_or_else(now_iso),
        model_name: ask.model_name,
        compact: ask.compact,
        goal: ask.goal,
        review: ask.review,
        mission: ask.mission,
        assistant: ask.workflow_assistant,
        rewound: ask.rewound,
        settings: ask.settings,
        ..Letter::default()
    };
    let by = chats::By::Interface(interface);
    // An account another computer runs answers there, which the sync brings here (remote.rs).
    let host = remote_host(app, &ask.conversation_id).await?;
    let delivered = match host {
        Some(host) => {
            let still: Still = Box::new(|_, _| true);
            remote::deliver(app, &ask.conversation_id, letter, host, still).await
        }
        None => deliver(app, &ask.conversation_id, letter, Err(by)).await,
    };
    match delivered {
        Ok(made) => Ok(Answer::Sent {
            message: made.message,
            reply: made.reply,
        }),
        Err(Unsent::Busy) => Ok(Answer::Busy),
        Err(Unsent::Changed) => Err(NOT_SAVED.into()),
        Err(Unsent::Failed(error)) => Err(error),
    }
}

/// A message of Agent Studio's own, which a workflow sends (docs/promises/workflows.md) or another
/// chat's agent (`chat_calls`): its reply runs here or on the computer that runs the chat's account,
/// and the answer is the reply's id, at once, while it runs on. `mission` names the dynamic workflow
/// the chat orchestrates, whose tools its agent gets.
pub async fn by_app(
    app: &App,
    chat: &str,
    message: Value,
    mission: Option<Value>,
) -> Result<String, String> {
    let own = (mission, None);
    let reply = by_app_while(app, chat, message, own, Box::new(|_, _| true)).await?;
    Ok(reply["id"].as_str().unwrap_or_default().to_owned())
}

/// The same, where the chat is `still` as whoever sends this read it: it is asked again as the chat is
/// saved, since its user or another agent may have written there meanwhile. `settings` are those the chat has
/// from then on, where it is given any. Answers the reply, running.
pub(crate) async fn by_app_while(
    app: &App,
    chat: &str,
    message: Value,
    (mission, settings): (Option<Value>, Option<Value>),
    still: Still,
) -> Result<Value, String> {
    // Its workflow's tools go with every message of an orchestrator's or an assistant's chat.
    let role = app.state::<Sends>().watch.role(chat);
    let letter = Letter {
        message: Some(message),
        reply_id: uuid::Uuid::new_v4().to_string(),
        run_id: uuid::Uuid::new_v4().to_string(),
        at: now_iso(),
        mission: mission.or(role.mission),
        assistant: role.assistant,
        becomes: settings,
        ..Letter::default()
    };
    let host = match &letter.becomes {
        Some(settings) => host_of(app, settings)?,
        None => remote_host(app, chat).await?,
    };
    let delivered = match host {
        Some(host) => remote::deliver(app, chat, letter, host, still).await,
        None => {
            let own = Own {
                queued: None,
                still,
            };
            deliver(app, chat, letter, Ok(own)).await
        }
    };
    match delivered {
        Ok(made) => Ok(made.reply),
        Err(Unsent::Busy) => Err("Its reply is still running.".into()),
        Err(Unsent::Changed) => Err("It went on meanwhile.".into()),
        Err(Unsent::Failed(error)) => Err(error),
    }
}

/// The computer that runs the chat's account, where that is another than this one.
async fn remote_host(app: &App, chat: &str) -> Result<Option<String>, String> {
    let saved = crate::saved_conversation(app, chat)
        .await
        .ok_or(NOT_SAVED)?;
    host_of(app, &saved.settings)
}
/// The computer that runs the account of these settings, where that is another than this one.
fn host_of(app: &App, settings: &Value) -> Result<Option<String>, String> {
    let Some(connection) = settings["connectionId"]
        .as_str()
        .filter(|id| !id.is_empty())
    else {
        return Ok(None);
    };
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "Cannot locate app data")?;
    let unread = "The saved accounts could not be read.";
    let fleet = crate::saved::fleet(&root, unread, unread)?;
    let environment = places::connection(&fleet, connection)
        .and_then(|found| crate::relay_sync::json::text(found, "environmentId"))
        .ok_or("This connection no longer exists. Choose an account in Connections.")?;
    let host = places::execution_host(&fleet, environment).to_owned();
    let here = crate::profiles::installation(app)?.id;
    Ok((host != here).then_some(host))
}

/// Makes of the chat what a letter sends it, as it is saved.
fn compose(
    app: &App,
    chat: &str,
    index: &Map<String, Value>,
    letter: &Letter,
) -> Result<Composed, String> {
    let sends = app.state::<Sends>();
    letter::compose(chat, index, letter, &|provider, connection, model| {
        sends.accounts.name(provider, connection, model)
    })
}

/// What a send made, for whoever asked for it.
struct Delivered {
    message: Option<Value>,
    reply: Value,
}

/// Adds a letter's message and the reply that answers it to the chat, and starts the reply: one the
/// app sends by itself (`Ok`), which every interface hears of, or one an interface asked for
/// (`Err`), which the others hear of.
async fn deliver(
    app: &App,
    chat: &str,
    letter: Letter,
    own: Result<Own, chats::By>,
) -> Result<Delivered, Unsent> {
    let runs = app.state::<Runs>();
    let run_id = letter.run_id.clone();
    let cancel = CancellationToken::new();
    runs.reserve(&run_id, chat, cancel.clone())
        .map_err(|error| {
            if error == BUSY {
                Unsent::Busy
            } else {
                Unsent::Failed(error)
            }
        })?;
    // A window that reloads from here on finds the reply among those this app runs, so it never
    // takes the chat's running reply for an interrupted one.
    let feed = runs.2.open_sent(&run_id, chat.into());
    let unsent = |unsent: Unsent| {
        runs.forget(&run_id);
        runs.2.forget(&feed);
        Err(unsent)
    };
    let by = *own.as_ref().err().unwrap_or(&chats::By::App);
    let handle = app.clone();
    let made = chats::change_own(app, Some(chat), by, move |text, index| {
        let mut left = None;
        if let Ok(own) = own {
            let standing = Standing::of(text).ok_or(request::UNREADABLE)?;
            if !(own.still)(&standing, index) {
                return Ok((Edited::default(), None));
            }
            left = own
                .queued
                .and_then(|queued| queue::without(index, &[&queued]));
        }
        let answered = match &letter.answer {
            Some(answer) => Some(letter::answered(text, answer)?),
            None => None,
        };
        let text = answered.as_deref().unwrap_or(text);
        let text = &*letter::becoming(text, &letter, index)?;
        let made = compose(&handle, text, index, &letter)?;
        let edited = Edited {
            text: Some(letter::joined(
                text,
                made.message.as_ref(),
                &made.reply,
                &letter.at,
                letter.idle,
            )?),
            index: left,
        };
        Ok((edited, Some(made)))
    })
    .await;
    let made = match made {
        Ok(Some(Some(made))) => made,
        Ok(Some(None)) => return unsent(Unsent::Changed),
        Ok(None) => return unsent(Unsent::Failed(NOT_SAVED.into())),
        Err(error) => return unsent(Unsent::Failed(error)),
    };
    crate::reply_record::publish_now(app);
    let Composed {
        message,
        reply,
        request,
        connection,
        ..
    } = made;
    crate::runtime::spawn(run_sent(
        app.clone(),
        chat.to_owned(),
        request,
        connection,
        feed,
        cancel,
    ));
    began(app, by, chat, &run_id);
    Ok(Delivered { message, reply })
}

/// Tells each interface but the one that asked for it (`by`) that a reply runs in a chat it already
/// heard changed, which it then follows.
fn began(app: &App, by: chats::By, chat: &str, run_id: &str) {
    by.tell(
        app,
        BEGAN,
        serde_json::json!({"conversationId": chat, "runId": run_id}),
    );
}

/// Runs a reply the chat holds already, once the one before it has let go of its process.
async fn run_sent(
    app: App,
    chat: String,
    request: RunRequest,
    connection: Option<String>,
    feed: Arc<Feed>,
    cancel: CancellationToken,
) {
    let account = Account::of(&request, connection.clone());
    app.state::<Sends>().watch.asked(&request);
    // A panic ends this reply alone, which says so, as one of the reply itself does (panics.rs).
    let ready = crate::panics::caught(async {
        let runs = app.state::<Runs>();
        runs.stopped(&request.run_id, &chat).await?;
        profile(&app, &request, connection.as_deref())
    })
    .await;
    let result = match ready {
        Ok(profile) => {
            run(
                app.clone(),
                profile,
                request,
                connection,
                feed.clone(),
                cancel,
            )
            .await
        }
        // It never reached its CLI: the chat's reply says why.
        Err(error) => {
            if let Some(record) = crate::reply_record::start(&app, &request, &feed) {
                record.end(&Err(error.clone())).await;
            }
            Err(error)
        }
    };
    finish(&app, &account, &feed, result);
}

/// Runs a reply under its account's profile, which the app records in its chat (reply_record.rs).
async fn run(
    app: App,
    profile: crate::profiles::Profile,
    request: RunRequest,
    connection: Option<String>,
    feed: Arc<Feed>,
    cancel: CancellationToken,
) -> Result<String, String> {
    #[cfg(test)]
    if let Some(stage) = app.try_state::<tests::Stage>() {
        return stage.run(&app, request, &feed, cancel).await;
    }
    let reply = crate::runner::run(app, request, feed, cancel, connection);
    crate::profiles::scope(profile, reply).await
}

/// The account profile a request runs under, its folder and settings checked.
fn profile(
    app: &App,
    request: &RunRequest,
    connection: Option<&str>,
) -> Result<crate::profiles::Profile, String> {
    request.validate()?;
    crate::folders::validate_chat(app, request.location.as_ref(), connection)?;
    let mut profile = crate::profiles::resolve(app, &request.agent.provider, connection)?;
    profile.folder_distribution = request
        .location
        .as_ref()
        .map(|location| crate::folders::environment_distribution(app, &location.environment_id))
        .transpose()?
        .flatten();
    Ok(profile)
}

/// The account a reply ran on.
pub struct Account {
    provider: String,
    connection: Option<String>,
}

impl Account {
    pub fn of(request: &RunRequest, connection: Option<String>) -> Self {
        Self {
            provider: request.agent.provider.clone(),
            connection,
        }
    }
}

/// A reply of this computer's ended, whoever asked for it: its place is free, the window that
/// follows it hears its end, and what its chat waited to send goes.
pub fn finish(app: &App, account: &Account, feed: &Arc<Feed>, result: Result<String, String>) {
    let (runs, sends) = (app.state::<Runs>(), app.try_state::<Sends>());
    // Noted first, so that whoever finds its place free finds how it ended.
    if let Some(sends) = &sends {
        let connection = account.connection.as_deref();
        sends.accounts.replied(connection, &result);
        match &result {
            Ok(status) if status == "complete" => {
                sends.accounts.found(&account.provider, connection, true)
            }
            Err(error) if error.contains("login needs attention") => {
                sends.accounts.found(&account.provider, connection, false)
            }
            _ => {}
        }
        if let Some(chat) = feed.conversation() {
            sends.watch.ended(chat, feed.run_id());
        }
    }
    runs.forget(feed.run_id());
    runs.2.finish(feed, result);
    crate::prune_chat_images(app);
    let Some(sends) = sends else {
        return;
    };
    sends.wake();
    // A workflow waiting for this reply goes on at once, and so does a chat's starter.
    if let Some(flows) = app.try_state::<crate::workflows::Workflows>() {
        flows.wake();
    }
}

/// A running reply's CLI is idle while background work it waits for goes on (`wait` numbers that
/// stretch), or works again: the chat's next queued message goes to it at once (queue.rs).
pub fn waits(app: &App, chat: &str, run: &str, wait: Option<u64>) {
    if let Some(sends) = app.try_state::<Sends>() {
        sends.watch.waits(chat, run, wait);
    }
}

/// Chats changed here, by a window or by the sync. Something may have come to send at once (`now`)
/// where the workspace's settings did too, which hold the queued messages, or what a chat's next one
/// goes with.
pub fn changed(app: &App, chats: &[String], now: bool) {
    if let Some(sends) = app.try_state::<Sends>() {
        sends.watch.changed(chats, now);
    }
}

/// The chats the app's workflows work in (docs/promises/workflows.md, workflows/supervisor.rs),
/// which never go on by themselves, and which of them orchestrate a dynamic workflow or assist with
/// a static one. The app goes on with chats by itself once it knows them and a window started.
pub fn workflow_chats(app: &App, chats: WorkflowChats) {
    app.state::<Sends>().watch.workflows(chats);
}

/// A window said that what its start changed is saved: it ended the replies the app's last stop
/// interrupted and moved the last session's chats to History, which the app waits for before it goes
/// on with chats by itself.
pub fn window_started(app: &App) {
    app.state::<Sends>().watch.window_started();
}

/// Holds queued messages for an interface that takes them back, so that nobody sends one meanwhile,
/// and answers those it held: one already sent, or on its way to a reply that only waits for
/// background work, stays with its chat.
pub async fn hold_queued(app: &App, ids: Vec<String>) -> Result<Vec<String>, String> {
    let handle = app.clone();
    let held = chats::change_own(app, None, chats::By::App, move |_, index| {
        let ids: std::collections::HashSet<String> = {
            let sends = handle.state::<Sends>();
            let waiting = queue::by_chat(index);
            let there = waiting
                .values()
                .flatten()
                .filter_map(|message| crate::relay_sync::json::id(message));
            there
                .filter(|id| ids.iter().any(|asked| asked == id) && !sends.watch.going(id))
                .map(str::to_owned)
                .collect()
        };
        let edited = Edited {
            text: None,
            index: queue::held(index, &ids),
        };
        Ok((edited, ids.into_iter().collect()))
    })
    .await?;
    crate::reply_record::publish_now(app);
    Ok(held.unwrap_or_default())
}

/// A request an interface or another device made itself, ready to run, and the account profile it
/// runs under.
async fn prepared(
    app: &App,
    request: RunRequest,
    connection: Option<&str>,
) -> Result<(RunRequest, crate::profiles::Profile), String> {
    request.validate()?;
    // A request from an app older than the image store carries its images inline: keep them
    // and send references on, as every other request does.
    let request = if request
        .messages
        .iter()
        .flat_map(|message| &message.images)
        .any(|image| image.data.is_some())
    {
        let root = crate::chat_images::root(app)?;
        crate::panics::spawn_blocking(move || {
            let mut request = request;
            crate::chat_images::store_request(&root, &mut request).map(|_| request)
        })
        .await
        .map_err(|_| "Cannot keep the images of this message")??
    } else {
        request
    };
    // A request from a window or device that has not received a later rewind or file Undo
    // must not continue the replaced history. A newer request may arrive before sync does.
    if let Some(id) = &request.conversation_id {
        if let Some(conversation) = crate::saved_conversation(app, id).await {
            if conversation.history_revision.as_u64().unwrap_or(0) > request.history_revision {
                return Err(STALE_HISTORY.into());
            }
        }
    }
    let profile = profile(app, &request, connection)?;
    Ok((request, profile))
}

/// Such a request with what its agent hears beside the words it answers, of a stop that cut off the chat's last
/// reply, which the device that made it cannot tell, and of who wrote them (`letter::beside_for`).
async fn told_beside(app: &App, mut request: RunRequest) -> RunRequest {
    let (Ok(root), Some(chat)) = (app.path().app_local_data_dir(), &request.conversation_id) else {
        return request;
    };
    let (chat, run) = (chat.clone(), request.run_id.clone());
    let beside = crate::panics::spawn_blocking(move || {
        let chat = crate::chat_files::WORKSPACE.find(&root, &chat).ok()??;
        letter::beside_for(&chat, &run)
    });
    let beside = beside.await.ok().flatten().unwrap_or_default();
    request.stopped = beside.stopped;
    // Whoever asked for the reply knows who wrote the message, of which the chat may have yet to come here, or
    // may have lost it through an older relay.
    request.author = request.author.or(beside.author);
    request
}

/// The reply waiting for background work that such a request takes over.
fn waiting(request: &RunRequest) -> Option<&str> {
    let target = request.take_over.as_ref()?;
    Some(&target.run_id)
}

/// The message and the reply a take-over adds to its chat, as the device that asks for it made
/// them.
pub struct TakeOver {
    pub message: Value,
    pub reply: Value,
    pub at: String,
}

/// Runs a request another device made of a chat through the relay: `heard` gets each event of the
/// reply, which the app records in the chat and a window follows as any other. The chat holds the
/// message and the reply already, as that device published them, but for a `take_over`'s, which
/// join it once the reply has the waiting one's process.
pub async fn for_device(
    app: App,
    request: RunRequest,
    connection: Option<String>,
    heard: Heard,
    take_over: Option<TakeOver>,
) -> Result<String, String> {
    let runs = app.state::<Runs>();
    let (request, profile) = prepared(&app, request, connection.as_deref()).await?;
    let request = told_beside(&app, request).await;
    let cancel = CancellationToken::new();
    let chat = request.conversation_id.clone();
    runs.begin_unfollowed(
        &request.run_id,
        chat.as_deref(),
        cancel.clone(),
        waiting(&request),
    )
    .await?;
    let feed = runs.2.open_heard(&request.run_id, chat.clone(), heard);
    let joining = match (take_over, &chat) {
        (Some(TakeOver { message, reply, at }), Some(chat)) => {
            let joins = watch::Joins {
                message: Some(message),
                reply,
                at,
                queued: None,
            };
            Some(watch::join_at_take_over(&app, chat, &feed, joins))
        }
        (_, Some(chat)) => {
            began(&app, chats::By::App, chat, &request.run_id);
            None
        }
        _ => None,
    };
    let account = Account::of(&request, connection.clone());
    if let Some(sends) = app.try_state::<Sends>() {
        sends.watch.asked(&request);
    }
    crate::started_chats::begins(&app, &request);
    let result = run(
        app.clone(),
        profile,
        request,
        connection,
        feed.clone(),
        cancel,
    )
    .await;
    match joining {
        // The waiting reply kept its process, so the message stays with the device that sent it.
        Some(joining) if !joining.done().await => {
            runs.forget(feed.run_id());
            runs.2.forget(&feed);
            if let Some(records) = app.try_state::<crate::reply_record::Records>() {
                records.forget(feed.run_id());
            }
        }
        _ => finish(&app, &account, &feed, result.clone()),
    }
    result
}

/// Runs a request a window made itself, which does not know that the app sends, or that it answers
/// other devices (`job`: another device asked for the reply through the relay). `document` is the
/// document of the interface `interface` that asked: a reload of its page before the reply joins
/// those it follows refuses it.
pub async fn requested(
    app: App,
    request: RunRequest,
    connection: Option<String>,
    job: bool,
    (interface, document): (u64, u64),
    window: Window,
) -> Result<String, String> {
    let runs = app.state::<Runs>();
    let (request, profile) = prepared(&app, request, connection.as_deref()).await?;
    let request = told_beside(&app, request).await;
    let cancel = CancellationToken::new();
    let chat = request.conversation_id.as_deref();
    runs.begin(
        interface,
        &request.run_id,
        chat,
        cancel.clone(),
        waiting(&request),
    )
    .await?;
    // What the reply reports outlives the window's document: a reload follows it again.
    let feed = runs.open_feed(
        interface,
        document,
        &request.run_id,
        request.conversation_id.clone(),
        job,
        window,
    )?;
    let account = Account::of(&request, connection.clone());
    if let Some(sends) = app.try_state::<Sends>() {
        sends.watch.asked(&request);
    }
    let result = run(
        app.clone(),
        profile,
        request,
        connection,
        feed.clone(),
        cancel,
    )
    .await;
    finish(&app, &account, &feed, result.clone());
    result
}
