//! What a chat does, as the one light that its row, its tab and Now show: whether it needs its user,
//! works, waits for something, or has ended with something they have not seen. Its shape says as much
//! as its color. An envelope takes its place while a message from another chat waits in it.
use super::{
    actions,
    faces::Compared,
    lines,
    marks::{self, Progress},
    state::board,
    watch::{self, watch},
};
use crate::{
    format::{self, Millis},
    history,
    kit::{El, el, icon},
    look::{HasLook, arranged::Group},
    model::{
        HasModel, Message, Place, Row, Status, Workspace, background::RunKind, limits, started,
    },
    reservations::{self, MarkKind},
    usage, work, workflows,
};
use gpui_kit::{App, SharedString, Window};

/// What a chat does now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    /// It asks its user something.
    Asks,
    /// Its reply failed, and nobody has seen that.
    Failed,
    /// A stop of the computer or of Agent Studio cut its reply off, from where it goes on once its user
    /// says so.
    CutOff,
    /// Its command waits for PowerShell, which does not start.
    Hangs,
    Works,
    /// It waits for something else, with so much of that left, from 0 to 1, where that is known.
    Waits(Option<f32>),
    /// It ended with something its user has not seen.
    Done,
}

/// A chat's light, and what it is for.
#[derive(Clone, Debug, PartialEq)]
pub struct Light {
    pub state: Option<State>,
    /// All of it, which hovering the light tells.
    pub why: SharedString,
    /// The same in a few words, for a line that tells it.
    pub brief: SharedString,
    /// Who wrote the message of another chat that waits in it.
    pub mail: Option<SharedString>,
    /// How far its agent is with the plan it goes through, while it works, asks or waits for something.
    pub plan: Option<Progress>,
    /// What works is a compaction of the app's own, beside a chat that is idle: it is its reader's turn there still.
    pub aside: bool,
    /// The chat it is about: the one it is of, or of a comparison the run that does what it says.
    pub by: Option<SharedString>,
    /// Its reader has the steps stand around it.
    rings: bool,
    /// The chat or the workflow it is of.
    of: Option<SharedString>,
}

/// The light of what has ended with something its user has not seen.
pub fn finished() -> El {
    el("i.light.done").child(icon("check", 9.))
}

/// The light of what works: a dot, and around it the steps of a plan once it has one.
pub fn working() -> El {
    el("i.light.goes").child(el("b.far")).child(el("b.heart"))
}

/// The light of what waits for something, and nobody knows for how long: the same, grey and still.
pub fn waiting() -> El {
    working().class("still")
}

impl Light {
    fn new(state: Option<State>, why: impl Into<SharedString>, mail: Option<SharedString>) -> Self {
        let why = why.into();
        let brief = why.clone();
        Self {
            state,
            why,
            brief,
            mail,
            plan: None,
            aside: false,
            by: None,
            rings: false,
            of: None,
        }
    }

    /// Of something that works, whatever it is.
    pub fn works() -> Self {
        Self::new(Some(State::Works), "Working", None)
    }

    /// Of a chat nobody has, as Customize draws them: how it stands, and the step it is at of how many.
    pub fn invented(state: Option<State>, plan: Option<[usize; 2]>, rings: bool) -> Self {
        let plan = plan.map(|[count, total]| Progress {
            count,
            complete: count.saturating_sub(1),
            total,
        });
        Self {
            plan,
            rings,
            ..Self::new(state, "", None)
        }
    }

    fn in_short(self, brief: impl Into<SharedString>) -> Self {
        let brief = brief.into();
        Self { brief, ..self }
    }

