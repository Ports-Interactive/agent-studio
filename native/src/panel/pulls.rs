//! The pull requests of the chats, as GitHub's own `gh` tells them on the computer each chat runs on (the
//! core's worktrees/pulls.rs): the one of the chat's branch, and those its replies made. The chat that
//! shows has them read again every so often, more often while their checks run and while they show, and
//! as soon as a reply of it ended or something was done to one.
use super::pull::{checks, mark};
use crate::{
    client::Host,
    format::{self, Millis},
    kit::{El, el, nums},
    look::arranged::Tab,
    model::{ActivityStatus, Chat, FilePatch, HasModel, Location, Message, ReplyTold, Row},
};
use gpui_kit::{App, AppContext as _, Context, Entity, Global, SharedString, Task};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    rc::Rc,
    time::Duration,
};

/// How often they are read again: while their checks run, while they show, and while they do not.
const CHECKS_RUN: Duration = Duration::from_secs(12);
const SHOWN: Duration = Duration::from_secs(45);
const BESIDE: Duration = Duration::from_secs(180);

/// What this device keeps of them for its next start, by their chats: without that they came once GitHub had answered,
/// a second or two after the chat showed.
pub const KEPT: &str = "agent-studio.pull-requests";

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    #[default]
    Open,
    Merged,
    Closed,
}

