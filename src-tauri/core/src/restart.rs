//! Restarting the computer with every chat at a point it can go on from (asked for on 2026-12-28, as
//! 3C: "Restart has each chat save"; docs/BACKGROUND.md, Restarting the computer). Each agent that
//! replies here hears that the computer restarts, saves where it stands and ends its reply; one that
//! cannot hear it, since its command hangs, or that its user does not wait for, is cut off. Once every
//! chat is ready the interface that shows it counts down and has the computer restart (`now`), after
//! which each chat waits for its user to go on (cut_off.rs). Called off, those that had ended go on by
//! themselves.
//!
//! All of it goes by replies, not by chats: what one of them heard, saved or was left behind in says
//! nothing of the next that its chat begins. And a chat is ready only once what it saved is in its file:
//! a disk that takes nothing more would otherwise lose it with the restart.
//!
//! What a workflow drives is neither told nor waited for: it runs its step again by itself. What waits in
//! the chats to be sent, as a queued message, waits on meanwhile (`sends::queues_wait`).
use crate::{
    cut_off::{self, By, Stop},
    relay_sync::json::{text, truthy},
    reply_record::Records,
    reservations::Broker,
    runner::Runs,
    sends::{self, after_stop, Sends},
    App,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// How often the chats are looked at while a restart waits for them.
const LOOK: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 500 });
/// How long the computer may take to begin ending this session once it was told to restart, before its
/// chats wait for their users again. A dry run ends nothing.
const ENDS_WITHIN: Duration = Duration::from_millis(if cfg!(test) {
    200
} else if cfg!(debug_assertions) {
    5_000
} else {
    120_000
});
const SERVER: &str = "A server host stays on.";
const REFUSED: &str = "The computer did not restart.";
const LOST: &str = "Not every chat could be saved.";
/// Where a build under development records the restart it was asked for instead of restarting the
/// computer, so that native QA follows the whole path without doing it.
const DRY_RUN: &str = "restart-dry-run.txt";

/// What a reply shows of the message that the computer restarts, which its agent reads in more words: the
/// window draws it as a line of its own (`restarts` in native/src/work/timeline/said.rs).
pub const NOTICE: &str = "The computer restarts. Save where you stand and end your reply.";
/// What an agent reads as the computer is to restart.
const TOLD: &str = "The computer restarts as soon as every chat on it has saved where it stands. Do that now: finish or undo the step you are in, save your work (commit it, or write down what is needed to go on), start nothing new and stop what you run in the background, since it ends with the restart. Then end your reply with one line that says where you stand. You go on from there after the restart: Agent Studio tells you.";
const STAYS: &str = "The restart was called off: the computer stays on. Go on with your work instead of ending your reply.";
const CALLED_OFF: &str = "The restart was called off.";

/// Only the app itself restarts the computer, and says so as it starts: a test's app, whichever program
/// it runs in and however that was built, never does.
pub struct Restarts;

/// How far a chat is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Step {
    /// Its agent has yet to read that the computer restarts, which it does with its next call.
    Works,
    /// Its agent cannot be told, so it is waited for as it is: no way leads to one of Gemini's.
    Deaf,
    /// Its agent read it, and saves where it stands; or its reply ended, and is being saved.
    Saves,
    /// It saved and ended its reply.
    Saved,
    /// Its reply ended by itself.
    Ended,
    /// How its reply ended could not be saved, and would be lost: it is tried again.
    Unsaved,
    /// Its agent waits for its user's answer, which the chat still takes after the restart.
    Asks,
    /// Its command waits for PowerShell, which does not start: it is cut off.
    Hangs,
    /// Its user does not wait for it: it is cut off.
    Skipped,
}

impl Step {
    /// Whether the restart waits for it.
    pub fn is_ready(self) -> bool {
        !matches!(self, Self::Works | Self::Deaf | Self::Saves | Self::Unsaved)
    }
}

