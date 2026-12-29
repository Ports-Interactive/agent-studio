//! A server's life with no window (docs/decisions/one-core.md): the app's core alone, with no
//! interface to tell what changed, so it needs neither a webview nor a display. What the window did
//! as it started and while it ran is the app's: it ends the replies its last stop interrupted before
//! anything runs (restarted.rs), registers this computer and finds its CLIs and accounts (fleet.rs),
//! lets go of what deleted chats left, ends replies nothing runs (abandoned.rs), and connects to its
//! relay at once, since no window will. It ends as a window's close does when its service stops it,
//! and for its service to start it again when its runtime stops (liveness.rs).
use super::{abandoned, fleet, liveness, restarted, NoWindow};
use crate::{
    app::{Config, Headless},
    App,
};
use std::{fs::File, io::Write, path::Path};

/// Writes a line for whoever reads the service's log; one that cannot be written is let go.
fn log(line: &str) {
    let _ = writeln!(std::io::stderr(), "{line}");
}

/// Runs this app as a server with no window until its service stops it, in the data folder of the
/// app `config` names: the exit code of the process.
pub fn serve(config: Config) -> i32 {
    let app = App::new(config, Headless);
    crate::manage_states(&app);
    app.manage(NoWindow);
    let Ok(data) = app.path().app_local_data_dir() else {
        log("Cannot locate Agent Studio's data folder.");
        return 1;
    };
    // First, so that from here a panic in a reply ends that reply with its error, and one anywhere
    // else the app, each after its report (panics.rs).
    crate::panics::install(data.join(crate::diagnostics::FOLDER));
    let _held = match hold(&data) {
        Ok(held) => held,
        Err(error) => {
            log(&error);
            return 1;
        }
    };
    crate::runtime::handle().block_on(run(app))
}

const ANOTHER: &str = "Another Agent Studio server runs on this data folder.";

/// Keeps other servers off this data folder while it runs: two apps saving the same chats would
/// write over each other's saves. A folder that cannot be locked runs as before.
fn hold(data: &Path) -> Result<Option<File>, String> {
    std::fs::create_dir_all(data).map_err(|_| "Cannot create Agent Studio's data folder.")?;
    let Ok(file) = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(data.join("server.lock"))
    else {
        return Ok(None);
    };
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(std::fs::TryLockError::WouldBlock) => Err(ANOTHER.into()),
        Err(std::fs::TryLockError::Error(_)) => Ok(None),
    }
}

async fn run(app: App) -> i32 {
    log(&format!(
        "Agent Studio {} serves this computer with no window.",
        env!("CARGO_PKG_VERSION")
    ));
    let installation = match crate::profiles::installation(&app) {
        Ok(installation) => installation,
        Err(error) => {
            log(&error);
            return 1;
        }
    };
    settle(&app, &installation).await;
    crate::start(&app);
    go_on(&app);
    fleet::keep_looking(&app, installation.clone());
    abandoned::keep_ending(&app, installation.id);
    liveness::watch();
    announce(&app);
    stop_asked().await;
    // As a window's close: nothing the app sends by itself begins meanwhile, every reply and process
    // it owns is stopped and let go, and the devices whose replies they were hear so.
    if crate::has_owned_work(&app) {
        let paused = crate::sends::pause(&app);
        let stopping = crate::cut_off::stopping(&app, crate::cut_off::By::Quit);
        tokio::select! {
            _ = crate::release_owned_work(&app) => {}
            // Asked twice, it ends at once.
            _ = stop_asked() => {}
        }
        std::mem::forget((paused, stopping));
    }
    crate::thaw_held(&app);
    0
}

/// Changes what the last stop left in the chats before anything runs, as a window's start did:
/// this computer in the registry, the replies it ran ended, then what deleted chats left let go of.
pub(super) async fn settle(app: &App, installation: &crate::profiles::Installation) {
    match fleet::register(app, installation).await {
        Ok((before, after)) => {
            match restarted::settle(app, before, after, installation.id.clone()).await {
                Ok(saved) => {
                    if saved.complete {
                        let_go(app, saved);
                    }
                }
                Err(error) => log(&format!("The saved chats could not be read: {error}")),
            }
        }
        Err(error) => log(&format!("The saved workspace could not be read: {error}")),
    }
}

/// The start is saved: what waited for a window to start goes on by itself, as it does after one
/// (sends.rs, workflows/supervisor.rs).
pub(super) fn go_on(app: &App) {
    crate::sends::window_started(app);
    crate::workflows::window_started(app);
}

/// What a window that draws the chats and changes none of them as it starts leaves to the app
/// (docs/decisions/native-window.md): done before the app starts and any window reads them, the
/// replies its last stop interrupted end, and this computer is in the registry, as for a server.
pub async fn settle_for_window(app: &App) -> Result<(), String> {
    settle(app, &crate::profiles::installation(app)?).await;
    Ok(())
}

/// That window's chats are saved as it left them: what waited for a window to start goes on, and
/// replies nothing runs any more end as they are found.
pub fn go_on_for_window(app: &App) -> Result<(), String> {
    go_on(app);
    abandoned::keep_ending(app, crate::profiles::installation(app)?.id);
    Ok(())
}

/// Lets go of what the chats deleted while this computer was away held here (leases.rs), and of
/// the worktrees no chat works in any more (worktrees/chats.rs), as a window did once it read them.
fn let_go(app: &App, saved: restarted::Saved) {
    let app = app.clone();
    // A panic ends this alone, with its report (panics.rs).
    crate::runtime::spawn(crate::panics::caught(async move {
        let data = app
            .path()
            .app_local_data_dir()
            .map_err(|_| "Cannot locate app data")?;
        let ids = saved.ids;
        let _ = crate::panics::spawn_blocking(move || crate::leases::prune(&data, &ids)).await;
        crate::worktrees::chats::prune(app, saved.folders).await;
        Ok::<(), String>(())
    }));
}

/// Says in the service's log once the relay holds this computer's workspace, from when the server
/// syncs and answers the other devices, which nothing else tells whoever reads it there.
fn announce(app: &App) {
    let app = app.clone();
    crate::runtime::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            let Some((origin, link, _)) = app.state::<crate::relay::Relay>().link() else {
                continue;
            };
            let synced = app
                .try_state::<crate::relay_sync::Sync>()
                .is_some_and(|sync| sync.verified(link));
            if synced {
                log(&format!("Connected to its relay at {origin}."));
                return;
            }
        }
    });
}

/// Whether the service, or someone at a terminal, asked the server to stop.
async fn stop_asked() {
    tokio::select! {
        _ = interrupted() => {}
        _ = terminated() => {}
    }
}

async fn interrupted() {
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}

#[cfg(unix)]
async fn terminated() {
    use tokio::signal::unix::{signal, SignalKind};
    match signal(SignalKind::terminate()) {
        Ok(mut terminate) => {
            terminate.recv().await;
        }
        Err(_) => std::future::pending::<()>().await,
    }
}

#[cfg(not(unix))]
async fn terminated() {
    std::future::pending::<()>().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_server_holds_a_data_folder_at_a_time() {
        let folder = tempfile::tempdir().unwrap();
        let first = hold(folder.path()).unwrap();
        assert!(first.is_some());
        assert_eq!(hold(folder.path()).unwrap_err(), ANOTHER);
        drop(first);
        assert!(hold(folder.path()).unwrap().is_some());
    }
}
