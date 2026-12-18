//! The desktop retains its ordinary environment for a possible relaunch. The
//! child alone tracks local activity, owns CLIs and can freeze admission after a
//! save. These private calls have no public JSON command or renderer binding.
use super::{Arguments, Client, Frame, Incoming, Outgoing, Reply, Shared, CLOSED};
use crate::{profile, wire::Request, AppHandle, Manager};
use serde_json::{json, Value};
use std::{
    env,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
        Arc, Mutex, Weak,
    },
    time::Duration,
};
use studio_updates::{Action, Mode, Owner, Status, Updates, EVENT};
use tokio::sync::{RwLock, RwLockReadGuard};

pub(crate) const PREPARE: &str = "_prepare_verified_app_update";
const ACTIVE: &str = "_app_update_active";
const RESUME: &str = "_resume_after_app_update";
const BUSY: &str = "Wait for running replies and screen jobs to finish, then restart to update.";
const INSTALLING: &str = "Installing the update…";

pub(crate) fn private(command: &str) -> bool {
    matches!(command, PREPARE | ACTIVE | RESUME)
}

pub(super) fn handles(command: &str) -> bool {
    matches!(
        command,
        "app_update_status" | "check_app_update" | "set_app_update_channel" | "install_app_update"
    )
}

struct Application {
    requests: Weak<Mutex<Option<Sender<Request<Arguments>>>>>,
    incoming: Weak<Mutex<Incoming>>,
}

impl Application {
    fn ask(&self, command: &str) -> Result<Value, String> {
        let requests = self.requests.upgrade().ok_or(CLOSED)?;
        let incoming = self.incoming.upgrade().ok_or(CLOSED)?;
        let channel = Client::enqueue(&requests, &incoming, command, Arguments::Value(json!({})));
        // Dropping the UI's last Client must still cause a graceful disconnect.
        drop(requests);
        match channel.recv() {
            Ok(Reply::Done(result)) => result,
            _ => Err(CLOSED.into()),
        }
    }
}

impl Owner for Application {
    fn active(&self) -> Result<bool, String> {
        self.ask(ACTIVE)?.as_bool().ok_or_else(|| CLOSED.into())
    }
    fn prepare(&self) -> Result<(), String> {
        self.ask(PREPARE).map(|_| ())
    }
    fn resume(&self) {
        let _ = self.ask(RESUME);
    }
    fn changed(&self, status: Status) {
        if let Some(incoming) = self.incoming.upgrade() {
            incoming.lock().unwrap().deliver(Frame::Broadcast {
                name: EVENT.to_owned(),
                value: json!(status),
            });
        }
    }
}

pub(super) fn start(
    root: &Path,
    mode: profile::Mode,
    requests: &Outgoing,
    incoming: &Shared,
) -> Arc<Updates> {
    let owner = Arc::new(Application {
        requests: Arc::downgrade(requests),
        incoming: Arc::downgrade(incoming),
    });
    let mode = if mode != profile::Mode::Private
        || cfg!(test)
        || [
            "STUDIO_GPUI_PROFILE",
            "STUDIO_GPUI_TEST_CLI_DIR",
            "STUDIO_GPUI_VERIFY_INSTALLED",
        ]
        .iter()
        .any(|key| env::var_os(key).is_some())
    {
        Mode::Verification
    } else if env::var("AGENT_STUDIO_SERVER").is_ok_and(|enabled| enabled.trim() == "1") {
        Mode::Server
    } else {
        Mode::Native
    };
    Arc::new(Updates::start(root, mode, owner))
}

fn action(command: &str, args: Arguments) -> Result<Action, String> {
    let args = match args {
        Arguments::Value(value) => value,
        Arguments::Serialized(bytes) => {
            serde_json::from_slice(&bytes).map_err(|_| "Invalid native arguments")?
        }
    };
    if !args.is_object() {
        return Err("Invalid native arguments".into());
    }
    Ok(match command {
        "app_update_status" => Action::Status,
        "check_app_update" => Action::Check,
        "set_app_update_channel" => Action::SetChannel(
            serde_json::from_value(args["channel"].clone())
                .map_err(|_| "Unknown update channel.")?,
        ),
        "install_app_update" => Action::Install {
            relaunch: match args.get("relaunch") {
                None => true,
                Some(Value::Bool(value)) => *value,
                _ => return Err("Invalid relaunch setting.".into()),
            },
        },
        _ => return Err("Unrecognized native command".into()),
    })
}

