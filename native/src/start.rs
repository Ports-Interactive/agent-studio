//! The app's start, in 1.x's order (src-tauri/src/lib.rs): what other programs start this one for
//! answers and ends, Windows' data folder is verified before anything reads or writes in it, a
//! server runs the core alone, another launch shows the running window, and only then do the core
//! and the window start.
use crate::{
    active,
    assets::Assets,
    autostart::BACKGROUND,
    client::Client,
    composer, customize,
    desktop::{Ask, Desktop},
    frame,
    identity::{self, IDENTIFIER},
    instance, look, menu_bar,
    model::{HasModel, Model},
    screens, sidebar,
    start_times::mark,
    tray::Tray,
    ui,
    updates::Updates,
    viewers,
    watchdog::Watchdog,
    web,
    window::{self, Parts, Studio},
};
use agent_studio_core::{
    App as Core, device_settings, diagnostics, linking, panics, providers, reservations, runtime,
    server, session, startup,
};
use futures::{
    StreamExt,
    channel::{mpsc, oneshot},
};
use gpui_kit::{App, AppContext as _, QuitMode};
use std::rc::Rc;

/// Runs the app to its end, and answers what it exits with.
pub fn run() -> i32 {
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let has = |name: &str| arguments.iter().any(|argument| argument == name);
    // Codex runs this program before a chat's shell commands to ask the running app whether
    // another chat holds the computer.
    if arguments
        .first()
        .is_some_and(|first| first == reservations::codex_gate::GATE_ARG)
    {
        return reservations::codex_gate::gate_main();
    }
    // A WSL distribution's Antigravity runs it as the stdio MCP server that relays a Gemini chat's
    // calls of Agent Studio's tools.
    if arguments
        .first()
        .is_some_and(|first| first == providers::gemini_mcp::RELAY_ARG)
    {
        return providers::gemini_mcp::relay_main();
    }
    // A server's settings leave the environment before any thread or process starts.
    server::init();
    // The VPS updater asks a release whether it runs as a server before deploying it.
    if has(server::CHECK) {
        println!("{}", server::CHECKED);
        return 0;
    }
    #[cfg(windows)]
    if let Some(code) = helper(&arguments) {
        return code;
    }
    let check_only = has("--check-startup");
    if let Err(message) = startup::verify(IDENTIFIER) {
        eprintln!("{message}");
        // No one sees a server's dialog, which would keep it from ending.
        if !check_only && !server::active() {
            startup::show_error(message);
        }
        return 1;
    }
    if check_only {
        println!("Agent Studio startup storage verified.");
        return 0;
    }
    session::started();
    if server::active() {
        return server::serve(identity::config());
    }
    #[cfg(target_os = "macos")]
    agent_studio_core::search_path::begin(IDENTIFIER);
    let (desktop, asked) = Desktop::new();
    let Some(instance) = instance::take(IDENTIFIER, &desktop) else {
        return 0;
    };
    let core = Core::new(identity::config(), desktop.clone());
    agent_studio_core::manage_states(&core);
    // A build that is tried out, on whose computer others work, only records that it would.
    if core.config().is_released() {
        core.manage(agent_studio_core::restart::Restarts);
    }
    if let Ok(data) = core.path().app_local_data_dir() {
        panics::install(data.join(diagnostics::FOLDER));
    }
    let hidden = has(BACKGROUND);
    let app = gpui_kit::application().with_assets(Assets);
    // A click on the app's icon in the Dock brings back a window that is hidden.
    let dock = desktop.clone();
    app.on_reopen(move |_| dock.ask(Ask::Show));
    app.run(move |cx| {
        if let Err(error) = begin(core, desktop, asked, hidden, cx) {
            failed(error);
        }
    });
    drop(instance);
    0
}

/// The helpers Windows starts this program as: to save a minidump of a frozen app, and to link two
/// shared Claude files with the user's permission. Each does only that and ends.
#[cfg(windows)]
fn helper(arguments: &[String]) -> Option<i32> {
    use crate::watchdog::dump;
    let (first, rest) = arguments.split_first()?;
    if first == dump::DUMP {
        let data = startup::data_root(IDENTIFIER);
        return Some(data.map_or(2, |data| dump::dump_main(&data, rest)));
    }
    if first == linking::ELEVATED {
        let data = startup::verify(IDENTIFIER).and_then(|()| startup::data_root(IDENTIFIER));
        return Some(data.map_or(2, |data| linking::elevated_main(&data, rest)));
    }
    None
}

