//! What the app follows of its chats for as long as it runs, whichever window shows them: which wait
//! for the user (the badge on the app's icon), which finished while they looked elsewhere, what the
//! computer alerts about, which their Monitors keep at work, and when a usage limit lets go of one.
//! The sidebar draws from it, and a window built again finds it as it was.
use super::{
    alerts::{Kind, Notice, Tracker},
    faces::Compared,
    finished::Finished,
    state::lists,
    top,
};
use crate::{
    badge::Waiting,
    comparisons, composer,
    format::{self, Millis},
    model::{
        Clock, Event, HasModel, Model, ReplyTold, Row, Stamp, Status, Told, asks_the_user, limits,
        new_id,
        started::{self, Standing, Starters},
    },
    settings::{Tells, tells_of},
    workflows,
};
use gpui_kit::{App, AppContext as _, Context, Entity, Global, SharedString, Task};
use serde_json::json;
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

/// The least time between two looks at every chat, however fast replies report.
const LOOK_EVERY: Duration = Duration::from_millis(100);
/// How often a row says anew how long ago something was, which goes by minutes.
const MINUTES: Duration = Duration::from_secs(15);
/// How often the relay hears which chat the user reads, whose alerts their phone then leaves out.
const LEASE_EVERY: Duration = Duration::from_secs(5);

pub struct Watch {
    finished: Finished,
    alerts: Tracker,
    /// Each chat as it was last looked at: only those that changed since are looked at again, and those that
    /// something keeps at work now and did not then, or the other way round.
    looked: HashMap<SharedString, Stamp>,
    /// The number of the last change of a chat until then.
    looked_at: u64,
    /// The chats whose computer had yet to say then whether something does.
    awaited: HashSet<SharedString>,
    /// The chats a Monitor, or a chat they started, keeps at work though their reply ended.
    monitored: HashSet<SharedString>,
    /// The chats of other computers, by the last reply of theirs that this app saw complete.
    completed: HashMap<SharedString, SharedString>,
    /// The running replies whose agent called a question tool that has yet to say its question.
    asking: HashSet<SharedString>,
    /// The time by which rows say since when something is so.
    minutes: Entity<Clock>,
    pending: usize,
    /// All that waits for the user, told apart from the rest so that nothing else is drawn as it changes.
    waiting: Entity<Waiting>,
    /// They are about to be counted.
    counting: bool,
    /// The chat a window in front shows.
    reading: Option<SharedString>,
    /// The chats on screen, in front or not.
    shown: Vec<SharedString>,
    view: SharedString,
    revision: u64,
    /// A look that waits for its turn, and whether another was asked for since.
    looking: Option<Task<()>>,
    asked: bool,
    /// The next time something changes by itself: a limit lets go, an alert is due, a day begins.
    waking: Option<Task<()>>,
    wake_at: Option<Millis>,
    lease: Option<Task<()>>,
    /// When PowerShell was found not to start, once that was told of.
    hung: Option<Millis>,
}

struct Watching(Entity<Watch>);

impl Global for Watching {}

/// The app's watch over its chats, begun by whoever asks first.
pub fn watch(cx: &mut App) -> Entity<Watch> {
    if let Some(Watching(watch)) = cx.try_global::<Watching>() {
        return watch.clone();
    }
    let started = agent_studio_core::session::started().started_at as Millis;
    let watch = cx.new(|cx| Watch::new(started, cx));
    cx.set_global(Watching(watch.clone()));
    watch
}

/// The time now, for what is drawn by the minutes that passed: it is drawn again a few times in each.
pub fn minutes(cx: &mut App) -> Millis {
    let minutes = watch(cx).read(cx).minutes.clone();
    Clock::read(&minutes, cx)
}

/// Has the chats looked at and their lists drawn again: something told beside them changed, such as
/// which of them the workflows have started.
pub fn look_again(cx: &mut App) {
    watch(cx).update(cx, |watch, cx| watch.look_soon(cx));
    lists(cx).update(cx, |_, cx| cx.notify());
}

/// Has what is on screen read, where that is another though the window went nowhere: one run of a comparison shows by
/// itself in the place of all, or all of them again in its.
pub fn reads(cx: &mut App) {
    watch(cx).update(cx, |watch, cx| watch.reads(cx));
}