impl State {
    pub fn word(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Merged => "merged",
            Self::Closed => "closed",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::Merged => "Merged",
            Self::Closed => "Closed",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Open => "git-pull-request",
            Self::Merged => "git-merge",
            Self::Closed => "git-pull-request-closed",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Standing {
    Passed,
    Failed,
    Runs,
    Waits,
    Skipped,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Check {
    pub name: SharedString,
    pub standing: Standing,
    #[serde(default)]
    pub began: Option<SharedString>,
    #[serde(default)]
    pub ended: Option<SharedString>,
    #[serde(default)]
    pub url: Option<SharedString>,
}

impl Check {
    /// How long it ran or runs, in seconds.
    pub fn took(&self, now: Millis) -> Option<f64> {
        let at = |time: &Option<SharedString>| time.as_deref().and_then(format::parse);
        let ended = match self.standing {
            Standing::Runs => now,
            _ => at(&self.ended)?,
        };
        Some((ended - at(&self.began)?).max(0) as f64 / 1000.)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Commit {
    pub id: SharedString,
    pub title: SharedString,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Note {
    pub by: SharedString,
    pub text: SharedString,
    pub at: SharedString,
}

/// A pull request.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Pull {
    pub url: SharedString,
    pub number: u64,
    pub title: SharedString,
    pub body: SharedString,
    pub state: State,
    pub draft: bool,
    pub branch: SharedString,
    pub into: SharedString,
    pub added: u64,
    pub removed: u64,
    pub files: u64,
    pub created_at: SharedString,
    pub ended_at: Option<SharedString>,
    pub conflicts: bool,
    pub checks: Vec<Check>,
    pub commits: Vec<Commit>,
    pub notes: Vec<Note>,
}

/// How the checks of one stand together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Checks {
    pub passed: usize,
    pub all: usize,
    pub failed: bool,
    pub going: bool,
}

impl Pull {
    pub fn is_open(&self) -> bool {
        self.state == State::Open
    }

    /// Those that had nothing to do count for nothing.
    pub fn checks(&self) -> Checks {
        let counted = || {
            let checks = self.checks.iter().map(|check| check.standing);
            checks.filter(|standing| *standing != Standing::Skipped)
        };
        Checks {
            passed: counted().filter(|own| *own == Standing::Passed).count(),
            all: counted().count(),
            failed: counted().any(|own| own == Standing::Failed),
            going: counted().any(|own| matches!(own, Standing::Runs | Standing::Waits)),
        }
    }

    /// What became of it, or of its checks, as its card in a reply says it.
    pub fn stands(&self) -> String {
        let checks = self.checks();
        match self.state {
            State::Merged => "Merged".into(),
            State::Closed => "Closed".into(),
            State::Open if checks.failed => "A check failed".into(),
            State::Open if checks.going => format!("{} of {} checks", checks.passed, checks.all),
            State::Open if self.conflicts => "Conflicts".into(),
            State::Open if self.draft => "Draft".into(),
            State::Open if checks.all == 0 => "Open".into(),
            State::Open => "Checks passed".into(),
        }
    }

    /// How it stands, in a few words.
    pub fn says(&self, now: Millis) -> String {
        let ended = self.ended_at.as_deref().and_then(format::parse);
        let checks = self.checks();
        match self.state {
            State::Merged => match ended.map(|ended| super::ago(ended, now).to_lowercase()) {
                Some(ago) if matches!(ago.as_str(), "now" | "yesterday") => format!("Merged {ago}"),
                Some(ago) => format!("Merged {ago} ago"),
                None => "Merged".into(),
            },
            State::Closed => "Closed".into(),
            State::Open if checks.failed => "A check failed".into(),
            State::Open if checks.going => format!("{} of {} checks", checks.passed, checks.all),
            State::Open if self.conflicts => "Conflicts".into(),
            State::Open if self.draft => "Draft".into(),
            State::Open => "Ready to merge".into(),
        }
    }
}

/// A file one changes, with what changed in it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Changed {
    #[serde(flatten)]
    pub patch: FilePatch,
    #[serde(default)]
    pub added: u64,
    #[serde(default)]
    pub removed: u64,
}

#[derive(Debug, Default, Deserialize)]
struct Listed {
    #[serde(default)]
    branch: Option<SharedString>,
    #[serde(default)]
    pulls: Vec<Pull>,
    #[serde(default)]
    trouble: Option<SharedString>,
}

/// What is known of a chat's.
#[derive(Default)]
struct Known {
    /// The branch the chat's folder is on.
    branch: Option<SharedString>,
    pulls: Vec<Rc<Pull>>,
    trouble: Option<SharedString>,
    read: bool,
    reading: Option<Task<()>>,
    /// The chat showed already as they were told for the first time ever.
    late: bool,
}

/// What is kept of a chat's between two starts: what its lists show of them.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
struct Last {
    #[serde(default)]
    branch: Option<SharedString>,
    #[serde(default)]
    pulls: Vec<Pull>,
}

impl Last {
    fn of(known: &Known) -> Self {
        let pulls = known.pulls.iter().map(|pull| Pull {
            body: SharedString::default(),
            // No list has those of one that is over.
            checks: match pull.is_open() {
                true => pull.checks.clone(),
                false => Vec::new(),
            },
            commits: Vec::new(),
            notes: Vec::new(),
            ..Pull::clone(pull)
        });
        Self {
            branch: known.branch.clone(),
            pulls: pulls.collect(),
        }
    }
}

/// How a pull request's commits come onto the branch it is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Squash,
    Merge,
    Rebase,
}

impl How {
    pub const ALL: [(Self, &'static str); 3] = [
        (Self::Squash, "One commit"),
        (Self::Merge, "As they are"),
        (Self::Rebase, "On top"),
    ];

    fn word(self) -> &'static str {
        match self {
            Self::Squash => "squash",
            Self::Merge => "merge",
            Self::Rebase => "rebase",
        }
    }
}

pub struct Pulls {
    chats: HashMap<SharedString, Known>,
    kept: BTreeMap<SharedString, Last>,
    files: HashMap<SharedString, Result<Rc<Vec<Changed>>, SharedString>>,
    asked: HashSet<SharedString>,
    /// Those something is done to now.
    busy: HashSet<SharedString>,
    next: Task<()>,
    shown: Option<SharedString>,
}

struct Shared(Entity<Pulls>);

impl Global for Shared {}

/// Whether a call made a pull request.
pub fn makes_one(tool: &crate::model::Tool) -> bool {
    let asked = |text: &Option<SharedString>| {
        text.as_deref().is_some_and(|text| {
            text.contains("gh pr create") || text.contains("create_pull_request")
        })
    };
    let done = matches!(
        tool.status,
        ActivityStatus::Complete | ActivityStatus::Running
    );
    let named =
        tool.name.contains("create_pull_request") || tool.name.contains("Create pull request");
    done && (named || asked(&tool.command) || asked(&tool.input) || asked(&tool.detail))
}

/// Whether the agent of a chat opened a pull request, as far as the chat tells.
pub fn names_one(of: &super::Of, cx: &App) -> bool {
    !made(&of.chat.read(cx).messages).is_empty()
}

/// The addresses of pull requests in `text`.
fn addresses(text: &str) -> impl Iterator<Item = SharedString> + '_ {
    text.match_indices("https://").filter_map(|(at, _)| {
        let rest = &text[at..];
        let own = |c: char| c.is_ascii_alphanumeric() || "-_./:".contains(c);
        let end = rest.find(|c| !own(c)).unwrap_or(rest.len());
        let mut parts = rest[8..end].split('/');
        let (host, owner, name) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next()? != "pull" || !host.contains("github") {
            return None;
        }
        let number: String = parts
            .next()?
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        (!number.is_empty()).then(|| format!("https://{host}/{owner}/{name}/pull/{number}").into())
    })
}

/// The pull requests the replies of a chat made, by their addresses: those told of in a reply that made
/// one.
pub fn made(messages: &[Message]) -> Vec<SharedString> {
    let mut found: Vec<SharedString> = Vec::new();
    for message in messages.iter().filter(|message| message.is_reply()) {
        if !message.tools().any(makes_one) {
            continue;
        }
        let told = message.blocks.iter().filter_map(|block| match block {
            crate::model::Block::Markdown { text, .. } => Some(text.as_ref()),
            crate::model::Block::Activity(own) => Some(own.text.as_ref()),
            crate::model::Block::Reasoning(_) => None,
        });
        for text in told {
            for url in addresses(text) {
                if !found.contains(&url) {
                    found.push(url);
                }
            }
        }
    }
    found
}

/// Where a chat's folder is.
fn place(chat: &str, cx: &App) -> Option<(Host, Location)> {
    let workspace = cx.model().workspace.read(cx);
    let location = workspace.row(chat)?.location.clone();
    let location = location.filter(|location| !location.path.is_empty())?;
    Some((
        workspace.host_of_environment(&location.environment_id),
        location,
    ))
}

impl Pulls {
    pub fn of(cx: &mut App) -> Entity<Self> {
        if let Some(own) = Self::get(cx) {
            return own;
        }
        let model = cx.model().clone();
        let own = cx.new(|cx: &mut Context<Self>| {
            cx.observe(&model.nav, |own, nav, cx| {
                let shown = nav.read(cx).of_chat().cloned();
                if own.shown != shown {
                    // They have their place as one comes back.
                    if let Some(known) = own.shown.as_ref().and_then(|own_| own.chats.get_mut(own_))
                    {
                        known.late = false;
                    }
                    own.shown = shown;
                    own.look(cx);
                }
            })
            .detach();
            cx.subscribe(&model.replies, |own, _, told, cx| {
                if let ReplyTold::Ended { chat, .. } = told
                    && own.shown.as_ref() == Some(chat)
                {
                    own.look(cx);
                }
            })
            .detach();
            // Its cards in the chat say what became of them.
            cx.observe_self(|own, cx| {
                if let Some(chat) = own.shown.clone() {
                    crate::chat::changed(&chat, cx);
                }
            })
            .detach();
            Self {
                chats: HashMap::new(),
                kept: model.device.read(cx).read(KEPT).unwrap_or_default(),
                files: HashMap::new(),
                asked: HashSet::new(),
                busy: HashSet::new(),
                next: Task::ready(()),
                shown: None,
            }
        });
        cx.set_global(Shared(own.clone()));
        own.update(cx, |own, cx| {
            own.shown = cx.model().nav.read(cx).of_chat().cloned();
            own.look(cx);
        });
        own
    }