/// What an interface shows of a restart on its way.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    /// The chats that replied here as it began or since, those other chats' agents started among them.
    pub chats: BTreeMap<String, Step>,
    /// The computer restarts: nothing calls it off any more.
    pub now: bool,
    /// Which restart it is: what its user says of one is said of no other.
    pub number: u64,
    /// The reply of each of these chats that is waited for, which another may follow.
    pub runs: BTreeMap<String, String>,
}

/// A chat as its user saw it, whom the restart need not wait for.
#[derive(Clone, Debug, Deserialize)]
pub struct Saw {
    pub run: String,
    pub step: Step,
}

struct Going {
    chats: BTreeMap<String, Chat>,
    now: bool,
    /// Which restart it is, for what follows it.
    number: u64,
    /// Its user was told that Agent Studio will not open by itself after it.
    warned: bool,
    /// The replies whose end is in no file yet, and would be lost with it, as its user was told, and those
    /// they let go so: they waited for that save no longer.
    told_of_loss: HashSet<String>,
    lost: HashSet<String>,
    _waits: sends::Waits,
}

struct Chat {
    /// Its latest reply.
    run: String,
    step: Step,
    /// The message that the computer restarts waits for its agents, or was read.
    told: bool,
}

#[derive(Default)]
struct State {
    going: Option<Going>,
    number: u64,
    /// Replies whose agents end them for a restart that was called off since, or had, each with its chat,
    /// which goes on by itself then.
    closing: HashMap<String, String>,
    /// Somebody looks at the chats every `LOOK`.
    watched: bool,
}

#[derive(Default)]
pub struct Restart(Mutex<State>);

impl Restart {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What became of a reply that ended, as its chat is saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Became {
    /// Its agent ended it for the restart, and its chat waits to go on from there.
    Saved,
    Ended,
    Unsaved,
}

/// What tells how the chats stand.
#[derive(Default)]
struct Seen {
    /// Each chat that replies here, with its reply's run.
    replies: HashMap<String, String>,
    /// The replies whose agents read that the computer restarts.
    heard: HashSet<String>,
    /// The chats whose agents cannot be told, that wait for their users, and that a command that hangs holds
    /// up.
    deaf: HashSet<String>,
    asks: HashSet<String>,
    hangs: HashSet<String>,
    /// The replies that ended, as far as they are saved.
    became: HashMap<String, Became>,
}

impl Seen {
    /// How the chats that reply here stand at this moment, by what the app holds of them.
    fn now(app: &App) -> Self {
        let replies = replies(app);
        let broker = broker(app);
        let which = |is: &dyn Fn(&Broker, &str) -> bool| -> HashSet<String> {
            let of_chat = |chat: &&String| broker.as_ref().is_some_and(|broker| is(broker, chat));
            replies.keys().filter(of_chat).cloned().collect()
        };
        let deaf = which(&|broker, chat| broker.replies(chat) && !broker.is_told(chat));
        let runs = replies.values().filter(|run| ends_for_it(app, run));
        let heard = runs.cloned().collect();
        let records = app.state::<Records>();
        let asks = replies.iter().filter(|(_, run)| records.waits(run));
        let asks = asks.map(|(chat, _)| chat.clone()).collect();
        let hangs = crate::powershell::held_up(app);
        Self {
            replies,
            heard,
            deaf,
            asks,
            hangs,
            became: HashMap::new(),
        }
    }
}

impl Going {
    /// Takes in how the chats stand. One that began another reply since is waited for anew.
    fn take(&mut self, seen: &Seen) {
        for (chat, run) in &seen.replies {
            if self.chats.get(chat).is_none_or(|own| own.run != *run) {
                let own = Chat {
                    run: run.clone(),
                    step: Step::Works,
                    told: false,
                };
                self.chats.insert(chat.clone(), own);
            }
        }
        for (chat, own) in &mut self.chats {
            own.step = if !seen.replies.contains_key(chat) {
                match (own.step, seen.became.get(&own.run)) {
                    (step @ (Step::Saved | Step::Ended), _) => step,
                    (_, Some(Became::Saved)) => Step::Saved,
                    (_, Some(Became::Ended)) => Step::Ended,
                    // Whoever is not waited for can go on from where it was cut off, but not from what
                    // is in no file.
                    (_, Some(Became::Unsaved)) if !self.lost.contains(&own.run) => Step::Unsaved,
                    (Step::Skipped, _) | (_, Some(Became::Unsaved)) => Step::Skipped,
                    (_, None) => Step::Saves,
                }
            } else if own.step == Step::Skipped {
                Step::Skipped
            } else if seen.hangs.contains(chat) {
                Step::Hangs
            } else if seen.asks.contains(chat) {
                Step::Asks
            } else if seen.heard.contains(&own.run) {
                Step::Saves
            } else if seen.deaf.contains(chat) {
                Step::Deaf
            } else {
                Step::Works
            };
        }
    }

