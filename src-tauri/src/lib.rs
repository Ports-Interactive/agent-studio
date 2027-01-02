//! Agent Studio's desktop window: Tauri shows the app's core (core/, docs/decisions/one-core.md),
//! implements what the core asks of the interface it runs in (interface.rs), hands every call its
//! page makes of the app to the app's one interface API (forward.rs), and keeps what
//! only a window has: the tray, the taskbar, the window's health and repair, claude.ai pages, its
//! looks and app updates, with a command of its own for each (surface.json lists them).
mod alerts;
mod appearance;
mod badges;
mod calls;
mod claude_pages;
mod forward;
mod interface;
mod page_guard;
mod page_settings;
#[cfg(windows)]
mod reload_key;
mod tray;
mod updates;
mod watchdog;
mod window_health;
mod window_recovery;
// The core's modules and what it shares, by the names the window's modules use for them.
use agent_studio_core::*;
// The allocator main.rs installs.
pub use agent_studio_core::memory;
use interface::{Core, CoreExt};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::Manager;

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
static APP_SESSION_ASKED: AtomicBool = AtomicBool::new(false);
/// What the app owns was released as its window closed. A chat that could not be written whole then
/// keeps the app no longer.
static RELEASED: AtomicBool = AtomicBool::new(false);
#[tauri::command]
async fn app_session() -> Result<AppSession, String> {
    crate::panics::caught(async move {
        let reloaded = APP_SESSION_ASKED.swap(true, Ordering::SeqCst);
        let started = session::started();
        Ok(AppSession {
            id: started.id.clone(),
            started_at: started.started_at,
            reloaded,
            chat: reloaded.then(watchdog::reopen_chat).flatten(),
        })
    })
    .await
}

const CANNOT_READ_WORKSPACE: &str =
    "Cannot read the saved workspace. Check your app data permissions.";
/// The whole workspace, for the native smoke scripts that read what a test did: no interface reads
/// it whole (core/src/api.rs), and the page names it nowhere (`src/lib/interface-api.test.ts`).
#[tauri::command]
async fn load_workspace(app: Core) -> Result<Option<serde_json::Value>, String> {
    crate::panics::caught(async move {
        crate::panics::spawn_blocking(move || with_workspace(&app, workspace_file::read_whole))
            .await
            .map_err(|_| CANNOT_READ_WORKSPACE)?
    })
    .await
}

