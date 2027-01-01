//! What this computer does for the other devices of its workspace (docs/decisions/one-core.md).
//!
//! The app tells the relay that this computer is here, with its accounts as they were last found,
//! the replies it runs and the chats its Monitors keep at work (presence.rs), and does what the
//! other devices ask of it through the relay: run a chat's reply, list folders, sign in to an
//! account (jobs.rs). The window did both from its own timers, so a phone reached this computer
//! only while a window was open.
//!
//! The app does it by itself, window or not. Its heartbeats go out beside the sync, which can take
//! longer than the relay waits for a computer it no longer hears before it refuses that computer's
//! work. An interface asks for one after each sync it asked for (`hear`), since what another
//! computer says of a chat is read after the chats of the same poll. Where no window does, the app
//! also makes the connection itself (link.rs) and checks the accounts (checks.rs), since a device
//! sends to an account only once its computer says it is signed in.
mod checks;
pub mod drawings;
mod events;
mod jobs;
mod link;
mod presence;
pub mod routed;

pub(crate) use presence::ask;

#[cfg(test)]
mod differential_tests;
#[cfg(test)]
mod restart_tests;
#[cfg(test)]
mod tests;

use crate::{
    relay::Relay,
    relay_sync::Sync,
    reply_feed::{Feed, LiveRun},
    runner::Runs,
    App,
};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeSet, HashMap},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

/// How often the relay hears from this computer. It counts one it has not heard from for 15 seconds
/// as offline.
const BEAT_EVERY: Duration = Duration::from_millis(2500);
/// How long the app leaves the next heartbeat to the interface that asked for the last one, which
/// asks as often by itself while it is shown.
const ASKED_AGAIN: Duration = Duration::from_millis(4500);
/// What the window hears when another device changed the plugins, skills or MCP servers of a
/// profile here, whose sources it shows from its own copy.
pub const SOURCES: &str = "studio-sources";

/// What the app does for the other devices, for its life.
#[derive(Default)]
pub struct Devices {
    /// One heartbeat at a time, and one taking of requests, which may wait longer for its answer.
    beating: tokio::sync::Mutex<()>,
    taking: tokio::sync::Mutex<()>,
    woken: tokio::sync::Notify,
    state: Mutex<State>,
    checks: checks::Checks,
    pub drawings: drawings::Drawings,
    sign_ins: SignInViews,
}

#[derive(Default)]
struct State {
    /// When the last heartbeat ended, and whether an interface asked for it.
    beat: Option<(Instant, bool)>,
    /// The requests under way here, by id.
    work: HashMap<String, Work>,
    /// The chats the last heartbeat named as kept at work by this computer's Monitors.
    monitoring: BTreeSet<String>,
    /// The chats whose reply ended that go on once chats their agents started have, as the
    /// interface that follows those last said, or as the app found itself.
    awaiting: BTreeSet<String>,
    /// How the relay knew the other devices at the last heartbeat, and when.
    peers: Option<(Instant, Vec<Value>)>,
    /// The requests of this computer it follows on others, and whether each was asked to stop
    /// (routed.rs).
    following: HashMap<String, bool>,
}

/// A request of another device under way here.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Work {
    pub id: String,
    pub method: String,
    /// The chat whose reply it runs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    /// Whether it keeps this computer from leaving the relay: all but reads, whose late answers
    /// nobody misses.
    pub holds: bool,
    /// It is done, and only the relay has yet to hear so, which may be away for long.
    #[serde(skip)]
    over: bool,
}

/// What an interface hears of the other devices: how the relay knows each, and the requests under
/// way here.
#[derive(Serialize)]
pub struct Heard {
    pub peers: Vec<Value>,
    pub work: Vec<Work>,
}

/// How the sign-ins of this computer change, for the requests that follow one.
struct SignInViews(tokio::sync::broadcast::Sender<crate::sign_in::View>);

impl Default for SignInViews {
    fn default() -> Self {
        Self(tokio::sync::broadcast::channel(64).0)
    }
}

impl Devices {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The requests under way here.
    pub fn work(&self) -> Vec<Work> {
        let state = self.lock();
        let under_way = state.work.values().filter(|work| !work.over);
        let mut work: Vec<Work> = under_way.cloned().collect();
        work.sort_by(|a, b| a.id.cmp(&b.id));
        work
    }

    /// How a test has the relay know the other devices, for as long as a full computer takes with it.
    #[cfg(test)]
    pub fn knows(&self, peers: Vec<Value>) {
        let until = Instant::now() + Duration::from_secs(600);
        self.lock().peers = Some((until, peers));
    }

    /// Whether this computer runs this request, or is about to.
    pub fn holds(&self, id: &str) -> bool {
        self.lock().work.get(id).is_some_and(|work| !work.over)
    }
}

/// Whether the sync verified the workspace of the relay this app is paired with: nothing else is
/// told to it, or taken from it, before.
fn verified(app: &App) -> Option<u64> {
    let (_, link, _) = app.try_state::<Relay>()?.link()?;
    app.try_state::<Sync>()?.verified(link).then_some(link)
}

