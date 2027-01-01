//! What the app sends by itself, without a window: a chat's queued messages once the reply they wait
//! for ends or only waits for background work, `CONTINUE` once the usage limit that stopped a chat
//! resets, a compaction shortly before an idle chat's prompt cache expires, and the next run of a
//! comparison that runs one at a time.
//!
//! The app looks every few seconds, and at once when a reply ends, when the queues change and when
//! an account is found signed in. It keeps in memory which chats may come to want something, told
//! from how each ends as it was last saved, so a look reads only those whose time has come. What it
//! decides from a chat is checked again as the chat is saved with the message (`Own::still`), since
//! the user, another device or a turn its CLI began by itself may have come first.
use super::{
    accounts, began, compose, deliver, finish, idle,
    letter::{self, Letter, Standing},
    limits::{self, Reading, Step},
    now_iso, places, profile,
    queue::{self, Step as Next},
    run as run_reply, Account, Feed, Own, Sends, Unsent, WAITS_ON,
};
use crate::{
    chat_files::{Found, WORKSPACE},
    chats, cut_off, light_chats,
    providers::{take_over::Target, RunRequest},
    relay_sync::json::{get, list, number, text},
    runner::Runs,
    workspace_file::Edited,
    App,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex, MutexGuard, PoisonError,
    },
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

/// How often the app looks at what its chats wait for, beside what wakes it.
const LOOK_EVERY: Duration = Duration::from_secs(15);
/// How long the app waits, as it starts, for a window that opens the chats and says which of them
/// its workflows drive: a window that starts ends the replies the app's last stop interrupted and
/// puts the chats of its last session away. Without one, the app goes on by itself after it.
const WINDOW_WAIT: Duration = Duration::from_secs(60);
/// How long the app leaves what it looked at as it panicked, which it would likely do again.
const AFTER_PANIC: Duration = Duration::from_secs(5 * 60);
/// How long between two readings of the usage of an account a chat waits for.
const READ_EVERY: Duration = Duration::from_secs(60);
/// How long after its last request a chat may still compact: its cache's hour, and the turns its
/// CLI began by itself since.
const CACHE_KEPT: i64 = 3 * 60 * 60_000;

/// The chats a window's workflows work in.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowChats {
    /// Every chat a workflow started or talks in.
    #[serde(default)]
    pub chats: HashSet<String>,
    /// The dynamic workflow each orchestrator's chat drives, by chat.
    #[serde(default)]
    pub missions: HashMap<String, String>,
    /// The chats that assist with a static workflow.
    #[serde(default)]
    pub assistants: HashSet<String>,
}

/// What a chat's last request named of its workflow, since a window last told of them all.
#[derive(Clone, Default)]
pub(super) struct Role {
    pub mission: Option<Value>,
    pub assistant: bool,
}

#[derive(Default)]
struct State {
    /// The chats the app's workflows drive, once they said.
    workflows: Option<WorkflowChats>,
    /// Whether a window said that what its start changed is saved.
    window: bool,
    roles: HashMap<String, Role>,
    /// The chats a look is deciding about now, and those something came for meanwhile.
    at_work: HashSet<String>,
    missed: HashSet<String>,
    /// The chats a look panicked over, and when.
    panicked: HashMap<String, Instant>,
    /// The replies that ended since the last look, by chat.
    ended: HashMap<String, Vec<String>>,
    /// The chats whose end changed since it was last read.
    changed: HashSet<String>,
    /// Whether every saved chat was read once.
    read_all: bool,
    /// The chats a usage limit stopped that wait to go on, and when each next asks something.
    plans: HashMap<String, i64>,
    /// The idle chats that may compact, as each ends.
    idle: HashMap<String, Standing>,
    /// The running replies that only wait for background work, by chat: the run and the idle
    /// stretch it is in.
    waiting: HashMap<String, (String, u64)>,
    /// The stretch in which each such reply refused a message, by run.
    refused: HashMap<String, u64>,
    /// The queued messages on their way to such a reply, which nobody takes back meanwhile.
    going: HashSet<String>,
    /// When the usage of the account a chat waits for was last read for it.
    readings: HashMap<String, Instant>,
}

/// What the app watches to send by itself.
#[derive(Default)]
pub struct Watch {
    woken: tokio::sync::Notify,
    /// How many pauses hold the app from sending by itself (`pause`), and how many keep back what waits in
    /// the chats (`queues_wait`).
    paused: AtomicUsize,
    held: AtomicUsize,
    state: Mutex<State>,
}