    /// How its chat stands, in a word or two: nothing where it is quiet.
    pub fn stands(&self) -> &'static str {
        match self.state {
            None => "",
            Some(State::Asks | State::Hangs) => "Needs you",
            Some(State::Failed) => "Failed",
            Some(State::CutOff) => "Cut off",
            Some(State::Works) => "Working",
            Some(State::Waits(_)) => "Waiting",
            Some(State::Done) => "Finished",
        }
    }

    /// What it is for, within a sentence: the names in it stay as they are.
    pub fn told(&self) -> String {
        format::within(&self.why)
    }

    pub fn waits(&self) -> bool {
        matches!(self.state, Some(State::Waits(_)))
    }

    /// Whether it needs its user now.
    pub fn needs(&self) -> bool {
        use State::{Asks, CutOff, Failed, Hangs};
        matches!(self.state, Some(Asks | Failed | CutOff | Hangs))
    }

    /// The same without its steps around it, for a row that shows them otherwise.
    pub fn without_ring(&self) -> Self {
        Self {
            rings: false,
            ..self.clone()
        }
    }

    /// Whether it tells how much of a wait is left, which turns with the time alone.
    pub fn tells_time(&self) -> bool {
        matches!(self.state, Some(State::Waits(Some(_))))
    }

    /// The steps that stand around it.
    pub fn ring(&self) -> Option<Progress> {
        self.plan.filter(|_| self.rings)
    }

    pub fn draw(&self) -> Option<El> {
        if let Some(mail) = self.mail.as_ref().filter(|_| !self.needs()) {
            let own = el("span.letter").title(mail.clone());
            return Some(own.child(icon("mail", 14.)));
        }
        let own = el("i.light");
        let light = match self.state? {
            State::Asks => own.class("needs").child("?"),
            State::Failed => own.class("needs").class("bad").child("!"),
            State::CutOff => own.class("needs").class("is-cut").child(icon("play", 8.)),
            State::Hangs => own.class("needs").child("!"),
            State::Works | State::Waits(None) => return Some(self.goes()),
            State::Waits(Some(left)) => {
                let left = (left.clamp(0., 1.) * 100.).round();
                own.class("wait").own("--left", format!("{left}%"))
            }
            State::Done => finished(),
        };
        Some(light.title(self.why.clone()))
    }

    /// A dot, and the steps of its plan around it once it has one: those done and the one under way. Both are
    /// there from the start, so that the sheet leads from the one to the other as steps come, are added or
    /// done, and as it goes from working to waiting and back. It is known by what it is of: where another chat
    /// comes to show, its light is there at once.
    fn goes(&self) -> El {
        let of = self.of.clone().unwrap_or_default();
        let own = match self.waits() {
            true => waiting(),
            false => working(),
        };
        let own = own.key(SharedString::from(format!("light/{of}")));
        match self.ring() {
            Some(plan) => own
                .class("planned")
                .own("--at", format!("{}%", plan.share() * 100.))
                .title(format!("{}, {}", self.why, plan.text().to_lowercase())),
            None => own.title(self.why.clone()),
        }
    }
}

/// How much of the wait until `until` is left, of what a five-hour limit takes at most.
fn left(until: Millis, now: Millis, whole: Millis) -> f32 {
    ((until - now) as f32 / whole.max(1) as f32).clamp(0.04, 1.)
}

const FIVE_HOURS: Millis = 5 * 60 * 60 * 1000;

/// The limit that stopped a chat, and until when where that is known.
fn limited(row: &Row, now: Millis) -> String {
    let until = limits::limited_until(row).filter(|until| *until > now);
    let back = until.map(|until| format!(", back {}", usage::at(until, now)));
    format!("{}{}", limits::called(row), back.unwrap_or_default())
}

/// What the one Monitor of `chat` watches, as its agent called it.
fn watched(chat: &str, cx: &App) -> Option<SharedString> {
    let runs = &cx.model().background.read(cx).of(chat)?.runs;
    let mut watches = runs.iter().filter(|run| run.kind == RunKind::Monitor);
    let first = watches.next()?;
    watches.next().is_none().then(|| first.label.clone())
}

