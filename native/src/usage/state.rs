//! What the window keeps of the accounts' use for as long as it runs, whatever it shows
//! (src/routes/+page.svelte): how much of each limit every chat and reply used, worked out off the
//! window's thread; the readings this device keeps between two starts; and the readings asked for as
//! a reply ends and once a chat got its title, which both used the account.
#[cfg(test)]
mod measures;
#[cfg(test)]
mod tests;

use super::{
    cost::{
        choices::Choices,
        facts::{self, Facts},
    },
    estimate::{AccountKeys, Estimate, Estimator, Live, records::Records},
    kept::{self, Shown},
    limits::{Shows, Slot, visible_limits},
};
use crate::{
    format::Millis,
    model::{
        Clock, Event, HasModel, Model, Provider, ReplyTold, Told, Workspace,
        accounts::{Reading, UsageKey},
    },
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Global, KeystrokeEvent, SharedString, Subscription, Task,
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

/// How far apart two estimates begin.
const EVERY: Duration = Duration::from_secs(5);
/// How long after a reading came it is kept, with those that come meanwhile.
const KEPT_AFTER: Duration = Duration::from_secs(1);
/// How often a report that shows is worked out again: replies run and the hour goes on without
/// anything new to read.
const MINUTE: Duration = Duration::from_secs(60);
/// How often what tells the age of a reading is drawn again.
const AGES: Duration = Duration::from_secs(15);

/// What the estimates and the cost report are worked out from.
#[derive(Default)]
struct Source {
    /// The replies of every chat, in the workspace's order.
    chats: Vec<Records>,
    keys: AccountKeys,
    /// The readings the window holds, newer than any reply's.
    live: Vec<Live>,
}

impl Source {
    fn read(model: &Model, cx: &App) -> Self {
        let workspace = model.workspace.read(cx);
        let chats = workspace.rows().map(|row| {
            let runs = row.running().and_then(|_| workspace.held(&row.id));
            match runs {
                // What its running reply told since the lists last heard of it.
                Some(chat) => chat.read(cx).spent(),
                None => row.spent.clone(),
            }
        });
        let mut readings: Vec<_> = model.accounts.read(cx).readings().collect();
        readings
            .sort_by_key(|(key, _)| (key.provider.id(), key.connection.clone(), key.model.clone()));
        let live = readings
            .into_iter()
            .filter_map(|(_, held)| Live::of(held.value.as_ref()?));
        Self {
            chats: chats.collect(),
            keys: AccountKeys::new(&workspace.settings().fleet),
            live: live.collect(),
        }
    }

    /// Whether both say the same: a chat's records are made anew once a reply told something.
    fn is(&self, other: &Self) -> bool {
        self.chats.len() == other.chats.len()
            && self
                .chats
                .iter()
                .zip(&other.chats)
                .all(|(one, other)| Arc::ptr_eq(one, other))
            && self.keys == other.keys
            && self.live == other.live
    }
}

/// What the cost report adds up, and the moment it was worked out at.
pub struct Costs {
    pub facts: Facts,
    pub now: Millis,
}

/// One round of working them out.
struct Work {
    source: Arc<Source>,
    estimator: Estimator,
    estimates: bool,
    costs: bool,
    now: Millis,
}

struct Done {
    estimator: Estimator,
    estimate: Option<Estimate>,
    costs: Option<Costs>,
}

impl Work {
    fn run(mut self) -> Done {
        let Source { chats, keys, live } = &*self.source;
        let estimator = &mut self.estimator;
        let seconds = self.now as f64 / 1000.;
        let estimate = self
            .estimates
            .then(|| estimator.estimate(chats, keys, live, seconds));
        let costs = self.costs.then(|| Costs {
            facts: facts::facts(estimator, chats, keys, live, self.now),
            now: self.now,
        });
        Done {
            estimator: self.estimator,
            estimate,
            costs,
        }
    }
}

pub struct Usage {
    model: Model,
    source: Arc<Source>,
    estimate: Arc<Estimate>,
    costs: Option<Arc<Costs>>,
    /// How many estimates were worked out.
    version: u64,
    /// What is kept from one estimate to the next, which the round under way holds.
    estimator: Option<Estimator>,
    began: Option<Instant>,
    working: Option<Task<()>>,
    /// Something changed since the last round began.
    changed: bool,
    /// Cost reports that show now, each worked out again every minute.
    reports: usize,
    minutes: Option<Task<()>>,
    /// What the reader of the cost report chose.
    pub choices: Choices,
    /// The kinds of limit each account showed, which only its readings change.
    shown: Rc<RefCell<Shown>>,
    keeping: Option<Task<()>>,
    /// Chats whose title is being made.
    untitled: HashSet<SharedString>,
    /// The details of the panel under the composer show, whatever chat does.
    pub open: bool,
    /// Closes them with Escape while they show.
    escape: Option<Subscription>,
}

/// What usage holds, and beside it what more shows of than its estimates, which change all the time: a
/// card that tells the time of a reading is not drawn again for those.
struct State {
    usage: Entity<Usage>,
    /// The workspace it was made for.
    of: Entity<Workspace>,
    ages: Entity<Clock>,
    resets: Entity<Resets>,
    shown: Rc<RefCell<Shown>>,
}

impl Global for State {}

/// Resets asked for whose outcome is not known, by connection: asked again, each is the same.
#[derive(Default)]
struct Resets(HashMap<SharedString, String>);

/// It, made as it is first asked for.
pub fn state(cx: &mut App) -> Entity<Usage> {
    held(cx).unwrap_or_else(|| {
        let usage = Usage::new(cx);
        let ages = cx.model().clock.read(cx).paced(AGES);
        let state = State {
            usage: usage.clone(),
            of: cx.model().workspace.clone(),
            ages: cx.new(|_| ages),
            resets: cx.new(|_| Resets::default()),
            shown: usage.read(cx).shown.clone(),
        };
        cx.set_global(state);
        usage
    })
}

/// It, where it was made for this model.
pub fn held(cx: &App) -> Option<Entity<Usage>> {
    let state = cx.try_global::<State>()?;
    (state.of == cx.model().workspace).then(|| state.usage.clone())
}

/// The time now, for what tells of readings, which age in minutes.
pub fn now(cx: &mut App) -> Millis {
    state(cx);
    let ages = cx.global::<State>().ages.clone();
    Clock::read(&ages, cx)
}

/// The kinds of limit the account `connection` showed here last, where that is known. They change with
/// its readings alone, by which whoever shows it is told.
pub fn expected(provider: Provider, connection: &SharedString, cx: &App) -> Option<Vec<Slot>> {
    held(cx)?;
    let shown = cx.try_global::<State>()?.shown.borrow();
    shown.expected(provider, connection)
}

fn resets(cx: &mut App) -> Entity<Resets> {
    state(cx);
    cx.global::<State>().resets.clone()
}

/// What names the reset of an account that is under way or is asked for now.
pub fn attempt(connection: &SharedString, cx: &mut App) -> String {
    resets(cx).update(cx, |Resets(asked), cx| {
        cx.notify();
        let attempt = asked.entry(connection.clone());
        let new = || crate::model::new_id().to_string();
        attempt.or_insert_with(new).clone()
    })
}

pub fn has_attempt(connection: &str, cx: &mut App) -> bool {
    resets(cx).read(cx).0.contains_key(connection)
}

/// The outcome of an account's reset is known.
pub fn settled(connection: &str, cx: &mut App) {
    resets(cx).update(cx, |Resets(asked), cx| {
        asked.remove(connection);
        cx.notify();
    });
}

impl Usage {
    fn new(cx: &mut App) -> Entity<Self> {
        let model = cx.model().clone();
        cx.new(|cx: &mut Context<Self>| {
            cx.subscribe(&model.workspace, |usage, _, told, cx| usage.told(told, cx))
                .detach();
            cx.subscribe(&model.accounts, |usage, _, reading, cx| {
                usage.read(reading, cx);
            })
            .detach();
            cx.subscribe(&model.replies, |usage, _, told, cx| usage.replied(told, cx))
                .detach();
            let mut usage = Self {
                source: Arc::default(),
                estimate: Arc::default(),
                costs: None,
                version: 0,
                estimator: None,
                began: None,
                working: None,
                changed: false,
                reports: 0,
                minutes: None,
                choices: Choices::default(),
                shown: Rc::default(),
                keeping: None,
                untitled: HashSet::new(),
                open: false,
                escape: None,
                model,
            };
            if usage.model.workspace.read(cx).is_ready() {
                usage.opened(cx);
            }
            usage
        })
    }

    /// How much of each limit every chat and reply used, as last worked out.
    pub fn estimate(&self) -> &Estimate {
        &self.estimate
    }

    /// What the cost report shows, once it was worked out for one that shows.
    pub fn costs(&self) -> Option<&Arc<Costs>> {
        self.costs.as_ref()
    }

    fn told(&mut self, told: &Told, cx: &mut Context<Self>) {
        match told {
            Told::Opened => self.opened(cx),
            Told::Taken(chats) => {
                self.titled(chats, cx);
                self.estimate_soon(cx);
            }
            Told::Removed(chats) => {
                self.untitled.retain(|chat| !chats.contains(chat));
                self.estimate_soon(cx);
            }
            Told::Settings => self.estimate_soon(cx),
            Told::Read(_) => {}
        }
    }

    /// The chats can be read: what this device kept stands until each account is read again.
    fn opened(&mut self, cx: &mut Context<Self>) {
        let device = self.model.device.read(cx);
        self.shown.replace(Shown::read(device.get(kept::SHOWN)));
        let workspace = self.model.workspace.read(cx);
        let kept = kept::readings(device.get(kept::READINGS), &workspace.settings().fleet);
        let untitled = workspace.rows().filter(|row| is_untitled(row));
        self.untitled = untitled.map(|row| row.id.clone()).collect();
        self.model.accounts.update(cx, |accounts, cx| {
            for (key, reading) in kept {
                accounts.take_kept(key, reading, cx);
            }
        });
        self.estimate_soon(cx);
    }

    /// A reading of an account came.
    fn read(&mut self, reading: &Reading, cx: &mut Context<Self>) {
        self.keep_soon(cx);
        self.estimate_soon(cx);
        let key = &reading.key;
        let Some(connection) = key.connection.as_ref() else {
            return;
        };
        if !reading.whole || !key.model.is_empty() {
            return;
        }
        let snapshot = self.model.accounts.read(cx).usage(key).value;
        let Some(snapshot) = snapshot.filter(|snapshot| !snapshot.partial) else {
            return;
        };
        let shows = Shows {
            provider: key.provider,
            ..Shows::default()
        };
        let limits = visible_limits(Some(&snapshot), shows);
        let limits: Vec<Slot> = limits.iter().map(Slot::of).collect();
        let fleet = &self.model.workspace.read(cx).settings().fleet;
        let mut shown = self.shown.borrow_mut();
        if shown.remember(key.provider, connection, limits, fleet) {
            let shown = shown.text();
            let device = self.model.device.clone();
            device.update(cx, |device, cx| device.set(kept::SHOWN, Some(shown), cx));
        }
    }

    fn keep_soon(&mut self, cx: &mut Context<Self>) {
        if self.keeping.is_some() {
            return;
        }
        self.keeping = Some(cx.spawn(async move |usage, cx| {
            cx.background_executor().timer(KEPT_AFTER).await;
            let _ = usage.update(cx, |usage, cx| {
                usage.keeping = None;
                let accounts = usage.model.accounts.read(cx);
                let readings = accounts.readings();
                let readings = readings.filter_map(|(key, held)| Some((key, held.value.as_ref()?)));
                let fleet = &usage.model.workspace.read(cx).settings().fleet;
                let kept = kept::text(readings, fleet);
                let device = usage.model.device.clone();
                device.update(cx, |device, cx| device.set(kept::READINGS, kept, cx));
            });
        }));
    }

    /// A chat's title was made with its account, whose limits moved.
    fn titled(&mut self, chats: &[SharedString], cx: &mut Context<Self>) {
        for id in chats {
            let Some(row) = self.model.workspace.read(cx).row(id) else {
                continue;
            };
            if is_untitled(row) {
                self.untitled.insert(id.clone());
                continue;
            }
            let made = row.title_status.as_deref() == Some("generated");
            let key = UsageKey::of(&row.settings);
            if self.untitled.remove(id) && made {
                self.read_again(&key, cx);
            }
        }
    }

    fn replied(&mut self, told: &ReplyTold, cx: &mut Context<Self>) {
        match told {
            ReplyTold::Began { .. } => {}
            ReplyTold::Heard { events, .. } => {
                let told_use = |event: &Event| {
                    matches!(
                        event,
                        Event::Usage(_) | Event::AccountUsage(_) | Event::TimeSpent(_)
                    )
                };
                if events.iter().any(told_use) {
                    self.estimate_soon(cx);
                }
            }
            ReplyTold::Ended { chat, run, .. } => {
                let held = self.model.workspace.read(cx).held(chat);
                let key = held.map(|chat| {
                    let chat = chat.read(cx);
                    let mut messages = chat.messages.iter().rev();
                    let reply = messages
                        .find(|reply| reply.is_reply() && reply.run_id.as_ref() == Some(run));
                    let own = reply.and_then(|reply| reply.settings.as_deref());
                    UsageKey::of(own.unwrap_or(&chat.settings))
                });
                if let Some(key) = key {
                    self.read_again(&key, cx);
                }
                self.estimate_soon(cx);
            }
        }
    }

    fn read_again(&mut self, key: &UsageKey, cx: &mut Context<Self>) {
        let accounts = self.model.accounts.clone();
        accounts.update(cx, |accounts, cx| accounts.read_usage(key, true, cx));
    }

    /// Works the estimate out again soon: `EVERY` after the last one began, and one at a time.
    fn estimate_soon(&mut self, cx: &mut Context<Self>) {
        self.changed = true;
        if self.working.is_some() || !self.model.workspace.read(cx).is_ready() {
            return;
        }
        let now = cx.background_executor().now();
        let next = self.began.map_or(now, |began| began + EVERY);
        self.work(next.saturating_duration_since(now), cx);
    }

    fn work(&mut self, after: Duration, cx: &mut Context<Self>) {
        self.working = Some(cx.spawn(async move |usage, cx| {
            cx.background_executor().timer(after).await;
            let Ok(work) = usage.update(cx, |usage: &mut Self, cx| usage.begin(cx)) else {
                return;
            };
            let done = match work {
                Some(work) => Some(cx.background_spawn(async move { work.run() }).await),
                None => None,
            };
            let _ = usage.update(cx, |usage, cx| {
                usage.working = None;
                if let Some(done) = done {
                    usage.finish(done, cx);
                }
                if usage.changed {
                    usage.estimate_soon(cx);
                }
            });
        }));
    }

    /// What the next round works out, or none where nothing changed.
    fn begin(&mut self, cx: &mut Context<Self>) -> Option<Work> {
        self.changed = false;
        self.began = Some(cx.background_executor().now());
        let source = Source::read(&self.model, cx);
        let estimates = self.version == 0 || !source.is(&self.source);
        let costs = self.reports > 0;
        if !estimates && !costs {
            return None;
        }
        if estimates {
            self.source = Arc::new(source);
        }
        Some(Work {
            source: self.source.clone(),
            estimator: self.estimator.take().unwrap_or_default(),
            estimates,
            costs,
            now: self.model.clock.read(cx).now(),
        })
    }

    fn finish(&mut self, done: Done, cx: &mut Context<Self>) {
        self.estimator = Some(done.estimator);
        let mut old = None;
        if let Some(estimate) = done.estimate {
            old = Some(std::mem::replace(&mut self.estimate, Arc::new(estimate)));
            self.version += 1;
        }
        if self.reports > 0 && done.costs.is_some() {
            self.costs = done.costs.map(Arc::new);
        }
        // One of thousands of replies takes a while to let go of.
        cx.background_spawn(async move { drop(old) }).detach();
        cx.notify();
    }

    /// Shows or closes the details of the panel. Escape closes them too, unless something else took
    /// it.
    pub fn show(&mut self, open: bool, cx: &mut Context<Self>) {
        self.open = open;
        self.escape = open.then(|| {
            cx.observe_keystrokes(|usage: &mut Self, event: &KeystrokeEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    usage.show(false, cx);
                }
            })
        });
        cx.notify();
    }

    /// A cost report shows: it is worked out at once, and each minute until it is `closed`.
    pub fn reports(&mut self, cx: &mut Context<Self>) {
        self.reports += 1;
        self.changed = true;
        self.work(Duration::ZERO, cx);
        self.minutes = Some(cx.spawn(async move |usage, cx| {
            loop {
                cx.background_executor().timer(MINUTE).await;
                let again = usage.update(cx, |usage: &mut Self, cx| usage.estimate_soon(cx));
                if again.is_err() {
                    break;
                }
            }
        }));
    }

    /// A cost report shows no longer.
    pub fn closed(&mut self) {
        self.reports = self.reports.saturating_sub(1);
        if self.reports == 0 {
            self.costs = None;
            self.minutes = None;
        }
    }
}

fn is_untitled(row: &crate::model::Row) -> bool {
    row.title_status.as_deref() == Some("pending")
}