impl Watch {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub fn wake(&self) {
        self.woken.notify_one();
    }
    /// The reply `run` ended. A look finds that once its place is free (`step`).
    pub fn ended(&self, chat: &str, run: &str) {
        let mut state = self.lock();
        if state
            .waiting
            .get(chat)
            .is_some_and(|(waiting, _)| waiting == run)
        {
            state.waiting.remove(chat);
        }
        state.refused.remove(run);
        state
            .ended
            .entry(chat.to_owned())
            .or_default()
            .push(run.to_owned());
    }
    /// Takes the replies of a chat that ended, but for those it still counts as `running`.
    pub(super) fn take_ended(&self, chat: &str, running: &[(String, bool)]) -> Vec<String> {
        let mut state = self.lock();
        let all = state.ended.remove(chat).unwrap_or_default();
        let runs = |ended: &String| running.iter().any(|(run, _)| run == ended);
        let (later, ended): (Vec<_>, Vec<_>) = all.into_iter().partition(runs);
        if !later.is_empty() {
            state.ended.insert(chat.to_owned(), later);
        }
        ended
    }
    pub fn waits(&self, chat: &str, run: &str, wait: Option<u64>) {
        {
            let mut state = self.lock();
            match wait {
                Some(wait) => {
                    state
                        .waiting
                        .insert(chat.to_owned(), (run.to_owned(), wait));
                }
                None => {
                    state.waiting.remove(chat);
                    return;
                }
            }
        }
        self.wake();
    }
    pub fn changed(&self, chats: &[String], now: bool) {
        self.lock().changed.extend(chats.iter().cloned());
        if now {
            self.wake();
        }
    }
    /// Whether a queued message is on its way to a reply that only waits for background work.
    pub fn going(&self, id: &str) -> bool {
        self.lock().going.contains(id)
    }
    pub fn workflows(&self, chats: WorkflowChats) {
        let first = {
            let mut state = self.lock();
            state.roles.clear();
            state.workflows.replace(chats).is_none()
        };
        if first {
            self.wake();
        }
    }
    /// A window said that what its start changed is saved.
    pub fn window_started(&self) {
        let first = !std::mem::replace(&mut self.lock().window, true);
        if first {
            self.wake();
        }
    }
    /// Whether the app goes on with chats by itself: a window started, and the workflows said which
    /// chats they drive.
    fn told(&self) -> bool {
        let state = self.lock();
        state.window && state.workflows.is_some()
    }
    /// A reply of a chat was asked for with this request, whose workflow the chat's next message
    /// belongs to as well.
    pub fn asked(&self, request: &RunRequest) {
        let Some(chat) = &request.conversation_id else {
            return;
        };
        let role = Role {
            mission: request
                .mission
                .as_ref()
                .and_then(|mission| serde_json::to_value(mission).ok()),
            assistant: request.workflow_assistant,
        };
        let mut state = self.lock();
        state.roles.insert(chat.clone(), role);
        // A chat that replies waits for nothing.
        state.plans.remove(chat);
        state.idle.remove(chat);
    }
    /// What a message of this chat says of its workflow: as its last request did, or as the window
    /// told it since.
    pub(super) fn role(&self, chat: &str) -> Role {
        let state = self.lock();
        if let Some(role) = state.roles.get(chat) {
            return role.clone();
        }
        let workflows = state.workflows.as_ref();
        Role {
            mission: workflows
                .and_then(|workflows| workflows.missions.get(chat))
                .map(|run| json!({"runId": run, "role": "orchestrator"})),
            assistant: workflows.is_some_and(|workflows| workflows.assistants.contains(chat)),
        }
    }
    /// Whether a workflow drives this chat, and so decides itself when it goes on.
    pub(super) fn driven(&self, chat: &str) -> bool {
        let state = self.lock();
        state
            .workflows
            .as_ref()
            .is_some_and(|workflows| workflows.chats.contains(chat))
            || state
                .roles
                .get(chat)
                .is_some_and(|role| role.mission.is_some() || role.assistant)
    }
    /// Takes a chat to decide about, or notes that something came for it while another look does.
    fn take(&self, app: &App, chat: &str) -> Option<Turn> {
        let mut state = self.lock();
        if state.at_work.insert(chat.to_owned()) {
            return Some(Turn {
                app: app.clone(),
                chat: chat.to_owned(),
            });
        }
        state.missed.insert(chat.to_owned());
        None
    }
}

/// A chat a look decides about, which no other look does meanwhile.
struct Turn {
    app: App,
    chat: String,
}

impl Drop for Turn {
    fn drop(&mut self) {
        let watch = &self.app.state::<Sends>().inner().watch;
        let missed = {
            let mut state = watch.lock();
            state.at_work.remove(&self.chat);
            state.missed.remove(&self.chat)
        };
        if missed {
            watch.wake();
        }
    }
}

/// Holds the app from sending by itself until it is dropped, as while it quits, installs an update
/// or turns the computer off: what is due meanwhile goes after it.
pub struct Pause(App);

impl Drop for Pause {
    fn drop(&mut self) {
        let sends = self.0.state::<Sends>();
        sends.watch.paused.fetch_sub(1, Ordering::SeqCst);
        sends.wake();
    }
}

/// Whether the app begins nothing by itself now (`pause`).
pub fn paused(app: &App) -> bool {
    app.try_state::<Sends>()
        .is_some_and(|sends| sends.watch.paused.load(Ordering::SeqCst) > 0)
}

pub fn pause(app: &App) -> Pause {
    app.state::<Sends>()
        .watch
        .paused
        .fetch_add(1, Ordering::SeqCst);
    Pause(app.clone())
}

/// Keeps back until it is dropped what waits in the saved chats to be sent, as while a restart of the
/// computer waits for them: their queues, and what goes on after a usage limit. All else goes on, unlike
/// under a `Pause`: the chats answer their users, on other devices too, and hear what they started came to,
/// which nothing would tell them after the restart.
pub struct Waits(App);

impl Drop for Waits {
    fn drop(&mut self) {
        let sends = self.0.state::<Sends>();
        sends.watch.held.fetch_sub(1, Ordering::SeqCst);
        sends.wake();
    }
}

pub fn queues_wait(app: &App) -> Waits {
    app.state::<Sends>()
        .watch
        .held
        .fetch_add(1, Ordering::SeqCst);
    Waits(app.clone())
}

