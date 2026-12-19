//! The child owns its Tokio runtime, CLI sessions, account registry and writer lock.
//! There are no host services in the WebAssembly target.
use crate::{
    client::updates,
    ipc, panics, profile,
    wire::{self, Frame, Payload, Request},
    AppHandle, Manager,
};
use serde_json::Value;
use std::{
    io::{self, BufReader, BufWriter},
    path::PathBuf,
    sync::mpsc,
    thread,
    time::Duration,
};
use tokio::task::JoinSet;

fn ordered(command: &str) -> bool {
    // These calls hold the storage lock, but crossing a lock is not FIFO across worker
    // tasks. Preserve submit order, including a read the next message depends on.
    // app_session reads an in-memory OnceLock and the open chat only. Keep
    // window recovery responsive even when an in-flight save has stalled.
    matches!(
        command,
        "open_workspace"
            | updates::PREPARE
            | crate::terminal::COMMAND
            | "prepare_installed_workspace"
            | "load_workspace"
            | "read_workspace_chats"
            | "read_saved_chats"
            | "unsynced_chats"
            | "stage_workspace_chats"
            | "save_workspace"
            | "save_workspace_patch"
            | "open_sync_state"
            | "load_sync_state"
            | "read_sync_state_chats"
            | "read_checkpoint_chats"
            | "close_sync_state"
            | "stage_sync_state_chats"
            | "save_sync_state"
            | "load_drafts"
            | "save_drafts"
            | "get_installation"
            | "export_workspace"
            | "workflow_file_read"
            | "workflow_file_write"
            | "workflow_file_remove"
            | "workflow_file_names"
    )
}

// Only the three inventory commands may reach a staged WSL program. Provider
// launch, folder browsing, user scripts and every unrelated task remain denied.
tokio::task_local! { static INVENTORY: PathBuf; }

pub(crate) fn inventory_fixture() -> bool {
    INVENTORY.try_with(|_| ()).is_ok()
}

#[cfg(windows)]
pub(crate) fn inventory_program() -> Result<PathBuf, String> {
    if profile::cli_directory().is_some() || crate::installed::active() {
        return INVENTORY
            .try_with(Clone::clone)
            .map_err(|_| "No WSL in an isolated CLI test".into());
    }
    Ok(PathBuf::from("wsl.exe"))
}

async fn invoke(app: AppHandle, request: Request) -> Result<Payload, String> {
    let fixture = profile::recovery::fixture(&request.command);
    if let Some(fault) = &fixture {
        fault.before().await?;
    }
    let result = invoke_inner(app, request).await;
    if let Some(fault) = fixture {
        if result.is_ok() {
            fault.after();
        }
    }
    result
}

async fn invoke_inner(app: AppHandle, request: Request) -> Result<Payload, String> {
    if matches!(
        request.command.as_str(),
        "discover_wsl" | "inspect_environment_clis" | "install_cli"
    ) {
        if let Some(program) = profile::inventory_fixture() {
            return INVENTORY.scope(program, dispatch(app, request)).await;
        }
        if profile::cli_directory().is_some() && request.command != "inspect_environment_clis" {
            return Err("Unavailable in an isolated CLI test".into());
        }
    }
    dispatch(app, request).await
}

