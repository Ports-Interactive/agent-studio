//! Restarting the computer: every chat that works here saves where it stands and ends its reply first (the
//! core's restart.rs has each hear so, and says how far it is). Once all are ready it counts down for a
//! moment, then saves what the window holds and has the core restart the computer. That looks at the chats
//! once more, so that none that works again by then is cut off. Cancel ends it at any moment before that, and
//! what a user says before the core has it on its way is done once it has. Where anything written here could
//! not be saved it does not come by itself any more: its user is told, and has it come or not.
use super::{dialog::Restarting, tell};
use crate::{
    composer,
    format::Millis,
    kit::{El, el, icon},
    model::{
        HasModel,
        computer::{self, Step},
        started,
    },
};
use gpui_kit::{App, AppContext as _, Context, Entity, Global, SharedString, Subscription, Task};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

/// How long it counts down once every chat is ready.
const COUNTDOWN: Duration = Duration::from_secs(3);
const COUNT_EVERY: Duration = Duration::from_millis(250);
/// How long after the core took it up the window may yet hear how its chats stand.
const HEARS_WITHIN: Duration = Duration::from_secs(5);

/// What its user said before the core had it on its way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    Cancel,
    Now,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Off,
    /// The core was asked for it, and has yet to say how its chats stand.
    Opening(Option<Said>),
    /// Some chat is not ready.
    Waiting,
    Counting {
        until: Instant,
    },
    /// What the window holds is saved first.
    Saving,
    /// The computer restarts: nothing calls it off any more.
    Restarting,
    /// It was called off here, and the core has yet to say so. `again` where its user wants another.
    Ending {
        again: bool,
    },
}

#[derive(Default)]
pub struct Restart {
    state: State,
    /// The chats as they came to be waited for, each with the step it is at and since when.
    steps: Vec<(SharedString, Step, Millis)>,
    /// Something went wrong as it was to come by itself: from then on its user says when.
    held: bool,
    /// They were told that something they wrote could not be saved, and would be lost.
    warned: bool,
    /// Hears whether the core took it up, the last time it was asked.
    opening: Option<Task<()>>,
    counting: Option<Task<()>>,
    _follows: Option<Subscription>,
}

struct Shared(Entity<Restart>);

impl Global for Shared {}

/// The app's one restart, whichever window shows it.
pub fn restart(cx: &mut App) -> Entity<Restart> {
    if let Some(Shared(restart)) = cx.try_global::<Shared>() {
        return restart.clone();
    }
    let computer = cx.model().computer.clone();
    let restart = cx.new(|cx| Restart {
        _follows: Some(cx.observe(&computer, |own: &mut Restart, _, cx| own.look(cx))),
        ..Restart::default()
    });
    cx.set_global(Shared(restart.clone()));
    // One may be on its way already.
    restart.update(cx, |own, cx| own.look(cx));
    restart
}

/// The chats that work, each with those that work for it: the topmost chat that started them.
pub(super) fn rows(
    going: &computer::Restart,
    cx: &App,
) -> BTreeMap<SharedString, Vec<SharedString>> {
    let workspace = cx.model().workspace.read(cx);
    let mut rows: BTreeMap<SharedString, Vec<SharedString>> = BTreeMap::new();
    for id in going.chats.keys() {
        let mut top = id.clone();
        let mut seen = vec![top.clone()];
        while let Some(starter) = workspace
            .row(&top)
            .and_then(|row| started::starter(row))
            .filter(|starter| !seen.contains(starter) && workspace.row(starter).is_some())
        {
            top = starter.clone();
            seen.push(top.clone());
        }
        rows.entry(top).or_default().push(id.clone());
    }
    rows
}

/// How many chats are not ready, and how many there are.
pub(super) fn counted(going: &computer::Restart, cx: &App) -> (usize, usize) {
    let rows = rows(going, cx);
    let ready = |id: &SharedString| going.chats.get(id).is_none_or(|step| step.is_ready());
    let left = rows.values().filter(|chats| !chats.iter().all(ready));
    (left.count(), rows.len())
}