/// Sends what this computer's chats wait for, for the app's life.
pub fn keep_sending(app: &App) {
    keep_looking(app, LOOK_EVERY, WINDOW_WAIT);
}

/// Looks `every` so often and when woken, from when a window said its start is saved and the app's
/// workflows which chats they drive, or once `window` passed without both.
pub(super) fn keep_looking(app: &App, every: Duration, window: Duration) {
    let app = app.clone();
    crate::runtime::spawn(async move {
        let started = Instant::now();
        loop {
            let sends = app.state::<Sends>();
            let timed = tokio::select! {
                _ = tokio::time::sleep(every) => true,
                _ = sends.watch.woken.notified() => false,
            };
            if !sends.watch.told() && started.elapsed() < window {
                continue;
            }
            // A panic ends this look alone, and leaves its report (panics.rs).
            let looked = async {
                look(&app, timed).await;
                Ok::<(), String>(())
            };
            if crate::panics::caught(looked).await.is_err() {
                tokio::time::sleep(AFTER_PANIC).await;
            }
        }
    });
}

/// Looks once at what this computer's chats wait for, and sends what is due: `timed` reads how the
/// chats that changed since end, too, which nobody waits a moment for.
pub(super) async fn look(app: &App, timed: bool) {
    let sends = app.state::<Sends>();
    let held = [&sends.watch.paused, &sends.watch.held];
    if held.iter().any(|own| own.load(Ordering::SeqCst) > 0) {
        return;
    }
    let Some((root, index)) = index(app).await else {
        return;
    };
    let index = Arc::new(index);
    if timed {
        read_ends(app, root);
    }
    let now = now();
    let mut due: HashSet<String> = {
        let state = sends.watch.lock();
        let late = state.plans.iter().filter(|(_, at)| **at <= now);
        let late = late.map(|(chat, _)| chat);
        state.ended.keys().chain(late).cloned().collect()
    };
    for (chat, messages) in queue::by_chat(&index) {
        if messages.iter().any(|message| !queue::is_held(message)) {
            due.insert(chat);
        }
    }
    due.extend(compacting(app, &index, now));
    for chat in due {
        let panicked = sends.watch.lock().panicked.get(&chat).copied();
        if panicked.is_some_and(|at| at.elapsed() < AFTER_PANIC) {
            continue;
        }
        // Whoever decides about it now looks again for what came meanwhile.
        let Some(turn) = sends.watch.take(app, &chat) else {
            continue;
        };
        let (app, index) = (app.clone(), index.clone());
        crate::runtime::spawn(async move {
            // A panic ends this step alone, and leaves its report (panics.rs).
            let step = async {
                step(&app, &turn.chat, &index).await;
                Ok::<(), String>(())
            };
            if crate::panics::caught(step).await.is_err() {
                let mut state = app.state::<Sends>().inner().watch.lock();
                state.panicked.insert(turn.chat.clone(), Instant::now());
            }
            drop(turn);
        });
    }
}

fn now() -> i64 {
    crate::diagnostics::now_ms() as i64
}

/// Everything the saved workspace holds beside its chats, and where it is kept.
async fn index(app: &App) -> Option<(PathBuf, Map<String, Value>)> {
    let root = app.path().app_local_data_dir().ok()?;
    crate::panics::spawn_blocking(move || match WORKSPACE.read(&root) {
        Ok(Found::Listed(listed)) => Some((root, listed.rest)),
        _ => None,
    })
    .await
    .ok()?
}

/// How a chat ends as it is saved, with its text.
async fn saved(app: &App, chat: &str) -> Option<(Standing, String)> {
    let (root, chat) = (app.path().app_local_data_dir().ok()?, chat.to_owned());
    crate::panics::spawn_blocking(move || {
        let text = WORKSPACE.find(&root, &chat).ok()??;
        Some((Standing::of(&text)?, text))
    })
    .await
    .ok()?
}

/// Reads how the chats that changed since the last timed look end, and every saved chat once as the
/// app starts, to know which may come to want something. The look goes on meanwhile: what they tell
/// is for a later one.
fn read_ends(app: &App, root: PathBuf) {
    let (changed, all) = {
        let mut state = app.state::<Sends>().inner().watch.lock();
        let all = !std::mem::replace(&mut state.read_all, true);
        (std::mem::take(&mut state.changed), all)
    };
    if changed.is_empty() && !all {
        return;
    }
    let app = app.clone();
    crate::panics::spawn_blocking(move || {
        let sends = app.state::<Sends>();
        let keep = |chat: &str, text: Option<&str>| {
            let standing = text.and_then(Standing::of);
            let mut state = sends.watch.lock();
            // One that replies now is told of as that reply ends.
            if app.state::<Runs>().of(chat).is_empty() {
                note(&mut state, chat, standing, now());
            }
        };
        for chat in &changed {
            let text = WORKSPACE.find(&root, chat).ok().flatten();
            keep(chat, text.as_deref());
        }
        if !all {
            return;
        }
        let Ok(Found::Listed(listed)) = WORKSPACE.read(&root) else {
            return;
        };
        for entry in &listed.chats {
            let Ok(light) = light_chats::read(&root, entry) else {
                continue;
            };
            // Most chats wait for nothing, which their text says without being taken apart.
            if light.text.contains("\"autoContinue\"") || light.text.contains("\"cache\"") {
                keep(&entry.id, Some(&light.text));
            }
        }
    });
}