/// Tells the relay now that this computer is here, takes what the other devices ask of it, and
/// answers how the relay knows them. `awaiting` names the chats that have not finished though their
/// reply ended, since chats their agents started still work for them (src/lib/chat-calls.ts).
pub async fn hear(app: &App, awaiting: Vec<String>) -> Result<Heard, String> {
    // An app that follows the chats agents start knows them itself.
    if app
        .try_state::<crate::started_chats::StartedChats>()
        .is_none()
    {
        app.state::<Devices>().lock().awaiting = awaiting
            .into_iter()
            .filter(|chat| crate::reply_record::is_uuid(chat))
            .collect();
    }
    let peers = presence::beat(app, true).await?;
    Ok(Heard {
        peers,
        work: app.state::<Devices>().work(),
    })
}

/// The chats whose reply ended that go on once chats their agents started have, as the app found
/// them: the heartbeat names them at once when they change.
pub fn awaiting(app: &App, chats: Vec<String>) {
    let Some(devices) = app.try_state::<Devices>() else {
        return;
    };
    let chats: BTreeSet<String> = chats
        .into_iter()
        .filter(|chat| crate::reply_record::is_uuid(chat))
        .collect();
    let changed = {
        let mut state = devices.lock();
        let changed = state.awaiting != chats;
        state.awaiting = chats;
        changed
    };
    if changed {
        devices.woken.notify_one();
    }
}

/// The replies other devices asked for that have yet to begin here, such as one that waits for the
/// sync to bring its chat: a window that reloads meanwhile finds the reply running in that chat,
/// and must not take it for an interrupted one.
pub fn upcoming(app: &App) -> Vec<LiveRun> {
    let feeds = &app.state::<Runs>().inner().2;
    let work = app.state::<Devices>().work();
    work.into_iter()
        .filter(|work| work.method == "run" && feeds.get(&work.id).is_none())
        .map(|work| LiveRun {
            run_id: work.id,
            conversation_id: work.conversation_id,
            job: true,
            ended: false,
            peer: None,
            report: None,
            seq: 0,
        })
        .collect()
}

/// What the reply `run` reports, for a window to follow: of one another device asked for that has
/// yet to begin, once it does.
pub async fn feed(app: &App, run: &str) -> Option<Arc<Feed>> {
    loop {
        let feed = app.state::<Runs>().2.get(run);
        if feed.is_some() || !app.state::<Devices>().holds(run) {
            return feed;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Connects to the relay, says that this computer is here and does what the other devices ask, for
/// the app's life.
pub fn keep_answering(app: &App) {
    link::keep_linked(app);
    let app = app.clone();
    crate::runtime::spawn(async move {
        loop {
            let devices = app.state::<Devices>();
            let woken = tokio::select! {
                _ = tokio::time::sleep(until_due(&devices)) => false,
                _ = devices.woken.notified() => true,
            };
            if verified(&app).is_none() {
                // Not linked, or to a relay whose workspace is not known to be this one's yet.
                if until_due(&devices).is_zero() {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
                continue;
            }
            if !woken && !until_due(&devices).is_zero() {
                continue;
            }
            // A heartbeat that fails is followed by the next, and a panic ends that one alone
            // (panics.rs).
            let _ = crate::panics::caught(presence::beat(&app, false)).await;
        }
    });
}

/// How long until the relay is to hear from this computer again.
fn until_due(devices: &Devices) -> Duration {
    match devices.lock().beat {
        Some((at, true)) => ASKED_AGAIN.saturating_sub(at.elapsed()),
        Some((at, false)) => BEAT_EVERY.saturating_sub(at.elapsed()),
        None => Duration::ZERO,
    }
}

/// What a chat's CLI still runs changed. The relay hears at once which chats this computer's
/// Monitors keep at work, before the reply that armed one ends, which would otherwise alert a
/// phone.
pub fn monitors(app: &App, snapshot: &crate::background_work::Snapshot) {
    let Some(devices) = app.try_state::<Devices>() else {
        return;
    };
    let told = devices
        .lock()
        .monitoring
        .contains(&snapshot.conversation_id);
    if told != presence::monitored(snapshot) {
        devices.woken.notify_one();
    }
}

/// A sign-in on this computer changed: the request that follows it hears so, and an account signed
/// in is checked at once, for the device that waits to send to it.
pub fn signed(app: &App, view: &crate::sign_in::View) {
    let Some(devices) = app.try_state::<Devices>() else {
        return;
    };
    let _ = devices.sign_ins.0.send(view.clone());
    if view.phase == crate::sign_in::Phase::Connected {
        if let Some(connection) = view.connection_id.clone() {
            let (app, provider) = (app.clone(), view.provider.clone());
            crate::runtime::spawn(async move {
                let check = crate::sends::accounts::check(&app, &provider, Some(&connection));
                let _ = crate::panics::caught(check).await;
                app.state::<Devices>().woken.notify_one();
            });
        }
    }
}

/// A CLI of this computer was updated. A check made while the update replaced it may have found
/// none there, so its accounts are checked again.
pub fn cli_updated(app: &App, provider: &str, environment: &str) {
    let Ok(computer) = crate::profiles::installation(app) else {
        return;
    };
    let Some(sends) = app.try_state::<crate::sends::Sends>() else {
        return;
    };
    for own in presence::own_accounts(app, &computer.id) {
        if own.provider == provider && own.environment == environment {
            sends.accounts.doubted(&own.connection);
        }
    }
}

/// Waits a moment, as the app quits, for the requests it ends to tell the devices that asked.
pub async fn settle(app: &App, longest: Duration) {
    let Some(devices) = app.try_state::<Devices>() else {
        return;
    };
    let until = Instant::now() + longest;
    while Instant::now() < until && devices.lock().work.values().any(|work| work.holds) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}