/// How a restart on its way stands, in a sentence.
pub fn says(going: &computer::Restart, cx: &App) -> String {
    match counted(going, cx).0 {
        _ if going.now => "The computer restarts.".into(),
        0 => "Every chat is ready.".into(),
        1 => "Once one more chat is ready.".into(),
        left => format!("Once {left} more chats are ready."),
    }
}

/// The button in the sidebar that leads back to a restart on its way, whose dialog can be closed without
/// calling it off.
pub fn coming(cx: &mut App) -> Option<El> {
    let going = cx.model().computer.read(cx).restart()?.clone();
    let says = says(&going, cx);
    let label = match going.now {
        true => "Restarting…",
        false => "Restarts soon",
    };
    let button = el("button.restart")
        .key("sidebar-restart")
        .says(label)
        .title(SharedString::from(says))
        .disabled(going.now)
        .child(icon("refresh-cw", 14.))
        .child(label);
    Some(button.press(|_, _, cx| ask_to_restart(cx)))
}

/// Has the computer restart once every chat saved where it stands, and shows how far they are.
pub fn ask_to_restart(cx: &mut App) {
    let watch = restart(cx);
    watch.update(cx, |own, cx| own.open(cx));
    show(&watch, cx);
}

/// Which restart is on its way, as the core tells: every step names the one it means, since another may be
/// by the time the core hears of it.
fn number(cx: &App) -> Option<u64> {
    let computer = cx.model().computer.read(cx);
    computer.restart().map(|going| going.number)
}

/// Asks the core for a step of it. What it answers to `now` is whether the computer restarts, to `cancel`
/// whether it was called off, and to any other nothing of use.
fn asks(request: Value, cx: &App) -> futures::future::BoxFuture<'static, Result<bool, String>> {
    let client = cx.model().client.clone();
    client.call::<bool>("restart_computer", json!({ "request": request }))
}

fn show(watch: &Entity<Restart>, cx: &mut App) {
    let nav = cx.model().nav.clone();
    if nav.read(cx).is_open(Restarting::NAME) {
        return;
    }
    let view = cx.new(|cx| Restarting::new(watch, cx));
    nav.update(cx, |nav, cx| nav.open(Restarting::NAME, view, cx));
}

pub(super) fn hide(cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.close(Restarting::NAME, cx));
}

impl Restart {
    pub fn state(&self) -> State {
        self.state
    }

    /// Whether it was called off here and the core has yet to say so.
    pub(super) fn is_called_off(&self) -> bool {
        matches!(self.state, State::Ending { .. })
    }

    /// Since when the chat `id` is at the step it is at.
    pub(super) fn since(&self, id: &str) -> Option<Millis> {
        let mut steps = self.steps.iter();
        steps.find(|own| own.0 == id).map(|own| own.2)
    }

    /// The rows in the order their chats came, so that none moves as others get ready.
    pub(super) fn ordered(
        &self,
        rows: BTreeMap<SharedString, Vec<SharedString>>,
    ) -> Vec<(SharedString, Vec<SharedString>)> {
        let place = |id: &SharedString| self.steps.iter().position(|own| own.0 == *id);
        let mut rows: Vec<_> = rows.into_iter().collect();
        rows.sort_by_key(|(_, chats)| chats.iter().filter_map(place).min());
        rows
    }

    /// Takes in how far each chat is.
    fn steps(&mut self, going: Option<&computer::Restart>, cx: &App) {
        let Some(going) = going else {
            return self.steps.clear();
        };
        let now = cx.now();
        for (id, step) in &going.chats {
            match self.steps.iter_mut().find(|own| own.0 == *id) {
                Some(own) if own.1 == *step => {}
                Some(own) => (own.1, own.2) = (*step, now),
                None => self.steps.push((id.clone(), *step, now)),
            }
        }
    }