/// Keeps what a chat may come to want, told from how it ends.
fn note(state: &mut State, chat: &str, standing: Option<Standing>, now: i64) {
    state.plans.remove(chat);
    state.idle.remove(chat);
    let Some(standing) = standing else {
        return;
    };
    if let Some(plan) = limits::plan(&standing.last) {
        state.plans.insert(chat.to_owned(), limits::due(plan, now));
        return;
    }
    let cached = get(&standing.last, "usage")
        .and_then(|usage| get(usage, "cache"))
        .map(|cache| crate::relay_sync::json::time(text(cache, "at")) as i64)
        .is_some_and(|at| now - at < CACHE_KEPT);
    // One that did its work for the chat that started it is seldom gone on with.
    if cached && !standing.archived && !standing.running && !standing.for_starter {
        state.idle.insert(chat.to_owned(), standing);
    }
}

/// The context size from which idle chats compact on this computer (Settings → Idle compaction).
fn idle_tokens(index: &Map<String, Value>) -> Option<f64> {
    number(
        index
            .get("preferences")
            .and_then(|preferences| preferences.get("idleCompactTokens")),
    )
    .filter(|tokens| *tokens > 0.0)
}

/// What the turns a chat's CLI began by itself since its last reply did.
fn own_turns(app: &App, chat: &str) -> Option<crate::background_work::OwnTurns> {
    app.try_state::<crate::background_work::Registry>()?
        .snapshots()
        .into_iter()
        .find(|snapshot| snapshot.conversation_id == chat)?
        .own
}

/// The idle chats whose prompt cache is about to expire, where Settings turned that on.
fn compacting(app: &App, index: &Map<String, Value>, now: i64) -> Vec<String> {
    let Some(tokens) = idle_tokens(index) else {
        return Vec::new();
    };
    let sends = app.state::<Sends>();
    let state = sends.watch.lock();
    state
        .idle
        .iter()
        .filter(|(chat, standing)| {
            idle_plan(app, chat, standing, tokens).is_some_and(|plan| plan.now(now))
        })
        .map(|(chat, _)| chat.clone())
        .collect()
}

fn idle_plan(app: &App, chat: &str, standing: &Standing, tokens: f64) -> Option<idle::Plan> {
    idle::plan(
        &idle::Chat {
            archived: standing.archived,
            rewound: standing.rewound,
            settings: &standing.settings,
            last: &standing.last,
        },
        tokens,
        own_turns(app, chat).as_ref(),
    )
}

/// Takes the next step of a chat: what its replies that ended leave to do, and what it waited to send,
/// with the workspace's settings as the look `read` them.
pub(super) async fn step(app: &App, chat: &str, read: &Map<String, Value>) {
    #[cfg(test)]
    super::tests::fall(app, chat);
    let running = app.state::<Runs>().of(chat);
    let sends = app.state::<Sends>();
    // Every reply that ended before that, and then what was queued behind them until they did.
    let ended = sends.watch.take_ended(chat, &running);
    let mut again = None;
    if !ended.is_empty() {
        again = index(app).await.map(|(_, index)| index);
        if again.is_none() {
            let mut state = sends.watch.lock();
            state.ended.entry(chat.into()).or_default().extend(ended);
            return;
        }
    }
    let index = again.as_ref().unwrap_or(read);
    // A chat that replies sends nothing, unless its reply only waits for background work.
    let replies = !running.is_empty() && !sends.watch.lock().waiting.contains_key(chat);
    if replies && ended.is_empty() {
        return;
    }
    let Some((mut standing, body)) = saved(app, chat).await else {
        note(&mut sends.watch.lock(), chat, None, now());
        return;
    };
    let Ok(computer) = crate::profiles::installation(app) else {
        return;
    };
    let fleet = index.get("fleet").cloned().unwrap_or_default();
    let host = places::host(&fleet, standing.connection(), standing.place.as_ref());
    let here = host == Some(computer.id.as_str());
    let queued = queue::by_chat(index).remove(chat).unwrap_or_default();
    // One the chat holds went before, whatever brought it back.
    let went = |message: &Value| text(message, "id").is_some_and(|id| letter::holds(&body, id));
    let (sent, queued): (Vec<Value>, Vec<Value>) = queued.into_iter().partition(went);
    if !sent.is_empty() {
        leave(app, sent).await;
    }
    // A device also sends what it queued for a chat no computer is known to run.
    let mut mine: Vec<Value> = queued
        .iter()
        .filter(|message| {
            here || host.is_none() && text(message, "from") == Some(computer.id.as_str())
        })
        .cloned()
        .collect();
    // A turn its CLI began by itself may follow a reply that ended (`Runs::adopt`), and be over too by
    // now. What was queued behind that reply waits for its writer all the same where it was stopped or
    // failed.
    let last = text(&standing.last, "runId").filter(|_| running.is_empty());
    let passed = ended.iter().filter(|run| last != Some(run.as_str()));
    for mut reply in passed.filter_map(|run| crate::reply_record::reply_in(&body, run)) {
        // The chat no longer goes on from it.
        reply.remove(cut_off::MARK);
        let reply = Value::Object(reply);
        let (settings, chosen_at) = (&standing.settings, &*standing.chosen_at);
        let next = queue::step(Some(&reply), settings, chosen_at, &mine, false);
        if let Next::Hold(ids) = next {
            mine.retain(|message| !text(message, "id").is_some_and(|id| ids.contains(id)));
            hold(app, ids).await;
        }
    }
    if replies {
        return;
    }
    if !running.is_empty() {
        take_over(app, chat, &standing, &mine, &running).await;
        return;
    }
    if here {
        if let Some(stopped) = plan_to_go_on(app, chat, &standing, &ended).await {
            standing.last = stopped;
        }
    }
    match queue::step(
        Some(&standing.last).filter(|last| !last.is_null()),
        &standing.settings,
        &standing.chosen_at,
        &mine,
        standing.running,
    ) {
        Next::Wait => {}
        Next::Hold(ids) => hold(app, ids).await,
        Next::Send(message) => {
            // The chat as the message goes with it, whose settings may have come before the chat's.
            let goes = standing.with(&message);
            send_queued(app, chat, &goes, &fleet, &message).await;
            return;
        }
    }
    let mut sent = false;
    if here && !standing.running && !sends.watch.driven(chat) {
        sent = go_on(app, chat, &mut standing, &body, &fleet).await;
        if !sent && queued.is_empty() {
            sent = compact(app, chat, &standing, &fleet, index).await;
        }
    }
    if !sent {
        let settled = !here || waits_for_its_user(app, &standing);
        let mut state = sends.watch.lock();
        note(&mut state, chat, Some(standing), now());
        if settled {
            state.plans.remove(chat);
        }
    }
    if !ended.is_empty() {
        next_run(app, chat, index, &fleet, &computer.id).await;
    }
}

