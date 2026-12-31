//! This computer: its background work and reservations, what its CPU, memory and GPU do, its desktop
//! alerts, Shut down when chats finish, the workflows it runs and their files, and what this device
//! keeps of its interface.
use super::{arguments, entries, json, Answer, Call, Entry};
use crate::{
    background_work, computer, device_settings, notifications, panics, powershell, reservations,
    resources, restart, shutdown, workflow_files, workflows, App,
};
use serde::Deserialize;
use std::{collections::BTreeMap, sync::Arc};

pub(super) const CALLS: &[Entry] = entries![
    Reads background_work,
    Acts stop_background_work,
    Reads pc_state,
    Reads pc_history,
    Acts pc_run_now,
    Reads resource_usage,
    Reads pc_settings,
    Reads set_pc_settings,
    Reads desktop_notification_settings,
    Reads set_desktop_notifications,
    Reads desktop_notification,
    Reads shutdown_watch,
    Acts set_shutdown_watch,
    Acts shut_down_computer,
    Reads computer_state,
    Acts stop_waiting_command,
    Acts restart_computer,
    Reads workflow_store,
    Reads workflows_state,
    Reads workflow_file_read,
    Acts workflow_file_write,
    Acts workflow_file_remove,
    Reads workflow_file_names,
    Acts change_device_settings,
];

async fn background_work(app: App, _call: Call) -> Result<Answer, String> {
    json(Ok(app.state::<background_work::Registry>().snapshots()))
}

/// Ends one background command, Monitor or sub-agent of a chat, while its reply goes on.
async fn stop_background_work(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, conversation_id: String, id: String);
    json(background_work::stop(&app, &conversation_id, &id).await)
}

fn broker(app: &App) -> Option<Arc<reservations::Broker>> {
    app.try_state::<Arc<reservations::Broker>>()
        .map(|broker| broker.inner().clone())
}

/// The reservations of this computer for performance measurements (reservations.rs).
async fn pc_state(app: App, _call: Call) -> Result<Answer, String> {
    json(Ok(broker(&app)
        .map(|broker| broker.snapshot())
        .unwrap_or_default()))
}

/// Whether PowerShell starts on this computer, with the chats that wait for it, and the restart on its
/// way (computer.rs), as `studio-computer` tells it from then on.
async fn computer_state(app: App, _call: Call) -> Result<Answer, String> {
    json(Ok(computer::state(&app)))
}

/// Stops the command of a chat that waits for PowerShell, whose agent hears why.
async fn stop_waiting_command(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, conversation_id: String);
    json(powershell::stop(&app, &conversation_id).await)
}

/// A step of restarting the computer (restart.rs): every chat saves where it stands (`begin`), some are
/// waited for no longer (`skip`), it is called off (`cancel`), or the computer restarts now (`now`),
/// whatever its chats do where its user said so (`forced`). The last answers whether it does, only where
/// it does not, and the one before it whether it was still to be called off.
/// All but the first name the restart they mean, and `skip` each chat with the reply and the step its user saw.
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Restarting {
    Begin,
    Skip {
        number: u64,
        chats: BTreeMap<String, restart::Saw>,
    },
    Cancel {
        number: u64,
    },
    Now {
        number: u64,
        forced: bool,
    },
}

async fn restart_computer(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, request: Restarting);
    json(match request {
        Restarting::Begin => restart::begin(&app).await.map(|_| true),
        Restarting::Skip { number, chats } => {
            restart::skip(&app, number, &chats);
            Ok(true)
        }
        Restarting::Cancel { number } => Ok(restart::cancel(&app, number)),
        Restarting::Now { number, forced } => restart::now(&app, number, forced).await,
    })
}

/// The reservations this computer kept, oldest first, as its history records them.
async fn pc_history(app: App, _call: Call) -> Result<Answer, String> {
    let Some(broker) = broker(&app) else {
        return json(Ok(Vec::<serde_json::Value>::new()));
    };
    json(
        panics::spawn_blocking(move || broker.history())
            .await
            .map_err(|error| error.to_string()),
    )
}

