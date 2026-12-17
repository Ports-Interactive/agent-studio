mod appearance;
mod artifacts;
mod background_work;
mod badges;
mod calls;
mod chat_files;
mod chat_images;
mod claude_pages;
mod cli_queries;
mod cli_updates;
mod console;
mod context;
mod drafts;
mod folder_icons;
mod folders;
mod imports;
mod leases;
mod lending;
mod light;
mod linking;
mod live_usage;
mod mcp;
pub mod memory;
mod mentions;
mod models;
mod native_instructions;
mod notifications;
mod page_guard;
mod page_preview;
mod panics;
mod parts;
mod peer_replies;
mod plugins;
mod pool;
mod profiles;
mod protocol;
mod providers;
mod relay;
#[cfg(windows)]
mod reload_key;
mod reply_feed;
mod reservations;
mod resources;
mod retention;
mod runner;
mod saved;
mod screens;
mod sent;
mod server;
mod shared_context;
mod shutdown;
mod sign_in;
mod site_icons;
mod spend;
mod standalone;
mod startup;
mod structured_output;
mod sync_state;
mod titles;
mod tool_output;
mod tray;
mod undo;
mod updates;
mod usage;
mod watchdog;
mod window_health;
mod window_recovery;
mod workflow_files;
mod workspace_file;
mod worktrees;
mod wsl;
use std::sync::Mutex;
use tauri::{ipc::Channel, Manager, State};
use tokio_util::sync::CancellationToken;
/// Lets one save of the workspace or the sync checkpoint run at a time, and holds what a window's
/// calls share.
#[derive(Default)]
struct Storage(Mutex<StorageState>);
#[derive(Default)]
struct StorageState {
    workspace: workspace_file::Held,
    checkpoint: sync_state::Held,
}

#[tauri::command]
async fn manage_plugins(
    app: tauri::AppHandle,
    call: calls::Call,
    provider: String,
    connection_id: String,
    conversation_id: Option<String>,
    location: Option<folders::ChatLocation>,
    action: plugins::Action,
) -> Result<plugins::ResultView, String> {
    crate::panics::caught(async move {
        call.once(plugins::manage(
            app,
            provider,
            connection_id,
            conversation_id,
            location,
            action,
        ))
        .await
    })
    .await
}

#[tauri::command]
async fn manage_mcp(
    app: tauri::AppHandle,
    call: calls::Call,
    provider: String,
    connection_id: String,
    conversation_id: Option<String>,
    location: Option<folders::ChatLocation>,
    action: mcp::Action,
) -> Result<mcp::ResultView, String> {
    crate::panics::caught(async move {
        call.once(mcp::manage(
            app,
            provider,
            connection_id,
            conversation_id,
            location,
            action,
        ))
        .await
    })
    .await
}

#[tauri::command]
async fn read_native_instructions(
    app: tauri::AppHandle,
    conversation_id: String,
    provider: String,
    connection_id: Option<String>,
) -> Result<native_instructions::NativeInstructions, String> {
    crate::panics::caught(async move {
        native_instructions::read(app, conversation_id, provider, connection_id).await
    })
    .await
}

/// The CLI session stores of this computer and its WSL distributions: each separate account
/// profile and each environment's default CLI directory, for importing their chats.
#[tauri::command]
async fn list_import_sources(app: tauri::AppHandle) -> Result<Vec<imports::SourceView>, String> {
    crate::panics::caught(async move { imports::sources(&app).await }).await
}
/// One source's chats, newest first, each with an opaque key to import it by.
#[tauri::command]
async fn list_importable_chats(
    app: tauri::AppHandle,
    catalog: State<'_, imports::Catalog>,
    source: String,
) -> Result<imports::SourceChats, String> {
    crate::panics::caught(async move { imports::chats(&app, &catalog, &source).await }).await
}
/// Reads one listed chat whole into a new conversation's messages; its first reply forks the
/// chat's own session.
#[tauri::command]
async fn import_chat(
    app: tauri::AppHandle,
    catalog: State<'_, imports::Catalog>,
    key: String,
    conversation_id: String,
    connection_id: Option<String>,
) -> Result<imports::Imported, String> {
    crate::panics::caught(async move {
        imports::import(&app, &catalog, &key, &conversation_id, connection_id).await
    })
    .await
}
/// A finished tool call's result, kept on this computer by the run that made it, with each
/// stream whole. `full`, which windows of earlier releases send, changes nothing.
#[tauri::command]
async fn read_tool_output(
    app: tauri::AppHandle,
    pending: State<'_, std::sync::Arc<tool_output::Pending>>,
    run_id: String,
    tool_id: String,
    full: Option<bool>,
) -> Result<tool_output::View, String> {
    crate::panics::caught(async move {
        let _ = full;
        let root = tool_output::root(&app)?;
        tool_output::read(root, pending.inner().clone(), run_id, tool_id).await
    })
    .await
}
/// One 3D model a finished tool call kept, whole and however large, for a viewer on another
/// device: as base64.
#[tauri::command]
async fn read_tool_output_model(
    app: tauri::AppHandle,
    pending: State<'_, std::sync::Arc<tool_output::Pending>>,
    run_id: String,
    tool_id: String,
    index: usize,
) -> Result<tool_output::ModelData, String> {
    crate::panics::caught(async move {
        let root = tool_output::root(&app)?;
        tool_output::read_model(root, pending.inner().clone(), run_id, tool_id, index).await
    })
    .await
}
/// One 3D model a finished tool call kept, whole and however large, as raw bytes for this
/// computer's window.
#[tauri::command]
async fn read_tool_output_model_file(
    app: tauri::AppHandle,
    pending: State<'_, std::sync::Arc<tool_output::Pending>>,
    run_id: String,
    tool_id: String,
    index: usize,
) -> Result<tauri::ipc::Response, String> {
    crate::panics::caught(async move {
        let root = tool_output::root(&app)?;
        tool_output::read_model_file(root, pending.inner().clone(), run_id, tool_id, index)
            .await
            .map(tauri::ipc::Response::new)
    })
    .await
}
/// The views this computer keeps of one of its models for other devices, with the model's
/// format and size for rendering them when none are kept.
#[tauri::command]
async fn read_tool_output_model_views(
    app: tauri::AppHandle,
    pending: State<'_, std::sync::Arc<tool_output::Pending>>,
    run_id: String,
    tool_id: String,
    index: usize,
) -> Result<tool_output::ModelViews, String> {
    crate::panics::caught(async move {
        let root = tool_output::root(&app)?;
        tool_output::read_model_views(root, pending.inner().clone(), run_id, tool_id, index).await
    })
    .await
}
/// Keeps the views this computer's window rendered of one of its models.
#[tauri::command]
async fn store_tool_output_model_views(
    app: tauri::AppHandle,
    pending: State<'_, std::sync::Arc<tool_output::Pending>>,
    run_id: String,
    tool_id: String,
    index: usize,
    renderer: u32,
    views: Vec<String>,
) -> Result<(), String> {
    crate::panics::caught(async move {
        let root = tool_output::root(&app)?;
        tool_output::store_model_views(
            root,
            pending.inner().clone(),
            run_id,
            tool_id,
            index,
            renderer,
            views,
        )
        .await
    })
    .await
}
/// Rows of a table a finished tool call kept, a page at a time, with every sheet's size.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn read_tool_output_table(
    app: tauri::AppHandle,
    pending: State<'_, std::sync::Arc<tool_output::Pending>>,
    tables: State<'_, std::sync::Arc<tool_output::files::Tables>>,
    run_id: String,
    tool_id: String,
    index: usize,
    sheet: usize,
    start: usize,
    count: usize,
) -> Result<tool_output::files::TablePage, String> {
    crate::panics::caught(async move {
        let root = tool_output::root(&app)?;
        tool_output::read_table(
            root,
            pending.inner().clone(),
            tables.inner().clone(),
            run_id,
            tool_id,
            index,
            sheet,
            start,
            count,
        )
        .await
    })
    .await
}
/// The text of a document a finished tool call kept: whole, or its beginning for a card.
#[tauri::command]
async fn read_tool_output_document(
    app: tauri::AppHandle,
    pending: State<'_, std::sync::Arc<tool_output::Pending>>,
    run_id: String,
    tool_id: String,
    index: usize,
    head: Option<u64>,
) -> Result<tool_output::files::DocumentText, String> {
    crate::panics::caught(async move {
        let root = tool_output::root(&app)?;
        tool_output::read_document(root, pending.inner().clone(), run_id, tool_id, index, head)
            .await
    })
    .await
}
/// A table, document or video a finished tool call kept, whole and however large, as base64 for
/// a viewer on another device.
#[tauri::command]
async fn read_tool_output_file(
    app: tauri::AppHandle,
    pending: State<'_, std::sync::Arc<tool_output::Pending>>,
    run_id: String,
    tool_id: String,
    index: usize,
) -> Result<tool_output::FileData, String> {
    crate::panics::caught(async move {
        let root = tool_output::root(&app)?;
        tool_output::read_other(root, pending.inner().clone(), run_id, tool_id, index).await
    })
    .await
}
/// One image of a finished tool call's result.
#[tauri::command]
async fn read_tool_output_image(
    app: tauri::AppHandle,
    pending: State<'_, std::sync::Arc<tool_output::Pending>>,
    run_id: String,
    tool_id: String,
    index: usize,
) -> Result<tool_output::ImageData, String> {
    crate::panics::caught(async move {
        let root = tool_output::root(&app)?;
        tool_output::read_image(root, pending.inner().clone(), run_id, tool_id, index).await
    })
    .await
}
#[tauri::command]
async fn search_mentions(
    app: tauri::AppHandle,
    provider: String,
    connection_id: String,
    location: Option<folders::ChatLocation>,
    conversation_id: Option<String>,
    kind: String,
    query: String,
) -> Result<mentions::Results, String> {
    crate::panics::caught(async move {
        folders::validate_chat(&app, location.as_ref(), Some(&connection_id))?;
        let mut profile = profiles::resolve(&app, &provider, Some(&connection_id))?;
        profile.folder_distribution = location
            .as_ref()
            .map(|l| folders::environment_distribution(&app, &l.environment_id))
            .transpose()?
            .flatten();
        profiles::scope(
            profile,
            mentions::read(app, provider, location, conversation_id, kind, query),
        )
        .await
    })
    .await
}

#[tauri::command]
async fn read_context(
    app: tauri::AppHandle,
    provider: String,
    model: String,
    location: Option<folders::ChatLocation>,
    connection_id: Option<String>,
    conversation_id: Option<String>,
    forked: Option<bool>,
) -> Result<context::ContextSnapshot, String> {
    crate::panics::caught(async move {
        inspect_context(
            app,
            provider,
            model,
            location,
            connection_id,
            conversation_id,
            forked,
            false,
        )
        .await
    })
    .await
}