/// Whether a chat the user put away waits for nobody but them: the limit that stopped it reset, as
/// its account's usage read since shows. It is looked at again only once it changes.
fn waits_for_its_user(app: &App, standing: &Standing) -> bool {
    let Some(plan) = limits::plan(&standing.last).filter(|plan| limits::held(plan)) else {
        return false;
    };
    let reading = reading(
        app,
        standing.provider(),
        standing.connection(),
        standing.model(),
    );
    limits::planned_at(plan).is_some_and(|at| {
        at <= now() && reading.is_some_and(|reading| reading.checked_at as i64 * 1000 >= at)
    })
}

/// Whether the account of a chat's next message can take it now, where its folder is.
async fn ready(app: &App, standing: &Standing, fleet: &Value) -> bool {
    standing
        .folder()
        .is_none_or(|folder| places::account_fits(fleet, standing.connection(), folder))
        && accounts::ready(app, standing.provider(), standing.connection()).await
}

/// A letter the app writes by itself, with what the chat's workflow gives its agent.
fn letter(app: &App, chat: &str, message: Option<Value>, at: String) -> Letter {
    let role = app.state::<Sends>().watch.role(chat);
    Letter {
        message,
        reply_id: uuid::Uuid::new_v4().to_string(),
        run_id: uuid::Uuid::new_v4().to_string(),
        at,
        mission: role.mission,
        assistant: role.assistant,
        ..Letter::default()
    }
}

/// The letter a queued message becomes, with the settings its writer saw.
fn waited(app: &App, chat: &str, queued: &Value) -> Letter {
    let at = now_iso();
    Letter {
        settings: get(queued, "settings").cloned(),
        chosen_at: Some(queue::choice(queued).to_owned()),
        ..letter(app, chat, Some(letter::queued_message(queued, &at)), at)
    }
}

/// Whether a chat still ends in the message it was decided by, and no stop cut that off, from which its
/// user alone has it go on.
fn ends_in(standing: &Standing, last: &Value) -> bool {
    text(&standing.last, "id") == text(last, "id")
        && text(&standing.last, "status") == text(last, "status")
        && cut_off::of(&standing.last).is_none()
}

/// Sends a chat's next queued message, once the account it goes to can take it.
pub(super) async fn send_queued(
    app: &App,
    chat: &str,
    standing: &Standing,
    fleet: &Value,
    queued: &Value,
) -> bool {
    if !ready(app, standing, fleet).await {
        return false;
    }
    let Some(id) = text(queued, "id").map(str::to_owned) else {
        return false;
    };
    let letter = waited(app, chat, queued);
    let (last, waits) = (standing.last.clone(), id.clone());
    // Another account may be chosen as this one is asked whether it can take it, and what the message
    // mentions was looked at for this one.
    let (message, account) = (queued.clone(), standing.connection().map(str::to_owned));
    let own = Own {
        queued: Some(id),
        still: Box::new(move |standing, index| {
            ends_in(standing, &last)
                && !standing.running
                && queue::waits(index, &waits)
                && standing.with(&message).connection() == account.as_deref()
        }),
    };
    deliver(app, chat, letter, Ok(own)).await.is_ok()
}

/// Holds queued messages whose reply stopped or failed, for whoever wrote them to take back.
async fn hold(app: &App, ids: HashSet<String>) {
    let _ = chats::change_own(app, None, chats::By::App, move |_, index| {
        Ok((
            Edited {
                text: None,
                index: queue::held(index, &ids),
            },
            (),
        ))
    })
    .await;
    crate::reply_record::publish_now(app);
}

/// Takes these messages out of the queue.
async fn leave(app: &App, messages: Vec<Value>) {
    let _ = chats::change_own(app, None, chats::By::App, move |_, index| {
        let ids: Vec<&str> = messages.iter().filter_map(|it| text(it, "id")).collect();
        let index = queue::without(index, &ids);
        Ok((Edited { text: None, index }, ()))
    })
    .await;
    crate::reply_record::publish_now(app);
}