async fn dispatch(app: AppHandle, request: Request) -> Result<Payload, String> {
    let Request { command, id, args } = request;
    if crate::installed::active() && !crate::installed::allows(&command) {
        return Err("Unavailable in an installed CLI test".into());
    }
    if command == "share_claude_files" {
        return Err("Use Allow on the selected computer.".into());
    }
    let isolated = profile::cli_directory().is_some();
    if crate::server::active() && crate::server::interactive(&command) {
        return Err("Unavailable on an unattended computer.".into());
    }
    if matches!(
        command.as_str(),
        "cli_update_status" | "check_cli_updates" | "set_cli_auto_update"
    ) && !profile::live_cli_updates()
        && profile::cli_update_fixture().is_none()
    {
        return Err(if isolated {
            "CLI updates are off in isolated profiles."
        } else {
            "CLI updates require an installed release."
        }
        .into());
    }
    if isolated
        && !(crate::server::active()
            && matches!(
                command.as_str(),
                "relay_resume" | "relay_request" | "upload_chat_images"
            ))
        && matches!(
            command.as_str(),
            "desktop_notification"
                | "set_desktop_notifications"
                | "shut_down_computer"
                | "set_shutdown_watch"
                | "relay_connect"
                | "relay_resume"
                | "relay_disconnect"
                | "relay_request"
                | "upload_chat_images"
                | "site_icon"
                | "run_in_console"
        )
    {
        return Err("Unavailable in an isolated CLI test".into());
    }
    // Only 1.x body handlers expect a raw object. A legacy array of byte values
    // must still pass through Sent::of and ordinary argument validation.
    if args.get().starts_with('{')
        && matches!(
            command.as_str(),
            "save_workspace_patch"
                | "stage_workspace_chats"
                | "save_sync_state"
                | "stage_sync_state_chats"
                | "relay_request"
        )
    {
        return crate::dispatch(ipc::Invocation::raw(app, id, command, args)).await;
    }
    let args = serde_json::from_str::<Value>(args.get()).map_err(|_| "Invalid native arguments")?;
    if updates::private(&command) {
        if isolated || crate::installed::active() || crate::server::active() {
            return Err("Updates are unavailable in this profile.".into());
        }
        return updates::child(&app, &command).await.map(Payload::Json);
    }
    let _admission = updates::admit(&command)?;
    if crate::installed::active() {
        crate::installed::validate(&command, &args)?;
        if command == "prepare_installed_workspace" {
            return crate::installed::prepare_workspace(app, &args)
                .await
                .map(Payload::Json);
        }
    }
    if isolated && command == "sign_in" && args["provider"] == "gemini" {
        return Err("Unavailable in an isolated CLI test".into());
    }
    match command.as_str() {
        #[cfg(windows)]
        crate::sharing::COMMAND => crate::sharing::dispatch(app, args).await.map(Payload::Json),
        "check_context_change" => {
            crate::panics::spawn_blocking(move || crate::isolation::preview(app, args))
                .await
                .map_err(|_| "Cannot check shared context.")?
                .map(Payload::Json)
        }
        crate::terminal::COMMAND => crate::terminal::dispatch(&app, args).map(Payload::Json),
        crate::history::COMMAND => crate::history::dispatch(app, args).await.map(Payload::Json),
        crate::export::DIRECTORY => crate::export::directory(app).await.map(Payload::Json),
        "native_resource" => resource(&app, &args).await.map(Payload::Json),
        "native_window" => {
            let visible = args["visible"]
                .as_bool()
                .ok_or("Invalid window visibility")?;
            app.set_visible(visible);
            crate::diagnostics::host_memory(&app, visible);
            crate::watchdog::set_open_chat(args["chat"].as_str().map(str::to_owned));
            Ok(Payload::Json(Value::Null))
        }
        "native_reload" => {
            let preserve = match args.get("preserveFeeds") {
                Some(Value::Bool(preserve)) => *preserve,
                None => false,
                _ => return Err("Invalid preserveFeeds setting".into()),
            };
            crate::watchdog::page_started();
            if preserve {
                // GPUI can reconstruct its views without replacing the controller.
                // The original renderer's workers still own their run channels,
                // pending plugin calls and MCP operations.
                crate::APP_SESSION_ASKED.store(true, std::sync::atomic::Ordering::SeqCst);
            } else {
                app.state::<crate::runner::Runs>().reloaded();
                for token in crate::plugins::active_tokens() {
                    token.cancel();
                }
                app.state::<crate::mcp::Management>()
                    .sweep(&app, true)
                    .await;
            }
            Ok(Payload::Json(Value::Null))
        }
        _ => crate::dispatch(ipc::Invocation::new(app, id, command, args)?).await,
    }
}