    pub fn get(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<Shared>().map(|own| own.0.clone())
    }

    /// Begins again over the app a test stages.
    #[cfg(any(test, feature = "pictures", feature = "checks"))]
    pub fn forget(cx: &mut App) {
        if cx.has_global::<Shared>() {
            cx.remove_global::<Shared>();
        }
    }

    pub fn of_chat(&self, chat: &str) -> &[Rc<Pull>] {
        self.chats.get(chat).map_or(&[], |known| &known.pulls)
    }

    /// Whether those of the chat came after it showed, for the first time ever: they stand below what shows until one
    /// comes back, and move none of it.
    pub fn came_late(&self, chat: &str) -> bool {
        self.chats.get(chat).is_some_and(|known| known.late)
    }

    pub fn pull(&self, chat: &str, url: &str) -> Option<&Rc<Pull>> {
        self.of_chat(chat).iter().find(|pull| pull.url == url)
    }

    /// The branch the folder of the chat is on, where it lies in a repository.
    pub fn branch(&self, chat: &str) -> Option<&SharedString> {
        self.chats.get(chat)?.branch.as_ref()
    }

    /// Why there are none of the chat's that there should be.
    pub fn trouble(&self, chat: &str) -> Option<&SharedString> {
        self.chats.get(chat)?.trouble.as_ref()
    }