/// The instruction files of a chat on this computer and their sizes, read without starting its
/// CLI, for the warning badge on Model context (src/lib/instruction-size.ts).
#[tauri::command]
async fn read_instruction_files(
    app: tauri::AppHandle,
    provider: String,
    model: String,
    location: Option<folders::ChatLocation>,
    connection_id: Option<String>,
    conversation_id: Option<String>,
    forked: Option<bool>,
) -> Result<context::ContextSnapshot, String> {
    crate::panics::caught(async move {
        inspect_context(
            app,
            provider,
            model,
            location,
            connection_id,
            conversation_id,
            forked,
            true,
        )
        .await
    })
    .await
}

#[allow(clippy::too_many_arguments)]
async fn inspect_context(
    app: tauri::AppHandle,
    provider: String,
    model: String,
    location: Option<folders::ChatLocation>,
    connection_id: Option<String>,
    conversation_id: Option<String>,
    forked: Option<bool>,
    quick: bool,
) -> Result<context::ContextSnapshot, String> {
    folders::validate_chat(&app, location.as_ref(), connection_id.as_deref())?;
    let mut profile = profiles::resolve(&app, &provider, connection_id.as_deref())?;
    profile.folder_distribution = location
        .as_ref()
        .map(|location| folders::environment_distribution(&app, &location.environment_id))
        .transpose()?
        .flatten();
    profiles::scope(
        profile,
        context::read(
            app,
            provider,
            model,
            location,
            conversation_id,
            forked.unwrap_or(false),
            quick,
        ),
    )
    .await
}

#[tauri::command]
async fn read_usage(
    app: tauri::AppHandle,
    state: State<'_, usage::UsageState>,
    provider: String,
    model: String,
    force: bool,
    connection_id: Option<String>,
) -> Result<usage::UsageSnapshot, String> {
    crate::panics::caught(async move {
        let profile = profiles::resolve(&app, &provider, connection_id.as_deref())?;
        profiles::scope(profile, usage::read(app, &state, &provider, &model, force)).await
    })
    .await
}

#[tauri::command]
async fn live_account_updates(
    state: State<'_, live_usage::LiveUsage>,
) -> Result<Vec<live_usage::Update>, String> {
    crate::panics::caught(async move { Ok(state.snapshots()) }).await
}

#[tauri::command]
async fn background_work(
    state: State<'_, background_work::Registry>,
) -> Result<Vec<background_work::Snapshot>, String> {
    crate::panics::caught(async move { Ok(state.snapshots()) }).await
}

/// The reservations of this computer for performance measurements (reservations.rs).
#[tauri::command]
async fn pc_state(app: tauri::AppHandle) -> Result<reservations::Snapshot, String> {
    crate::panics::caught(async move {
        Ok(app
            .try_state::<std::sync::Arc<reservations::Broker>>()
            .map(|broker| broker.snapshot())
            .unwrap_or_default())
    })
    .await
}

/// What this computer's CPU, memory and GPU do now and how much of it is Agent Studio's, for the
/// tracker in the sidebar (resources.rs), with the totals of the last minutes (`history`) and who
/// uses what (`details`) when asked; none where the computer cannot be read.
#[tauri::command]
async fn resource_usage(
    app: tauri::AppHandle,
    tracker: State<'_, std::sync::Arc<resources::Tracker>>,
    history: bool,
    details: bool,
) -> Result<Option<resources::Answer>, String> {
    crate::panics::caught(async move {
        let tracker = tracker.inner().clone();
        let broker = app
            .try_state::<std::sync::Arc<reservations::Broker>>()
            .map(|broker| broker.inner().clone());
        // A window hidden in the tray tells its page it shows: nothing is read for nobody.
        let seen = window_recovery::shown(&app);
        crate::panics::spawn_blocking(move || {
            if let Some(broker) = broker.as_ref().filter(|_| seen) {
                tracker.read_wsl(broker.jobs.wsl());
            }
            tracker.answer(
                || {
                    broker
                        .as_ref()
                        .map(|b| b.jobs.members())
                        .unwrap_or_default()
                },
                seen,
                history,
                details,
            )
        })
        .await
        .map_err(|error| error.to_string())
    })
    .await
}

/// The reservations this computer kept, oldest first, as its history records them.
#[tauri::command]
async fn pc_history(app: tauri::AppHandle) -> Result<Vec<serde_json::Value>, String> {
    crate::panics::caught(async move {
        let Some(broker) = app
            .try_state::<std::sync::Arc<reservations::Broker>>()
            .map(|broker| broker.inner().clone())
        else {
            return Ok(vec![]);
        };
        crate::panics::spawn_blocking(move || broker.history())
            .await
            .map_err(|error| error.to_string())
    })
    .await
}

/// This computer's settings of reservations (Settings → Reservations).
#[tauri::command]
async fn pc_settings(app: tauri::AppHandle) -> Result<reservations::Settings, String> {
    crate::panics::caught(async move {
        Ok(app
            .try_state::<std::sync::Arc<reservations::Broker>>()
            .map(|broker| broker.settings())
            .unwrap_or_default())
    })
    .await
}

#[tauri::command]
async fn set_pc_settings(
    app: tauri::AppHandle,
    settings: reservations::Settings,
) -> Result<reservations::Settings, String> {
    crate::panics::caught(async move {
        let broker = app
            .try_state::<std::sync::Arc<reservations::Broker>>()
            .map(|broker| broker.inner().clone())
            .ok_or("Reservations are not available here")?;
        crate::panics::spawn_blocking(move || broker.set_settings(settings))
            .await
            .map_err(|error| error.to_string())?
    })
    .await
}