/// The three private resource handlers used by the desktop. The path identifies kept
/// content by hash or run and tool id. No handler accepts a filesystem path.
async fn resource(app: &AppHandle, args: &Value) -> Result<Value, String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let path = args["path"]
        .as_str()
        .ok_or("Missing native resource path")?;
    let response = match args["scheme"].as_str() {
        Some("studio-artifact") => crate::artifacts::response(path),
        Some("studio-image") => crate::chat_images::serve(app, path).await,
        Some("studio-file") => {
            let range = args["range"].as_str().map(String::from);
            crate::tool_output::serve_other(app, path, range).await
        }
        _ => return Err("Invalid native resource scheme".into()),
    };
    let (parts, bytes) = response.into_parts();
    let mut headers = serde_json::Map::new();
    for (key, value) in &parts.headers {
        let text = value
            .to_str()
            .map_err(|_| "Invalid native resource header")?;
        headers.insert(key.as_str().to_owned(), Value::String(text.to_owned()));
    }
    let mut result = serde_json::json!({"status":parts.status.as_u16()});
    result["headers"] = Value::Object(headers);
    result["body"] = Value::String(STANDARD.encode(bytes));
    Ok(result)
}

async fn answer(app: AppHandle, request: Request) {
    let (id, output) = (request.id, app.output());
    let result = panics::caught(invoke(app, request)).await;
    let _ = output.send(Frame::Done { id, result });
}

fn write_frames(frames: mpsc::Receiver<Frame>) {
    let out = io::stdout();
    let mut writer = BufWriter::new(out.lock());
    for frame in frames {
        if wire::write(&mut writer, &frame).is_err() || matches!(frame, Frame::Closed) {
            break;
        }
    }
}

pub(super) fn serve(
    root: PathBuf,
    window: u32,
    fixtures: Option<PathBuf>,
    downloads: Option<PathBuf>,
) -> Result<(), String> {
    let _profile_lock = profile::enter(&root, window, fixtures)?;
    panics::install(root.join("diagnostics"));
    crate::authority::enter(&root);
    crate::terminal::enter(&root);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("studio-host-worker")
        .thread_stack_size(8 * 1024 * 1024)
        .build()
        .map_err(|_| "Could not start the host runtime")?;
    crate::async_runtime::install(runtime.handle());
    let _guard = runtime.enter();
    let (tx, rx) = mpsc::channel();
    let writer = thread::Builder::new()
        .name("studio-host-events".into())
        .spawn(move || write_frames(rx))
        .map_err(|_| "Could not start the host stream")?;
    let app = AppHandle::new(&root, tx.clone(), downloads);
    let (quit, stop) = tokio::sync::oneshot::channel();
    let retirement = runtime.spawn(crate::authority::retire(app.clone(), stop));
    if profile::live_cli_updates() && !crate::server::active() {
        crate::cli_updates::start(&app);
    }
    let (queue, mut serial) = tokio::sync::mpsc::unbounded_channel();
    let mut dispatch = JoinSet::new();
    let storage = {
        let app = app.clone();
        runtime.spawn(async move {
            while let Some(request) = serial.recv().await {
                answer(app.clone(), request).await;
            }
        })
    };
    let _ = tx.send(Frame::Started(Ok(())));
    let input = io::stdin();
    let mut reader = BufReader::new(input.lock());
    while let Ok(Some(request)) = wire::read::<Request>(&mut reader) {
        while dispatch.try_join_next().is_some() {}
        if ordered(&request.command) {
            if queue.send(request).is_err() {
                break;
            }
        } else {
            dispatch.spawn(answer(app.clone(), request));
        }
    }
    drop(queue);
    runtime.block_on(async {
        let _ = storage.await;
        // Refuse pre-reload requests still waiting on another run. Continuously release
        // any work admitted while another command was resolving its account or folder.
        app.state::<crate::runner::Runs>().reloaded();
        let stopping = {
            let app = app.clone();
            tokio::spawn(async move {
                loop {
                    for cancel in crate::owned_tokens(&app) {
                        cancel.cancel();
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            })
        };
        if crate::has_owned_work(&app) || !dispatch.is_empty() {
            crate::release_owned_work(&app).await;
        } else {
            crate::thaw_held(&app);
        }
        while dispatch.join_next().await.is_some() {}
        if crate::has_owned_work(&app) {
            crate::release_owned_work(&app).await;
        }
        stopping.abort();
        let _ = quit.send(());
        let _ = retirement.await;
    });
    let _ = tx.send(Frame::Closed);
    let _ = writer.join();
    Ok(())
}