impl Watch {
    fn new(started: Millis, cx: &mut Context<Self>) -> Self {
        let Model {
            workspace,
            replies,
            accounts,
            background,
            flows,
            reservations,
            computer,
            nav,
            clock,
            ..
        } = cx.model().clone();
        // A picture's or a test's clock stands elsewhere than this app's start.
        let started = started.min(cx.now());
        cx.observe(&workspace, |watch, _, cx| watch.look_soon(cx))
            .detach();
        cx.observe(&accounts, |watch, _, cx| watch.look_soon(cx))
            .detach();
        cx.observe(&background, |watch, _, cx| watch.look_soon(cx))
            .detach();
        // What a run asks, and what a chat waits for, are nothing of a chat's own.
        cx.observe(&flows, |watch, _, cx| watch.count(cx)).detach();
        cx.observe(&reservations, |watch, _, cx| watch.count(cx))
            .detach();
        cx.observe(&computer, |watch, _, cx| {
            watch.count(cx);
            watch.hangs(cx);
        })
        .detach();
        cx.subscribe(&workspace, |watch, _, told, cx| match told {
            Told::Opened => watch.look(cx),
            Told::Taken(ids) => watch.taken(ids, cx),
            Told::Read(_) | Told::Settings | Told::Removed(_) => {}
        })
        .detach();
        cx.subscribe(&replies, |watch, _, told, cx| watch.heard(told, cx))
            .detach();
        cx.observe(&nav, |watch, _, cx| watch.follow_reader(cx))
            .detach();
        let mut watch = Self {
            finished: Finished::new(started),
            alerts: Tracker::new(started),
            looked: HashMap::new(),
            looked_at: 0,
            awaited: HashSet::new(),
            monitored: HashSet::new(),
            completed: HashMap::new(),
            asking: HashSet::new(),
            minutes: {
                let minutes = clock.read(cx).paced(MINUTES);
                cx.new(|_| minutes)
            },
            pending: 0,
            waiting: cx.new(|_| Waiting::default()),
            counting: false,
            reading: None,
            shown: on_screen(shown_chat(cx).as_ref(), cx),
            view: new_id(),
            revision: 0,
            looking: None,
            asked: false,
            waking: None,
            wake_at: None,
            lease: None,
            hung: None,
        };
        if workspace.read(cx).is_ready() {
            watch.look(cx);
        }
        watch
    }

    /// What is on screen is read, and what was until now, while the window is in front: behind another program, or
    /// away, it shows nobody anything.
    fn reads(&mut self, cx: &mut Context<Self>) {
        let model = cx.model().clone();
        let shown = on_screen(shown_chat(cx).as_ref(), cx);
        let left = std::mem::replace(&mut self.shown, shown.clone());
        if cx.active_window().is_none() {
            // One that was left unseen has its light from now on.
            if left != shown {
                self.count(cx);
            }
            return;
        }
        let (workspace, now) = (model.workspace.read(cx), cx.now());
        let mut were_marked = false;
        for row in left.iter().chain(&shown).filter_map(|id| workspace.row(id)) {
            were_marked |= self.finished.read(row, now);
        }
        if were_marked {
            self.count(cx);
            cx.notify();
        }
    }

    /// How many chats and runs need the user, as Now has it.
    pub fn pending(&self) -> usize {
        self.pending
    }

    /// All that waits for the user, by whether they have read it: what the app's icon tells of.
    pub fn waiting(&self) -> &Entity<Waiting> {
        &self.waiting
    }

    /// Whether the chat finished, or its agent told the user something, while they looked elsewhere: what its light
    /// tells of, which a chat on screen has none for.
    pub fn is_unread(&self, chat: &str) -> bool {
        self.has_news(chat) && !self.shown.iter().any(|shown| shown == chat)
    }

    /// The same of a chat on screen too, which its user may have left there for another program.
    pub fn has_news(&self, chat: &str) -> bool {
        self.finished.is_marked(chat)
    }

    /// Whether the last reply of `chat` ended, and what came of that is yet to be told.
    pub fn is_due(&self, chat: &Row, now: Millis) -> bool {
        self.finished.is_due(chat, now)
    }