/// What a chat does, in a few words: what it waits for, what its reply does now, or what its light is for.
/// Nothing while all is quiet there. The view that asks is drawn again as it goes on to something else.
pub fn says(
    id: &SharedString,
    light: &Light,
    window: &mut Window,
    cx: &mut App,
) -> Option<SharedString> {
    let does = match light.waits() {
        true => None,
        false => work::doing_now(id, window, cx),
    };
    does.or_else(|| Some(light.brief.clone()).filter(|says| !says.is_empty()))
}

/// Who wrote the messages a chat has yet to read (`unreadNote`).
fn written(unread: &[reservations::Message], workspace: &Workspace) -> Option<SharedString> {
    let from = |own: &reservations::Message| workspace.row(&own.from).map(|row| row.title.clone());
    match unread {
        [] => None,
        [one] => {
            let from = from(one).unwrap_or("another chat".into());
            Some(format!("Message from {from}").into())
        }
        several => Some(format!("{} messages from other chats", several.len()).into()),
    }
}

/// The chat whose replies tell of `row`, whose light tells of `runs`: itself, or of a comparison the run that asks, was
/// cut off, works or is at its limit, else one that ended unseen, before all one that failed.
fn voice<'a>(
    row: &'a Row,
    runs: &[SharedString],
    compared: &Compared,
    is_news: impl Fn(&SharedString) -> bool,
    workspace: &'a Workspace,
    now: Millis,
) -> &'a Row {
    if runs.len() == 1 {
        return row;
    }
    let voice = compared.voice(row, |id| workspace.row(id), now);
    let tells = |row: &Row| row.running().is_some() || row.cut_off().is_some();
    if voice.id != row.id || tells(row) || limits::at_limit(row, now) {
        return voice;
    }
    let unseen = runs.iter().filter(|run| is_news(run));
    let unseen: Vec<&Row> = unseen.filter_map(|run| workspace.row(run)).collect();
    let failed = unseen.iter().find(|run| has_failed(run));
    failed.or(unseen.first()).copied().unwrap_or(row)
}

/// Whether its last reply failed. The app's own compaction of an idle chat is no reply of its user's, failed or not.
fn has_failed(chat: &Row) -> bool {
    let last = chat.latest_reply();
    last.is_some_and(|last| last.status == Status::Error)
}

/// What a light is asked for.
#[derive(Clone, Copy, PartialEq)]
enum For {
    Row,
    Itself,
    Now,
    /// Now, had its user read nothing of it.
    Unread,
}

/// The light of the chat `id`: of a comparison, that of the run that speaks for it.
pub fn of(id: &SharedString, cx: &mut App) -> Light {
    of_chat(id, For::Row, cx)
}

/// That of the chat `id` by itself, though it is a run of a comparison.
pub fn alone(id: &SharedString, cx: &mut App) -> Light {
    of_chat(id, For::Itself, cx)
}

/// That by which it stands in Now, where the app's own compaction of a chat at rest moves it nowhere.
pub fn in_now(id: &SharedString, cx: &mut App) -> Light {
    of_chat(id, For::Now, cx)
}

/// The same, had its user read nothing of it: what failed says so until the chat goes on.
pub fn if_unread(id: &SharedString, cx: &mut App) -> Light {
    of_chat(id, For::Unread, cx)
}

/// What its user has yet to read of how the chat `id` ended, or any run of the comparison it stands for: that it failed,
/// else that it is done. The chat on screen has no light for that, though they may have left it there for another
/// program.
pub fn news(id: &SharedString, cx: &mut App) -> Option<State> {
    let runs = board(cx).borrow().compared.runs(id);
    let watch = watch(cx);
    let (watch, workspace) = (watch.read(cx), cx.model().workspace.read(cx));
    let runs = runs.iter().filter_map(|run| workspace.row(run));
    let new = runs.filter(|run| watch.has_news(&run.id) && !started::works_for_starter(run, None));
    let failed = new.map(has_failed).reduce(|one, other| one || other)?;
    Some(if failed { State::Failed } else { State::Done })
}