/// Has the build or run waiting in line at `id` start now, beside whatever runs.
async fn pc_run_now(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, id: String);
    let broker = broker(&app).ok_or("Reservations are not available here")?;
    json(
        panics::spawn_blocking(move || broker.run_now(&id))
            .await
            .map_err(|error| error.to_string())?,
    )
}

/// What this computer's CPU, memory and GPU do now and how much of it is Agent Studio's, for the
/// tracker in the sidebar (resources.rs), with the totals of the last minutes (`history`) and who
/// uses what (`details`) when asked; none where the computer cannot be read.
async fn resource_usage(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, history: bool, details: bool);
    let tracker = app.state::<Arc<resources::Tracker>>().inner().clone();
    let broker = broker(&app);
    // A window hidden in the tray tells its page it shows: nothing is read for nobody.
    let seen = app.interface().shown();
    json(
        panics::spawn_blocking(move || {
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
        .map_err(|error| error.to_string()),
    )
}

/// This computer's settings of reservations (Settings → Reservations).
async fn pc_settings(app: App, _call: Call) -> Result<Answer, String> {
    json(Ok(Chosen::of(broker(&app).map(|broker| broker.settings()))))
}

/// The settings, with what suits this computer where they leave it open.
#[derive(serde::Serialize)]
struct Chosen {
    #[serde(flatten)]
    settings: reservations::Settings,
    suits: reservations::Suits,
}
impl Chosen {
    fn of(settings: Option<reservations::Settings>) -> Self {
        Self {
            settings: settings.unwrap_or_default(),
            suits: reservations::Settings::suits(),
        }
    }
}

async fn set_pc_settings(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, settings: reservations::Settings);
    let broker = broker(&app).ok_or("Reservations are not available here")?;
    json(
        panics::spawn_blocking(move || broker.set_settings(settings))
            .await
            .map_err(|error| error.to_string())?
            .map(|settings| Chosen::of(Some(settings))),
    )
}

async fn desktop_notification_settings(app: App, _call: Call) -> Result<Answer, String> {
    json(notifications::settings(app).await)
}

async fn set_desktop_notifications(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, enabled: bool, sound: bool);
    json(notifications::set(app, enabled, sound).await)
}

async fn desktop_notification(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, notice: notifications::Notice);
    json(notifications::notify(app, notice).await)
}

async fn shutdown_watch(app: App, _call: Call) -> Result<Answer, String> {
    json(shutdown::shutdown_watch(app).await)
}

async fn set_shutdown_watch(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, armed: bool);
    json(shutdown::set_shutdown_watch(app, armed).await)
}

async fn shut_down_computer(app: App, _call: Call) -> Result<Answer, String> {
    json(shutdown::shut_down_computer(app).await)
}

/// A request of the workflow store the app chose, which only the app writes to.
async fn workflow_store(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, request: workflows::calls::Request);
    json(
        panics::spawn_blocking(move || workflows::calls::store_request(&app, request))
            .await
            .map_err(|_| "The workflow store could not be read.".to_owned())?,
    )
}

/// What an interface shows of the app's workflows, which `studio-workflows` tells as it changes.
async fn workflows_state(app: App, _call: Call) -> Result<Answer, String> {
    json(Ok(workflows::state(&app)))
}

async fn workflow_file_read(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, name: String);
    json(workflow_files::workflow_file_read(app, name).await)
}

async fn workflow_file_write(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, name: String, text: String);
    json(workflow_files::workflow_file_write(app, name, text).await)
}

async fn workflow_file_remove(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, name: String);
    json(workflow_files::workflow_file_remove(app, name).await)
}

async fn workflow_file_names(app: App, _call: Call) -> Result<Answer, String> {
    json(workflow_files::workflow_file_names(app).await)
}

/// Keeps a change an interface made of what this device keeps of it: each name with its new text,
/// or none to forget it. `copied` changes are what an earlier release kept in WebView2's storage,
/// which the app takes only while it keeps nothing (device_settings.rs).
async fn change_device_settings(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        changes: device_settings::Changes,
        copied: Option<bool>,
    );
    json(device_settings::change(app, changes, copied.unwrap_or(false)).await)
}
