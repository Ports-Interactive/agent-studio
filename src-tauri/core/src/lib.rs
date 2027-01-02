//! What Agent Studio does, apart from the interface that shows it: its chats and replies, the CLIs
//! they run, sync, workflows, screens and reservations (docs/decisions/one-core.md). It builds and
//! runs its tests without Tauri: what it asks of the interface goes through `App` (app.rs), and the
//! desktop window's crate (src-tauri/src) implements that with Tauri.
pub mod api;
pub mod app;
pub mod artifacts;
pub mod background_work;
pub mod canonical;
mod chat_additions;
pub mod chat_files;
pub mod chat_images;
pub mod chats;
pub mod cli_queries;
pub mod cli_updates;
pub mod command_kind;
pub mod command_reads;
pub mod computer;
pub mod console;
pub mod context;
pub mod context_files;
pub mod context_history;
pub mod cut_off;
pub mod device_settings;
pub mod devices;
pub mod diagnostics;
pub mod drafts;
pub mod folder_icons;
pub mod folders;
pub mod imports;
pub mod leases;
pub mod lending;
pub mod light;
pub mod light_chats;
pub mod linking;
pub mod live_output;
pub mod live_usage;
pub mod mcp;
pub mod memories;
pub mod memory;
pub mod mentions;
pub mod models;
pub mod native_instructions;
pub mod notifications;
pub mod page_preview;
pub mod panics;
pub mod parts;
pub mod peer_replies;
pub mod plugins;
pub mod pool;
pub mod powershell;
pub mod profiles;
pub mod protocol;
pub mod providers;
pub mod relay;
pub mod relay_sync;
pub mod reply_feed;
pub mod reply_record;
pub mod requests;
pub mod reservations;
pub mod resources;
pub mod restart;
pub mod retention;
pub mod runner;
pub mod runtime;
pub mod saved;
pub mod screens;
#[cfg(target_os = "macos")]
pub mod search_path;
pub mod sends;
pub mod sent;
pub mod server;
pub mod session;
pub mod shared_context;
pub mod shutdown;
pub mod sign_in;
pub mod site_icons;
pub mod spend;
pub mod standalone;
pub mod started_chats;
pub mod startup;
pub mod structured_output;
pub mod sync_state;
pub mod time_report;
pub mod titles;
pub mod tool_output;
pub mod undo;
pub mod usage;
pub mod workflow_files;
pub mod workflows;
pub mod workspace_file;
pub mod worktrees;
pub mod wsl;

pub use app::App;
use std::{path::Path, sync::Mutex};
use tokio_util::sync::CancellationToken;

/// Lets one save of the workspace or the sync checkpoint run at a time, and holds what a window's
/// calls share.
#[derive(Default)]
pub struct Storage(pub Mutex<StorageState>);
#[derive(Default)]
pub struct StorageState {
    pub workspace: workspace_file::Held,
    pub checkpoint: sync_state::Held,
}

/// The states the core keeps for the app's life, each found by its type (`App::state`).
pub fn manage_states(app: &App) {
    app.manage(api::Calls::default());
    app.manage(context_files::Places::default());
    // The chats that work on a proposal are kept to its copies from their first call on.
    if let Ok(data) = app.path().app_local_data_dir() {
        context_files::serves(&data);
    }
    app.manage(cli_updates::CliUpdates::default());
    app.manage(runner::Runs::default());
    app.manage(pool::Pool::default());
    app.manage(mcp::Management::default());
    app.manage(providers::questions::Questions::default());
    app.manage(titles::Titles::default());
    app.manage(folder_icons::FolderIcons::default());
    app.manage(Storage::default());
    app.manage(drafts::DraftStorage::default());
    app.manage(device_settings::DeviceSettings::default());
    app.manage(workflow_files::WorkflowFiles::default());
    app.manage(notifications::Notifications::default());
    app.manage(relay::Relay::default());
    app.manage(relay_sync::Sync::default());
    app.manage(cut_off::Stops::default());
    app.manage(reply_record::Records::default());
    app.manage(sends::Sends::default());
    app.manage(devices::Devices::default());
    app.manage(usage::UsageState::default());
    app.manage(live_usage::LiveUsage::default());
    app.manage(background_work::Registry::default());
    app.manage(std::sync::Arc::new(resources::Tracker::default()));
    app.manage(std::sync::Arc::new(tool_output::Pending::default()));
    app.manage(std::sync::Arc::new(tool_output::files::Tables::default()));
    app.manage(std::sync::Arc::new(live_output::Live::default()));
    app.manage(imports::Catalog::default());
    app.manage(std::sync::Arc::new(screens::Screens::default()));
    app.manage(sign_in::SignIns::default());
    app.manage(shutdown::Shutdown::default());
    app.manage(restart::Restart::default());
    app.manage(workflows::Workflows::default());
    app.manage(workflows::calls::Waits::default());
    app.manage(started_chats::StartedChats::default());
    app.manage(worktrees::making::Makings::default());
    app.manage(worktrees::tending::Tending::default());
}