    /// Has the core take it up, unless it is on its way.
    fn open(&mut self, cx: &mut Context<Self>) {
        match self.state {
            State::Off => {}
            // Its user wants it after all.
            State::Opening(Some(Said::Cancel)) => self.state = State::Opening(None),
            State::Ending { .. } => self.state = State::Ending { again: true },
            _ => return,
        }
        cx.notify();
        if self.state != State::Off {
            return;
        }
        self.state = State::Opening(None);
        let begun = asks(json!({ "op": "begin" }), cx);
        self.opening = Some(cx.spawn(async move |this, cx| {
            let begun = begun.await;
            if begun.is_ok() {
                // It told of it before it answered.
                cx.background_executor().timer(HEARS_WITHIN).await;
            }
            let _ = this.update(cx, |own, cx| {
                if matches!(own.state, State::Opening(_)) {
                    own.state = State::Off;
                    cx.defer(hide);
                    cx.notify();
                }
                if let Err(error) = begun {
                    cx.defer(move |cx| tell(error, cx));
                }
            });
        }));
    }

    /// Goes by what the core tells of the chats.
    fn look(&mut self, cx: &mut Context<Self>) {
        let going = cx.model().computer.read(cx).restart().cloned();
        self.steps(going.as_ref(), cx);
        if going.is_none() {
            (self.held, self.warned) = (false, false);
        }
        let next = match (going, self.state) {
            // The core has yet to have it on its way.
            (None, State::Opening(_)) => return cx.notify(),
            (None, State::Ending { again: true }) => {
                self.state = State::Off;
                return self.open(cx);
            }
            (None, _) => State::Off,
            (Some(going), _) if going.now => State::Restarting,
            (Some(_), State::Opening(Some(Said::Cancel))) => return self.calls_off(cx),
            (Some(_), State::Opening(Some(Said::Now))) => return self.comes(true, cx),
            (Some(_), State::Saving | State::Ending { .. }) => return cx.notify(),
            // It did not come after all, of which its user hears why: from then on they say when.
            (Some(_), State::Restarting) => {
                self.held = true;
                State::Waiting
            }
            (Some(going), state) => match (going.is_ready() && !self.held, state) {
                (false, _) => State::Waiting,
                (true, State::Counting { .. }) => return cx.notify(),
                (true, _) => State::Counting {
                    until: cx.background_executor().now() + COUNTDOWN,
                },
            },
        };
        if next == self.state {
            return cx.notify();
        }
        self.state = next;
        self.counting = None;
        match next {
            // It is over, or was called off elsewhere.
            State::Off => cx.defer(hide),
            State::Counting { .. } => {
                // Whoever hid it sees that it comes.
                let own = cx.entity();
                cx.defer(move |cx| show(&own, cx));
                self.count(cx);
            }
            _ => {}
        }
        cx.notify();
    }