/// Reservations of this computer, which name chats by the titles of the workspace this app last
/// saved and follow the background work chats' CLIs keep.
fn reservations_broker(app: &tauri::AppHandle) -> std::sync::Arc<reservations::Broker> {
    let (emitter, titles, background, pool) = (app.clone(), app.clone(), app.clone(), app.clone());
    let broker = reservations::Broker::new(
        Box::new(move |snapshot| {
            use tauri::Emitter;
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
                            snapshot
                                .runs
                                .into_iter()
                                .map(move |run| reservations::BackgroundWork {
                                    conversation: conversation.clone(),
                                    id: run.id,
                                    label: run.label,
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
    // pc_stop ends a chat's background work by releasing its CLI, as History does.
    broker.set_release(Box::new(move |conversation| {
        let app = pool.clone();
        Box::pin(async move { app.state::<pool::Pool>().release(&conversation).await })
    }));
    broker
}

#[tauri::command]
async fn manage_account(
    app: tauri::AppHandle,
    call: calls::Call,
    connection_id: String,
    input: live_usage::Action,
) -> Result<serde_json::Value, String> {
    crate::panics::caught(async move {
        call.once(async move {
            let profile = profiles::resolve(&app, "codex", Some(&connection_id))?;
            profiles::scope(profile, live_usage::manage(&app, input)).await
        })
        .await
    })
    .await
}

#[tauri::command]
async fn generate_title(
    app: tauri::AppHandle,
    titles: State<'_, titles::Titles>,
    call: calls::Call,
    conversation_id: String,
    provider: String,
    first_message: String,
    connection_id: Option<String>,
) -> Result<titles::GeneratedTitle, String> {
    crate::panics::caught(async move {
        call.once(title(
            app,
            &titles,
            conversation_id,
            provider,
            first_message,
            connection_id,
        ))
        .await
    })
    .await
}
async fn title(
    app: tauri::AppHandle,
    titles: &titles::Titles,
    conversation_id: String,
    provider: String,
    first_message: String,
    connection_id: Option<String>,
) -> Result<titles::GeneratedTitle, String> {
    let profile = profiles::resolve(&app, &provider, connection_id.as_deref())?;
    // A borrowed Codex login writes titles on Windows, where that login lives: a one-shot
    // `codex exec` in WSL could not sign in with it.
    let profile = match profile.lender {
        Some(lender) => *lender,
        None => profile,
    };
    uuid::Uuid::parse_str(&conversation_id).map_err(|_| "Invalid conversation id")?;
    let cancel = CancellationToken::new();
    {
        let mut active = titles.0.lock().map_err(|_| "Title registry lock failed")?;
        if active.contains_key(&conversation_id) {
            return Err("Title generation is already busy".into());
        }
        active.insert(conversation_id.clone(), cancel.clone());
    }
    let result = profiles::scope(
        profile,
        titles::generate(app, &provider, &first_message, cancel),
    )
    .await;
    if let Ok(mut active) = titles.0.lock() {
        active.remove(&conversation_id);
    }
    result
}
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn generate_folder_icon(
    app: tauri::AppHandle,
    icons: State<'_, folder_icons::FolderIcons>,
    call: calls::Call,
    conversation_id: String,
    provider: String,
    folder: String,
    first_message: String,
    connection_id: Option<String>,
) -> Result<folder_icons::ChosenIcon, String> {
    crate::panics::caught(async move {
        call.once(folder_icon(
            app,
            &icons,
            conversation_id,
            provider,
            folder,
            first_message,
            connection_id,
        ))
        .await
    })
    .await
}
async fn folder_icon(
    app: tauri::AppHandle,
    icons: &folder_icons::FolderIcons,
    conversation_id: String,
    provider: String,
    folder: String,
    first_message: String,
    connection_id: Option<String>,
) -> Result<folder_icons::ChosenIcon, String> {
    let profile = profiles::resolve(&app, &provider, connection_id.as_deref())?;
    // A borrowed Codex login chooses icons on Windows, where that login lives, as it writes
    // titles.
    let profile = match profile.lender {
        Some(lender) => *lender,
        None => profile,
    };
    uuid::Uuid::parse_str(&conversation_id).map_err(|_| "Invalid conversation id")?;
    let cancel = CancellationToken::new();
    {
        let mut active = icons
            .0
            .lock()
            .map_err(|_| "Folder icon registry lock failed")?;
        if active.contains_key(&conversation_id) {
            return Err("Folder icon choice is already busy".into());
        }
        active.insert(conversation_id.clone(), cancel.clone());
    }
    let result = profiles::scope(
        profile,
        folder_icons::choose(app, &provider, &folder, &first_message, cancel),
    )
    .await;
    if let Ok(mut active) = icons.0.lock() {
        active.remove(&conversation_id);
    }
    result
}
#[tauri::command]
async fn cancel_title(
    titles: State<'_, titles::Titles>,
    conversation_id: String,
) -> Result<(), String> {
    crate::panics::caught(async move {
        if let Ok(active) = titles.0.lock() {
            if let Some(cancel) = active.get(&conversation_id) {
                cancel.cancel();
            }
        }
        Ok(())
    })
    .await
}

#[tauri::command]
async fn list_models(
    app: tauri::AppHandle,
    provider: Option<String>,
    connection_id: Option<String>,
) -> Result<std::collections::BTreeMap<String, Vec<models::ModelInfo>>, String> {
    crate::panics::caught(async move {
        let profile = profiles::resolve(
            &app,
            provider.as_deref().unwrap_or("codex"),
            connection_id.as_deref(),
        )?;
        // Claude names its aliases from a query in the same neutral folder as usage readings.
        let runtime = app
            .path()
            .app_local_data_dir()
            .ok()
            .map(|root| root.join("usage-runtime"));
        Ok(profiles::scope(
            profile,
            models::catalog(provider.as_deref().unwrap_or("codex"), runtime.as_deref()),
        )
        .await)
    })
    .await
}

/// The app session this process opened: History groups the chats used until the next start of
/// the app under it. Page reloads keep it.
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct AppSession {
    id: String,
    started_at: u64,
    /// An earlier page of this process asked already: the window reloaded, and the app did not
    /// start again.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    reloaded: bool,
    /// The chat the window showed before it reloaded, which the new page opens again
    /// (watchdog.rs).
    #[serde(skip_serializing_if = "Option::is_none")]
    chat: Option<String>,
}
static APP_SESSION_ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static APP_SESSION: std::sync::OnceLock<AppSession> = std::sync::OnceLock::new();
fn app_session_started() -> &'static AppSession {
    APP_SESSION.get_or_init(|| AppSession {
        id: uuid::Uuid::new_v4().to_string(),
        started_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_millis() as u64),
        reloaded: false,
        chat: None,
    })
}
#[tauri::command]
async fn app_session() -> Result<AppSession, String> {
    crate::panics::caught(async move {
        let reloaded = APP_SESSION_ASKED.swap(true, std::sync::atomic::Ordering::SeqCst);
        Ok(AppSession {
            reloaded,
            chat: reloaded.then(watchdog::reopen_chat).flatten(),
            ..app_session_started().clone()
        })
    })
    .await
}
#[tauri::command]
async fn get_installation(app: tauri::AppHandle) -> Result<profiles::Installation, String> {
    crate::panics::caught(async move {
        let mut installation = crate::panics::spawn_blocking(move || profiles::installation(&app))
            .await
            .map_err(|_| "Cannot read the installation identity")??;
        installation.server = server::active();
        Ok(installation)
    })
    .await
}
#[tauri::command]
async fn discover_wsl(app: tauri::AppHandle) -> Result<wsl::Discovery, String> {
    crate::panics::caught(async move { wsl::discover(&profiles::installation(&app)?.id).await })
        .await
}
#[tauri::command]
async fn inspect_environment_clis(
    app: tauri::AppHandle,
    environment_id: String,
) -> Result<Vec<providers::CliInstallation>, String> {
    crate::panics::caught(async move {
        match folders::environment_distribution(&app, &environment_id)? {
            Some(distribution) => wsl::installations(&distribution).await,
            None => Ok(providers::native_installations()),
        }
    })
    .await
}
#[tauri::command]
async fn list_folders(
    app: tauri::AppHandle,
    environment_id: String,
    path: String,
) -> Result<folders::FolderListing, String> {
    crate::panics::caught(async move { folders::list(app, environment_id, path).await }).await
}
/// Where this computer keeps new worktrees (Settings → Worktrees, worktrees.rs).
#[tauri::command]
async fn worktree_folder(app: tauri::AppHandle) -> Result<worktrees::Folder, String> {
    crate::panics::caught(async move { worktrees::folder(&app).await }).await
}
#[tauri::command]
async fn set_worktree_folder(
    app: tauri::AppHandle,
    folder: Option<String>,
) -> Result<worktrees::Folder, String> {
    crate::panics::caught(async move { worktrees::set_folder(app, folder).await }).await
}
/// The git worktrees that keep a comparison's runs apart (worktrees.rs, docs/COMPARISONS.md).
#[tauri::command]
async fn create_comparison_worktrees(
    app: tauri::AppHandle,
    call: calls::Call,
    environment_id: String,
    path: String,
    comparison_id: String,
    count: u32,
) -> Result<worktrees::Created, String> {
    crate::panics::caught(async move {
        call.once(worktrees::create(
            app,
            environment_id,
            path,
            comparison_id,
            count,
        ))
        .await
    })
    .await
}
#[tauri::command]
async fn comparison_changes(
    app: tauri::AppHandle,
    call: calls::Call,
    comparison_id: String,
    run: u32,
    apply: bool,
) -> Result<Vec<worktrees::Change>, String> {
    crate::panics::caught(async move {
        call.once(worktrees::changes(app, comparison_id, run as usize, apply))
            .await
    })
    .await
}
#[tauri::command]
async fn remove_comparison_worktrees(
    app: tauri::AppHandle,
    call: calls::Call,
    comparison_id: String,
) -> Result<(), String> {
    crate::panics::caught(async move { call.once(worktrees::remove(app, comparison_id)).await })
        .await
}
/// The branches of a folder's repository, and the worktree a chat starts in (worktrees/chats.rs,
/// docs/WORKTREES.md).
#[tauri::command]
async fn manage_repository(
    call: calls::Call,
    app: tauri::AppHandle,
    environment_id: String,
    request: worktrees::chats::Request,
) -> Result<serde_json::Value, String> {
    crate::panics::caught(async move {
        call.once(worktrees::chats::manage(app, environment_id, request))
            .await
    })
    .await
}
#[tauri::command]
async fn detect_connection(
    app: tauri::AppHandle,
    provider: String,
    connection_id: String,
) -> Result<providers::ProviderStatus, String> {
    crate::panics::caught(async move {
        let profile = profiles::resolve(&app, &provider, Some(&connection_id))?;
        let lender = profile.lender.clone();
        let shares = profile
            .links_directory()
            .filter(|_| profile.distribution.is_none());
        let root = profile.root.clone();
        let mut status = profiles::scope(profile, providers::detect_one(&provider)).await;
        // The check linked the profile to this computer's directory of its agent, as far as Windows
        // let it.
        if let Some(kind) = shares {
            match root.as_deref().and_then(linking::last) {
                Some(linking::State::NeedsPermission) => {
                    status.sharing = Some(kind.needs_permission.into());
                    status.sharing_permission = cfg!(windows);
                }
                Some(linking::State::Unlinked(reason)) => status.sharing = Some(reason),
                _ => {}
            }
        }
        // A borrowed Codex login is the Windows login: its state and identity are that login's,
        // while the installation stays this distribution's own.
        if let Some(lender) = lender.filter(|_| status.installed) {
            let source = profiles::scope(*lender, providers::detect_one(&provider)).await;
            status.account = source.account;
            status.detail = if source.auth == "ready" {
                "Uses this account's Windows login.".into()
            } else {
                "Uses this account's Windows login, which needs signing in. Open sign-in signs in on Windows.".into()
            };
            status.auth = source.auth;
        }
        Ok(status)
    })
    .await
}
/// Asks Windows once to link the two shared files of every separate profile on this computer that
/// shares its directory of its agent and still lacks them (`linking`): Claude's settings.json and
/// CLAUDE.md, Codex's config.toml and AGENTS.md. An automatic request asks at most once per
/// profile in a run of the app; Allow in Connections asks again.
async fn share_files(app: &tauri::AppHandle, explicit: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        static ASKING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        static ASKED: std::sync::Mutex<Vec<std::path::PathBuf>> = std::sync::Mutex::new(Vec::new());
        let _one = ASKING.lock().await;
        let mut pending: Vec<(&'static linking::Shared, std::path::PathBuf, Vec<String>)> = vec![];
        for (kind, id, root) in profiles::directory_sharing(app)? {
            let Some(source) = context::native_default_root(kind.provider) else {
                continue;
            };
            if linking::ensure_of(kind, root.clone(), source.clone()).await
                != linking::State::NeedsPermission
            {
                continue;
            }
            let mut asked = ASKED.lock().unwrap_or_else(|p| p.into_inner());
            if explicit || !asked.contains(&root) {
                asked.push(root);
                match pending
                    .iter_mut()
                    .find(|(seen, ..)| seen.provider == kind.provider)
                {
                    Some((_, _, ids)) => ids.push(id),
                    None => pending.push((kind, source, vec![id])),
                }
            }
        }
        if pending.is_empty() {
            return Ok(());
        }
        let owner = app
            .get_webview_window("main")
            .and_then(|window| window.hwnd().ok())
            .map(|hwnd| hwnd.0 as isize)
            .unwrap_or(0);
        let result =
            crate::panics::spawn_blocking(move || linking::request_permission(&pending, owner))
                .await
                .map_err(|_| "Could not ask Windows for permission")?;
        // Whatever Windows allowed is each profile's state for this run from now on.
        for (kind, _, root) in profiles::directory_sharing(app)? {
            if let Some(source) = context::native_default_root(kind.provider) {
                linking::ensure_of(kind, root, source).await;
            }
        }
        result
    }
    #[cfg(not(windows))]
    {
        let _ = (app, explicit);
        Ok(())
    }
}
#[tauri::command]
async fn share_claude_files(app: tauri::AppHandle, call: calls::Call) -> Result<(), String> {
    crate::panics::caught(async move { call.once(share_files(&app, true)).await }).await
}
// Read-only check of one environment's existing CLI login, used before a connection exists so
// the app can tell whether that login is already connected through another profile.
#[tauri::command]
async fn detect_environment_login(
    app: tauri::AppHandle,
    provider: String,
    environment_id: String,
) -> Result<providers::ProviderStatus, String> {
    crate::panics::caught(async move {
        let profile = profiles::environment_profile(&app, &provider, &environment_id)?;
        Ok(profiles::scope(profile, providers::detect_one(&provider)).await)
    })
    .await
}
#[tauri::command]
async fn relay_connect(
    app: tauri::AppHandle,
    state: State<'_, relay::Relay>,
    url: String,
    token: String,
) -> Result<(), String> {
    crate::panics::caught(async move {
        relay::connect(
            &state,
            &app.config().identifier,
            url,
            token,
            profiles::installation(&app)?.id,
            &app.path()
                .app_local_data_dir()
                .map_err(|_| "Cannot locate app data")?,
        )
        .await
    })
    .await
}
#[tauri::command]
async fn relay_resume(
    app: tauri::AppHandle,
    state: State<'_, relay::Relay>,
) -> Result<Option<String>, String> {
    crate::panics::caught(async move {
        relay::resume(
            &state,
            &app.config().identifier,
            profiles::installation(&app)?.id,
            &app.path()
                .app_local_data_dir()
                .map_err(|_| "Cannot locate app data")?,
        )
        .await
    })
    .await
}
#[tauri::command]
async fn relay_disconnect(
    app: tauri::AppHandle,
    state: State<'_, relay::Relay>,
) -> Result<(), String> {
    crate::panics::caught(async move {
        relay::disconnect(
            &state,
            &app.config().identifier,
            &profiles::installation(&app)?.id,
        )
        .await
    })
    .await
}
/// A relay request from the window: `method`, `path` and an optional `body`. One that carries
/// conversations sends those arguments as bytes (sent.rs), and its body goes on as it is.
#[tauri::command]
async fn relay_request(
    state: State<'_, relay::Relay>,
    request: tauri::ipc::Request<'_>,
) -> Result<serde_json::Value, String> {
    crate::panics::caught(async move {
        let sent = sent::Sent::of(request.body());
        let sent = crate::panics::spawn_blocking(move || relay::Sent::read(sent))
            .await
            .map_err(|_| "Invalid request")??;
        relay::request(&state, &sent.method, &sent.path, sent.body).await
    })
    .await
}
// File commands read and write megabytes. Keep them off the UI thread: it also handles window
// input, so a blocked save made text selection and typing stall. performance-guards.test.ts
// fails when a new command runs synchronously; see docs/PERFORMANCE.md.
#[tauri::command]
async fn load_sync_state(app: tauri::AppHandle) -> Result<Option<serde_json::Value>, String> {
    crate::panics::caught(async move {
        crate::panics::spawn_blocking(move || read_sync_state(&app))
            .await
            .map_err(|_| "Cannot read sync checkpoint")?
    })
    .await
}
/// Opens the sync checkpoint for the window to read: everything but its conversations, which
/// the window then reads a few at a time (parts.rs), or the whole file where it cannot be taken
/// apart.
#[tauri::command]
async fn open_sync_state(app: tauri::AppHandle) -> Result<parts::Opened, String> {
    crate::panics::caught(async move {
        crate::panics::spawn_blocking(move || match with_sync_state(&app, sync_state::open)? {
            Some(opened) => Ok(opened),
            None => read_sync_state(&app).map(parts::Opened::Whole),
        })
        .await
        .map_err(|_| "Cannot read sync checkpoint")?
    })
    .await
}
/// Some of the conversations of the checkpoint a window opened, as the bytes of their JSON list.
#[tauri::command]
async fn read_sync_state_chats(
    app: tauri::AppHandle,
    read: u64,
    ids: Vec<String>,
    // Each without the work of its replies (light.rs).
    light: Option<bool>,
) -> Result<tauri::ipc::Response, String> {
    crate::panics::caught(async move {
        crate::panics::spawn_blocking(move || {
            with_sync_state(&app, |root, held| match light {
                Some(true) => held.read_light(root, read, &ids),
                _ => held.read(root, read, &ids),
            })
        })
        .await
        .map_err(|_| "Cannot read sync checkpoint")?
        .map(tauri::ipc::Response::new)
    })
    .await
}
/// The checkpoint's copies of these conversations, whole, as the bytes of a JSON list holding each
/// or `null`: what a sync of a window that holds its baseline light merges against.
#[tauri::command]
async fn read_checkpoint_chats(
    app: tauri::AppHandle,
    ids: Vec<String>,
) -> Result<tauri::ipc::Response, String> {
    crate::panics::caught(async move {
        crate::panics::spawn_blocking(move || {
            with_sync_state(&app, |root, _| sync_state::read_copies(root, &ids))
        })
        .await
        .map_err(|_| "Cannot read sync checkpoint")?
        .map(tauri::ipc::Response::new)
    })
    .await
}
/// The window read what it needed of the checkpoint it opened.
#[tauri::command]
async fn close_sync_state(app: tauri::AppHandle, read: u64) -> Result<(), String> {
    crate::panics::caught(async move {
        crate::panics::spawn_blocking(move || {
            with_sync_state(&app, |_, held| {
                held.close(read);
                Ok(())
            })
        })
        .await
        .map_err(|_| "Cannot read sync checkpoint")?
    })
    .await
}
/// Conversations of a checkpoint write, sent ahead of the `save_sync_state` that names them.
#[tauri::command]
async fn stage_sync_state_chats(
    app: tauri::AppHandle,
    request: tauri::ipc::Request<'_>,
) -> Result<(), String> {
    crate::panics::caught(async move {
        let sent = sent::Sent::of(request.body());
        crate::panics::spawn_blocking(move || {
            let ahead = sent.read().map_err(|_| "Invalid sync checkpoint")?;
            with_sync_state(&app, |_, held| {
                held.staged
                    .add(ahead)
                    .map_err(|()| "Invalid sync checkpoint".into())
            })
        })
        .await
        .map_err(|_| "Cannot save sync checkpoint")?
    })
    .await
}
fn read_sync_state(app: &tauri::AppHandle) -> Result<Option<serde_json::Value>, String> {
    with_sync_state(app, |root, held| sync_state::read_whole(root, held))
}
/// Saves the sync checkpoint: `value` whole, or `value` without its conversations beside the
/// `upsert` of those that changed and the `order` of them all, which sync_state.rs completes
/// from those sent ahead under the name `staged` gives and from what is saved.
#[tauri::command]
async fn save_sync_state(
    app: tauri::AppHandle,
    request: tauri::ipc::Request<'_>,
) -> Result<(), String> {
    crate::panics::caught(async move {
        let sent = sent::Sent::of(request.body());
        crate::panics::spawn_blocking(move || {
            with_sync_state(&app, |root, held| sync_state::save(root, sent, held))
        })
        .await
        .map_err(|_| "Cannot save sync checkpoint")?
    })
    .await
}
/// Reads or writes the checkpoint under the storage lock, in this app's data folder.
fn with_sync_state<T>(
    app: &tauri::AppHandle,
    work: impl FnOnce(&std::path::Path, &mut sync_state::Held) -> Result<T, String>,
) -> Result<T, String> {
    with_storage(app, |root, state| work(root, &mut state.checkpoint))
}
/// Reads or writes the workspace under the storage lock, in this app's data folder.
fn with_workspace<T>(
    app: &tauri::AppHandle,
    work: impl FnOnce(&std::path::Path, &mut workspace_file::Held) -> Result<T, String>,
) -> Result<T, String> {
    with_storage(app, |root, state| work(root, &mut state.workspace))
}
fn with_storage<T>(
    app: &tauri::AppHandle,
    work: impl FnOnce(&std::path::Path, &mut StorageState) -> Result<T, String>,
) -> Result<T, String> {
    let storage = app.state::<Storage>();
    let mut state = storage.0.lock().map_err(|_| "Storage lock failed")?;
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "Cannot locate app data")?;
    work(&root, &mut state)
}

#[tauri::command]
async fn detect_providers() -> Result<Vec<providers::ProviderStatus>, String> {
    crate::panics::caught(async move {
        let (a, b, c) = tokio::join!(
            providers::detect_one("codex"),
            providers::detect_one("claude"),
            providers::detect_one("gemini")
        );
        Ok(vec![a, b, c])
    })
    .await
}
const CANNOT_READ_WORKSPACE: &str =
    "Cannot read the saved workspace. Check your app data permissions.";
#[tauri::command]
async fn load_workspace(app: tauri::AppHandle) -> Result<Option<serde_json::Value>, String> {
    crate::panics::caught(async move {
        crate::panics::spawn_blocking(move || with_workspace(&app, workspace_file::read_whole))
            .await
            .map_err(|_| CANNOT_READ_WORKSPACE)?
    })
    .await
}
/// Opens the saved workspace for the window to read: everything but its conversations, which the
/// window then reads a few at a time (parts.rs), or all of it where it cannot be taken apart.
#[tauri::command]
async fn open_workspace(app: tauri::AppHandle) -> Result<parts::Opened, String> {
    crate::panics::caught(async move {
        crate::panics::spawn_blocking(move || {
            with_workspace(&app, |root, held| match workspace_file::open(root, held)? {
                Some(opened) => Ok(opened),
                None => workspace_file::read_whole(root, held).map(parts::Opened::Whole),
            })
        })
        .await
        .map_err(|_| CANNOT_READ_WORKSPACE)?
    })
    .await
}
/// Some of the conversations of the workspace a window opened, as the bytes of their JSON list.
/// Fails with `parts::MOVED` once the workspace was saved since, so the window opens it again.
#[tauri::command]
async fn read_workspace_chats(
    app: tauri::AppHandle,
    read: u64,
    ids: Vec<String>,
    // Each without the work of its replies, with the ids of the messages that held some
    // (light.rs).
    light: Option<bool>,
) -> Result<tauri::ipc::Response, String> {
    crate::panics::caught(async move {
        crate::panics::spawn_blocking(move || {
            with_workspace(&app, |root, held| match light {
                Some(true) => workspace_file::read_light(root, held, read, &ids),
                _ => workspace_file::read_chats(root, held, read, &ids),
            })
        })
        .await
        .map_err(|_| CANNOT_READ_WORKSPACE)?
        .map(tauri::ipc::Response::new)
    })
    .await
}
/// These conversations whole, as they are saved now, as the bytes of a JSON list holding each or
/// `null`. A window that holds its conversations light reads one so to show it.
#[tauri::command]
async fn read_saved_chats(
    app: tauri::AppHandle,
    ids: Vec<String>,
) -> Result<tauri::ipc::Response, String> {
    crate::panics::caught(async move {
        crate::panics::spawn_blocking(move || {
            with_workspace(&app, |root, held| {
                workspace_file::read_saved(root, held, &ids)
            })
        })
        .await
        .map_err(|_| CANNOT_READ_WORKSPACE)?
        .map(tauri::ipc::Response::new)
    })
    .await
}

/// The conversations saved otherwise than the sync checkpoint holds them, or `null` when the files
/// cannot tell.
#[tauri::command]
async fn unsynced_chats(app: tauri::AppHandle) -> Result<Option<Vec<String>>, String> {
    crate::panics::caught(async move {
        crate::panics::spawn_blocking(move || {
            // Compared outside the storage lock, so no save waits while the files are read.
            let listed = with_workspace(&app, |root, held| {
                Ok(workspace_file::listed(root, held)?.map(|lists| (root.to_owned(), lists)))
            })?;
            Ok(listed.map(|(root, (here, there))| workspace_file::unsynced(&root, &here, &there)))
        })
        .await
        .map_err(|_| CANNOT_READ_WORKSPACE)?
    })
    .await
}
/// Conversations of a save, sent ahead of the `save_workspace_patch` that names them.
#[tauri::command]
async fn stage_workspace_chats(
    app: tauri::AppHandle,
    request: tauri::ipc::Request<'_>,
) -> Result<(), String> {
    crate::panics::caught(async move {
        let sent = sent::Sent::of(request.body());
        crate::panics::spawn_blocking(move || {
            let ahead: parts::Ahead = sent.read().map_err(|_| "Invalid workspace")?;
            for conversation in &ahead.upsert {
                workspace_file::readable(conversation)?;
            }
            with_workspace(&app, |_, held| {
                held.staged
                    .add(ahead)
                    .map_err(|()| "Invalid workspace".into())
            })
        })
        .await
        .map_err(|_| "Cannot save the workspace")?
    })
    .await
}
#[tauri::command]
async fn save_workspace(app: tauri::AppHandle, workspace: serde_json::Value) -> Result<(), String> {
    crate::panics::caught(async move {
        crate::panics::spawn_blocking(move || {
            with_workspace(&app, |root, held| {
                workspace_file::save_whole(root, held, workspace)
            })
        })
        .await
        .map_err(|_| "Cannot save the workspace")?
    })
    .await
}
/// Saves the conversations that changed, with the `index`, everything else the workspace holds, and
/// the `order` of every conversation in it. A save of many conversations sends them ahead, a few
/// megabytes a call (`stage_workspace_chats`), and names them here with `staged`.
/// The window sends `index`, `upsert` and `order` as bytes (sent.rs): a streamed reply saves its
/// conversation every few seconds, and a long one is megabytes.
#[tauri::command]
async fn save_workspace_patch(
    app: tauri::AppHandle,
    request: tauri::ipc::Request<'_>,
) -> Result<u64, String> {
    crate::panics::caught(async move {
        #[derive(serde::Deserialize)]
        struct Patch {
            index: serde_json::Value,
            upsert: Vec<Box<serde_json::value::RawValue>>,
            order: Vec<String>,
            #[serde(default)]
            staged: Option<String>,
            // The messages sent light, by conversation, whose work the files keep (light.rs).
            #[serde(default)]
            restore: std::collections::HashMap<String, Vec<String>>,
        }
        let sent = sent::Sent::of(request.body());
        crate::panics::spawn_blocking(move || {
            let Patch {
                index,
                upsert,
                order,
                staged,
                restore,
            } = sent.read().map_err(|_| "Invalid workspace")?;
            for conversation in &upsert {
                workspace_file::readable(conversation)?;
            }
            with_workspace(&app, |root, held| {
                workspace_file::save_restoring(
                    root,
                    held,
                    index,
                    upsert,
                    &order,
                    staged.as_deref(),
                    &restore,
                )
            })
        })
        .await
        .map_err(|_| "Cannot save the workspace")?
    })
    .await
}
#[tauri::command]
async fn run_agent(
    app: tauri::AppHandle,
    runs: State<'_, runner::Runs>,
    call: calls::Call,
    request: providers::RunRequest,
    on_event: Channel<protocol::RunEvent>,
    connection_id: Option<String>,
    job: Option<bool>,
) -> Result<String, String> {
    crate::panics::caught(async move {
        // A second copy of this call (calls.rs) holds its own handle on the window's channel, which
        // ends the channel in the window when it goes: keep each until the reply has answered.
        let channel = on_event.clone();
        let answer = call
            .once(reply(
                app,
                &runs,
                request,
                on_event,
                connection_id,
                job.unwrap_or(false),
            ))
            .await;
        drop(channel);
        answer
    })
    .await
}
/// A conversation as it was last saved.
async fn saved_conversation(app: &tauri::AppHandle, id: &str) -> Option<saved::Conversation> {
    let root = app.path().app_local_data_dir().ok()?;
    let id = id.to_string();
    crate::panics::spawn_blocking(move || saved::conversation(&root, &id))
        .await
        .ok()?
}
/// How a reply's events reach the window following it through `channel`.
fn follower(channel: Channel<protocol::RunEvent>) -> reply_feed::Window {
    std::sync::Arc::new(move |event| channel.send(event).map_err(|e| e.to_string()))
}
async fn reply(
    app: tauri::AppHandle,
    runs: &runner::Runs,
    request: providers::RunRequest,
    on_event: Channel<protocol::RunEvent>,
    connection_id: Option<String>,
    // Another device asked for this reply through the relay (reply_feed.rs).
    job: bool,
) -> Result<String, String> {
    // The document that asked: a reload before the reply joins those a window follows refuses it.
    let document = runs.document();
    request.validate()?;
    // A request from an app older than the image store carries its images inline: keep them
    // and send references on, as every other request does.
    let request = if request
        .messages
        .iter()
        .flat_map(|message| &message.images)
        .any(|image| image.data.is_some())
    {
        let root = chat_images::root(&app)?;
        crate::panics::spawn_blocking(move || {
            let mut request = request;
            chat_images::store_request(&root, &mut request).map(|_| request)
        })
        .await
        .map_err(|_| "Cannot keep the images of this message")??
    } else {
        request
    };
    // A request from a window or device that has not received a later rewind or file Undo
    // must not continue the replaced history. A newer request may arrive before sync does.
    if let Some(id) = &request.conversation_id {
        if let Some(conversation) = saved_conversation(&app, id).await {
            if conversation.history_revision.as_u64().unwrap_or(0) > request.history_revision {
                return Err(providers::sessions::STALE_HISTORY.into());
            }
        }
    }
    folders::validate_chat(&app, request.location.as_ref(), connection_id.as_deref())?;
    let mut profile = profiles::resolve(&app, &request.agent.provider, connection_id.as_deref())?;
    profile.folder_distribution = request
        .location
        .as_ref()
        .map(|location| folders::environment_distribution(&app, &location.environment_id))
        .transpose()?
        .flatten();
    let cancel = CancellationToken::new();
    runs.begin(
        &request.run_id,
        request.conversation_id.as_deref(),
        cancel.clone(),
        request
            .take_over
            .as_ref()
            .map(|target| target.run_id.as_str()),
    )
    .await?;
    let id = request.run_id.clone();
    // What the reply reports outlives the window's document: a reload follows it again.
    let feed = runs.open_feed(
        document,
        &id,
        request.conversation_id.clone(),
        job,
        follower(on_event),
    )?;
    let _ = feed.send(protocol::RunEvent::Activity {
        text: "Starting the provider CLI".into(),
    });
    let handle = app.clone();
    let result = profiles::scope(
        profile,
        runner::run(app, request, feed.clone(), cancel, connection_id),
    )
    .await;
    if let Ok(mut active) = runs.0.lock() {
        active.remove(&id);
    }
    runs.2.finish(&feed, result.clone());
    prune_chat_images(&handle);
    result
}
/// The replies this app runs that a window may follow (reply_feed.rs): a reloaded window takes
/// up each one its document saved as running.
#[tauri::command]
async fn live_runs(runs: State<'_, runner::Runs>) -> Result<Vec<reply_feed::LiveRun>, String> {
    crate::panics::caught(async move { Ok(runs.2.live()) }).await
}
/// Follows a reply this app runs from a window that reloaded since it began: what the reply
/// reported comes again, then the rest as it comes, and the answer is the reply's end.
#[tauri::command]
async fn follow_run(
    runs: State<'_, runner::Runs>,
    call: calls::Call,
    run_id: String,
    on_event: Channel<protocol::RunEvent>,
) -> Result<String, String> {
    crate::panics::caught(async move {
        let feeds = runs.2.clone();
        let channel = on_event.clone();
        let answer = call
            .once(async move {
                let feed = feeds
                    .get(&run_id)
                    .ok_or("This response is no longer running.")?;
                let window = follower(on_event);
                let end = feed.follow(window.clone()).await;
                feeds.release(&feed, &window);
                end
            })
            .await;
        drop(channel);
        answer
    })
    .await
}
/// Removes stored chat images no saved chat names any more, off the UI thread.
fn prune_chat_images(app: &tauri::AppHandle) {
    static SWEEP: saved::Sweep = saved::Sweep::new();
    if !SWEEP.due(std::time::Instant::now()) {
        return;
    }
    if let Ok(root) = chat_images::root(app) {
        crate::panics::spawn_blocking(move || chat_images::prune(&root));
    }
}
/// Keeps an attached image, sent as the request body, in the image store.
#[tauri::command]
async fn store_chat_image(
    app: tauri::AppHandle,
    request: tauri::ipc::Request<'_>,
) -> Result<chat_images::Stored, String> {
    crate::panics::caught(async move {
        let bytes = chat_images::sent_bytes(request.body())?;
        let root = chat_images::root(&app)?;
        crate::panics::spawn_blocking(move || chat_images::store(&root, &bytes))
            .await
            .map_err(|_| "Cannot keep the image")?
    })
    .await
}
/// A kept image's bytes, from this computer or the relay, for a window that attaches a sent
/// message's images again, as a rewind returning the message to the composer does.
#[tauri::command]
async fn read_chat_image(
    app: tauri::AppHandle,
    hash: String,
) -> Result<tauri::ipc::Response, String> {
    crate::panics::caught(async move {
        chat_images::ensure(&app, &hash)
            .await
            .map(tauri::ipc::Response::new)
    })
    .await
}
/// Uploads the images of `hashes` the relay lacks from this computer, returning those it still
/// lacks because this computer does not hold them either.
#[tauri::command]
async fn upload_chat_images(
    app: tauri::AppHandle,
    hashes: Vec<String>,
) -> Result<Vec<String>, String> {
    crate::panics::caught(async move { chat_images::upload(&app, hashes).await }).await
}
#[tauri::command]
async fn cancel_run(
    runs: State<'_, runner::Runs>,
    run_id: String,
    wait_for_completion: Option<bool>,
) -> Result<(), String> {
    crate::panics::caught(async move {
        {
            let active = runs.0.lock().map_err(|_| "Run registry lock failed")?;
            if let Some(run) = active.get(&run_id) {
                run.cancel.cancel();
            }
        }
        if wait_for_completion.unwrap_or(false) {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while runs
                .0
                .lock()
                .map_err(|_| "Run registry lock failed")?
                .contains_key(&run_id)
            {
                if std::time::Instant::now() >= deadline {
                    return Err("The response has not stopped yet. Try deleting again.".into());
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        }
        Ok(())
    })
    .await
}
#[tauri::command]
async fn release_conversation(
    app: tauri::AppHandle,
    pool: State<'_, pool::Pool>,
    conversation_id: String,
    closed: Option<bool>,
) -> Result<(), String> {
    crate::panics::caught(async move {
        uuid::Uuid::parse_str(&conversation_id).map_err(|_| "Invalid conversation id")?;
        pool.release(&conversation_id).await;
        // A chat closed, moved to History or deleted, lets go of what its work held (`leases`), and
        // of the turns it held or waited for, which its next reply would otherwise have taken on.
        if closed == Some(true) {
            if let Ok(data) = app.path().app_local_data_dir() {
                leases::close(&data, &conversation_id);
            }
            if let Some(broker) = app.try_state::<std::sync::Arc<reservations::Broker>>() {
                broker.chat_closed(&conversation_id);
            }
        }
        Ok(())
    })
    .await
}
/// Lets go of what chats no longer open held on this computer, as the window starts (`leases`).
#[tauri::command]
async fn prune_leases(app: tauri::AppHandle, open: Vec<String>) -> Result<usize, String> {
    crate::panics::caught(async move {
        let data = app
            .path()
            .app_local_data_dir()
            .map_err(|e| format!("Cannot locate app data: {e}"))?;
        Ok(leases::prune(&data, &open.into_iter().collect()))
    })
    .await
}
/// Removes the worktrees no chat works in any more, as the window starts (`worktrees::chats`):
/// `open` holds the folders of the chats there are.
#[tauri::command]
async fn prune_worktrees(
    app: tauri::AppHandle,
    call: calls::Call,
    open: Vec<folders::ChatLocation>,
) -> Result<(), String> {
    crate::panics::caught(async move {
        call.once(async {
            worktrees::chats::prune(app, open).await;
            Ok(())
        })
        .await
    })
    .await
}
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn undo_files(
    app: tauri::AppHandle,
    runs: State<'_, runner::Runs>,
    storage: State<'_, Storage>,
    call: calls::Call,
    conversation_id: String,
    run_id: String,
    connection_id: Option<String>,
    commit: bool,
) -> Result<undo::Preview, String> {
    crate::panics::caught(async move {
        call.once(undo(
            app,
            &runs,
            &storage,
            conversation_id,
            run_id,
            connection_id,
            commit,
        ))
        .await
    })
    .await
}
async fn undo(
    app: tauri::AppHandle,
    runs: &runner::Runs,
    storage: &Storage,
    conversation_id: String,
    run_id: String,
    connection_id: Option<String>,
    commit: bool,
) -> Result<undo::Preview, String> {
    let operation = uuid::Uuid::new_v4().to_string();
    runs.begin(
        &operation,
        Some(&conversation_id),
        CancellationToken::new(),
        None,
    )
    .await?;
    let result = async {
        let root = app
            .path()
            .app_local_data_dir()
            .map_err(|_| "Cannot locate app data")?;
        let conversation = saved_conversation(&app, &conversation_id)
            .await
            .ok_or("Conversation is unavailable")?;
        if conversation.settings["connectionId"].as_str() != connection_id.as_deref() {
            return Err("The selected account changed. Reopen Undo.".into());
        }
        let messages = conversation
            .messages
            .as_ref()
            .ok_or("Invalid conversation")?;
        if messages.iter().any(|m| m.status == "running") {
            return Err("Wait for the response to finish before Undo".into());
        }
        if !messages
            .iter()
            .any(|m| m.role == "assistant" && m.run_id == run_id)
        {
            return Err("The response is no longer in this conversation".into());
        }
        let provider = conversation.settings["provider"]
            .as_str()
            .ok_or("Invalid provider")?;
        let location: Option<folders::ChatLocation> = if conversation.location["path"]
            .as_str()
            .is_none_or(str::is_empty)
        {
            None
        } else {
            Some(
                serde_json::from_value(conversation.location.clone())
                    .map_err(|_| "Invalid conversation folder")?,
            )
        };
        folders::validate_chat(&app, location.as_ref(), connection_id.as_deref())?;
        let mut profile = profiles::resolve(&app, provider, connection_id.as_deref())?;
        profile.folder_distribution = location
            .as_ref()
            .map(|l| folders::environment_distribution(&app, &l.environment_id))
            .transpose()?
            .flatten();
        uuid::Uuid::parse_str(&conversation_id).map_err(|_| "Invalid conversation id")?;
        std::fs::create_dir_all(root.join("native-sessions"))
            .map_err(|_| "Cannot lock the conversation")?;
        let lock = std::fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(
                root.join("native-sessions")
                    .join(format!("{conversation_id}.lock")),
            )
            .map_err(|_| "Cannot lock the conversation")?;
        lock.try_lock()
            .map_err(|_| "This conversation is running in another window")?;
        if commit {
            app.state::<pool::Pool>().release(&conversation_id).await;
        }
        let preview = profiles::scope(profile, async {
            let scope = providers::sessions::location_scope(provider, location.as_ref())?;
            undo::apply(&root, &conversation_id, &run_id, &scope, commit)
        })
        .await?;
        if preview.undone {
            // The session goes on, and its next reply is told the files changed under it.
            let _ = providers::sessions::note_files_undone(&root, &conversation_id);
            // Save the receipt on the executing host even if the requesting Viewer
            // disconnects before receiving its result. Retrying is idempotent.
            let mut state = storage.0.lock().map_err(|_| "Storage lock failed")?;
            workspace_file::change(
                &root,
                &mut state.workspace,
                &conversation_id,
                |conversation| {
                    if let Some(message) = conversation["messages"]
                        .as_array_mut()
                        .and_then(|list| list.iter_mut().find(|m| m["runId"] == run_id))
                    {
                        if message["filesUndone"] != true {
                            message["filesUndone"] = true.into();
                            conversation["historyRevision"] =
                                (conversation["historyRevision"].as_u64().unwrap_or(0) + 1).into();
                        }
                    }
                },
            )
            .map_err(|_| "Files were undone, but their status could not be saved. Retry Undo.")?;
        }
        Ok(preview)
    }
    .await;
    if let Ok(mut active) = runs.0.lock() {
        active.remove(&operation);
    }
    result
}
#[tauri::command]
async fn answer_question(
    questions: State<'_, providers::questions::Questions>,
    call: calls::Call,
    run_id: String,
    connection_id: Option<String>,
    answer: providers::questions::Answer,
) -> Result<(), String> {
    crate::panics::caught(async move {
        call.once(questions.answer(&run_id, connection_id.as_deref(), answer))
            .await
    })
    .await
}
#[tauri::command]
async fn manage_elicitation(
    questions: State<'_, providers::questions::Questions>,
    call: calls::Call,
    run_id: String,
    connection_id: Option<String>,
    input: providers::elicitation::Input,
) -> Result<Option<providers::elicitation::Request>, String> {
    crate::panics::caught(async move {
        call.once(questions.2.manage(&run_id, connection_id.as_deref(), input))
            .await
    })
    .await
}
/// This window's answer to a workflow tool call of a reply this computer runs.
#[tauri::command]
async fn answer_workflow_call(
    questions: State<'_, providers::questions::Questions>,
    call: calls::Call,
    run_id: String,
    connection_id: Option<String>,
    id: String,
    text: String,
    error: bool,
) -> Result<(), String> {
    crate::panics::caught(async move {
        call.once(
            questions
                .4
                .answer(&run_id, connection_id.as_deref(), &id, text, error),
        )
        .await
    })
    .await
}
/// Workflow tool calls still waiting for this computer's window, which a reloaded window takes.
#[tauri::command]
async fn pending_workflow_calls(
    questions: State<'_, providers::questions::Questions>,
) -> Result<Vec<providers::workflow_calls::Call>, String> {
    crate::panics::caught(async move { Ok(questions.4.pending()) }).await
}
#[tauri::command]
async fn steer_run(
    app: tauri::AppHandle,
    questions: State<'_, providers::questions::Questions>,
    call: calls::Call,
    run_id: String,
    connection_id: Option<String>,
    input: providers::steering::Message,
) -> Result<(), String> {
    crate::panics::caught(async move {
        let hub = questions.1.clone();
        call.once(async move {
            let (input, mut carried) = input.split()?;
            chat_images::fill(&app, &mut carried.images).await?;
            hub.deliver(&run_id, connection_id.as_deref(), input, carried)
                .await
        })
        .await
    })
    .await
}
/// Signs in to the selected profile's CLI. Claude Code and Codex sign in without a terminal:
/// their sign-in page opens in the browser, and windows follow the sign-in through
/// `sign_in::EVENT` until the CLI reports its end. Antigravity keeps its terminal and returns
/// no sign-in to follow.
#[tauri::command]
async fn sign_in(
    app: tauri::AppHandle,
    sign_ins: State<'_, sign_in::SignIns>,
    call: calls::Call,
    provider: String,
    connection_id: Option<String>,
    remote: Option<bool>,
) -> Result<Option<sign_in::View>, String> {
    crate::panics::caught(async move {
        let sign_ins = sign_ins.inner().clone();
        call.once(open_sign_in(app, sign_ins, provider, connection_id, remote))
            .await
    })
    .await
}
async fn open_sign_in(
    app: tauri::AppHandle,
    sign_ins: sign_in::SignIns,
    provider: String,
    connection_id: Option<String>,
    remote: Option<bool>,
) -> Result<Option<sign_in::View>, String> {
    // Opened from another device, through the relay, which shows the page itself.
    let remote = remote.unwrap_or(false);
    let profile = profiles::resolve(&app, &provider, connection_id.as_deref())?;
    // A WSL Codex profile that borrows a Windows login signs in on Windows, where the login
    // lives. Claude profiles sign in inside their own distribution.
    let profile = match profile.lender {
        Some(lender) => *lender,
        None => profile,
    };
    let directory = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "Cannot locate app data")?
        .join("sign-in");
    if provider == "gemini" {
        if remote {
            return Err("Antigravity signs in through a terminal on its own computer.".into());
        }
        return profiles::scope(profile, providers::terminal_sign_in(&directory))
            .await
            .map(|()| None);
    }
    if !matches!(provider.as_str(), "claude" | "codex") {
        return Err("Unknown provider".into());
    }
    let account = if profile.id.is_empty() {
        provider.clone()
    } else {
        profile.id.clone()
    };
    let (notify, open) = (sign_in::notifier(&app), sign_in::browser(&app));
    profiles::scope(profile, async move {
        std::fs::create_dir_all(&directory).map_err(|_| "Cannot prepare the sign-in directory")?;
        let exe = providers::resolve(&provider).await?;
        let start = sign_in::Start {
            exe,
            provider,
            connection_id,
            account,
            directory,
            remote,
        };
        sign_ins.start(start, notify, open).await.map(Some)
    })
    .await
}
/// The sign-ins waiting for the browser, for a window that opens or reloads.
#[tauri::command]
async fn sign_ins(sign_ins: State<'_, sign_in::SignIns>) -> Result<Vec<sign_in::View>, String> {
    crate::panics::caught(async move { Ok(sign_ins.list()) }).await
}
/// Sends the code a Claude sign-in page showed to the CLI waiting for it.
#[tauri::command]
async fn sign_in_code(
    app: tauri::AppHandle,
    sign_ins: State<'_, sign_in::SignIns>,
    call: calls::Call,
    id: String,
    code: String,
) -> Result<sign_in::View, String> {
    crate::panics::caught(async move {
        call.once(sign_ins.code(&id, &code, &sign_in::notifier(&app)))
            .await
    })
    .await
}
#[tauri::command]
async fn cancel_sign_in(sign_ins: State<'_, sign_in::SignIns>, id: String) -> Result<(), String> {
    crate::panics::caught(async move {
        sign_ins.cancel(&id);
        Ok(())
    })
    .await
}
/// Opens a console window on this computer, in a chat's working folder, and runs the code of
/// one block of a reply there. The chat's own connection names the computer, as for a reply.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn run_in_console(
    app: tauri::AppHandle,
    call: calls::Call,
    provider: String,
    connection_id: Option<String>,
    location: Option<folders::ChatLocation>,
    conversation_id: String,
    shell: console::Shell,
    code: String,
) -> Result<console::Opened, String> {
    crate::panics::caught(async move {
        call.once(async move {
            folders::validate_chat(&app, location.as_ref(), connection_id.as_deref())?;
            let mut profile = profiles::resolve(&app, &provider, connection_id.as_deref())?;
            profile.folder_distribution = location
                .as_ref()
                .map(|l| folders::environment_distribution(&app, &l.environment_id))
                .transpose()?
                .flatten();
            profiles::scope(
                profile,
                console::open(app, provider, location, conversation_id, shell, code),
            )
            .await
        })
        .await
    })
    .await
}

/// Where an export went, and how many of its images neither this computer nor the relay held.
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Export {
    path: String,
    missing_images: usize,
}
#[tauri::command]
async fn export_workspace(
    app: tauri::AppHandle,
    call: calls::Call,
    mut workspace: serde_json::Value,
    // The window holds its conversations light (light.rs): each is exported as it is saved.
    saved: Option<bool>,
) -> Result<Export, String> {
    crate::panics::caught(async move {
        call.once(async move {
            if saved == Some(true) {
                let stored = app.clone();
                workspace = crate::panics::spawn_blocking(move || {
                    with_workspace(&stored, |root, held| {
                        workspace_file::with_saved(root, held, &mut workspace)
                    })
                    .map(|()| workspace)
                })
                .await
                .map_err(|_| "Cannot write workspace export")??;
            }
            // An export stands on its own: its images carry their bytes. Those this computer does
            // not hold are read from the relay first.
            if let Some(conversations) = workspace.get_mut("conversations") {
                for hash in chat_images::hashes(conversations) {
                    let _ = chat_images::ensure(&app, &hash).await;
                }
            }
            crate::panics::spawn_blocking(move || {
                let root = chat_images::root(&app)?;
                let missing_images = workspace
                    .get_mut("conversations")
                    .map_or(0, |conversations| {
                        chat_images::inline_all(&root, conversations)
                    });
                Ok(Export {
                    path: write_export(&app, &workspace)?,
                    missing_images,
                })
            })
            .await
            .map_err(|_| "Cannot write workspace export")?
        })
        .await
    })
    .await
}
fn write_export(app: &tauri::AppHandle, workspace: &serde_json::Value) -> Result<String, String> {
    if workspace["version"] != 3 {
        return Err("Invalid workspace".into());
    }
    let root = app
        .path()
        .download_dir()
        .map_err(|_| "Cannot locate Downloads")?;
    std::fs::create_dir_all(&root).map_err(|_| "Cannot create Downloads directory")?;
    let path = root.join(format!("agent-studio-{}.json", uuid::Uuid::new_v4()));
    let bytes = serde_json::to_vec_pretty(workspace).map_err(|_| "Cannot encode export")?;
    std::fs::write(&path, bytes).map_err(|_| "Cannot write workspace export")?;
    Ok(path.to_string_lossy().into_owned())
}

/// Cancellation tokens of work this app owns: replies, titles, folder icons, usage reads,
/// sign-ins and plugin evaluations.
fn owned_tokens(app: &tauri::AppHandle) -> Vec<CancellationToken> {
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
fn background_tokens(app: &tauri::AppHandle) -> Vec<CancellationToken> {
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

fn has_owned_work(app: &tauri::AppHandle) -> bool {
    !owned_tokens(app).is_empty()
        || app.state::<pool::Pool>().len() > 0
        || app.state::<mcp::Management>().has_work()
        || app
            .state::<std::sync::Arc<screens::Screens>>()
            .jobs
            .running()
            > 0
}

/// Lets the processes a measurement holds run again (reservations/hold.rs): what other chats'
/// programs started while its window was open waits no longer once this app quits.
fn thaw_held(app: &tauri::AppHandle) {
    if let Some(broker) = app.try_state::<std::sync::Arc<reservations::Broker>>() {
        broker.thaw_all();
    }
}

/// Cancel all owned work, release parked CLIs, and wait until owned processes have stopped,
/// including the ones still ending after their work, which may be saving a renewed login.
async fn release_owned_work(app: &tauri::AppHandle) {
    thaw_held(app);
    for token in owned_tokens(app) {
        token.cancel();
    }
    app.state::<mcp::Management>().sweep(app, true).await;
    let screens = app.state::<std::sync::Arc<screens::Screens>>();
    screens.calls.shutdown().await;
    // Screens' jobs keep what they printed, read as stopped.
    screens.jobs.shutdown().await;
    app.state::<pool::Pool>().shutdown().await;
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        if owned_tokens(app).is_empty() && !providers::ending() {
            break;
        }
    }
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
}

/// Releases owned work before this computer turns off (`shutdown.rs`) as `release_owned_work`
/// does, except replies: none runs when it begins, and one that begins meanwhile is the caller's
/// to wait for rather than stop.
async fn release_for_shutdown(app: &tauri::AppHandle) {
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
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Codex runs this program before a chat's shell commands to ask the running app whether
    // another chat holds the computer (reservations/codex_gate.rs): it answers and exits at once.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == reservations::codex_gate::GATE_ARG)
    {
        std::process::exit(reservations::codex_gate::gate_main());
    }
    // A WSL distribution's Antigravity runs this program as the stdio MCP server that relays a
    // Gemini chat's calls of Agent Studio's tools to the reply on this computer
    // (providers/gemini_mcp.rs): it relays until its input closes.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == providers::gemini_mcp::RELAY_ARG)
    {
        std::process::exit(providers::gemini_mcp::relay_main());
    }
    // A server's settings leave the environment before any thread or process starts.
    server::init();
    // The VPS updater asks a release whether it runs as a server before deploying it.
    if std::env::args_os().skip(1).any(|arg| arg == server::CHECK) {
        println!("{}", server::CHECKED);
        return;
    }
    let mut context = tauri::generate_context!();
    // The elevated helper Windows starts, with the user's permission, to link two shared Claude
    // files (`linking`): it does only that and exits, before anything else of the app starts.
    #[cfg(windows)]
    {
        let args: Vec<String> = std::env::args_os()
            .skip(1)
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        // The helper the watchdog starts to save a minidump of a frozen app, which a process
        // cannot safely do for itself.
        if args.first().is_some_and(|arg| arg == watchdog::DUMP) {
            let identifier = &context.config().identifier;
            let code = match startup::data_root(identifier) {
                Ok(data) => watchdog::dump_main(&data, &args[1..]),
                Err(_) => 2,
            };
            std::process::exit(code);
        }
        if args.first().is_some_and(|arg| arg == linking::ELEVATED) {
            let identifier = &context.config().identifier;
            let code =
                match startup::verify(identifier).and_then(|()| startup::data_root(identifier)) {
                    Ok(data) => linking::elevated_main(&data, &args[1..]),
                    Err(_) => 2,
                };
            std::process::exit(code);
        }
    }
    let version = context.package_info().version.to_string();
    let check_only = std::env::args_os()
        .skip(1)
        .any(|arg| arg == "--check-startup");
    if let Err(message) = startup::verify(&context.config().identifier) {
        eprintln!("{message}");
        if !check_only {
            startup::show_error(message);
        }
        std::process::exit(1);
    }
    if check_only {
        println!("Agent Studio startup storage verified.");
        return;
    }
    app_session_started();
    // The window opens in the background its page last had.
    let appearance = appearance::Appearance::saved(&context.config().identifier);
    for window in &mut context.config_mut().app.windows {
        appearance.opening(window);
    }
    let app = tauri::Builder::default()
        // First, so a second launch shows the running window and exits before anything else
        // starts on the same data.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show_window(app)
        }))
        .register_uri_scheme_protocol("studio-artifact", |_context, request| {
            artifacts::response(request.uri().path())
        })
        // Chat images for windows, by hash, from this computer or the relay.
        .register_asynchronous_uri_scheme_protocol("studio-image", |context, request, responder| {
            let app = context.app_handle().clone();
            let path = request.uri().path().to_string();
            tauri::async_runtime::spawn(async move {
                responder.respond(chat_images::serve(&app, &path).await);
            });
        })
        // Videos replies show, streamed to this computer's window a part at a time as they play.
        .register_asynchronous_uri_scheme_protocol("studio-file", |context, request, responder| {
            let app = context.app_handle().clone();
            let path = request.uri().path().to_string();
            let range = request
                .headers()
                .get("range")
                .and_then(|value| value.to_str().ok())
                .map(String::from);
            tauri::async_runtime::spawn(async move {
                responder.respond(tool_output::serve_other(&app, &path, range).await);
            });
        })
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(updates::Updates::new(version))
        .manage(cli_updates::CliUpdates::default())
        .manage(runner::Runs::default())
        .manage(calls::Calls::default())
        .manage(pool::Pool::default())
        .manage(mcp::Management::default())
        .manage(providers::questions::Questions::default())
        .manage(titles::Titles::default())
        .manage(folder_icons::FolderIcons::default())
        .manage(Storage::default())
        .manage(drafts::DraftStorage::default())
        .manage(workflow_files::WorkflowFiles::default())
        .manage(notifications::Notifications::default())
        .manage(relay::Relay::default())
        .manage(usage::UsageState::default())
        .manage(live_usage::LiveUsage::default())
        .manage(background_work::Registry::default())
        .manage(std::sync::Arc::new(resources::Tracker::default()))
        .manage(std::sync::Arc::new(tool_output::Pending::default()))
        .manage(std::sync::Arc::new(tool_output::files::Tables::default()))
        .manage(tray::Tray::default())
        .manage(imports::Catalog::default())
        .manage(std::sync::Arc::new(screens::Screens::default()))
        .manage(sign_in::SignIns::default())
        .manage(shutdown::Shutdown::default())
        .manage(watchdog::Watchdog::default())
        .manage(window_recovery::Recovery::default())
        .manage(appearance)
        .setup(|app| {
            // First, so that from here a panic in a reply ends that reply with its error, and one
            // anywhere else the app, each after its report (panics.rs).
            if let Ok(data) = app.path().app_local_data_dir() {
                panics::install(data.join(watchdog::FOLDER));
            }
            let reservations = reservations_broker(app.handle());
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
            tray::setup(app.handle());
            if let Some(window) = app.get_webview_window("main") {
                app.state::<appearance::Appearance>().opened(&window);
            }
            // The taskbar overlay is set off the window thread, on the window's own handle.
            #[cfg(windows)]
            app.manage(badges::Overlay::new());
            watchdog::start(app.handle());
            // The taskbar count, WebView2's failures recorded and repaired, and F5 and the menu's
            // Reload no longer reloading the window.
            #[cfg(windows)]
            if let Some(window) = app.get_webview_window("main") {
                window_recovery::prepare(app.handle(), &window, 0);
            }
            // Ctrl+R builds the window again while it is in front, also when its page takes no
            // keys. A server has no one at its window.
            #[cfg(windows)]
            if !server::active() {
                reload_key::start(app.handle());
            }
            // When a Claude profile's two shared files need Windows' permission, ask once for
            // every account that needs it.
            {
                let handle = app.handle().clone();
                linking::on_permission_needed(Box::new(move || {
                    let handle = handle.clone();
                    Box::pin(async move {
                        let _ = share_files(&handle, false).await;
                    })
                }));
            }
            // Remove kept tool results of deleted chats and old runs once startup settles.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                let pending = handle
                    .state::<std::sync::Arc<tool_output::Pending>>()
                    .inner()
                    .clone();
                if let Ok(root) = tool_output::root(&handle) {
                    let _ =
                        crate::panics::spawn_blocking(move || tool_output::sweep(&root, &pending))
                            .await;
                }
                prune_chat_images(&handle);
                // Worktrees of deleted chats that something still used when they were to go.
                worktrees::chats::finish(handle).await;
            });
            // Drop parked CLI processes that exited on their own. Idle ones stay until the
            // user closes their chat.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                    handle.state::<pool::Pool>().sweep().await;
                    handle
                        .state::<mcp::Management>()
                        .sweep(&handle, false)
                        .await;
                }
            });
            updates::start(app.handle());
            cli_updates::start(app.handle());
            Ok(())
        })
        .on_page_load(|webview, payload| {
            if webview.label() == "main"
                && payload.event() == tauri::webview::PageLoadEvent::Started
            {
                // Replies run on through a reload, and the new document follows them again.
                webview.state::<runner::Runs>().reloaded();
                // It opens the chat the old document showed.
                watchdog::page_started();
                // The claude.ai panes belonged to the old document's panels.
                claude_pages::page_loaded(webview.app_handle());
                for token in plugins::active_tokens() {
                    token.cancel();
                }
                let handle = webview.app_handle().clone();
                tauri::async_runtime::spawn(async move {
                    handle.state::<mcp::Management>().sweep(&handle, true).await;
                });
            }
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Moved(_) = event {
                claude_pages::window_moved();
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle().clone();
                // Restart to update is already stopping work; its installer ends the app.
                if updates::installing(&app) {
                    api.prevent_close();
                    return;
                }
                // The app keeps running in the tray, with its replies, relay jobs and parked
                // CLIs, until Quit is chosen there.
                if tray::hides_on_close(&app) {
                    api.prevent_close();
                    let _ = window.hide();
                    return;
                }
                // The window's last minutes, which tell what a window quit for freezing did.
                watchdog::keep_quit_minutes(&app, window_health::Reason::Quit);
                // An idle app installs a downloaded update as it closes, without relaunching.
                let update = updates::take_for_close(&app);
                if update.is_none() && !has_owned_work(&app) {
                    return;
                }
                // Cancel all owned work and release parked CLIs before closing the window.
                for token in owned_tokens(&app) {
                    token.cancel();
                }
                api.prevent_close();
                let window = window.clone();
                tauri::async_runtime::spawn(async move {
                    release_owned_work(&app).await;
                    if let Some(update) = update {
                        if updates::install_on_close(&app, update) {
                            app.exit(0);
                            return;
                        }
                    }
                    let _ = window.close();
                });
            }
        })
        .invoke_handler(tauri::generate_handler![
            badges::set_pending_chat_badge,
            notifications::desktop_notification_settings,
            notifications::set_desktop_notifications,
            notifications::desktop_notification,
            updates::app_update_status,
            updates::check_app_update,
            updates::set_app_update_channel,
            updates::install_app_update,
            cli_updates::cli_update_status,
            cli_updates::set_cli_auto_update,
            cli_updates::check_cli_updates,
            cli_updates::install_cli,
            artifacts::save_artifact,
            claude_pages::claude_page,
            claude_pages::close_claude_pages,
            site_icons::site_icon,
            app_session,
            get_installation,
            discover_wsl,
            inspect_environment_clis,
            list_folders,
            worktree_folder,
            set_worktree_folder,
            create_comparison_worktrees,
            comparison_changes,
            remove_comparison_worktrees,
            manage_repository,
            detect_connection,
            share_claude_files,
            detect_environment_login,
            relay_connect,
            relay_resume,
            relay_disconnect,
            relay_request,
            load_sync_state,
            open_sync_state,
            read_sync_state_chats,
            read_checkpoint_chats,
            close_sync_state,
            stage_sync_state_chats,
            save_sync_state,
            detect_providers,
            list_models,
            read_usage,
            live_account_updates,
            background_work,
            pc_state,
            pc_history,
            resource_usage,
            pc_settings,
            set_pc_settings,
            manage_account,
            read_context,
            read_instruction_files,
            search_mentions,
            manage_mcp,
            manage_plugins,
            read_native_instructions,
            list_import_sources,
            list_importable_chats,
            import_chat,
            read_tool_output,
            read_tool_output_image,
            read_tool_output_table,
            read_tool_output_document,
            read_tool_output_file,
            read_tool_output_model,
            read_tool_output_model_file,
            read_tool_output_model_views,
            store_tool_output_model_views,
            load_workspace,
            open_workspace,
            read_workspace_chats,
            read_saved_chats,
            unsynced_chats,
            stage_workspace_chats,
            save_workspace,
            save_workspace_patch,
            store_chat_image,
            read_chat_image,
            upload_chat_images,
            drafts::load_drafts,
            drafts::save_drafts,
            run_agent,
            live_runs,
            follow_run,
            generate_title,
            cancel_title,
            generate_folder_icon,
            cancel_run,
            release_conversation,
            prune_leases,
            prune_worktrees,
            undo_files,
            answer_question,
            answer_workflow_call,
            pending_workflow_calls,
            workflow_files::workflow_file_read,
            workflow_files::workflow_file_write,
            workflow_files::workflow_file_remove,
            workflow_files::workflow_file_names,
            manage_elicitation,
            steer_run,
            sign_in,
            sign_ins,
            sign_in_code,
            cancel_sign_in,
            run_in_console,
            screens::manage_screen,
            export_workspace,
            appearance::set_window_look,
            appearance::installed_fonts,
            tray::window_behavior,
            tray::set_close_to_tray,
            shutdown::shutdown_watch,
            shutdown::set_shutdown_watch,
            shutdown::shut_down_computer,
            watchdog::window_heartbeat,
            watchdog::record_window_stall,
            watchdog::record_ipc_fallback,
            window_recovery::window_reload_ready
        ])
        .build(context)
        .expect("error while building tauri application");
    app.run(|handle, event| {
        // The window thread stops taking tasks on purpose now; that is no freeze.
        if let tauri::RunEvent::Exit = event {
            watchdog::stop(handle);
            thaw_held(handle);
        }
        // The window is built again after WebView2 ended under it, and closing the old one
        // left none for a moment (window_recovery.rs).
        if let tauri::RunEvent::ExitRequested {
            code: None, api, ..
        } = &event
        {
            if window_recovery::rebuilding(handle) {
                api.prevent_exit();
            }
        }
        // The Dock icon brings back a window kept running in the menu bar.
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Reopen {
            has_visible_windows: false,
            ..
        } = event
        {
            tray::show_window(handle);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = event;
    });
}

