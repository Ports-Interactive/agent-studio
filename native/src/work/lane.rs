//! Where the rows of some work are drawn from: a part of a reply's, or the conversation of one of
//! its sub-agents. Rows hold it and read the message anew each time they are drawn, so that none
//! shows what it no longer says.
use super::{
    kept::Work,
    moves, opened,
    outcome::{Outcome, is_background, of_tool, outcome},
    subagents::{self, is_carried},
    timeline::{NESTED, tool_at},
};
use crate::{
    chat::{Of, Piece},
    look::Tokens,
    model::{Agent, Message, Status, Tool},
};
use gpui_kit::{AnyElement, App, FocusHandle, Hsla, SharedString, Window};
use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};

pub struct Lane {
    pub of: Of,
    pub work: Rc<RefCell<Work>>,
    /// Its name among the lanes of its message.
    pub name: SharedString,
    /// Each call shows what it does in a row of its own until it folds.
    pub live: bool,
    /// The sub-agent whose conversation it is.
    pub agent: Option<SharedString>,
    /// Where what is open in it is kept: the rows of a running reply and the Work history they
    /// become keep their own.
    pub opens: SharedString,
    /// Where the message was found last among those of its chat.
    place: Cell<usize>,
}

impl Lane {
    pub fn new(
        of: &Of,
        work: &Rc<RefCell<Work>>,
        name: SharedString,
        live: bool,
        agent: Option<SharedString>,
    ) -> Rc<Self> {
        let view = if live { "live" } else { "history" };
        Rc::new(Self {
            of: of.clone(),
            work: work.clone(),
            opens: format!("{name}/{view}").into(),
            name,
            live,
            agent,
            place: Cell::new(usize::MAX),
        })
    }

    /// The lane of a reply as it is read: what its reader opened stays so as it ends.
    pub fn reading(
        of: &Of,
        work: &Rc<RefCell<Work>>,
        name: SharedString,
        live: bool,
    ) -> Rc<Self> {
        Rc::new(Self {
            of: of.clone(),
            work: work.clone(),
            opens: format!("{name}/read").into(),
            name,
            live,
            agent: None,
            place: Cell::new(usize::MAX),
        })
    }