/// Starts what the app does for its life, whatever interface shows it: a window (src-tauri/src) or
/// none (`server::serve`). Its panics are reported from here on only once `panics::install` ran,
/// which each interface does first.
pub fn start(app: &App) {
    #[cfg(target_os = "macos")]
    search_path::follow();
    // The app syncs the chats with the relay itself, when no window polls too.
    relay_sync::keep_synced(app);
    // And sends what its chats wait for: queued messages, and those a usage limit stopped.
    sends::keep_sending(app);
    // And tells the other devices it is here, and does what they ask.
    devices::keep_answering(app);
    // And runs the workflows, their schedules and triggers, and follows the chats agents started.
    workflows::keep_running(app);
    let reservations = reservations_broker(app);
    app.manage(reservations.clone());
    // A workflow's commands and screen actions wait at the same gate as chats' commands.
    let _ = app
        .state::<std::sync::Arc<screens::Screens>>()
        .reservations
        .set(reservations.clone());
    // Codex chats' gate asks on a named pipe of its own (reservations/codex_gate.rs).
    #[cfg(windows)]
    reservations::codex_gate::serve(reservations);
    #[cfg(not(windows))]
    drop(reservations);
    // The worktrees of finished chats are free for others, or go (worktrees/tending.rs).
    worktrees::tending::keep_tending(app);
    if let Ok(data) = app.path().app_local_data_dir() {
        panics::spawn_blocking(move || worktrees::chats::learn_all(&data));
    }
    // PowerShell may stop starting on this computer, which chats' commands would wait for in silence.
    powershell::keep_watching(app);
    // Remove kept tool results of deleted chats and old runs once startup settles.
    let handle = app.clone();
    runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        let pending = handle
            .state::<std::sync::Arc<tool_output::Pending>>()
            .inner()
            .clone();
        if let Ok(root) = tool_output::root(&handle) {
            let _ = panics::spawn_blocking(move || tool_output::sweep(&root, &pending)).await;
        }
        prune_chat_images(&handle);
        // Worktrees of deleted chats that something still used when they were to go.
        worktrees::chats::finish(handle).await;
    });
    // Drop parked CLI processes that exited on their own. Idle ones stay until the user closes
    // their chat.
    let handle = app.clone();
    runtime::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            handle.state::<pool::Pool>().sweep().await;
            handle
                .state::<mcp::Management>()
                .sweep(&handle, false)
                .await;
        }
    });
    cli_updates::start(app);
}

/// Reads or writes the checkpoint under the storage lock, in this app's data folder.
pub fn with_sync_state<T>(
    app: &App,
    work: impl FnOnce(&Path, &mut sync_state::Held) -> Result<T, String>,
) -> Result<T, String> {
    with_storage(app, |root, state| work(root, &mut state.checkpoint))
}

/// Reads or writes the workspace under the storage lock, in this app's data folder.
pub fn with_workspace<T>(
    app: &App,
    work: impl FnOnce(&Path, &mut workspace_file::Held) -> Result<T, String>,
) -> Result<T, String> {
    with_storage(app, |root, state| work(root, &mut state.workspace))
}

pub fn with_storage<T>(
    app: &App,
    work: impl FnOnce(&Path, &mut StorageState) -> Result<T, String>,
) -> Result<T, String> {
    let storage = app.state::<Storage>();
    let mut state = storage.0.lock().map_err(|_| "Storage lock failed")?;
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "Cannot locate app data")?;
    work(&root, &mut state)
}