    pub fn is_busy(&self, url: &str) -> bool {
        self.busy.contains(url)
    }

    /// Whether the side panel of the chat has them on screen.
    fn is_seen(chat: &str, cx: &App) -> bool {
        let frame = cx.model().frame.read(cx);
        let panel = frame.panel(chat, cx);
        let shows = match &panel.at {
            Some(at) => at.kind == "pr",
            None => matches!(panel.tab, Tab::Work | Tab::Results),
        };
        shows && (panel.open || frame.sheet)
    }

    /// Reads those of the chat that shows, and again after a while.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = self.shown.clone() else {
            self.next = Task::ready(());
            return;
        };
        let seen = Self::is_seen(&chat, cx);
        self.read(&chat, !seen, cx);
        let going = self
            .of_chat(&chat)
            .iter()
            .any(|pull| pull.is_open() && pull.checks().going);
        let after = match (going, seen) {
            (true, _) => CHECKS_RUN,
            (false, true) => SHOWN,
            _ => BESIDE,
        };
        self.next = cx.spawn(async move |own, cx| {
            cx.background_executor().timer(after).await;
            let _ = own.update(cx, |own, cx| own.again(cx));
        });
    }

    /// The next reading, unless nobody looks at the window.
    fn again(&mut self, cx: &mut Context<Self>) {
        if cx.active_window().is_some() {
            return self.look(cx);
        }
        self.next = cx.spawn(async move |own, cx| {
            cx.background_executor().timer(CHECKS_RUN).await;
            let _ = own.update(cx, |own, cx| own.again(cx));
        });
    }

    fn read(&mut self, chat: &SharedString, quiet: bool, cx: &mut Context<Self>) {
        let Some((host, location)) = place(chat, cx) else {
            return;
        };
        let kept = &self.kept;
        let known = self.chats.entry(chat.clone()).or_insert_with(|| {
            let last = kept.get(chat).cloned().unwrap_or_default();
            Known {
                branch: last.branch,
                pulls: last.pulls.into_iter().map(Rc::new).collect(),
                ..Known::default()
            }
        });
        // Another computer is asked through the relay: once by itself, and then for whoever looks.
        if known.reading.is_some() || quiet && known.read && host != Host::Here {
            return;
        }
        let model = cx.model();
        let row = model.workspace.read(cx).row(chat);
        let since = row.map(|row| row.created_at.clone()).unwrap_or_default();
        let held: Option<Entity<Chat>> = model.workspace.read(cx).held(chat);
        let named = held
            .map(|held| made(&held.read(cx).messages))
            .unwrap_or_default();
        let asked = model.client.at::<Listed>(
            &host,
            "manage_pulls",
            json!({
                "environmentId": location.environment_id,
                "request": {
                    "op": "list", "path": location.path, "named": named, "since": since,
                    "quiet": quiet,
                },
            }),
        );
        let of = chat.clone();
        known.reading = Some(cx.spawn(async move |own, cx| {
            let answer = asked.await;
            let _ = own.update(cx, |own, cx| own.take(&of, answer, cx));
        }));
    }

    fn take(
        &mut self,
        chat: &SharedString,
        answer: Result<Listed, String>,
        cx: &mut Context<Self>,
    ) {
        let known = self.chats.entry(chat.clone()).or_default();
        known.reading = None;
        let is_first = !std::mem::replace(&mut known.read, true) && known.pulls.is_empty();
        let shows = cx.model().nav.read(cx).on_screen().of_chat() == Some(chat);
        let Ok(listed) = answer else {
            // What was read before stays, and an app that does not know the question says nothing.
            return;
        };
        let was_going = known.pulls.iter().any(|pull| pull.checks().going);
        let same = known.pulls.len() == listed.pulls.len()
            && known
                .pulls
                .iter()
                .zip(&listed.pulls)
                .all(|(a, b)| **a == *b);
        if same && known.trouble == listed.trouble && known.branch == listed.branch {
            return;
        }
        // One that could not be read now stays as it was.
        if listed.trouble.is_none() || !listed.pulls.is_empty() {
            for pull in &listed.pulls {
                let before = known.pulls.iter().find(|own| own.url == pull.url);
                if before.is_some_and(|own| own.commits != pull.commits) {
                    self.files.remove(&pull.url);
                    self.asked.remove(&pull.url);
                }
            }
            known.late = is_first && shows;
            known.pulls = listed.pulls.into_iter().map(Rc::new).collect();
        }
        known.trouble = listed.trouble;
        known.branch = listed.branch;
        let going = known
            .pulls
            .iter()
            .any(|pull| pull.is_open() && pull.checks().going);
        if going && !was_going && self.shown.as_ref() == Some(chat) {
            self.next = cx.spawn(async move |own, cx| {
                cx.background_executor().timer(CHECKS_RUN).await;
                let _ = own.update(cx, |own, cx| own.again(cx));
            });
        }
        self.keep(chat, cx);
        cx.notify();
    }

    /// Keeps those of `chat` for the next start.
    fn keep(&mut self, chat: &SharedString, cx: &mut Context<Self>) {
        let Some(last) = self.chats.get(chat).map(Last::of) else {
            return;
        };
        if *self.kept.get(chat).unwrap_or(&Last::default()) == last {
            return;
        }
        let model = cx.model().clone();
        let workspace = model.workspace.read(cx);
        self.kept.retain(|chat, _| workspace.row(chat).is_some());
        self.kept.insert(chat.clone(), last);
        let kept = &self.kept;
        model
            .device
            .update(cx, |device, cx| device.write(KEPT, kept, cx));
    }

    /// What `url` changes, file by file, read as it is first asked for.
    pub fn files(
        &mut self,
        chat: &SharedString,
        url: &SharedString,
        cx: &mut Context<Self>,
    ) -> Option<Result<Rc<Vec<Changed>>, SharedString>> {
        if self.asked.insert(url.clone()) {
            let asked = self.ask::<Vec<Changed>>(chat, json!({ "op": "files", "url": url }), cx);
            let url = url.clone();
            if let Some(asked) = asked {
                cx.spawn(async move |own, cx| {
                    let answer = asked.await.map(Rc::new).map_err(Into::into);
                    let _ = own.update(cx, |own, cx| {
                        own.files.insert(url, answer);
                        cx.notify();
                    });
                })
                .detach();
            }
        }
        self.files.get(url).cloned()
    }

    fn ask<T: serde::de::DeserializeOwned + Send + 'static>(
        &self,
        chat: &SharedString,
        request: Value,
        cx: &App,
    ) -> Option<futures::future::BoxFuture<'static, Result<T, String>>> {
        let (host, location) = place(chat, cx)?;
        let arguments = json!({ "environmentId": location.environment_id, "request": request });
        Some(cx.model().client.at(&host, "manage_pulls", arguments))
    }

    /// Does `request` to the pull request `url`, shows what became of it, and says `done`, or why not.
    fn change(
        &mut self,
        chat: &SharedString,
        url: &SharedString,
        request: Value,
        change: impl Fn(&mut Pull) + 'static,
        done: impl FnOnce(&mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(asked) = self.ask::<Value>(chat, request, cx) else {
            return;
        };
        self.busy.insert(url.clone());
        let (chat, url) = (chat.clone(), url.clone());
        cx.spawn(async move |own, cx| {
            let answer = asked.await;
            let _ = own.update(cx, |own, cx| {
                own.busy.remove(&url);
                cx.notify();
                match answer {
                    Ok(_) => {
                        let known = own.chats.entry(chat).or_default();
                        for pull in known.pulls.iter_mut().filter(|pull| pull.url == url) {
                            change(Rc::make_mut(pull));
                        }
                        cx.defer(done);
                        own.look(cx);
                    }
                    Err(error) => crate::kit::tell(error, cx),
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub fn merge(
        &mut self,
        chat: &SharedString,
        pull: &Pull,
        how: How,
        delete: bool,
        cx: &mut Context<Self>,
    ) {
        let request = json!({
            "op": "merge", "url": pull.url, "how": how.word(), "delete": delete,
        });
        let (now, says) = (
            format::iso(format::now()),
            format!("#{} is merged.", pull.number),
        );
        let url = pull.url.clone();
        self.change(
            chat,
            &url,
            request,
            move |own| {
                own.state = State::Merged;
                own.ended_at = Some(now.clone().into());
            },
            move |cx| crate::kit::tell(says, cx),
            cx,
        );
    }

    /// Closes it, or opens it again.
    pub fn close(&mut self, chat: &SharedString, pull: &Pull, open: bool, cx: &mut Context<Self>) {
        let op = if open { "reopen" } else { "close" };
        let (own, of) = (pull.clone(), chat.clone());
        let now = format::iso(format::now());
        let url = pull.url.clone();
        self.change(
            chat,
            &url,
            json!({ "op": op, "url": pull.url }),
            move |own| {
                own.state = if open { State::Open } else { State::Closed };
                own.ended_at = (!open).then(|| now.clone().into());
            },
            move |cx| {
                if open {
                    return;
                }
                let says = format!("#{} is closed.", own.number);
                crate::kit::tell_with(
                    says,
                    "Undo",
                    move |_, cx| {
                        let pulls = Pulls::of(cx);
                        pulls.update(cx, |pulls, cx| pulls.close(&of, &own, true, cx));
                    },
                    cx,
                );
            },
            cx,
        );
    }

    pub fn draft(&mut self, chat: &SharedString, pull: &Pull, draft: bool, cx: &mut Context<Self>) {
        let request = json!({ "op": "draft", "url": pull.url, "draft": draft });
        let url = pull.url.clone();
        self.change(
            chat,
            &url,
            request,
            move |own| own.draft = draft,
            |_| {},
            cx,
        );
    }
}

/// Those `pulls` has of the chat `chat` that its reply `message` made, which made one: the ones it told of, and the
/// ones that were opened while it ran.
pub fn made_by(chat: &str, message: &Message, pulls: &Pulls) -> Vec<Rc<Pull>> {
    let told = made(std::slice::from_ref(message));
    let began = format::parse(&message.created_at);
    let ended = began
        .zip(message.duration_ms)
        .map(|(began, took)| began + took as Millis);
    let within = |pull: &Pull| {
        let opened = format::parse(&pull.created_at);
        let (Some(opened), Some(began)) = (opened, began) else {
            return false;
        };
        opened >= began && (message.is_running() || ended.is_some_and(|ended| opened <= ended))
    };
    let all = pulls.of_chat(chat).iter();
    all.filter(|pull| told.contains(&pull.url) || within(pull))
        .cloned()
        .collect()
}

/// The card of a pull request in the reply that made it.
pub fn card(key: impl Into<gpui_kit::ElementId>, chat: &SharedString, pull: &Pull) -> El {
    let (chat, own) = (chat.clone(), pull.url.clone());
    el("button.card.pr-card")
        .key(key)
        .child(mark(pull, 15.))
        .child(el("b").child(pull.title.clone()))
        .child(el("small.pr-no").child(format!("#{}", pull.number)))
        .child(nums(pull.added as usize, pull.removed as usize))
        .child(el("small").child(pull.stands()))
        .press(move |_, _, cx| super::open_pull(&chat, &own, cx))
}

/// The chip of a chat's pull request in its head, which opens it in the side panel.
pub fn chip(row: &Row, cx: &mut App) -> Option<El> {
    let chat = SharedString::from(row.id.to_string());
    // They are read from now on.
    Pulls::of(cx);
    let pull = super::pull_of(&chat, cx)?;
    let url = pull.url.clone();
    let chip = el("button.pr-chip")
        .key("head/pr")
        .title(pull.title.clone())
        .says(format!("Pull request #{}, {}", pull.number, pull.title))
        .child(mark(&pull, 15.))
        .child(format!("#{}", pull.number))
        .children(checks(&pull))
        .press(move |_, _, cx| super::open_pull(&chat, &url, cx));
    Some(chip)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(command: &str, text: &str) -> Message {
        serde_json::from_value(json!({
            "id": "m", "role": "assistant", "status": "complete",
            "blocks": [
                { "type": "activity", "text": "Bash", "tool": { "id": "t", "category": "tool",
                    "name": "Bash", "status": "complete", "command": command } },
                { "type": "markdown", "text": text }
            ],
        }))
        .unwrap()
    }

    #[test]
    fn a_chat_has_the_pull_requests_its_replies_made() {
        let url = "https://github.com/tide/pool/pull/209";
        let told = format!("Opened [#209]({url}), again {url}/files.");
        assert_eq!(made(&[message("gh pr create --fill", &told)]), [url]);
        // One it only read about is another's.
        assert!(made(&[message("gh pr view 209", &told)]).is_empty());
        assert!(
            made(&[message(
                "gh pr create",
                "See https://example.org/a/b/pull/2"
            )])
            .is_empty()
        );
    }

    fn pull(state: State, checks: &[Standing]) -> Pull {
        let check = |standing: &Standing| Check {
            name: "Tests".into(),
            standing: *standing,
            began: Some("2026-12-24T12:00:00Z".into()),
            ended: Some("2026-12-24T12:01:28Z".into()),
            url: None,
        };
        Pull {
            state,
            checks: checks.iter().map(check).collect(),
            ended_at: Some("2026-12-24T12:00:00Z".into()),
            ..Pull::default()
        }
    }

    #[test]
    fn what_keeps_one_from_being_merged_is_told_first() {
        use Standing::*;
        let now = format::parse("2026-12-24T12:10:00Z").unwrap();
        let says = |checks: &[Standing]| pull(State::Open, checks).says(now);
        assert_eq!(says(&[Passed, Skipped]), "Ready to merge");
        assert_eq!(says(&[Passed, Runs, Skipped]), "1 of 2 checks");
        assert_eq!(says(&[Failed, Runs]), "A check failed");
        assert_eq!(
            pull(State::Merged, &[Failed]).says(now),
            "Merged 10 min ago"
        );
        let draft = Pull {
            draft: true,
            ..pull(State::Open, &[Passed])
        };
        assert_eq!(draft.says(now), "Draft");
        assert_eq!(draft.checks[0].took(now), Some(88.));
    }
}