    /// Whether the computer may restart with every chat as it is.
    fn is_ready(&self) -> bool {
        self.chats.values().all(|own| own.step.is_ready())
    }

    fn shown(&self) -> Shown {
        let chats = self.chats.iter();
        Shown {
            chats: chats.map(|(chat, own)| (chat.clone(), own.step)).collect(),
            now: self.now,
            number: self.number,
            runs: self
                .chats
                .iter()
                .map(|(chat, own)| (chat.clone(), own.run.clone()))
                .collect(),
        }
    }
}

/// How the restart on its way stands, if one is.
pub fn shown(app: &App) -> Option<Shown> {
    let restart = app.try_state::<Restart>()?;
    let state = restart.lock();
    state.going.as_ref().map(Going::shown)
}

fn broker(app: &App) -> Option<Arc<Broker>> {
    let broker = app.try_state::<Arc<Broker>>()?;
    Some(broker.inner().clone())
}

/// Whether the agent of the reply `run` ends it since the computer is to restart: it read so, and has yet
/// to read otherwise where that was called off.
pub fn ends_for_it(app: &App, run: &str) -> bool {
    broker(app).is_some_and(|broker| broker.ends_for_restart(run))
}

/// The stop the reply `run` of `chat`, which completed, is marked with, where its agent ended it since the
/// computer restarts. Where that was called off meanwhile its chat goes on by itself.
pub fn saved_for(app: &App, chat: &str, run: &str) -> Option<Stop> {
    if !ends_for_it(app, run) {
        return None;
    }
    let is_off = {
        let restart = app.try_state::<Restart>()?;
        let mut state = restart.lock();
        let is_off = state.going.is_none();
        if is_off {
            state.closing.insert(run.into(), chat.into());
        }
        is_off
    };
    if is_off {
        watch(app);
    }
    Some(Stop::now(By::Computer))
}

/// The chats that reply here now, each with its reply's run. A workflow sends its own on by itself.
fn replies(app: &App) -> HashMap<String, String> {
    let sends = app.state::<Sends>();
    let mut replies = app.state::<Runs>().replying();
    replies.retain(|chat, _| !sends.is_driven(chat));
    replies
}

/// Whether the reply `run` of `chat` has let go of its place, which it does once its end is saved.
fn is_over(app: &App, chat: &str, run: &str) -> bool {
    let runs = app.state::<Runs>().of(chat);
    !runs.iter().any(|(own, _)| own == run)
}

/// The same with what became of those that ended, as their files have it.
async fn seen(app: &App) -> Seen {
    let mut seen = Seen::now(app);
    let ended: Vec<(String, String)> = {
        let restart = app.state::<Restart>();
        let state = restart.lock();
        let chats = state.going.iter().flat_map(|going| &going.chats);
        let ended = chats.filter(|(chat, own)| {
            let is_known = matches!(own.step, Step::Saved | Step::Ended);
            !is_known && !seen.replies.contains_key(*chat) && is_over(app, chat, &own.run)
        });
        ended
            .map(|(chat, own)| (chat.clone(), own.run.clone()))
            .collect()
    };
    for (chat, run) in ended {
        let how = what_became(app, &chat, &run).await;
        seen.became.insert(run, how);
    }
    seen
}

/// What became of the reply `run`, which let go of its chat, as that is saved.
async fn what_became(app: &App, chat: &str, run: &str) -> Became {
    if app.state::<Records>().keeps(run) {
        return Became::Unsaved;
    }
    let messages = match after_stop::heads(app, chat).await {
        Ok(messages) => messages.unwrap_or_default(),
        Err(_) => return Became::Unsaved,
    };
    let mut replies = messages.iter().rev();
    let reply = replies.find(|message| text(message, "runId") == Some(run));
    // One that is not there went with its chat, or as its user took it back.
    match reply {
        Some(reply) if text(reply, "status") == Some("running") => Became::Unsaved,
        Some(reply) if cut_off::of(reply).is_some_and(|mark| truthy(mark.get("saved"))) => {
            Became::Saved
        }
        _ => Became::Ended,
    }
}

/// Has every chat that replies here save where it stands, for the computer to restart once all did. One
/// already on its way goes on.
pub async fn begin(app: &App) -> Result<(), String> {
    if crate::server::active() {
        return Err(SERVER.into());
    }
    {
        let restart = app.state::<Restart>();
        let mut state = restart.lock();
        if state.going.is_some() {
            return Ok(());
        }
        if let Some(broker) = broker(app) {
            broker.restart_again();
        }
        state.number += 1;
        // Whoever still ended its reply for the last one does it for this one.
        let closing = std::mem::take(&mut state.closing).into_iter();
        let chats = closing.map(|(run, chat)| {
            let (step, told) = (Step::Saves, false);
            (chat, Chat { run, step, told })
        });
        state.going = Some(Going {
            chats: chats.collect(),
            now: false,
            number: state.number,
            warned: false,
            told_of_loss: HashSet::new(),
            lost: HashSet::new(),
            _waits: sends::queues_wait(app),
        });
    }
    look(app).await;
    // With nobody at work it is ready at once, which changed nothing above.
    crate::computer::tell(app);
    watch(app);
    Ok(())
}

/// Looks at the chats every `LOOK`, for as long as a restart waits for them, or some have yet to end the
/// replies they were ending for one.
fn watch(app: &App) {
    let watched = {
        let restart = app.state::<Restart>();
        let mut state = restart.lock();
        std::mem::replace(&mut state.watched, true)
    };
    if watched {
        return;
    }
    let app = app.clone();
    crate::runtime::spawn(async move {
        loop {
            tokio::time::sleep(LOOK).await;
            {
                let restart = app.state::<Restart>();
                let mut state = restart.lock();
                let waits = state.going.as_ref().is_some_and(|going| !going.now);
                state.watched = waits || !state.closing.is_empty();
                if !state.watched {
                    return;
                }
            }
            // A panic ends this look alone, and leaves its report (panics.rs).
            let looked = async {
                look(&app).await;
                settle(&app);
                Ok::<(), String>(())
            };
            let _ = crate::panics::caught(looked).await;
        }
    });
}

/// Takes in how the chats stand, tells those that have yet to be told, and the interfaces what changed.
async fn look(app: &App) {
    let seen = seen(app).await;
    let changed = {
        let restart = app.state::<Restart>();
        let mut state = restart.lock();
        let Some(going) = state.going.as_mut().filter(|going| !going.now) else {
            return;
        };
        let before = going.shown();
        going.take(&seen);
        // While nobody can call it off, or one would hear of a restart that no longer comes. A reply
        // whose CLI has yet to run is told with a later look.
        if let Some(broker) = broker(app) {
            for (chat, own) in &mut going.chats {
                let replies = seen.replies.get(chat) == Some(&own.run);
                if replies && !own.told {
                    own.told = broker.tell_restart(chat, TOLD);
                }
            }
        }
        going.shown() != before
    };
    if changed {
        crate::computer::tell(app);
    }
}

/// Goes on with the chats whose agents ended their replies for a restart that was called off.
fn settle(app: &App) {
    let Some(broker) = broker(app) else { return };
    let ended: Vec<(String, String)> = {
        let restart = app.state::<Restart>();
        let mut state = restart.lock();
        let records = app.state::<Records>();
        // One that read that the computer stays on works on. One whose end the disk has yet to take goes on
        // once it has, as from a file that knows nothing of it nothing does.
        let is_settled = |chat: &str, run: &str| {
            !broker.ends_for_restart(run) || is_over(app, chat, run) && !records.keeps(run)
        };
        let closing = state.closing.iter();
        let settled = closing.filter(|(run, chat)| is_settled(chat, run));
        let settled: Vec<String> = settled.map(|(run, _)| run.clone()).collect();
        let settled = settled.into_iter();
        settled
            .filter_map(|run| state.closing.remove_entry(&run))
            .collect()
    };
    for (run, chat) in ended {
        broker.forget_restart(&run);
        // Where that reply is not saved so, as one that heard in time and works on, this does nothing.
        let app = app.clone();
        crate::runtime::spawn(async move { after_stop::called_off(&app, &chat, &run).await });
    }
}

/// The restart `number` waits no longer for these chats, which it cuts off where they are, each with the reply
/// and the step its user saw: whoever would not wait for one that works said nothing of the next, nor of
/// what is in no file.
pub fn skip(app: &App, number: u64, chats: &BTreeMap<String, Saw>) {
    {
        let restart = app.state::<Restart>();
        let mut state = restart.lock();
        let going = state.going.as_mut().filter(|own| own.number == number);
        let Some(Going {
            chats: all, lost, ..
        }) = going
        else {
            return;
        };
        for (chat, own) in all {
            let saw = chats.get(chat).filter(|saw| saw.run == own.run);
            let Some(saw) = saw.filter(|_| !own.step.is_ready()) else {
                continue;
            };
            match (own.step, saw.step) {
                (Step::Unsaved, Step::Unsaved) => drop(lost.insert(own.run.clone())),
                (Step::Unsaved, _) => continue,
                _ => {}
            }
            own.step = Step::Skipped;
        }
    }
    crate::computer::tell(app);
}

/// Calls the restart `number` off: chats that had saved go on, and those that were about to hear so. Returns
/// whether it was: nothing calls off one that comes now.
pub fn cancel(app: &App, number: u64) -> bool {
    {
        let restart = app.state::<Restart>();
        let mut state = restart.lock();
        let going = state.going.as_ref().filter(|own| own.number == number);
        if going.is_none_or(|going| going.now) {
            return false;
        }
        let going = state.going.take();
        if let Some(broker) = broker(app) {
            broker.restart_over(STAYS, CALLED_OFF);
            for (chat, own) in going.into_iter().flat_map(|going| going.chats) {
                // It ended its reply for it, or may yet, before it reads otherwise. One whose CLI began a turn
                // by itself since waits by that one's reply, which had heard of nothing.
                if broker.ends_for_restart(&own.run) || own.step == Step::Saved {
                    state.closing.insert(own.run, chat);
                }
            }
        }
    }
    crate::computer::tell(app);
    watch(app);
    true
}

/// Restarts the computer now, as the restart `asked` has it: replies that still run are cut off, and Agent
/// Studio opens again once its user signed in. The interface saved what it holds first. One that comes by
/// itself, where its user did not say so (`forced`), goes by how the chats stand at this moment, and answers
/// `false` where one of them works again, or where it was called off as this looked. It answers `true` where the computer
/// already restarts, and else only why it did not: also once, before anything is ended, where Agent Studio
/// cannot open again after it, and once for each reply whose end the disk does not take, which would be
/// lost.
pub async fn now(app: &App, asked: u64, forced: bool) -> Result<bool, String> {
    if crate::server::active() {
        return Err(SERVER.into());
    }
    // Nothing is sent from here on, for another device neither: what is found ready stays so.
    let paused = sends::pause(app);
    if !forced {
        look(app).await;
    }
    let number = {
        let restart = app.state::<Restart>();
        let mut state = restart.lock();
        let Some(going) = state.going.as_mut().filter(|own| own.number == asked) else {
            return Ok(false);
        };
        if going.now {
            return Ok(true);
        }
        // Its user may have answered one since, or written to it here.
        going.take(&Seen::now(app));
        going.now = forced || going.is_ready();
        going.now.then_some(going.number)
    };
    crate::computer::tell(app);
    let Some(number) = number else {
        return Ok(false);
    };
    if let Err(error) = opens_again(app, true) {
        let is_known = {
            let restart = app.state::<Restart>();
            let mut state = restart.lock();
            let going = state.going.as_mut().ok_or(REFUSED)?;
            going.now = going.warned;
            std::mem::replace(&mut going.warned, true)
        };
        if !is_known {
            crate::computer::tell(app);
            watch(app);
            return Err(error);
        }
    }
    let stopping = cut_off::restarting(app);
    // Parked CLIs end as a terminal ends them, so none is cut off while it saves a renewed login.
    crate::release_owned_work(app).await;
    if loses(app).await {
        drop((stopping, paused));
        let _ = opens_again(app, false);
        look(app).await;
        crate::computer::tell(app);
        watch(app);
        return Err(LOST.into());
    }
    let restarted = if is_dry(app) {
        crate::shutdown::dry_run(app, DRY_RUN).await
    } else {
        crate::shutdown::restart().await
    };
    let error = match restarted {
        Err(error) => error,
        Ok(()) => {
            // The system ends this app now, unless something keeps it from restarting, such as a program
            // with unsaved work, whose user may call it off there.
            tokio::time::sleep(ENDS_WITHIN).await;
            while cut_off::session_ends() {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            REFUSED.into()
        }
    };
    drop(stopping);
    let _ = opens_again(app, false);
    over(app, number);
    drop(paused);
    Err(error)
}

/// Whether a reply that ended came to something that is in no file yet, so that the restart would lose it,
/// and its user has yet to hear so. The restart then waits again, for the disk or for them.
async fn loses(app: &App) -> bool {
    let kept = app.state::<Records>().save_ends().await;
    let restart = app.state::<Restart>();
    let mut state = restart.lock();
    let Some(going) = &mut state.going else {
        return false;
    };
    let is_news = |run: &String| !going.told_of_loss.contains(run) && !going.lost.contains(run);
    if !kept.iter().any(is_news) {
        return false;
    }
    going.told_of_loss = kept;
    going.now = false;
    true
}

/// The restart `number` did not come although it was not called off. What its chats ran was ended for it,
/// so each waits where it ended for its user, as after one.
fn over(app: &App, number: u64) {
    {
        let restart = app.state::<Restart>();
        let mut state = restart.lock();
        let going = state.going.take_if(|going| going.number == number);
        if let Some(broker) = broker(app) {
            broker.restart_again();
            let chats = going
                .into_iter()
                .flat_map(|going| going.chats.into_values());
            chats.for_each(|own| broker.forget_restart(&own.run));
        }
    }
    crate::computer::tell(app);
}

/// Whether this app only records the restart.
fn is_dry(app: &App) -> bool {
    cfg!(any(test, debug_assertions)) || app.try_state::<Restarts>().is_none()
}

/// Has the system open this app once its user signed in again, or no more. One that starts with the
/// computer needs no other start.
#[cfg(windows)]
fn opens_again(app: &App, opens: bool) -> Result<(), String> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    const ONCE: &str = r"Software\Microsoft\Windows\CurrentVersion\RunOnce";
    const NAME: &str = "Agent Studio";
    if is_dry(app) {
        return Ok(());
    }
    let set = || -> std::io::Result<()> {
        let (once, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(ONCE)?;
        if !opens {
            return once.delete_value(NAME);
        }
        let program = std::env::current_exe()?;
        once.set_value(NAME, &format!("\"{}\"", program.display()))
    };
    set().map_err(|error| format!("Agent Studio cannot open by itself after the restart: {error}"))
}

/// macOS opens the apps again that were open, and a Linux desktop as its session is set.
#[cfg(not(windows))]
fn opens_again(_: &App, _: bool) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests;