/// The sync checkpoint whole.
pub fn read_sync_state(app: &App) -> Result<Option<serde_json::Value>, String> {
    with_sync_state(app, |root, held| sync_state::read_whole(root, held))
}

/// A conversation as it was last saved.
pub async fn saved_conversation(app: &App, id: &str) -> Option<saved::Conversation> {
    let root = app.path().app_local_data_dir().ok()?;
    let id = id.to_string();
    crate::panics::spawn_blocking(move || saved::conversation(&root, &id))
        .await
        .ok()?
}

/// Removes stored chat images neither a saved chat nor an unsent draft names any more, off the UI
/// thread.
pub fn prune_chat_images(app: &App) {
    static SWEEP: saved::Sweep = saved::Sweep::new();
    if !SWEEP.due(std::time::Instant::now()) {
        return;
    }
    if let Ok(root) = chat_images::root(app) {
        crate::panics::spawn_blocking(move || chat_images::prune(&root));
    }
}

/// Reservations of this computer, which name chats by the titles of the workspace this app last
/// saved and follow the background work chats' CLIs keep.
pub fn reservations_broker(app: &App) -> std::sync::Arc<reservations::Broker> {
    let (emitter, titles, background, pool) = (app.clone(), app.clone(), app.clone(), app.clone());
    let broker = reservations::Broker::new(
        Box::new(move |snapshot| {
            let _ = emitter.emit(reservations::EVENT, snapshot);
        }),
        Box::new(move |conversation| {
            saved::title(&titles.path().app_local_data_dir().ok()?, conversation)
        }),
        Box::new(move || {
            background
                .try_state::<background_work::Registry>()
                .map(|registry| {
                    registry
                        .snapshots()
                        .into_iter()
                        .flat_map(|snapshot| {
                            let conversation = snapshot.conversation_id;
                            snapshot.runs.into_iter().map(move |run| {
                                reservations::BackgroundWork::of(&conversation, run)
                            })
                        })
                        .collect()
                })
                .unwrap_or_default()
        }),
        app.path()
            .app_local_data_dir()
            .ok()
            .map(|data| data.join("reservations").join("history.jsonl")),
    );
    // The user's own chats build and test before what workflows run.
    let flows = app.clone();
    broker.set_aside(Box::new(move |conversation| {
        started_chats::of_a_workflow(&flows, conversation)
    }));
    // pc_stop ends a chat's background work by releasing its CLI, as History does.
    broker.set_release(Box::new(move |conversation| {
        let app = pool.clone();
        Box::pin(async move { app.state::<pool::Pool>().release(&conversation).await })
    }));
    // The window hears at once that a chat waits for another's answer, and that one goes on with what its
    // reply left (started_chats/rest.rs).
    let asking = app.clone();
    broker.set_asked(Box::new(move || {
        if let Some(flows) = asking.try_state::<workflows::Workflows>() {
            flows.wake();
        }
    }));
    broker
}