/// Saves a whole workspace, for the native smoke scripts that set one up: the window never saves a
/// chat itself, and asks for changes (`change_workspace`).
#[tauri::command]
async fn save_workspace(app: Core, workspace: serde_json::Value) -> Result<(), String> {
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
        // No one sees a server's dialog, which would keep it from ending.
        if !check_only && !server::active() {
            startup::show_error(message);
        }
        std::process::exit(1);
    }
    if check_only {
        println!("Agent Studio startup storage verified.");
        return;
    }
    session::started();
    // A server opens no window: the core alone does what the window did, with neither a webview nor
    // a display (docs/decisions/one-core.md).
    if server::active() {
        std::process::exit(server::serve(app::Config {
            identifier: context.config().identifier.clone(),
            product_name: context.config().product_name.clone(),
        }));
    }
    #[cfg(target_os = "macos")]
    agent_studio_core::search_path::begin(&context.config().identifier);
    // The window opens in the background its page last had.
    let appearance = appearance::Appearance::saved(&context.config().identifier);
    for window in &mut context.config_mut().app.windows {
        appearance.opening(window);
        // Built in `setup`, with what its page keeps (page_settings.rs).
        if window.label == "main" {
            window.create = false;
        }
    }
    // The core starts first, with the window as its interface once Tauri has built it, and Tauri
    // runs its commands on the core's runtime.
    let desktop = interface::Desktop::default();
    let core = App::new(
        app::Config {
            identifier: context.config().identifier.clone(),
            product_name: context.config().product_name.clone(),
        },
        desktop.clone(),
    );
    agent_studio_core::manage_states(&core);
    tauri::async_runtime::set(agent_studio_core::runtime::handle().clone());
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
            let app = context.app_handle().core().clone();
            let path = request.uri().path().to_string();
            tauri::async_runtime::spawn(async move {
                responder.respond(chat_images::serve(&app, &path).await);
            });
        })
        // Videos replies show, streamed to this computer's window a part at a time as they play.
        .register_asynchronous_uri_scheme_protocol("studio-file", |context, request, responder| {
            let app = context.app_handle().core().clone();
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
        // The core, and what only the window keeps.
        .manage(core.clone())
        .manage(updates::Updates::new(version))
        .manage(calls::Calls::default())
        .manage(tray::Tray::default())
        .manage(watchdog::Watchdog::default())
        .manage(window_recovery::Recovery::default())
        .manage(appearance)
        .setup(move |app| {
            // First, so that from here a panic in a reply ends that reply with its error, and one
            // anywhere else the app, each after its report (the core's panics.rs).
            if let Ok(data) = core.path().app_local_data_dir() {
                panics::install(data.join(diagnostics::FOLDER));
            }
            // The window, with what its page keeps, before anything tells it what changed.
            let main = app.config().app.windows.iter().find(|w| w.label == "main");
            if let Some(config) = main.cloned() {
                page_settings::window(app.handle(), &config)?.build()?;
            }
            desktop.attach(app.handle().clone());
            // The window listens to the app and makes its page's calls through the app's API, from
            // before anything it does is told.
            app.manage(forward::connect(app.handle()));
            // What the app does for its life, the window or not: sync, sends, the other devices,
            // workflows, reservations and the sweeps of what deleted chats left.
            agent_studio_core::start(&core);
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
                let core = core.clone();
                linking::on_permission_needed(Box::new(move || {
                    let core = core.clone();
                    Box::pin(async move {
                        let _ = api::share_files(&core, false).await;
                    })
                }));
            }
            updates::start(app.handle());
            Ok(())
        })
        .on_page_load(|webview, payload| {
            if webview.label() == "main"
                && payload.event() == tauri::webview::PageLoadEvent::Started
            {
                // Replies run on through a reload, and the new document follows them again.
                if let Some(window) = webview.try_state::<forward::Window>() {
                    window.reloaded();
                }
                // What the old document drew for another device went with it.
                webview
                    .core()
                    .state::<devices::Devices>()
                    .drawings
                    .window_gone();
                // It opens the chat the old document showed.
                watchdog::page_started();
                // The claude.ai panes belonged to the old document's panels.
                claude_pages::page_loaded(webview.app_handle());
                for token in plugins::active_tokens() {
                    token.cancel();
                }
                let handle = webview.core().clone();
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
                let goes = match RELEASED.load(Ordering::SeqCst) {
                    true => !has_owned_work(app.core()),
                    false => can_go(app.core()),
                };
                if update.is_none() && goes {
                    return;
                }
                // Nothing the app sends by itself begins while it quits, and the replies it ends
                // were cut off by that (cut_off.rs).
                let paused = sends::pause(app.core());
                let stopping = cut_off::stopping(app.core(), cut_off::By::Quit);
                // Cancel all owned work and release parked CLIs before closing the window.
                for token in owned_tokens(app.core()) {
                    token.cancel();
                }
                api.prevent_close();
                let window = window.clone();
                tauri::async_runtime::spawn(async move {
                    release_owned_work(app.core()).await;
                    RELEASED.store(true, Ordering::SeqCst);
                    if let Some(update) = update {
                        if updates::install_on_close(&app, update) {
                            app.exit(0);
                            return;
                        }
                    }
                    let _ = window.close();
                    // The app ends with its window.
                    std::mem::forget((paused, stopping));
                });
            }
        })
        // Every call the page makes of the app goes to the app's one interface API, and the
        // window answers only what only a window has (forward.rs).
        .invoke_handler(forward::handler(tauri::generate_handler![
            app_session,
            load_workspace,
            save_workspace,
            badges::set_pending_chat_badge,
            updates::app_update_status,
            updates::check_app_update,
            updates::set_app_update_channel,
            updates::install_app_update,
            claude_pages::claude_page,
            claude_pages::close_claude_pages,
            appearance::set_window_look,
            appearance::installed_fonts,
            tray::window_behavior,
            tray::set_close_to_tray,
            watchdog::window_heartbeat,
            watchdog::record_window_stall,
            watchdog::record_ipc_fallback,
            watchdog::record_reply_feed,
            window_recovery::window_reload_ready,
        ]))
        .build(context)
        .expect("error while building tauri application");
    app.run(|handle, event| {
        // The window thread stops taking tasks on purpose now; that is no freeze.
        if let tauri::RunEvent::Exit = event {
            watchdog::stop(handle);
            thaw_held(handle.core());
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
    use super::session;
    #[tokio::test]
    async fn a_later_page_of_the_same_process_reloaded() {
        let first = super::app_session().await.unwrap();
        let second = super::app_session().await.unwrap();
        assert_eq!(first.id, second.id);
        assert!(!first.reloaded && second.reloaded);
        let first = serde_json::to_value(first).unwrap();
        assert_eq!(first["startedAt"], session::started().started_at);
        assert!(first.get("reloaded").is_none());
        assert_eq!(serde_json::to_value(second).unwrap()["reloaded"], true);
    }
}
#[cfg(test)]
mod command_tests {
    /// Every command answers its window with a panic's error, and blocking work belongs to what
    /// started it, in the commands and blocking work added later too (the core's panics.rs).
    #[test]
    fn every_command_is_caught_and_blocking_work_starts_here() {
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let found = crate::panics::uncaught(&source, &[]);
        assert!(found.commands >= 15, "found {} commands", found.commands);
        assert!(
            found.commands_uncaught.is_empty(),
            "wrap these commands' bodies in crate::panics::caught: {:?}",
            found.commands_uncaught
        );
        assert!(
            found.blocking.is_empty(),
            "start blocking work with crate::panics::spawn_blocking: {:?}",
            found.blocking
        );
    }
}
