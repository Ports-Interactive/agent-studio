//! What happened while the app ran: which chats finished, failed, asked, reached a limit or wrote to
//! another, and what workflows did. It is held in memory alone, the newest first.
use crate::{
    format::Millis,
    model::{HasModel, Status, events::Event, limits, replies::ReplyTold},
    reservations, workflows,
};
use gpui_kit::{App, AppContext as _, Context, Entity, Global, SharedString};
use std::collections::HashSet;

/// How many it keeps. A page of older news is what History is for.
const KEPT: usize = 60;

/// Of what something was told: a chat, or a workflow or a run of one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Of {
    Chat(SharedString),
    Flow(SharedString),
}

#[derive(Clone, Debug, PartialEq)]
pub struct News {
    pub at: Millis,
    pub icon: &'static str,
    pub of: Of,
    pub says: SharedString,
}

#[derive(Default)]
pub struct Feed {
    news: Vec<News>,
    /// The questions told of, by the run that asks.
    asked: HashSet<SharedString>,
    /// The messages between chats and the runs told of, or there as this began.
    mail: HashSet<u64>,
    runs: HashSet<SharedString>,
    ended: HashSet<SharedString>,
}

struct Shared(Entity<Feed>);

impl Global for Shared {}

/// What happened, which is noted from the first time this is asked for: once, as the window opens.
pub fn feed(cx: &mut App) -> Entity<Feed> {
    if let Some(Shared(feed)) = cx.try_global::<Shared>() {
        return feed.clone();
    }
    let feed = cx.new(Feed::new);
    cx.set_global(Shared(feed.clone()));
    feed
}

/// Whether what a reply reported asks its user something, and with what.
fn asks(events: &[Event]) -> Option<(&'static str, &'static str)> {
    events.iter().find_map(|event| match event {
        Event::Question { question, .. } if question.status == "pending" => {
            Some(match question.plan_approval.is_some() {
                true => ("list-checks", "has a plan to approve"),
                false => ("message-circle-question-mark", "asks you"),
            })
        }
        Event::Elicitation(form) if form.status == "pending" => {
            Some(("message-circle-question-mark", "asks you"))
        }
        _ => None,
    })
}

impl Feed {
    fn new(cx: &mut Context<Self>) -> Self {
        let model = cx.model().clone();
        cx.subscribe(&model.replies, |feed, _, told, cx| feed.replied(told, cx))
            .detach();
        cx.observe(&model.reservations, |feed, _, cx| feed.mailed(cx))
            .detach();
        cx.observe(&model.flows, |feed, _, cx| feed.ran(cx))
            .detach();
        // What was there before is no news.
        let mail = reservations::messages(cx);
        let mut feed = Self {
            mail: mail.iter().map(|own| own.id).collect(),
            ..Self::default()
        };
        for run in workflows::running(cx) {
            feed.runs.insert(run.id.clone());
            if run.asks {
                feed.asked.insert(run.id);
            }
        }
        feed
    }

    pub fn news(&self) -> &[News] {
        &self.news
    }

    fn note(
        &mut self,
        icon: &'static str,
        of: Of,
        says: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let at = cx.model().clock.read(cx).now();
        let news = News {
            at,
            icon,
            of,
            says: says.into(),
        };
        self.news.insert(0, news);
        self.news.truncate(KEPT);
        cx.notify();
    }

    /// Whether the chat is one its user has, and not a workflow's or one an agent started.
    fn is_told_of(chat: &str, cx: &App) -> bool {
        !workflows::owns(chat, cx) && cx.model().workspace.read(cx).row(chat).is_some()
    }

    fn replied(&mut self, told: &ReplyTold, cx: &mut Context<Self>) {
        match told {
            ReplyTold::Began { .. } => {}
            ReplyTold::Heard { chat, run, events } => {
                if let Some((icon, says)) = asks(events)
                    && self.asked.insert(run.clone())
                    && Self::is_told_of(chat, cx)
                {
                    self.note(icon, Of::Chat(chat.clone()), says, cx);
                }
            }
            ReplyTold::Ended { chat, run, status } => {
                self.asked.remove(run);
                if !Self::is_told_of(chat, cx) {
                    return;
                }
                let row = cx.model().workspace.read(cx).row(chat).cloned();
                let now = cx.model().clock.read(cx).now();
                let limited = row.is_some_and(|row| limits::at_limit(&row, now));
                let (icon, says) = match status {
                    _ if limited => ("hourglass", "reached its limit"),
                    Status::Error => ("circle-alert", "failed"),
                    Status::Complete => ("circle-check", "has finished"),
                    _ => return,
                };
                self.note(icon, Of::Chat(chat.clone()), says, cx);
            }
        }
    }

    /// A chat wrote to another.
    fn mailed(&mut self, cx: &mut Context<Self>) {
        for message in reservations::messages(cx) {
            if !self.mail.insert(message.id) {
                continue;
            }
            let to = reservations::title(&message.to, cx);
            self.note(
                "mail",
                Of::Chat(message.from),
                format!("wrote to “{to}”"),
                cx,
            );
        }
    }

    /// Workflows began, asked or ended.
    fn ran(&mut self, cx: &mut Context<Self>) {
        for run in workflows::running(cx) {
            if self.runs.insert(run.id.clone()) {
                self.note("workflow", Of::Flow(run.id.clone()), "started", cx);
            }
            match run.asks {
                true => {
                    if self.asked.insert(run.id.clone()) {
                        let icon = "message-circle-question-mark";
                        self.note(icon, Of::Flow(run.id.clone()), "asks you", cx);
                    }
                }
                false => _ = self.asked.remove(&run.id),
            }
        }
        for run in workflows::all_runs(cx) {
            if run.ended.is_none()
                || !self.runs.contains(&run.id)
                || !self.ended.insert(run.id.clone())
            {
                continue;
            }
            let (icon, says) = match run.status.as_ref() {
                "failed" => ("circle-alert", "failed"),
                "cancelled" | "canceled" => ("circle-stop", "was stopped"),
                _ => ("circle-check", "has finished"),
            };
            self.note(icon, Of::Flow(run.id.clone()), says, cx);
        }
    }

    /// Has it hold this, for pictures and tests of what shows it.
    #[cfg(any(test, feature = "pictures", feature = "checks"))]
    pub fn hold(&mut self, news: Vec<News>, cx: &mut Context<Self>) {
        self.news = news;
        cx.notify();
    }
}
