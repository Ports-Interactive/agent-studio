//! Shut down when chats finish (src/lib/shutdown-watch.ts, docs/promises/desktop.md): while it is
//! on, the app looks at the work this computer still has to do; once none is left it counts down
//! for a minute, which new work or Cancel ends, then saves and asks the core to turn the computer
//! off (shutdown.rs there), which refuses while a reply runs here. It is off whenever the app
//! starts.
use super::countdown::Countdown;
use crate::{
    composer,
    format::Millis,
    model::{HasModel, Model, limits, new_id},
    workflows,
};
use gpui_kit::{
    App, AppContext as _, AsyncApp, Context, Entity, Global, SharedString, Task, WeakEntity,
};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

/// How long it counts down before the computer turns off; the alert says so.
const COUNTDOWN: Duration = Duration::from_secs(60);
/// How often it looks at the work left while it waits, and while it counts down.
const WATCH_EVERY: Duration = Duration::from_secs(2);
const COUNT_EVERY: Duration = Duration::from_secs(1);
/// A computer still on this long after it began to turn off did not.
const TURNS_OFF_WITHIN: Duration = Duration::from_secs(120);
/// How long what is saved may take to reach the other devices before the computer turns off.
const SYNC_WITHIN: Duration = Duration::from_secs(15);
/// The longest wait for a usage limit to reset that keeps the computer on for the chat it stopped:
/// a session limit's does, while a weekly limit's days let it turn off.
const RESET_WITHIN: Millis = 5 * 3_600_000;

/// What it waits for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Waiting {
    pub chats: usize,
    pub workflows: usize,
}

impl Waiting {
    fn is_empty(self) -> bool {
        self.chats + self.workflows == 0
    }