    /// Has these chats finished while their reader looked elsewhere, for pictures and tests.
    #[cfg(any(test, feature = "pictures", feature = "checks"))]
    pub fn holds_unread(&mut self, chats: Vec<SharedString>, cx: &mut Context<Self>) {
        for chat in chats {
            self.finished.mark(chat);
        }
        cx.notify();
    }

    /// Whether a chat an agent started holds an answer to its user that they have not seen: what it
    /// did for its starter is that chat's to tell.
    pub fn answered_unseen(&self, chat: &Row, now: Millis) -> bool {
        self.is_unread(&chat.id)
            && !started::at_work(chat)
            && !limits::at_limit(chat, now)
            && !chat.is_told_by_starter()
    }

    /// The chats a Monitor, or a chat they started, keeps at work though their reply ended.
    pub fn monitored(&self) -> &HashSet<SharedString> {
        &self.monitored
    }

    /// Looks at every chat now, or soon where it just did.
    fn look_soon(&mut self, cx: &mut Context<Self>) {
        if self.looking.is_some() {
            self.asked = true;
            return;
        }
        self.look(cx);
        self.looking = Some(cx.spawn(async move |watch, cx| {
            loop {
                cx.background_executor().timer(LOOK_EVERY).await;
                let again = watch.update(cx, |watch, cx| {
                    let again = std::mem::take(&mut watch.asked);
                    if again {
                        watch.look(cx);
                    } else {
                        watch.looking = None;
                    }
                    again
                });
                if !again.unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        let model = cx.model().clone();
        let workspace = model.workspace.read(cx);
        if !workspace.is_ready() {
            return;
        }
        // However it came there, as a comparison another computer began does.
        self.reads(cx);
        let (workspace, now) = (model.workspace.read(cx), cx.now());
        let compared = Compared::new(&workspace.settings().comparisons);
        let monitored = kept_at_work(cx);
        let background = model.background.read(cx);
        // Whether a chat has finished is known once its computer said so.
        let kept = |id: &str| background.keeps(id).map(|_| monitored.contains(id));
        let shown = &self.shown;
        // What ends behind another program is news, on screen there or not.
        let in_front = cx.active_window().is_some();
        let is_open = |id: &str| in_front && shown.iter().any(|open| open == id);
        let awaited: HashSet<SharedString> = background.awaited().cloned().collect();
        let kept_then =
            |id: &str| (!self.awaited.contains(id)).then(|| self.monitored.contains(id));
        let either = (monitored.iter().chain(&self.monitored)).chain(&awaited);
        let either = either.chain(&self.awaited);
        let turned: HashSet<&SharedString> =
            either.filter(|id| kept_then(id) != kept(id)).collect();
        let all = workspace.all();
        let since = std::mem::replace(&mut self.looked_at, all.changes());
        let may_tell: Vec<&Row> = match turned.is_empty() {
            true => all.at_work_or_changed_since(since).collect(),
            false => all.iter().collect(),
        };
        let changed: Vec<&Row> = may_tell
            .into_iter()
            .filter(|row| {
                let known = self.looked.get(&row.id);
                if known.is_some_and(|stamp| row.is_as(stamp)) && !turned.contains(&row.id) {
                    // One that replies may have something to tell with the time alone.
                    return row.running().is_some();
                }
                self.looked.insert(row.id.clone(), row.stamp());
                true
            })
            .collect();
        let chats = || changed.iter().copied();
        let mut marks = self.finished.look(chats(), is_open, kept, now);
        let asking = &self.asking;
        let asks = |run: &str| asking.contains(run);
        let (notices, again) = self.alerts.look(chats(), kept, asks, now);
        if all.len() != self.looked.len() {
            let held = |id: &str| workspace.row(id).is_some();
            self.looked.retain(|id, _| held(id));
            marks |= self.finished.keep(held);
            self.alerts.keep(held);
        }
        // Alerts are for a computer someone sits at.
        let server = workspace.installation().and_then(|here| here.server) == Some(true);
        // Seldom is there one to tell of.
        let of_flows = match notices.is_empty() {
            true => HashSet::new(),
            false => {
                let rows = || workspace.rows();
                let hidden = rows().filter(|row| workflows::owns(&row.id, cx));
                let hidden = hidden.map(|row| row.id.clone()).collect();
                Starters::new(rows().map(|row| &**row.head())).with_theirs(hidden)
            }
        };
        let told: Vec<Notice> = notices
            .into_iter()
            .filter(|notice| {
                let what = match notice.kind {
                    Kind::Attention => Tells::Asks,
                    _ => Tells::Ends,
                };
                tells_of(what, cx)
            })
            .filter(|notice| !server && self.is_news(notice, &compared, &monitored, &of_flows, cx))
            .collect();
        for notice in told {
            let shown = model
                .client
                .call::<()>("desktop_notification", json!({ "notice": notice }));
            // The core keeps why one could not be shown, for Settings.
            cx.background_spawn(async move {
                let _ = shown.await;
            })
            .detach();
        }
        let changed = marks || monitored != self.monitored;
        (self.monitored, self.awaited) = (monitored, awaited);
        self.wake_next(again, cx);
        self.count(cx);
        if changed {
            cx.notify();
        }
    }

    /// Alerts a reader in another program that commands of their chats wait for PowerShell, which does not
    /// start, once for each time it stopped starting. In the window the chats say so.
    fn hangs(&mut self, cx: &mut Context<Self>) {
        let now = cx.model().computer.read(cx).now().clone();
        let powershell = &now.powershell;
        let (Some(since), Some(chat)) = (powershell.since, powershell.chats.keys().next()) else {
            return;
        };
        if self.hung.replace(since) == Some(since)
            || cx.active_window().is_some()
            || !tells_of(Tells::Asks, cx)
        {
            return;
        }
        let tag = format!("powershell:{since}");
        let notice = json!({ "kind": "powershell", "conversationId": chat, "tag": tag });
        let client = cx.model().client.clone();
        let shown = client.call::<()>("desktop_notification", json!({ "notice": notice }));
        cx.background_spawn(async move {
            let _ = shown.await;
        })
        .detach();
    }

    /// Counts what waits for the user once this is done with, since the lights that say it are told from here.
    fn count(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.counting, true) {
            return;
        }
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            let (pending, waiting) = top::counted(cx);
            let _ = this.update(cx, |watch, cx| {
                watch.counting = false;
                if std::mem::replace(&mut watch.pending, pending) != pending {
                    cx.notify();
                }
                watch.waiting.update(cx, |own, cx| {
                    if std::mem::replace(own, waiting) != waiting {
                        cx.notify();
                    }
                });
            });
        });
    }

    /// Whether an alert tells the user something they do not see already. `of_flows` names the chats
    /// of workflows and those their agents started.
    fn is_news(
        &self,
        notice: &Notice,
        compared: &Compared,
        monitored: &HashSet<SharedString>,
        of_flows: &HashSet<SharedString>,
        cx: &App,
    ) -> bool {
        let model = cx.model();
        let workspace = model.workspace.read(cx);
        let find = |id: &str| workspace.row(id);
        let chat = &notice.conversation_id;
        // The runs of a comparison are read together.
        if let Some(reading) = &self.reading
            && comparisons::on_screen_with(reading, cx).contains(chat)
        {
            return false;
        }
        if of_flows.contains(chat) {
            // A workflow's chats end quietly, and so do those they started. Those of its runs ask
            // nothing of their own, their orchestrator's among them: the run alerts for what
            // matters. Its assistant's questions are the user's.
            return notice.kind == Kind::Attention && !workflows::isolates(chat, cx);
        }
        if notice.kind == Kind::Attention {
            return true;
        }
        // A chat that did its work for another chat's agent is that chat's news, and the runs of a
        // comparison end quietly but for the last.
        let for_agent = find(chat).is_some_and(|chat| started::works_for_agent(chat, &notice.run));
        let quiet = compared.quiet(chat, |run| monitored.contains(run), find);
        !for_agent && !quiet
    }

    /// The app saved these chats otherwise than this app held them, as a sync does. One whose reply
    /// another computer completed waits for that computer's word on its Monitors, which it tells
    /// after its chats.
    fn taken(&mut self, ids: &[SharedString], cx: &mut Context<Self>) {
        let model = cx.model().clone();
        let workspace = model.workspace.read(cx);
        let mut waits = Vec::new();
        for row in ids.iter().filter_map(|id| workspace.row(id)) {
            let reply = row
                .latest_reply()
                .filter(|reply| reply.status == Status::Complete);
            let Some(run) = reply.and_then(|reply| reply.run_id.clone()) else {
                continue;
            };
            let connection = reply
                .and_then(|reply| reply.settings.as_ref()?.connection_id.clone())
                .or_else(|| row.settings.connection_id.clone());
            if workspace.runs_here(connection.as_deref()) {
                continue;
            }
            if self.completed.insert(row.id.clone(), run.clone()) != Some(run) {
                waits.push(row.id.clone());
            }
        }
        if waits.is_empty() {
            return;
        }
        let background = model.background.clone();
        background.update(cx, |background, cx| {
            for chat in waits {
                background.await_word(chat, cx);
            }
        });
        let accounts = model.accounts.clone();
        let asked = accounts.update(cx, |accounts, cx| accounts.look_at_peers(cx));
        cx.spawn(async move |_, cx| {
            if asked.await {
                background.update(cx, |background, cx| background.heard(cx));
            }
        })
        .detach();
    }

    fn heard(&mut self, told: &ReplyTold, cx: &mut Context<Self>) {
        match told {
            ReplyTold::Heard { run, events, .. } => {
                let asks = events.iter().any(|event| match event {
                    Event::Tool(tool) => tool.parent_id.is_none() && asks_the_user(&tool.name),
                    _ => false,
                });
                if asks && self.asking.insert(run.clone()) {
                    self.look_soon(cx);
                }
            }
            ReplyTold::Ended { run, .. } => {
                self.asking.remove(run);
            }
            ReplyTold::Began { .. } => {}
        }
    }

    /// Looks again once something changes by itself: an alert that waits for its question, a limit
    /// that lets go of a chat, or a day that begins, which History's headings are named from.
    fn wake_next(&mut self, again: Option<Millis>, cx: &mut Context<Self>) {
        let model = cx.model().clone();
        let now = cx.now();
        let workspace = model.workspace.read(cx);
        let ends = workspace.all().limited().flat_map(|row| {
            let held = limits::held_until(row).filter(|_| row.archived);
            [limits::limited_until(row), held]
        });
        let tomorrow = format::start_of_day(format::start_of_day(now) + 36 * 3_600_000);
        let next = ends
            .flatten()
            .chain([tomorrow])
            .chain(again.map(|again| now + again))
            .filter(|at| *at > now && *at != limits::FOREVER)
            .min();
        if next == self.wake_at && self.waking.is_some() {
            return;
        }
        self.wake_at = next;
        self.waking = next.map(|at| {
            let wait = Duration::from_millis((at - now) as u64);
            cx.spawn(async move |watch, cx| {
                cx.background_executor().timer(wait).await;
                let _ = watch.update(cx, |watch, cx| {
                    watch.waking = None;
                    watch.wake_at = None;
                    watch.look(cx);
                    // What the lists say of a limit or a day changed with the time alone.
                    cx.notify();
                });
            })
        });
    }

    /// Follows which chat the user reads: the one a window in front shows. Its alerts would tell
    /// nothing, here or on their phone.
    pub fn follow_reader(&mut self, cx: &mut Context<Self>) {
        self.reads(cx);
        let model = cx.model();
        let server = model
            .workspace
            .read(cx)
            .installation()
            .and_then(|here| here.server);
        let in_front = cx.active_window().is_some() && server != Some(true);
        let reading = shown_chat(cx).filter(|_| in_front);
        if reading == self.reading {
            return;
        }
        self.reading = reading;
        self.tell_relay(cx);
        self.lease = self.reading.is_some().then(|| {
            cx.spawn(async move |watch, cx| {
                loop {
                    cx.background_executor().timer(LEASE_EVERY).await;
                    if watch.update(cx, |watch, cx| watch.tell_relay(cx)).is_err() {
                        break;
                    }
                }
            })
        });
    }

    /// Tells the relay which chat is read here, for a few seconds: a lease that runs out by itself.
    fn tell_relay(&mut self, cx: &mut Context<Self>) {
        let model = cx.model().clone();
        // Without a relay nobody else is told.
        if model.accounts.read(cx).presence().is_empty() {
            return;
        }
        self.revision += 1;
        let view = json!({
            "viewId": self.view,
            "revision": self.revision,
            "conversationId": self.reading,
        });
        let asked = json!({ "method": "POST", "path": "v1/notification-view", "body": view });
        let told = model
            .client
            .call::<serde_json::Value>("relay_request", asked);
        cx.background_spawn(async move {
            let _ = told.await;
        })
        .detach();
    }
}

/// The chat the window shows, if any.
fn shown_chat(cx: &App) -> Option<SharedString> {
    cx.model().nav.read(cx).chat().cloned()
}

/// The chats that are read as the window shows `chat`: every run of a comparison that stands in its place.
fn on_screen(chat: Option<&SharedString>, cx: &App) -> Vec<SharedString> {
    chat.map(|chat| comparisons::on_screen_with(chat, cx))
        .unwrap_or_default()
}

/// The chats something keeps at work though their reply ended: a Monitor of theirs, here or on their
/// own computer, or a chat their agent started, or asked for something, that works for them or ended a
/// moment ago (`awaitingStarted`).
fn kept_at_work(cx: &App) -> HashSet<SharedString> {
    let model = cx.model();
    let workspace = model.workspace.read(cx);
    let mut kept = model.background.read(cx).kept();
    for row in workspace.all().started() {
        if let Some(starter) = started::starter(row)
            && !kept.contains(starter)
            && reports(row, cx)
            && workspace.row(starter).is_some_and(|row| may_wake(row, cx))
        {
            kept.insert(starter.clone());
        }
    }
    for (chat, others) in workflows::asked(cx) {
        let mut others = others.iter().filter_map(|id| workspace.row(id));
        if !kept.contains(chat)
            && others.any(answers)
            && workspace.row(chat).is_some_and(|row| may_wake(row, cx))
        {
            kept.insert(chat.clone());
        }
    }
    kept
}

/// Whether what a chat that was asked for something came to is told to who asked it: one its user stopped
/// brings nobody back.
fn answers(row: &Row) -> bool {
    !matches!(started::standing(row), Standing::Idle | Standing::Cancelled)
}

/// The chats with whose replies the agents of `chats` go on by themselves: those they started, and those they
/// asked for something.
pub(super) fn awaited<'a>(chats: &[SharedString], cx: &'a App) -> Vec<&'a Row> {
    let workspace = cx.model().workspace.read(cx);
    let of_it = |row: &&Row| started::starter(row).is_some_and(|by| chats.contains(by));
    let started = workspace.all().started().filter(of_it);
    let mut awaited: Vec<&Row> = started.filter(|row| reports(row, cx)).collect();
    let asked = workflows::asked(cx);
    let asked = chats.iter().filter_map(|chat| asked.get(chat)).flatten();
    for row in asked.filter_map(|id| workspace.row(id)) {
        if answers(row) && !awaited.iter().any(|own| own.id == row.id) {
            awaited.push(row);
        }
    }
    awaited
}