/// A running Claude reply that only waits for background work takes the chat's next queued message
/// at once: it hands its process to the new reply, which answers and goes on waiting for that work.
async fn take_over(
    app: &App,
    chat: &str,
    standing: &Standing,
    queued: &[Value],
    running: &[(String, bool)],
) {
    let sends = app.state::<Sends>();
    let Some((run, wait)) = sends.watch.lock().waiting.get(chat).cloned() else {
        return;
    };
    let alone = matches!(running, [(id, false)] if *id == run);
    let refused = sends.watch.lock().refused.get(&run) == Some(&wait);
    let next = queued.iter().find(|message| !queue::is_held(message));
    let (Some(message), true, false) = (next, alone, refused) else {
        return;
    };
    // The message the reply recorded, as it stands now.
    app.state::<crate::reply_record::Records>()
        .flush(&run)
        .await;
    let Some((now, body)) = saved(app, chat).await else {
        return;
    };
    let goes = now.with(message);
    if text(&now.last, "runId") != Some(run.as_str())
        || !queue::hands_over(&now.last, &goes.settings)
        || !queue::mentions_fit(message, goes.connection())
        || standing.connection() != now.connection()
    {
        return;
    }
    let (Some(reply), Some(id)) = (text(&now.last, "id"), text(message, "id")) else {
        return;
    };
    let mut letter = waited(app, chat, message);
    letter.takes_over = Some((
        reply.to_owned(),
        Target {
            run_id: run.clone(),
            wait,
        },
    ));
    if let Err(error) = hand_over(app, chat, letter, body, id.to_owned(), &run, wait).await {
        refuse(app, chat, &run, wait, &error);
    }
}

/// A waiting reply refused the next message in its idle stretch `wait`: the message waits for the
/// next stretch, or for the reply's end. Settings that need a process of their own are told, since
/// the reader may not see why the message waits.
fn refuse(app: &App, chat: &str, run: &str, wait: u64, error: &str) {
    let sends = app.state::<Sends>();
    sends.watch.lock().refused.insert(run.to_owned(), wait);
    if error == crate::providers::take_over::CHANGED {
        let _ = app.emit(WAITS_ON, json!({"conversationId": chat, "reason": error}));
    }
}

/// Asks a waiting reply for its process on behalf of the message `letter` sends, which joins the
/// chat only once that reply handed it over, with its place in the queue given up (`queued`).
async fn hand_over(
    app: &App,
    chat: &str,
    letter: Letter,
    body: String,
    queued: String,
    run: &str,
    wait: u64,
) -> Result<(), String> {
    let (_, index) = index(app).await.ok_or(super::NOT_SAVED)?;
    let (handle, written) = (app.clone(), letter.clone());
    let made = crate::panics::spawn_blocking(move || compose(&handle, &body, &index, &written))
        .await
        .map_err(|_| super::NOT_SAVED)??;
    let profile = profile(app, &made.request, made.connection.as_deref())?;
    let runs = app.state::<Runs>();
    let cancel = CancellationToken::new();
    runs.begin_unfollowed(&letter.run_id, Some(chat), cancel.clone(), Some(run))
        .await?;
    // From here on nobody takes the message back, unless somebody just did.
    let sends = app.state::<Sends>();
    sends.watch.lock().going.insert(queued.clone());
    let still = self::index(app)
        .await
        .is_some_and(|(_, index)| queue::waits(&index, &queued));
    if !still {
        sends.watch.lock().going.remove(&queued);
        runs.forget(&letter.run_id);
        return Ok(());
    }
    let feed = runs.2.open_sent(&letter.run_id, chat.into());
    let joins = Joins {
        message: made.message.clone(),
        reply: made.reply.clone(),
        at: letter.at.clone(),
        queued: Some(queued.clone()),
    };
    let joining = join_at_take_over(app, chat, &feed, joins);
    let (app, chat, run, id) = (app.clone(), chat.to_owned(), run.to_owned(), queued);
    crate::runtime::spawn(async move {
        let account = Account::of(&made.request, made.connection.clone());
        app.state::<Sends>().watch.asked(&made.request);
        let result = run_reply(
            app.clone(),
            profile,
            made.request,
            made.connection,
            feed.clone(),
            cancel,
        )
        .await;
        let joined = joining.done().await;
        let sends = app.state::<Sends>();
        sends.watch.lock().going.remove(&id);
        if joined {
            finish(&app, &account, &feed, result);
            return;
        }
        // The waiting reply kept its process, so the message stays queued.
        let runs = app.state::<Runs>();
        runs.forget(feed.run_id());
        runs.2.forget(&feed);
        if let Some(records) = app.try_state::<crate::reply_record::Records>() {
            records.forget(feed.run_id());
        }
        refuse(&app, &chat, &run, wait, &result.err().unwrap_or_default());
        sends.wake();
    });
    Ok(())
}

/// What joins a chat as its reply takes over the process of the one that only waited for background
/// work: the message it answers, the reply, when both were sent, and the queued message it is.
pub(super) struct Joins {
    pub message: Option<Value>,
    pub reply: Value,
    pub at: String,
    pub queued: Option<String>,
}