fn of_chat(id: &SharedString, what: For, cx: &mut App) -> Light {
    let light = told(id, what, cx);
    Light {
        rings: cx.own().row.plan,
        of: Some(id.clone()),
        ..light
    }
}

fn told(id: &SharedString, what: For, cx: &mut App) -> Light {
    let board = board(cx);
    let watch = watch(cx);
    let model = cx.model().clone();
    let workspace = model.workspace.read(cx);
    let Some(row) = workspace.row(id) else {
        return Light::new(None, "", None);
    };
    let now = cx.now();
    let board = board.borrow();
    let runs = match what {
        For::Itself => vec![id.clone()],
        For::Row | For::Now | For::Unread => board.compared.runs(id),
    };
    // Something its user has not seen. What a chat did for the one that started it is that one's to tell.
    let is_news = |run: &SharedString| {
        let row = workspace.row(run);
        let row = row.filter(|_| what == For::Unread || watch.read(cx).is_unread(run));
        row.is_some_and(|row| !started::works_for_starter(row, None))
    };
    let voice = voice(row, &runs, &board.compared, is_news, workspace, now).clone();
    let mail = board.mail.get(id).and_then(|mail| written(mail, workspace));
    drop(board);
    let unread = runs.iter().any(is_news);
    let lit = |state: State, why: String| Light {
        by: Some(voice.id.clone()),
        ..Light::new(Some(state), why, mail.clone())
    };
    let reply = voice.running();
    let in_now = matches!(what, For::Now | For::Unread);
    let reply = reply.filter(|reply| !in_now || !reply.idle_compact);
    let monitored = watch.read(cx).monitored();
    let is_kept = runs.iter().any(|run| monitored.contains(run));
    // The app compacts a chat at rest too, whose agent goes through nothing.
    let rests = voice.last().is_some_and(|last| last.idle_compact) && !is_kept;
    // In the middle of something it tells how far `by` is with that.
    let amid = |by: &Row, state: State, why: String| Light {
        plan: Progress::of(by).filter(|_| !rests),
        by: Some(by.id.clone()),
        ..lit(state, why)
    };
    // The run of a comparison that something is of which its replies do not tell.
    let run_with = |has: &dyn Fn(&SharedString) -> bool| {
        let run = runs.iter().filter(|_| runs.len() > 1).find(|run| has(run));
        run.and_then(|run| workspace.row(run)).unwrap_or(&voice)
    };
    let marked = |kind: MarkKind| {
        run_with(&|run| {
            reservations::marks(&[run], cx)
                .iter()
                .any(|own| own.kind == kind)
        })
    };
    if reply.is_some_and(Message::awaits_answer) {
        return amid(&voice, State::Asks, "Waits for you".into());
    }
    // What failed is gone from it before its next reply is there: it works from the press that asked for that.
    let again = runs.iter().find(|run| history::is_answering(run, cx));
    if let Some(run) = again.filter(|_| reply.is_none()) {
        return Light {
            by: Some(run.clone()),
            ..lit(State::Works, "Working".into())
        };
    }
    let computer = model.computer.read(cx);
    // Whoever moves such a chat to History leaves it as it is.
    let cut = voice.cut_off();
    if let Some(last) = cut.filter(|_| reply.is_none() && !row.archived) {
        // It asks what it had asked, and goes on with the answer.
        if last.still_asks().is_some() {
            return amid(&voice, State::Asks, "Waits for you".into());
        }
        // Its agent ended it for a restart that has yet to come.
        if computer.restart().is_some() {
            let why = "Saved, until the computer restarts".into();
            return amid(&voice, State::Waits(None), why);
        }
        return amid(&voice, State::CutOff, "Cut off".into());
    }
    let hangs = |run: &SharedString| computer.waits_since(run).is_some();
    if runs.iter().any(hangs) {
        return amid(
            run_with(&hangs),
            State::Hangs,
            "PowerShell does not start".into(),
        );
    }
    if reply.is_none() && limits::at_limit(&voice, now) {
        let until = limits::limited_until(&voice).unwrap_or(now);
        let why = limits::notes(&voice, now).join(", ");
        let left = left(until, now, FIVE_HOURS);
        let light = amid(&voice, State::Waits(Some(left)), why);
        return light.in_short(limited(&voice, now));
    }
    // One that failed needs its reader, whatever of its chat still runs.
    let failed = voice.latest_reply();
    let failed = failed.filter(|_| unread && has_failed(&voice));
    if let Some(failed) = failed.filter(|_| reply.is_none()) {
        let light = lit(State::Failed, "Failed".into());
        return match failed.error.as_deref().and_then(work::first_line) {
            Some(error) => light.in_short(error),
            None => light,
        };
    }
    let names: Vec<&str> = runs.iter().map(AsRef::as_ref).collect();
    let marks = reservations::marks(&names, cx);
    let waits = |mark: &&reservations::Mark| {
        matches!(mark.kind, MarkKind::Waiting | MarkKind::Turn) && !mark.measuring
    };
    let waits = marks.iter().find(waits);
    if let Some(waits) = waits {
        let brief = waits
            .title
            .split(": ")
            .next()
            .unwrap_or_default()
            .to_owned();
        let light = amid(
            marked(waits.kind),
            State::Waits(None),
            waits.title.to_string(),
        );
        return light.in_short(brief);
    }
    if let Some(reply) = reply {
        if let Some((until, next)) = reply.rests() {
            let until = until as Millis;
            let began = format::parse(&reply.created_at).unwrap_or(now);
            let why = match next {
                Some(next) => format!("Rests: {next}"),
                None => marks::resting_note(until, now),
            };
            let left = left(until, now, until - began);
            return amid(&voice, State::Waits(Some(left)), why);
        }
        let why = match marks.first() {
            _ if reply.is_compacting() => "Compacting".to_owned(),
            Some(mark) => mark.title.to_string(),
            None => "Working".to_owned(),
        };
        return Light {
            aside: rests,
            ..amid(&voice, State::Works, why)
        };
    }
    let monitors = runs.iter().map(|run| work::monitors(run, cx));
    let watches: usize = monitors.map(|own| own.running).sum();
    if watches > 0 {
        let why = match watches {
            1 => "A monitor watches".to_owned(),
            several => format!("{several} monitors watch"),
        };
        let watched = runs.iter().filter_map(|run| watched(run, cx)).next();
        let by = run_with(&|run| work::monitors(run, cx).running > 0);
        let light = amid(by, State::Waits(None), why);
        return match watched.filter(|_| watches == 1) {
            Some(watched) => light.in_short(watched),
            None => light,
        };
    }
    if let Some(mark) = marks.first() {
        return amid(marked(mark.kind), State::Works, mark.title.to_string());
    }
    // What its last Monitor reported begins a turn of its agent's own in a moment.
    let acts = |run: &SharedString| work::monitors(run, cx).acting;
    if runs.iter().any(acts) {
        return amid(
            run_with(&acts),
            State::Works,
            "Acting on its monitor".into(),
        );
    }
    // Its agent goes on by itself as the chats it started end.
    if is_kept {
        let of_it = |row: &&Row| started::starter(row).is_some_and(|by| runs.contains(by));
        let awaited = workspace.all().started().filter(of_it);
        let awaited: Vec<&Row> = awaited.filter(|row| watch::reports(row, cx)).collect();
        let why = match awaited[..] {
            [] => None,
            [one] => Some(format!("Waits for {}", one.title)),
            _ => Some(format!("Waits for {} chats", awaited.len())),
        };
        if let Some(why) = why {
            let by = run_with(&|run| monitored.contains(run));
            return amid(by, State::Waits(None), why);
        }
    }
    // It works until what came of a reply that just ended is told, which the next look at it does, or its
    // computer has to say first: it would stand among those that were read for that long.
    let is_due = |run: &SharedString| {
        let row = workspace.row(run);
        row.is_some_and(|row| watch.read(cx).is_due(row, now))
    };
    if runs.iter().any(is_due) {
        return amid(run_with(&is_due), State::Works, "Working".into());
    }
    if unread {
        return lit(State::Done, "New reply".into());
    }
    let snoozed = actions::snoozed(id, cx).is_some();
    Light::new(None, if snoozed { "Snoozed" } else { "" }, mail)
}