    /// The message as it is now, or none once it has gone.
    pub fn message<'a>(&self, cx: &'a App) -> Option<&'a Message> {
        let messages = &self.of.chat.read(cx).messages;
        let is = |message: &&Message| message.id == self.of.message;
        let known = messages.get(self.place.get()).filter(is);
        known.or_else(|| {
            let at = messages.iter().rposition(|message| is(&message))?;
            self.place.set(at);
            messages.get(at)
        })
    }

    /// How the work reads: as its reply stands, or as the sub-agent whose work it is does. One of a
    /// reply that a running one took over goes on for that.
    pub fn standing(&self, message: &Message, cx: &App) -> Status {
        let Some(id) = &self.agent else {
            return message.status;
        };
        let found = subagents::find(message, id);
        let reply = match message.status {
            Status::Running => Status::Running,
            _ if found.is_some_and(|found| runs(found.agent)) && self.is_carried(cx) => {
                Status::Running
            }
            status => status,
        };
        found.map_or(reply, |found| subagents::standing(found.agent, reply))
    }

    /// Whether a later reply that runs took this one over.
    pub fn is_carried(&self, cx: &App) -> bool {
        is_carried(&self.of.chat.read(cx).messages, &self.of.message)
    }

    /// The call at `at`.
    pub fn call<'a>(&self, message: &'a Message, at: usize) -> Option<Cow<'a, Tool>> {
        match &self.agent {
            Some(id) if at == NESTED => {
                let found = subagents::find(message, id)?;
                subagents::nested(found.holder, found.agent).map(Cow::Owned)
            }
            _ => tool_at(message, at).map(Cow::Borrowed),
        }
    }

    /// How a call reads. A background call of a reply that a running one took over works on for
    /// that.
    pub fn outcome(&self, message: &Message, tool: &Tool, cx: &App) -> Outcome {
        let reply = self.standing(message, cx);
        let aside = tool.background == Some(true) && tool_runs(tool);
        if aside && reply != Status::Running && self.is_carried(cx) {
            return of_tool(tool, Status::Running);
        }
        of_tool(tool, reply)
    }

    /// How a sub-agent reads.
    pub fn agent_outcome(&self, message: &Message, agent: &Agent, cx: &App) -> Outcome {
        let mut reply = self.standing(message, cx);
        if runs(agent) && reply != Status::Running && self.is_carried(cx) {
            reply = Status::Running;
        }
        outcome(agent.status, is_background(agent), reply)
    }

    /// The folder its chat works in.
    pub fn folder(&self, cx: &App) -> Option<String> {
        let location = self.of.chat.read(cx).location.as_ref()?;
        location.has_folder().then(|| location.path.to_string())
    }

    /// The connection that ran it.
    pub fn connection(&self, cx: &App) -> Option<SharedString> {
        let message = self.message(cx)?;
        match &message.settings {
            Some(settings) => settings.connection_id.clone(),
            None => self.of.chat.read(cx).settings.connection_id.clone(),
        }
    }

    /// Whether the reader left `name` open in it, if they ever touched it.
    pub fn left(&self, name: &str, cx: &App) -> Option<bool> {
        opened::left(&self.of.message, &self.opens, name, cx)
    }

    pub fn is_open(&self, name: &str, cx: &App) -> bool {
        self.left(name, cx) == Some(true)
    }

    /// When the reader opened `name` in it, if it is open.
    pub fn opened_at(&self, name: &str, cx: &App) -> Option<Instant> {
        opened::since(&self.of.message, &self.opens, name, cx)
    }

    /// Where the keyboard is on its Work history's heading.
    pub fn focus(&self, cx: &App) -> FocusHandle {
        let focuses = &mut self.work.borrow_mut().focuses;
        let known = focuses.entry(self.name.clone());
        known.or_insert_with(|| cx.focus_handle()).clone()
    }

    /// What its rows stand on: the chat, or the panel beside it.
    pub fn ground(&self, look: &Tokens) -> Hsla {
        match self.agent {
            Some(_) => look.bg_sidebar,
            None => look.bg,
        }
    }

    pub fn set_open(&self, name: &SharedString, open: bool, cx: &mut App) {
        opened::set_open(&self.of, &self.opens, name, open, cx);
    }

    /// The name of a piece of it among all of the chat's.
    pub fn key(&self, part: impl std::fmt::Display) -> SharedString {
        self.of.key(format_args!("work/{}/{part}", self.name))
    }

    /// The name of what was last made of it.
    pub fn made(&self) -> SharedString {
        self.key(if self.live { "live" } else { "history" })
    }

    /// A piece of it, which `draw` draws.
    pub fn piece(
        self: &Rc<Self>,
        part: impl std::fmt::Display,
        version: u64,
        draw: impl Fn(&Rc<Self>, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Piece {
        let lane = self.clone();
        Piece::new(self.key(part), version, move |window, cx| {
            draw(&lane, window, cx)
        })
    }
}

impl Lane {
    /// As `piece`, of what Work history opens, with which it fades in.
    pub fn piece_within(
        self: &Rc<Self>,
        part: impl std::fmt::Display,
        version: u64,
        draw: impl Fn(&Rc<Self>, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Piece {
        self.piece(part, version, move |lane, window, cx| {
            let drawn = draw(lane, window, cx);
            moves::revealed(lane.opened_at("history", cx), drawn, window, cx)
        })
    }
}

fn runs(agent: &Agent) -> bool {
    agent.status == crate::model::ActivityStatus::Running
}

fn tool_runs(tool: &Tool) -> bool {
    tool.status == crate::model::ActivityStatus::Running
}