/// Says why there is no window and ends: nothing of the app has begun yet.
fn failed(error: anyhow::Error) -> ! {
    eprintln!("The window could not open: {error:#}");
    startup::show_error("Agent Studio could not open its window.");
    std::process::exit(1);
}

/// Starts the window over the core, on GPUI's thread.
fn begin(
    core: Core,
    desktop: Desktop,
    asked: mpsc::UnboundedReceiver<Ask>,
    hidden: bool,
    cx: &mut App,
) -> anyhow::Result<()> {
    mark("the window's thread");
    cx.set_quit_mode(QuitMode::Explicit);
    cx.set_app_identity(IDENTIFIER, identity::PRODUCT_NAME);
    let kept = device_settings::kept(&core).unwrap_or_default();
    look::init(
        &kept,
        Some(Rc::new(|changes, cx: &mut App| {
            let device = cx.model().device.clone();
            device.update(cx, |device, cx| {
                for (name, value) in changes {
                    device.set(&name, value, cx);
                }
            });
        })),
        cx,
    );
    ui::init(cx);
    ui::spelling::init(cx);
    // The window listens from before anything the app does is told.
    let client = Client::connect(&core, cx);
    web::init(Some(client.clone()), cx);
    let model = Model::new(client.clone(), kept, cx);
    let workspace = model.workspace.clone();
    cx.set_global(model);
    // Other devices ask this window for pictures of its models from now on.
    viewers::answer_devices(cx);
    screens::begin(cx);
    // Active begins empty with each start of the app, once its chats are read.
    let ready = sidebar::begin(cx);
    composer::follow_queues(cx);
    window::draws_news_in_turns(cx);
    customize::begin(cx);
    active::begin(cx);
    let (changed, mut heard) = mpsc::unbounded();
    let updates = Updates::new(&core, move |status| {
        let _ = changed.unbounded_send(status);
    });
    let update_status = cx.new(|_| updates.status());
    let shown = update_status.downgrade();
    cx.spawn(async move |cx| {
        while let Some(status) = heard.next().await {
            let told = shown.update(cx, |shown, cx| {
                *shown = status;
                cx.notify();
            });
            if told.is_err() {
                break;
            }
        }
    })
    .detach();
    let tray = Tray::new(&core, &desktop);
    let watchdog = {
        let data = core
            .path()
            .app_local_data_dir()
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        Watchdog::start(&desktop, &data, window::say, cx)
    };
    // With no icon in the tray to bring it back, a window that stayed hidden would be lost.
    let shown = !hidden || !tray.keeps_running();
    Studio::start(
        Parts {
            core: core.clone(),
            desktop,
            tray,
            updates: updates.clone(),
            update_status,
            watchdog,
        },
        asked,
        cx,
    );
    if cfg!(target_os = "macos") {
        menu_bar::begin(cx);
    }
    mark("the window is asked for");
    let opened = window::open(shown, cx);
    cx.spawn(async move |_| {
        if let Err(error) = opened.await {
            failed(error);
        }
    })
    .detach();
    // What the app does for its life, the window or not: sync, sends, the other devices,
    // workflows, reservations and the sweeps of what deleted chats left.
    let _runtime = runtime::handle().enter();
    // The replies its last stop interrupted end before anything runs or reads them, and this computer
    // is among the user's: what 1.x's page did as it opened (the core's server/serve.rs).
    let (starting, begun) = (core.clone(), oneshot::channel());
    runtime::spawn(async move {
        let settled = server::settle_for_window(&starting).await;
        agent_studio_core::start(&starting);
        let _ = begun.0.send(settled);
    });
    let started = core.clone();
    cx.spawn(async move |cx| {
        if let Ok(Err(error)) = begun.1.await {
            eprintln!("{error}");
        }
        mark("what the last stop left is settled");
        workspace.update(cx, |workspace, cx| workspace.open(cx));
        // What waited for a window goes on over the chats as this start left them: queued messages,
        // limits that reset, workflows.
        if ready.await.is_ok() {
            mark("the chats");
            cx.update(frame::open_again);
            if let Err(error) = server::go_on_for_window(&started) {
                eprintln!("{error}");
            }
        }
    })
    .detach();
    // When a Claude profile's two shared files need Windows' permission, ask once for every
    // account that needs it.
    linking::on_permission_needed(Box::new(move || {
        let core = core.clone();
        Box::pin(async move {
            let _ = agent_studio_core::api::share_files(&core, false).await;
        })
    }));
    updates.start();
    Ok(())
}