/// The light of the workflow or run `id`.
pub fn of_flow(id: &str, cx: &App) -> Light {
    let runs = workflows::running(cx);
    let mut own = runs
        .iter()
        .filter(|run| run.id == id || run.definition.as_deref() == Some(id));
    let run = own.next_back();
    let (state, why) = match run {
        Some(run) if run.asks => (Some(State::Asks), "Waits for you"),
        Some(run) if run.status == "paused" => (Some(State::Waits(None)), "Paused"),
        Some(_) => (Some(State::Works), "Running"),
        None => (None, ""),
    };
    Light {
        of: Some(id.to_owned().into()),
        ..Light::new(state, why, None)
    }
}

/// The chats of Active in the order the list has them, whatever is folded there.
pub fn active_chats(cx: &mut App) -> Vec<SharedString> {
    let by_folder = cx.own().side.group == Group::Project;
    let board = board(cx);
    let board = board.borrow();
    let group = &board.groups.active;
    let pinned = group.pinned.iter().map(|chat| chat.id.clone());
    let folders = board.folders.iter();
    let folders = folders.map(|(at, place)| &group.sections[*at].folders[*place]);
    let mut chats: Vec<_> = folders.flat_map(|folder| folder.chats.clone()).collect();
    if !by_folder {
        let workspace = cx.model().workspace.read(cx);
        lines::latest_first(&mut chats, |id| workspace.row(id));
    }
    pinned.chain(chats).collect()
}