/// The save that adds them, once the reply took the process over.
#[derive(Clone, Default)]
pub(super) struct Joining(Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>);

impl Joining {
    /// Whether the reply took the process over, once what it brought is saved.
    pub(super) async fn done(&self) -> bool {
        let joining = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        match joining {
            Some(joining) => {
                let _ = joining.await;
                true
            }
            None => false,
        }
    }
}

/// Adds `joins` to the chat as `feed`'s reply takes the process over, and tells the window of the
/// reply then.
pub(super) fn join_at_take_over(app: &App, chat: &str, feed: &Arc<Feed>, joins: Joins) -> Joining {
    let joining = Joining::default();
    let (app, chat, saving) = (app.clone(), chat.to_owned(), joining.clone());
    // Weak, since the feed keeps this until the reply takes the process over.
    let (recorded, run_id) = (Arc::downgrade(feed), feed.run_id().to_owned());
    feed.joining(move || {
        let save = crate::runtime::spawn(async move {
            let joined = async {
                join(&app, &chat, joins).await;
                // What the reply reported before the chat held it is in its record.
                let record = recorded.upgrade().and_then(|feed| feed.recorded());
                if let Some(record) = record {
                    record.save().await;
                }
                Ok::<(), String>(())
            };
            let _ = crate::panics::caught(joined).await;
            crate::reply_record::publish_now(&app);
            began(&app, chats::By::App, &chat, &run_id);
        });
        *saving.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(save);
    });
    joining
}

async fn join(app: &App, chat: &str, joins: Joins) {
    let joins = Arc::new(joins);
    // The agent has the message already, so a save that fails is tried again.
    for wait in [0, 1, 5, 30] {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        let joins = joins.clone();
        let added = chats::change_own(app, Some(chat), chats::By::App, move |text, index| {
            let Joins {
                message,
                reply,
                at,
                queued,
            } = &*joins;
            Ok((
                Edited {
                    text: Some(letter::joined(text, message.as_ref(), reply, at, false)?),
                    index: queued
                        .as_deref()
                        .and_then(|queued| queue::without(index, &[queued])),
                },
                (),
            ))
        })
        .await;
        if added.is_ok() {
            return;
        }
    }
}

/// Begins the plan of a reply a usage limit just stopped: its chat goes on by itself once the limit
/// resets (`planContinue`), but a workflow's, which waits for resets itself, and a /compact, which
/// the next one follows. Answers the chat's last message with the plan.
async fn plan_to_go_on(
    app: &App,
    chat: &str,
    standing: &Standing,
    ended: &[String],
) -> Option<Value> {
    let last = &standing.last;
    let run = text(last, "runId")?;
    if !ended.iter().any(|ended| ended == run)
        || !limits::limited(last)
        || get(last, "autoContinue").is_some()
        || crate::relay_sync::json::truthy(last.get("compact"))
        || app.state::<Sends>().watch.driven(chat)
    {
        return None;
    }
    let plan = limits::started_plan(now());
    save_plan(app, chat, last, plan).await
}

/// Saves the plan to go on with the reply a usage limit stopped, unless the chat moved on: its last
/// message with the plan as saved.
async fn save_plan(app: &App, chat: &str, last: &Value, plan: Value) -> Option<Value> {
    let before = last.clone();
    chats::change_own(app, Some(chat), chats::By::App, move |body, _| {
        let standing = Standing::of(body).ok_or(super::request::UNREADABLE)?;
        // A plan the user cancelled or put away meanwhile stands.
        let same = get(&standing.last, "autoContinue") == get(&before, "autoContinue");
        if !ends_in(&standing, &before) || !same {
            return Ok((Edited::default(), None));
        }
        let mut last = standing.last;
        last["autoContinue"] = plan;
        Ok((
            Edited {
                text: letter::planned(body, &last["autoContinue"]),
                index: None,
            },
            Some(last),
        ))
    })
    .await
    .ok()
    .flatten()
    .flatten()
}

/// Goes on with a chat a usage limit stopped, once the limit resets (limits.rs): works out when,
/// reads the account's usage as the time comes, and sends it on its way. Whether it did.
async fn go_on(app: &App, chat: &str, standing: &mut Standing, body: &str, fleet: &Value) -> bool {
    if limits::plan(&standing.last).is_none() {
        return false;
    }
    let tries = limits::fruitless(|back| letter::message_from_end(body, back));
    let (provider, model) = (standing.provider().to_owned(), standing.model().to_owned());
    let connection = standing.connection().map(str::to_owned);
    let decide = |last: &Value, read: bool| {
        let reading = reading(app, &provider, connection.as_deref(), &model);
        limits::step(
            last,
            tries,
            &provider,
            &model,
            reading.as_ref(),
            now(),
            read,
        )
    };
    // A plan that just began often has its time at once, so this may take two steps.
    for _ in 0..2 {
        let mut step = decide(&standing.last, false);
        if step == Step::Read {
            let sends = app.state::<Sends>();
            let read_at = sends.watch.lock().readings.get(chat).copied();
            if read_at.is_some_and(|at| at.elapsed() < READ_EVERY) {
                return false;
            }
            sends
                .watch
                .lock()
                .readings
                .insert(chat.to_owned(), Instant::now());
            read_usage(app, &provider, connection.as_deref()).await;
            step = decide(&standing.last, true);
        }
        match step {
            Step::Wait | Step::Read => return false,
            Step::Plan(plan) => match save_plan(app, chat, &standing.last, plan).await {
                Some(last) => standing.last = last,
                None => return false,
            },
            Step::Send => {
                if !ready(app, standing, fleet).await {
                    return false;
                }
                let at = now_iso();
                let mut message = letter::user_message(limits::CONTINUE, &at);
                message.insert("sentBy".into(), "limit".into());
                let letter = letter(app, chat, Some(Value::Object(message)), at);
                let last = standing.last.clone();
                let own = Own {
                    queued: None,
                    still: Box::new(move |standing, _| {
                        ends_in(standing, &last)
                            && limits::plan(&standing.last).is_some_and(|plan| !limits::held(plan))
                    }),
                };
                return deliver(app, chat, letter, Ok(own)).await.is_ok();
            }
        }
    }
    false
}