    fn count(&mut self, cx: &mut Context<Self>) {
        self.counting = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(COUNT_EVERY).await;
                let over = this.update(cx, |own, cx| {
                    let State::Counting { until } = own.state else {
                        return true;
                    };
                    cx.notify();
                    let over = cx.background_executor().now() >= until;
                    if over {
                        own.comes(false, cx);
                    }
                    over
                });
                if over.unwrap_or(true) {
                    return;
                }
            }
        }));
    }

    /// Waits for the chat `id` no longer, whose reply `run` shows that it is at `step`: the restart cuts that one
    /// off there.
    pub fn skip(
        &mut self,
        id: &SharedString,
        run: Option<&SharedString>,
        step: Step,
        cx: &mut Context<Self>,
    ) {
        let Some(number) = number(cx) else { return };
        let chats = json!({ id.as_ref(): { "run": run, "step": step } });
        let skipped = asks(
            json!({ "op": "skip", "number": number, "chats": chats }),
            cx,
        );
        cx.background_spawn(async move {
            let _ = skipped.await;
        })
        .detach();
    }

    /// Calls it off: the chats that had saved go on.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        match self.state {
            State::Opening(_) => self.state = State::Opening(Some(Said::Cancel)),
            State::Waiting | State::Counting { .. } | State::Saving => self.calls_off(cx),
            // Another was wanted, and is no more.
            State::Ending { .. } => self.state = State::Ending { again: false },
            State::Off | State::Restarting => return,
        }
        cx.defer(hide);
        cx.notify();
    }

    /// Has the core call it off, and says so once it has: it may be too late for that.
    fn calls_off(&mut self, cx: &mut Context<Self>) {
        self.state = State::Ending { again: false };
        self.counting = None;
        cx.notify();
        let ended = asks(json!({ "op": "cancel", "number": number(cx) }), cx);
        cx.spawn(async move |this, cx| {
            let ended = ended.await;
            let _ = this.update(cx, |own, cx| {
                if ended == Ok(true) {
                    // Unless its user wants it again already.
                    if matches!(own.state, State::Off | State::Ending { again: false }) {
                        cx.defer(|cx| tell("The computer stays on.", cx));
                    }
                    return;
                }
                if matches!(own.state, State::Ending { .. }) {
                    own.state = State::Waiting;
                    own.look(cx);
                }
                if own.state != State::Off {
                    let own = cx.entity();
                    cx.defer(move |cx| show(&own, cx));
                }
                if let Err(error) = ended {
                    cx.defer(move |cx| tell(error, cx));
                }
            });
        })
        .detach();
    }

    /// Restarts the computer without waiting any longer, as its user says.
    pub fn now(&mut self, cx: &mut Context<Self>) {
        match self.state {
            State::Opening(_) => self.state = State::Opening(Some(Said::Now)),
            State::Waiting | State::Counting { .. } => self.comes(true, cx),
            _ => return,
        }
        cx.notify();
    }

    /// Saves what the window holds and restarts the computer: by itself, where no chat works again by then, or
    /// `forced`, whatever they do.
    fn comes(&mut self, forced: bool, cx: &mut Context<Self>) {
        let asked = number(cx);
        self.state = State::Saving;
        self.counting = None;
        cx.notify();
        let chats = cx.model().workspace.read(cx).saved();
        let drafts = composer::saved(cx);
        cx.spawn(async move |this, cx| {
            drafts.await;
            chats.await;
            let went = this.update(cx, |own, cx| {
                // Called off as it saved, after which another may do so by now.
                if own.state != State::Saving || number(cx) != asked {
                    return None;
                }
                let trouble = cx.model().workspace.read(cx).trouble.clone();
                Some(match trouble.or_else(|| composer::unsaved(cx)) {
                    // It would be lost with the restart, which its user may want all the same.
                    Some(why) if !(forced && own.warned) => {
                        own.warned = true;
                        Err(why.to_string())
                    }
                    _ => {
                        let now = json!({ "op": "now", "number": asked, "forced": forced });
                        Ok(asks(now, cx))
                    }
                })
            });
            let went = match went {
                Ok(Some(Ok(asked))) => asked.await,
                Ok(Some(Err(why))) => Err(why),
                Ok(None) | Err(_) => return,
            };
            let _ = this.update(cx, |own, cx| {
                // What became of one that is over says nothing of the next.
                if number(cx).is_some() && number(cx) != asked {
                    return;
                }
                let failed = match went {
                    Ok(true) => return,
                    // A chat works again, which is waited for, or it was called off meanwhile.
                    Ok(false) => None,
                    Err(why) => Some(why),
                };
                own.held |= failed.is_some();
                if matches!(own.state, State::Saving | State::Restarting) {
                    own.state = State::Waiting;
                }
                own.look(cx);
                if let Some(why) = failed {
                    cx.defer(move |cx| tell(why, cx));
                }
            });
        })
        .detach();
    }
}