/// The chats the row of `id` stands for: itself, or every run of its comparison.
pub fn stands_for(id: &SharedString, cx: &mut App) -> Vec<SharedString> {
    board(cx).borrow().compared.runs(id)
}

/// The chats that lie under the row of `id`, which its agent started.
pub fn under(id: &SharedString, cx: &mut App) -> Vec<SharedString> {
    let board = board(cx);
    board
        .borrow()
        .under
        .rows
        .get(id)
        .cloned()
        .unwrap_or_default()
}

fn open(id: &SharedString, cx: &mut App) {
    actions::open(id, cx);
}

/// Opens the chat after the one that shows, or the one before it, as the list has them.
pub fn step(on: bool, cx: &mut App) {
    let all = active_chats(cx);
    if all.is_empty() {
        return;
    }
    let shown = cx.model().nav.read(cx).of_chat().cloned();
    let at = shown.and_then(|shown| all.iter().position(|id| *id == shown));
    let to = match (at, on) {
        (None, true) => 0,
        (None, false) => all.len() - 1,
        (Some(at), true) => (at + 1) % all.len(),
        (Some(at), false) => (at + all.len() - 1) % all.len(),
    };
    open(&all[to], cx);
}

/// Opens the next chat that needs its user, and answers whether there is one.
pub fn next_that_needs(cx: &mut App) -> bool {
    let all = active_chats(cx).into_iter();
    let all: Vec<_> = all
        .flat_map(|id| [vec![id.clone()], under(&id, cx)].concat())
        .collect();
    let need: Vec<SharedString> = all.into_iter().filter(|id| of(id, cx).needs()).collect();
    let shown = cx.model().nav.read(cx).chat().cloned();
    let at = shown.and_then(|shown| need.iter().position(|id| *id == shown));
    let next = need.get(at.map_or(0, |at| (at + 1) % need.len()));
    if let Some(id) = next {
        open(id, cx);
        return true;
    }
    // A workflow may wait for them too.
    let waits = workflows::running(cx).into_iter().find(|run| run.asks);
    let Some(run) = waits else { return false };
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.go(Place::Workflow(run.id.clone()), cx));
    true
}