/// What the readings of an account say of its limits for a chat of this model.
fn reading(app: &App, provider: &str, connection: Option<&str>, model: &str) -> Option<Reading> {
    let readings = app
        .state::<crate::usage::UsageState>()
        .readings(provider, connection.unwrap_or_default());
    let live = connection.and_then(|connection| {
        app.state::<crate::live_usage::LiveUsage>()
            .latest(connection, provider)
    });
    let mut reading = Reading::of(&readings, live.as_ref())?;
    if model.is_empty() {
        // A reading for the CLI's own model names which that is.
        reading.default_model = readings
            .iter()
            .filter_map(|reading| reading.context.as_ref())
            .map(|context| context.model.clone())
            .next();
    }
    Some(reading)
}

/// Reads an account's usage now.
async fn read_usage(app: &App, provider: &str, connection: Option<&str>) {
    let Ok(profile) = crate::profiles::resolve(app, provider, connection) else {
        return;
    };
    let usage = app.state::<crate::usage::UsageState>();
    let read = crate::usage::read(app.clone(), &usage, provider, "", true);
    let _ = crate::profiles::scope(profile, read).await;
}

/// Compacts an idle chat before its prompt cache expires, the way its next message would go: one
/// whose account can answer, outside comparisons and not at work for the chat that started it.
/// Whether it did.
async fn compact(
    app: &App,
    chat: &str,
    standing: &Standing,
    fleet: &Value,
    index: &Map<String, Value>,
) -> bool {
    let due = idle_tokens(index)
        .and_then(|tokens| idle_plan(app, chat, standing, tokens))
        .is_some_and(|plan| plan.now(now()));
    if !due
        || standing.for_starter
        || comparison(index, chat).is_some()
        || !ready(app, standing, fleet).await
    {
        return false;
    }
    let (provider, model) = (standing.provider(), standing.model());
    let used_up = reading(app, provider, standing.connection(), model)
        .is_some_and(|reading| reading.exhausted_until(provider, model, now()).is_some());
    if used_up {
        return false;
    }
    let at = now_iso();
    let mut message = letter::user_message("/compact", &at);
    message.insert("idleCompact".into(), true.into());
    let mut letter = letter(app, chat, Some(Value::Object(message)), at);
    letter.compact = true;
    letter.idle = true;
    let (last, id) = (standing.last.clone(), chat.to_owned());
    let own = Own {
        queued: None,
        still: Box::new(move |standing, index| {
            ends_in(standing, &last)
                && !standing.archived
                && !standing.rewound
                && !queue::by_chat(index).contains_key(&id)
        }),
    };
    deliver(app, chat, letter, Ok(own)).await.is_ok()
}

/// The comparison a chat is a run of.
fn comparison<'a>(index: &'a Map<String, Value>, chat: &str) -> Option<&'a Value> {
    index
        .get("comparisons")?
        .as_array()?
        .iter()
        .find(|comparison| {
            list(comparison, "runs")
                .iter()
                .any(|run| text(run, "conversationId") == Some(chat))
        })
}

/// Starts the next run of a comparison that runs one at a time, once none of its runs replies
/// (`advanceComparison`), on the computer that runs it.
async fn next_run(
    app: &App,
    chat: &str,
    index: &Map<String, Value>,
    fleet: &Value,
    computer: &str,
) {
    let Some(comparison) = comparison(index, chat)
        .filter(|comparison| comparison.get("oneAtATime") == Some(&Value::Bool(true)))
    else {
        return;
    };
    let mut next: Option<(String, Standing)> = None;
    for run in list(comparison, "runs") {
        let Some(id) = text(run, "conversationId") else {
            continue;
        };
        let Some((standing, _)) = saved(app, id).await else {
            continue;
        };
        // One a stop cut off goes on first, once its user says so.
        let goes_on = standing.running || cut_off::of(&standing.last).is_some();
        if goes_on || !app.state::<Runs>().of(id).is_empty() {
            return;
        }
        if !standing.answered && next.is_none() {
            next = Some((id.to_owned(), standing));
        }
    }
    let Some((id, standing)) = next else {
        return;
    };
    if places::host(fleet, standing.connection(), standing.place.as_ref()) != Some(computer) {
        return;
    }
    let own = Own {
        queued: None,
        still: Box::new(|standing, _| !standing.answered && !standing.running),
    };
    let letter = letter(app, &id, None, now_iso());
    match deliver(app, &id, letter, Ok(own)).await {
        Ok(_) | Err(Unsent::Busy | Unsent::Changed) => {}
        // Its own reply says what failed once it began.
        Err(Unsent::Failed(_)) => {}
    }
}