#[cfg(test)]
mod app_session_tests {
    #[test]
    fn keeps_one_app_session_per_process() {
        let started = super::app_session_started();
        assert_eq!(super::app_session_started().id, started.id);
        assert!(uuid::Uuid::parse_str(&started.id).is_ok());
        assert!(started.started_at > 1_700_000_000_000);
        let value = serde_json::to_value(started).unwrap();
        assert_eq!(value["startedAt"], started.started_at);
        assert!(value.get("reloaded").is_none());
    }
    #[tokio::test]
    async fn a_later_page_of_the_same_process_reloaded() {
        let first = super::app_session().await.unwrap();
        let second = super::app_session().await.unwrap();
        assert_eq!(first.id, second.id);
        assert!(!first.reloaded && second.reloaded);
        assert_eq!(serde_json::to_value(second).unwrap()["reloaded"], true);
    }
}
#[cfg(test)]
mod command_future_tests {
    use super::*;
    fn size<A, B, C, D, E, G, H, F: std::future::Future>(_: fn(A, B, C, D, E, G, H) -> F) -> usize {
        std::mem::size_of::<F>()
    }
    /// Tauri moves a command's future on the window thread's stack before spawning it, several
    /// times over in a debug build: a `run_agent` future of 182 KB, which held its reply inline
    /// twice, overflowed it as a reply started (calls.rs keeps the work on the heap).
    #[test]
    fn a_reply_command_future_stays_small() {
        let run_agent = size(
            run_agent
                as fn(
                    tauri::AppHandle,
                    State<'static, runner::Runs>,
                    calls::Call,
                    providers::RunRequest,
                    Channel<protocol::RunEvent>,
                    Option<String>,
                    Option<bool>,
                ) -> _,
        );
        assert!(
            run_agent < 16 * 1024,
            "run_agent's future takes {run_agent} bytes"
        );
    }
}