pub(super) fn request(
    updater: &Updates,
    incoming: &Shared,
    id: u64,
    command: &str,
    args: Arguments,
) {
    let output = incoming.clone();
    let answer = move |result: studio_updates::Reply| {
        let result = result.map(|status| json!(status));
        output.lock().unwrap().deliver(Frame::Done { id, result });
    };
    match action(command, args) {
        Ok(action) => updater.request(action, answer),
        Err(error) => answer(Err(error)),
    }
}

// One child owns one profile for its entire lifetime. Reply preparation and
// screen actions hold a shared lease until their future leaves the handler.
// An installer never waits behind them, and never interrupts a running job.
static ADMISSION: RwLock<()> = RwLock::const_new(());
static APPLYING: AtomicBool = AtomicBool::new(false);

pub(crate) fn admit(command: &str) -> Result<Option<RwLockReadGuard<'static, ()>>, String> {
    if !matches!(command, "run_agent" | "undo_files" | "manage_screen") {
        return Ok(None);
    }
    let guard = ADMISSION.try_read().map_err(|_| INSTALLING)?;
    if APPLYING.load(Ordering::Acquire) {
        return Err(INSTALLING.into());
    }
    Ok(Some(guard))
}

async fn retire_background(app: &AppHandle) {
    // Like release_for_shutdown, but never shut down the screen job registry
    // or permanently cancel a screen's future MCP calls on a failed install.
    crate::thaw_held(app);
    for token in crate::background_tokens(app) {
        token.cancel();
    }
    app.state::<crate::mcp::Management>().sweep(app, true).await;
    app.state::<Arc<crate::screens::Screens>>()
        .calls
        .retire_for_update()
        .await;
    app.state::<crate::pool::Pool>().shutdown().await;
    while !crate::background_tokens(app).is_empty() || crate::providers::ending() {
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

fn active(app: &AppHandle) -> bool {
    app.state::<crate::runner::Runs>()
        .0
        .lock()
        .map(|runs| !runs.is_empty())
        .unwrap_or(true)
        || app.state::<Arc<crate::screens::Screens>>().jobs.running() > 0
}

pub(crate) async fn child(app: &AppHandle, command: &str) -> Result<Value, String> {
    match command {
        ACTIVE => Ok(Value::Bool(active(app))),
        PREPARE => {
            {
                let _gate = ADMISSION.try_write().map_err(|_| BUSY)?;
                if APPLYING.load(Ordering::Acquire) {
                    return Err(INSTALLING.into());
                }
                if active(app) {
                    return Err(BUSY.into());
                }
                APPLYING.store(true, Ordering::Release);
            }
            // Queued behind submitted saves on the storage FIFO.
            retire_background(app).await;
            if active(app) {
                return Err(BUSY.into());
            }
            Ok(Value::Null)
        }
        RESUME => {
            // Never wait for a lease held by a reply that won the race with
            // PREPARE. A failed update request must leave that reply alone.
            APPLYING.store(false, Ordering::Release);
            Ok(Value::Null)
        }
        _ => Err("Unrecognized native command".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_updates_use_strict_inputs_and_private_host_messages() {
        assert!(matches!(
            action("install_app_update", Arguments::Value(json!({}))),
            Ok(Action::Install { relaunch: true })
        ));
        assert!(matches!(
            action(
                "install_app_update",
                Arguments::Serialized(br#"{"relaunch":false}"#.to_vec())
            ),
            Ok(Action::Install { relaunch: false })
        ));
        assert!(action(
            "install_app_update",
            Arguments::Value(json!({"relaunch":0}))
        )
        .is_err());
        assert!(action("check_app_update", Arguments::Serialized(b"[".to_vec())).is_err());
        assert!(action(
            "set_app_update_channel",
            Arguments::Value(json!({"channel":"nightly"}))
        )
        .is_err());
        for command in [PREPARE, ACTIVE, RESUME] {
            assert!(private(command));
            assert!(!handles(command));
        }
    }

    #[test]
    fn admission_closes_only_after_existing_reply_and_screen_calls_finish() {
        let existing =
            ["run_agent", "undo_files", "manage_screen"].map(|name| admit(name).unwrap());
        assert!(ADMISSION.try_write().is_err());
        drop(existing);
        let lease = ADMISSION.try_write().unwrap();
        APPLYING.store(true, Ordering::Release);
        drop(lease);
        for command in ["run_agent", "undo_files", "manage_screen"] {
            assert!(admit(command).is_err());
        }
        assert!(admit("save_workspace_patch").unwrap().is_none());
        APPLYING.store(false, Ordering::Release);
        assert!(admit("run_agent").unwrap().is_some());
    }
}
