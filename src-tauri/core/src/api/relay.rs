//! The relay and the other devices: pairing, requests to the relay, the sync the app runs, what the
//! other devices know of this computer and what they asked of it, and what the app does itself
//! that a window of an earlier release did.
use super::{arguments, entries, json, Answer, Call, Entry};
use crate::{devices, panics, profiles, relay, relay_sync, App};

pub(super) const CALLS: &[Entry] = entries![
    Reads relay_connect,
    Reads relay_resume,
    Reads relay_disconnect,
    Reads relay_request,
    Reads relay_sync,
    Reads app_syncs_chats,
    Reads app_records_replies,
    Reads app_sends_messages,
    Reads app_answers_devices,
    Reads app_runs_workflows,
    Reads relay_devices,
    Reads work_for_devices,
    Reads answer_drawing,
    Acts ask_computer,
    Acts cancel_asked,
];

fn data(app: &App) -> Result<std::path::PathBuf, String> {
    app.path()
        .app_local_data_dir()
        .map_err(|_| "Cannot locate app data".into())
}

async fn relay_connect(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, url: String, token: String);
    let state = app.state::<relay::Relay>();
    json(
        relay::connect(
            &state,
            &app.config().identifier,
            url,
            token,
            profiles::installation(&app)?.id,
            &data(&app)?,
        )
        .await,
    )
}

async fn relay_resume(app: App, _call: Call) -> Result<Answer, String> {
    let state = app.state::<relay::Relay>();
    json(
        relay::resume(
            &state,
            &app.config().identifier,
            profiles::installation(&app)?.id,
            &data(&app)?,
        )
        .await,
    )
}

async fn relay_disconnect(app: App, _call: Call) -> Result<Answer, String> {
    let state = app.state::<relay::Relay>();
    json(
        relay::disconnect(
            &state,
            &app.config().identifier,
            &profiles::installation(&app)?.id,
            &data(&app)?,
        )
        .await,
    )
}

/// A relay request from an interface: `method`, `path` and an optional `body`. One that carries
/// conversations sends those arguments as bytes (sent.rs), and its body goes on as it is.
async fn relay_request(app: App, call: Call) -> Result<Answer, String> {
    let state = app.state::<relay::Relay>();
    let sent = call.sent();
    let sent = panics::spawn_blocking(move || relay::Sent::read(sent))
        .await
        .map_err(|_| "Invalid request")??;
    json(relay::request(&state, &sent.method, &sent.path, sent.body).await)
}

/// Polls the relay now, after any poll under way: the app syncs this computer's chats itself
/// (relay_sync.rs). `urgent` sends what changed without waiting for a chat's turn.
async fn relay_sync(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, urgent: Option<bool>);
    json(relay_sync::poll(&app, urgent.unwrap_or(false)).await)
}

/// Whether this app syncs the chats with the relay itself (relay_sync.rs), which a window asks
/// before leaving the sync to it.
async fn app_syncs_chats(_app: App, _call: Call) -> Result<Answer, String> {
    json(Ok(true))
}

/// Whether this app records the replies it runs in their chats itself (reply_record.rs), which a
/// window asks before leaving that to it.
async fn app_records_replies(_app: App, _call: Call) -> Result<Answer, String> {
    json(Ok(true))
}

/// Whether this app starts the replies of its chats itself (sends.rs), which a window asks before
/// leaving to it what its chats wait to send.
async fn app_sends_messages(_app: App, _call: Call) -> Result<Answer, String> {
    json(Ok(true))
}

/// Whether this app tells the other devices that this computer is online and does what they ask of
/// it (devices.rs), which a window asks before leaving both to it.
async fn app_answers_devices(_app: App, _call: Call) -> Result<Answer, String> {
    json(Ok(true))
}

/// Whether this app runs the workflows itself (workflows/supervisor.rs): their store, runs,
/// schedules, triggers and tool calls, and the chats agents start, which a window asks before
/// leaving them to it.
async fn app_runs_workflows(_app: App, _call: Call) -> Result<Answer, String> {
    json(Ok(true))
}

/// Tells the relay now that this computer is here and takes what the other devices ask of it, which
/// a window asks for after each sync: the answer says how the relay knows the workspace's devices
/// and which of their requests are under way here. `awaiting` names the chats that wait for chats
/// their agents started, which only the window knows of.
async fn relay_devices(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, awaiting: Option<Vec<String>>);
    json(devices::hear(&app, awaiting.unwrap_or_default()).await)
}

/// The requests of other devices under way here, for a window that is about to leave the relay.
async fn work_for_devices(app: App, _call: Call) -> Result<Answer, String> {
    json(Ok(app.state::<devices::Devices>().work()))
}

/// Asks another computer of the workspace, by the installation that runs there, for what it does for
/// its own interface, through the relay: `method` as the relay names it, with that call's arguments.
/// What the request reports as it goes, such as a sign-in's page, comes to the call's sink where it
/// has one, and the answer is its result.
async fn ask_computer(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        computer: String,
        method: String,
        args: serde_json::Value,
        id: Option<String>,
    );
    let id = id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let sink = call.sink().ok();
    let hear = move |event: &serde_json::Value| {
        if let (Some(sink), Ok(event)) = (&sink, serde_json::value::to_raw_value(event)) {
            let _ = sink(event);
        }
    };
    json(devices::routed::asked(&app, &computer, &method, args, &id, hear).await)
}

/// Stops what another computer was asked for under `id`, a reply it runs among them.
async fn cancel_asked(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, id: String);
    json(devices::routed::cancel(&app, &id).await)
}

/// An interface's answer to a model it was asked to draw for another device (`drawings::EVENT`):
/// the views it made, why it made none, or with neither that it draws them.
async fn answer_drawing(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        id: String,
        views: Option<serde_json::Value>,
        error: Option<String>,
    );
    let answer = match (views, error) {
        (Some(views), _) => Some(Ok(views)),
        (None, Some(error)) => Some(Err(error)),
        (None, None) => None,
    };
    app.state::<devices::Devices>().drawings.answer(&id, answer);
    json(Ok(()))
}
