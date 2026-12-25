//! The reports of a chat's time while they show: of the whole chat, and of one of its replies. Both are
//! read a while at a time, so that a chat of thousands of calls holds nothing up.
use super::{reading::Reader, report::Report};
use crate::model::Chat;
use gpui_kit::{App, AppContext as _, Context, Entity, SharedString, Task};
use std::{
    collections::VecDeque,
    rc::Rc,
    time::{Duration, Instant},
};

/// How long it reads at once, and what it leaves the window between.
const WHILE: Duration = Duration::from_millis(3);
const PAUSE: Duration = Duration::from_millis(1);

pub struct Reads {
    pub chat: Entity<Chat>,
    whole: Option<Rc<Report>>,
    one: Option<(SharedString, Rc<Report>)>,
    /// What it has yet to read, the first of it under way, and how many messages the chat had then.
    left: VecDeque<(Option<SharedString>, Reader)>,
    count: usize,
    going: bool,
    reads: Task<()>,
}

impl Reads {
    pub fn new(chat: Entity<Chat>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            // Only a message more or less changes what it tells, and one that ended.
            cx.observe(&chat, |this: &mut Self, chat, cx| {
                let now = Self::ended(chat.read(cx));
                if now != this.count {
                    this.count = now;
                    let one = this.one.take().map(|(of, _)| of);
                    this.read(None, cx);
                    if let Some(one) = one {
                        this.read(Some(one), cx);
                    }
                }
            })
            .detach();
            let mut this = Self {
                count: Self::ended(chat.read(cx)),
                chat,
                whole: None,
                one: None,
                left: VecDeque::new(),
                going: false,
                reads: Task::ready(()),
            };
            this.read(None, cx);
            this
        })
    }

    /// The report of the reply `of`, read at once, as for a copy of it.
    pub fn read_now(&self, of: &SharedString, cx: &App) -> Rc<Report> {
        if let Some((own, report)) = &self.one
            && own == of
        {
            return report.clone();
        }
        let chat = self.chat.read(cx);
        let folder = chat.location.as_ref();
        let folder = folder.map(|location| location.path.as_ref());
        let mut reader = Reader::new(folder, Some(of.clone()));
        reader.read(&chat.messages, Duration::MAX);
        Rc::new(reader.done())
    }

    fn ended(chat: &Chat) -> usize {
        chat.messages
            .iter()
            .filter(|message| !message.is_running())
            .count()
    }

    /// The report of the whole chat, or of its reply `of`, once that was read.
    pub fn report(
        &mut self,
        of: Option<&SharedString>,
        cx: &mut Context<Self>,
    ) -> Option<Rc<Report>> {
        let Some(of) = of else {
            return self.whole.clone();
        };
        let waits = self.left.iter().any(|(own, _)| own.as_ref() == Some(of));
        match &self.one {
            Some((own, report)) if own == of => Some(report.clone()),
            _ if waits => None,
            _ => {
                self.read(Some(of.clone()), cx);
                None
            }
        }
    }

    fn read(&mut self, of: Option<SharedString>, cx: &mut Context<Self>) {
        let chat = self.chat.read(cx);
        let folder = chat
            .location
            .as_ref()
            .map(|location| location.path.as_ref());
        let reader = Reader::new(folder, of.clone());
        self.left
            .retain(|(own, _)| *own != of && (own.is_none() || of.is_none()));
        // One reply is what is looked at: it is read first.
        match of.is_some() {
            true => self.left.push_front((of, reader)),
            false => self.left.push_back((of, reader)),
        }
        if self.going {
            return;
        }
        self.going = true;
        self.reads = cx.spawn(async move |this, cx| {
            while let Ok(true) = this.update(cx, |this, cx| this.read_a_while(cx)) {
                cx.background_executor().timer(PAUSE).await;
            }
        });
    }

    /// Answers whether there is more to read.
    fn read_a_while(&mut self, cx: &mut Context<Self>) -> bool {
        let began = Instant::now();
        while let Some((_, reader)) = self.left.front_mut() {
            let rest = WHILE.saturating_sub(began.elapsed());
            if !reader.read(&self.chat.read(cx).messages, rest) {
                return true;
            }
            let Some((of, reader)) = self.left.pop_front() else {
                break;
            };
            let report = Rc::new(reader.done());
            match of {
                Some(reply) => self.one = Some((reply, report)),
                None => self.whole = Some(report),
            }
            cx.notify();
        }
        self.going = false;
        false
    }
}