/// Cancellation tokens of work this app owns: replies, titles, folder icons, usage reads,
/// sign-ins and plugin evaluations.
pub fn owned_tokens(app: &App) -> Vec<CancellationToken> {
    let mut tokens = app
        .state::<runner::Runs>()
        .0
        .lock()
        .map(|active| {
            active
                .values()
                .map(|run| run.cancel.clone())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    tokens.extend(background_tokens(app));
    tokens
}

/// The owned work beside replies and file Undos: titles, folder icons, usage reads, sign-ins and
/// plugin evaluations.
fn background_tokens(app: &App) -> Vec<CancellationToken> {
    let mut tokens = Vec::new();
    tokens.extend(
        app.state::<titles::Titles>()
            .0
            .lock()
            .map(|active| active.values().cloned().collect::<Vec<_>>())
            .unwrap_or_default(),
    );
    tokens.extend(
        app.state::<folder_icons::FolderIcons>()
            .0
            .lock()
            .map(|active| active.values().cloned().collect::<Vec<_>>())
            .unwrap_or_default(),
    );
    tokens.extend(
        app.state::<usage::UsageState>()
            .active
            .lock()
            .map(|a| a.values().cloned().collect::<Vec<_>>())
            .unwrap_or_default(),
    );
    tokens.extend(app.state::<sign_in::SignIns>().tokens());
    tokens.extend(plugins::active_tokens());
    tokens
}

pub fn has_owned_work(app: &App) -> bool {
    !owned_tokens(app).is_empty()
        || !app.state::<pool::Pool>().is_empty()
        || app.state::<mcp::Management>().has_work()
        || {
            let screens = app.state::<std::sync::Arc<screens::Screens>>();
            screens.jobs.running() > 0 || screens.calls.has_work()
        }
        || providers::ending()
}

/// Lets the processes a measurement holds run again (reservations/hold.rs): what other chats'
/// programs started while its window was open waits no longer once this app quits.
pub fn thaw_held(app: &App) {
    if let Some(broker) = app.try_state::<std::sync::Arc<reservations::Broker>>() {
        broker.thaw_all();
    }
}

/// Cancel all owned work, release parked CLIs, and wait until owned processes have stopped,
/// including the ones still ending after their work, which may be saving a renewed login.
pub async fn release_owned_work(app: &App) {
    thaw_held(app);
    for token in owned_tokens(app) {
        token.cancel();
    }
    app.state::<mcp::Management>().sweep(app, true).await;
    let screens = app.state::<std::sync::Arc<screens::Screens>>();
    screens.calls.shutdown().await;
    // Screens' jobs keep what they printed, read as stopped.
    screens.jobs.shutdown().await;
    let pool = app.state::<pool::Pool>();
    pool.shutdown().await;
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        // A reply that was cut short parks its CLI as it ends, which is after the others went.
        pool.shutdown().await;
        let left = owned_tokens(app);
        if left.is_empty() && pool.is_empty() && !providers::ending() {
            break;
        }
        // What began in the moment before, such as a turn a chat's CLI began by itself, ends too.
        left.iter().for_each(CancellationToken::cancel);
    }
    // The devices whose replies these were hear that they stopped.
    devices::settle(app, std::time::Duration::from_secs(5)).await;
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    make_chats_whole(app).await;
}

/// Whether the app can go away as it is, without `release_owned_work`: it owns no work, and no chat is left
/// to be written whole, as one is that work of an ended reply was added to.
pub fn can_go(app: &App) -> bool {
    let root = app.path().app_local_data_dir();
    let added = root.is_ok_and(|root| chat_files::WORKSPACE.has_additions(&root));
    !added && !has_owned_work(app)
}

/// Writes each chat whole that work of an ended reply was still added to, for the version of the app
/// that opens the chats next: one from before knows nothing of additions (chat_additions.rs).
async fn make_chats_whole(app: &App) {
    let app = app.clone();
    let made = panics::spawn_blocking(move || with_workspace(&app, workspace_file::make_whole));
    let _ = made.await;
}

/// How long an app that goes away waits for all it owns to end: longer than a CLI takes that saves a renewed login
/// first. What takes longer never ends.
const GONE_WITHIN: std::time::Duration = std::time::Duration::from_secs(90);

/// `release_owned_work` for an app that goes away for sure, whose window answers until it has: what begins in it
/// meanwhile, such as the reply to a message, ends as well. An update that is about to be installed waits for that
/// instead (`release_owned_work`).
pub async fn release_for_good(app: &App) {
    let released = async {
        loop {
            release_owned_work(app).await;
            if !has_owned_work(app) {
                return;
            }
        }
    };
    let _ = tokio::time::timeout(GONE_WITHIN, released).await;
}

/// Releases owned work before this computer turns off (`shutdown.rs`) as `release_owned_work`
/// does, except replies: none runs when it begins, and one that begins meanwhile is the caller's
/// to wait for rather than stop.
pub async fn release_for_shutdown(app: &App) {
    thaw_held(app);
    for token in background_tokens(app) {
        token.cancel();
    }
    app.state::<mcp::Management>().sweep(app, true).await;
    let screens = app.state::<std::sync::Arc<screens::Screens>>();
    screens.calls.shutdown().await;
    screens.jobs.shutdown().await;
    app.state::<pool::Pool>().shutdown().await;
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        if background_tokens(app).is_empty() && !providers::ending() {
            break;
        }
    }
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    make_chats_whole(app).await;
}