    /// What the button says it waits for, or nothing.
    pub fn text(self) -> Option<String> {
        let some = |count: usize, one: &str| {
            (count > 0).then(|| format!("{count} {one}{}", if count == 1 { "" } else { "s" }))
        };
        let parts = [some(self.chats, "chat"), some(self.workflows, "workflow")];
        let parts: Vec<String> = parts.into_iter().flatten().collect();
        (!parts.is_empty()).then(|| format!("Waiting for {}", parts.join(" and ")))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Off,
    Watching,
    Counting {
        until: Instant,
    },
    /// Saving, then asking the core; `asked` once the computer is turning off.
    Shutting {
        asked: bool,
    },
}

impl State {
    /// The next one: it counts down once no work is left, and any work, as a reply that begins
    /// during the countdown, takes it back to waiting. Shutting down goes on by itself.
    fn next(self, busy: bool, now: Instant) -> Self {
        match self {
            Self::Off | Self::Shutting { .. } => self,
            _ if busy => Self::Watching,
            Self::Counting { .. } => self,
            Self::Watching => Self::Counting {
                until: now + COUNTDOWN,
            },
        }
    }
}

/// The time a countdown has left, as it shows: 1:00, 0:42.
pub fn time_left(until: Instant, now: Instant) -> String {
    let left = until.saturating_duration_since(now);
    let seconds = left.as_millis().div_ceil(1000);
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// The chats whose replies this computer runs, as the core says.
#[derive(Default, Deserialize)]
struct Status {
    #[serde(default)]
    running: Vec<SharedString>,
}

#[derive(Default)]
pub struct Shutdown {
    pub(super) state: State,
    waiting: Waiting,
    running: Vec<SharedString>,
    /// Goes up as it is turned on or off, which makes an answer to an earlier turn stale.
    turn: usize,
    looking: Option<Task<()>>,
    /// When the alert of a countdown last went out.
    alerted: Option<Instant>,
}

struct Shared(Entity<Shutdown>);

impl Global for Shared {}

/// The app's one watch, whichever window shows it.
pub fn shutdown(cx: &mut App) -> Entity<Shutdown> {
    if let Some(Shared(shutdown)) = cx.try_global::<Shared>() {
        return shutdown.clone();
    }
    let shutdown = cx.new(|_| Shutdown::default());
    cx.set_global(Shared(shutdown.clone()));
    shutdown
}

impl Shutdown {
    pub fn is_on(&self) -> bool {
        self.state != State::Off
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// What its button says on hover.
    pub fn hint(&self) -> String {
        let name = "Shut down when chats finish";
        let waits = self
            .waiting
            .text()
            .filter(|_| self.state == State::Watching);
        waits.map_or(name.to_owned(), |waits| format!("{name} · {waits}"))
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.is_on() {
            return self.cancel(cx);
        }
        self.turn += 1;
        let (turn, armed) = (self.turn, arm(true, cx));
        // It shows as it was pressed, and is taken back where the app cannot.
        self.state = State::Watching;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let armed = armed.await;
            let _ = this.update(cx, |this, cx| {
                if turn != this.turn {
                    return;
                }
                match armed {
                    Ok(status) => {
                        this.running = status.running;
                        this.look(cx);
                    }
                    Err(error) => {
                        this.turn_off(cx);
                        tell(error, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// Turns it off, ending its countdown, or a shutdown the core has not begun.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if matches!(self.state, State::Off | State::Shutting { asked: true }) {
            return;
        }
        self.turn_off(cx);
        let disarmed = arm(false, cx);
        cx.spawn(async move |_, cx| {
            if let Err(error) = disarmed.await {
                cx.update(|cx| tell(error, cx));
            }
        })
        .detach();
    }

    fn turn_off(&mut self, cx: &mut Context<Self>) {
        self.turn += 1;
        self.looking = None;
        self.waiting = Waiting::default();
        self.stand(State::Off, cx);
    }

    /// Turns the computer off without waiting for the countdown's end.
    pub fn now(&mut self, cx: &mut Context<Self>) {
        if matches!(self.state, State::Counting { .. }) {
            self.shut_down(cx);
        }
    }

    /// Takes the state `state`, whose countdown lies over the window while there is one.
    fn stand(&mut self, state: State, cx: &mut Context<Self>) {
        self.state = state;
        let counts = matches!(state, State::Counting { .. } | State::Shutting { .. });
        let nav = cx.model().nav.clone();
        let shutdown = cx.entity();
        nav.update(cx, |nav, cx| {
            if counts && !nav.is_open(Countdown::NAME) {
                let countdown = cx.new(|cx| Countdown::new(&shutdown, cx));
                nav.open(Countdown::NAME, countdown, cx);
            } else if !counts {
                nav.close(Countdown::NAME, cx);
            }
        });
        cx.notify();
    }

    /// Reads the work left and moves on, then looks again.
    fn look(&mut self, cx: &mut Context<Self>) {
        self.looking = None;
        if matches!(self.state, State::Off | State::Shutting { .. }) {
            return;
        }
        let now = cx.background_executor().now();
        self.waiting = work_left(&self.running, cx);
        let next = self.state.next(!self.waiting.is_empty(), now);
        if next != self.state {
            if matches!(next, State::Counting { .. }) {
                self.alert(now, cx);
            }
            self.stand(next, cx);
        }
        cx.notify();
        let every = match next {
            State::Counting { until } if now >= until => return self.shut_down(cx),
            State::Counting { .. } => COUNT_EVERY,
            _ => WATCH_EVERY,
        };
        let turn = self.turn;
        self.looking = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(every).await;
            let status = this.update(cx, |_, cx| {
                let client = cx.model().client.clone();
                client.call::<Status>("shutdown_watch", json!({}))
            });
            let Ok(status) = status else { return };
            let status = status.await;
            let _ = this.update(cx, |this, cx| {
                if turn != this.turn {
                    return;
                }
                // Without an answer it looks again with what it knew.
                if let Ok(status) = status {
                    this.running = status.running;
                }
                this.look(cx);
            });
        }));
    }

    /// Tells a reader in another app of the countdown, once for each; the window shows it.
    fn alert(&mut self, now: Instant, cx: &mut Context<Self>) {
        let lately = self
            .alerted
            .is_some_and(|alerted| now.saturating_duration_since(alerted) < COUNTDOWN);
        if lately || cx.active_window().is_some() {
            return;
        }
        self.alerted = Some(now);
        let notice = json!({ "kind": "shutdown", "tag": format!("shutdown:{}", new_id()) });
        let client = cx.model().client.clone();
        let shown = client.call::<()>("desktop_notification", json!({ "notice": notice }));
        cx.background_spawn(async move {
            let _ = shown.await;
        })
        .detach();
    }

    fn shut_down(&mut self, cx: &mut Context<Self>) {
        self.looking = None;
        let turn = self.turn;
        self.stand(State::Shutting { asked: false }, cx);
        cx.spawn(async move |this, cx| {
            let outcome = turn_off_computer(&this, turn, cx).await;
            let asked = this.update(cx, |this, cx| {
                if turn != this.turn {
                    return false;
                }
                match outcome.as_deref() {
                    // A reply began here meanwhile: it waits for that one.
                    Ok("running") => {
                        this.stand(State::Watching, cx);
                        this.look(cx);
                        false
                    }
                    Ok(_) => {
                        this.stand(State::Shutting { asked: true }, cx);
                        true
                    }
                    Err(error) => {
                        this.fail(error.clone(), cx);
                        false
                    }
                }
            });
            if !asked.unwrap_or(false) {
                return;
            }
            // An app on the computer may still cancel it.
            cx.background_executor().timer(TURNS_OFF_WITHIN).await;
            let _ = this.update(cx, |this, cx| {
                if turn == this.turn {
                    this.fail("This computer did not shut down.".into(), cx);
                }
            });
        })
        .detach();
    }

    fn fail(&mut self, error: String, cx: &mut Context<Self>) {
        self.turn_off(cx);
        let disarmed = arm(false, cx);
        cx.background_spawn(async move {
            let _ = disarmed.await;
        })
        .detach();
        tell(error, cx);
    }
}

fn arm(on: bool, cx: &App) -> futures::future::BoxFuture<'static, Result<Status, String>> {
    let client = cx.model().client.clone();
    client.call::<Status>("set_shutdown_watch", json!({ "armed": on }))
}

fn tell(error: String, cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.tell(error, cx));
}

/// Saves drafts and chats, and hands them to the other devices, then turns the computer off unless
/// that was called off meanwhile. Answers what the core made of it.
async fn turn_off_computer(
    this: &WeakEntity<Shutdown>,
    turn: usize,
    cx: &mut AsyncApp,
) -> Result<String, String> {
    let gone = || "The window has closed.".to_owned();
    let (drafts, chats, client, paired) = this
        .update(cx, |_, cx| {
            let Model {
                workspace,
                accounts,
                client,
                ..
            } = cx.model().clone();
            let paired = !accounts.read(cx).presence().is_empty();
            let chats = workspace.read(cx).saved();
            (composer::saved(cx), chats, client, paired)
        })
        .map_err(|_| gone())?;
    drafts.await;
    chats.await;
    let unsaved = this.update(cx, |_, cx| cx.model().workspace.read(cx).trouble.clone());
    if let Some(why) = unsaved.map_err(|_| gone())? {
        return Err(why.to_string());
    }
    if paired {
        let synced = client.call::<serde_json::Value>("relay_sync", json!({ "urgent": true }));
        let late = cx.background_executor().timer(SYNC_WITHIN);
        futures::future::select(synced, Box::pin(late)).await;
    }
    let stands = this.update(cx, |this, _| turn == this.turn);
    if !stands.unwrap_or(false) {
        return Err(gone());
    }
    client.call::<String>("shut_down_computer", json!({})).await
}

/// The work this computer still has: the replies it runs, for this window or another device, the
/// messages queued behind a running reply that it sends, the chats it goes on with once a usage
/// limit resets, within five hours, and the workflows it drives.
fn work_left(running: &[SharedString], cx: &App) -> Waiting {
    let model = cx.model();
    let workspace = model.workspace.read(cx);
    let accounts = model.accounts.read(cx);
    let now = cx.now();
    let mut chats: HashSet<SharedString> = running.iter().cloned().collect();
    // Messages held after a stopped or failed reply wait for their user, and hold nothing.
    let queued: HashSet<&SharedString> = workspace
        .settings()
        .queued_messages
        .iter()
        .filter(|message| message.held != Some(true))
        .map(|message| &message.conversation_id)
        .collect();
    for row in workspace.rows() {
        let connection = row.settings.connection_id.as_deref();
        if !workspace.runs_here(connection) {
            // What waits for a reply of a computer that sends none itself goes from here.
            if composer::sends_behind(row, cx) {
                chats.insert(row.id.clone());
            }
            continue;
        }
        let goes_on = || {
            !queued.contains(&row.id)
                && limits::goes_on_within(row, RESET_WITHIN, now)
                && !workflows::owns(&row.id, cx)
                && accounts.can_ask(row.settings.provider, connection, cx)
        };
        // Its own replies, one being started among them, and what is queued behind them.
        if row.running().is_some() || goes_on() {
            chats.insert(row.id.clone());
        }
    }
    Waiting {
        chats: chats.len(),
        workflows: workflows::driven(cx),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_counts_down_once_no_work_is_left() {
        let now = Instant::now();
        assert_eq!(State::Watching.next(true, now), State::Watching);
        let counting = State::Watching.next(false, now);
        let until = now + COUNTDOWN;
        assert_eq!(counting, State::Counting { until });
        // The countdown keeps its end while nothing changes, and a reply that begins ends it.
        let later = now + Duration::from_secs(5);
        assert_eq!(counting.next(false, later), counting);
        assert_eq!(counting.next(true, later), State::Watching);
        for stays in [State::Off, State::Shutting { asked: false }] {
            assert_eq!(stays.next(false, now), stays);
            assert_eq!(stays.next(true, now), stays);
        }
    }

    #[test]
    fn it_says_what_it_waits_for() {
        let text = |chats: usize, workflows: usize| Waiting { chats, workflows }.text();
        assert_eq!(text(0, 0), None);
        assert_eq!(text(1, 0).as_deref(), Some("Waiting for 1 chat"));
        assert_eq!(text(0, 1).as_deref(), Some("Waiting for 1 workflow"));
        assert_eq!(
            text(2, 2).as_deref(),
            Some("Waiting for 2 chats and 2 workflows")
        );
        let now = Instant::now();
        let left = |ms: u64| time_left(now + Duration::from_millis(ms), now);
        assert_eq!(left(60_000), "1:00");
        assert_eq!(left(42_300), "0:43");
        assert_eq!(left(1), "0:01");
        assert_eq!(time_left(now, now + Duration::from_secs(5)), "0:00");
    }
}