/// Whether the chat that started `row` is told of it by itself: of one at work for it, and of one that
/// ended until its agent has heard so (`ChatCalls.reports`). Nobody goes on over a chat the user
/// stopped.
fn reports(row: &Row, cx: &App) -> bool {
    match started::standing(row) {
        Standing::Working | Standing::Asking => started::works_for_starter(row, None),
        Standing::Complete | Standing::Error | Standing::Limited => {
            workflows::unheard(cx).contains_key(&row.id)
        }
        Standing::Idle | Standing::Cancelled => false,
    }
}

/// Whether a chat whose reply ended goes on by itself once a chat its agent started has ended
/// (`mayWake`): one in use that this computer runs, whose reply completed and whose account can answer
/// now. A chat of a workflow's run is the workflow's to send on, and one that was rewound waits for
/// its user.
fn may_wake(starter: &Row, cx: &App) -> bool {
    let connection = starter.settings.connection_id.as_deref();
    let last = starter.last();
    let completed = last.is_some_and(|last| last.is_reply() && last.status == Status::Complete);
    let driven = matches!(
        workflows::role(&starter.id, cx),
        Some(workflows::Role::Orchestrator(_))
    );
    completed
        && !starter.archived
        && starter.rewind.is_none()
        && !driven
        && !workflows::read_only(&starter.id, cx)
        && cx.model().workspace.read(cx).runs_here(connection)
        && composer::answers(&starter.settings, starter.location.as_ref(), true, cx)
        && limits::exhausted_until(&starter.settings, cx).is_none()
}
