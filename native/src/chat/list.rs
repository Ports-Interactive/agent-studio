//! The messages of the chat shown, in their column (column/): which there are, when one is made
//! again, and where their reader is among them.
use super::{
    Of, Piece,
    ahead::Ahead,
    changed,
    column::{Follows, Handle, Lies, Messages, Place, column},
    find::{Ask, Finder},
    is_any_pointed, message, point_at,
    recall::{Changes, Recalls, Seen, standing},
    story,
};
use crate::{
    format::{self, Millis},
    kit::{El, Press, el, icon, soft},
    look::{HasLook, Tokens, arranged::Follow},
    model::{Block, Chat, HasModel, Message, Reading},
    questions, sidebar,
    text::{self, Found, selectable},
    ui::{draws, measured},
    work, workflows,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, EntityId, EventEmitter, FocusHandle,
    InteractiveElement as _, IntoElement, Keystroke, MouseExitEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, Pixels, Point, Render, SharedString, Styled, Subscription, Task, Window, canvas,
    div, px,
};
use std::{
    cell::Cell,
    collections::HashSet,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
    time::Duration,
};

/// How long a chat may take to be read before the window says that it is, once what was there before
/// stood for it (shell/shown.rs).
const PATIENCE: Duration = Duration::from_millis(150);
/// How long after a chat is left its text gives back the room it was laid out in.
const LEFT: Duration = Duration::from_secs(2);
/// How often the day is looked at.
const DAYS: Duration = Duration::from_secs(60);
/// How long after what is out of sight folded more of it does.
const FOLDS: Duration = Duration::from_millis(1200);

/// The way back to the end came or went.
pub struct Moved;

impl EventEmitter<Moved> for MessageList {}

pub struct MessageList {
    focus: FocusHandle,
    chat: Entity<Chat>,
    id: SharedString,
    /// The chat it is, or whose sub-agent's it is.
    owner: SharedString,
    handle: Handle,
    lies: Lies,
    /// Where its reader was, until the chat is read.
    begins: Option<Place>,
    /// What they saw of it last: of it as it was before it showed here, until it is read.
    seen: Option<Seen>,
    /// The reply that goes on, as far as it was heard of.
    goes_on: Option<SharedString>,
    /// One stands as it was read only as long as its reader looks at a match of Find: they follow the chat's end.
    looks: bool,
    /// The day it is, which the days of the chat are named from.
    today: Millis,
    /// What the rows were measured with.
    look: Rc<Tokens>,
    /// The chat takes long to read.
    slow: bool,
    /// Finds words in it, while its bar is open.
    finder: Option<(Entity<Finder>, Subscription)>,
    /// Has what its reader comes to next get ready.
    pub(super) ahead: Ahead,
    /// Whether the way back to the end showed last.
    offers: bool,
    /// The reply its reader went up from, and how many steps it had taken.
    left: Option<(SharedString, usize)>,
    /// When what is out of sight was folded last.
    folded: Option<std::time::Instant>,
    /// Its last message, and how much that was told by then where it is a reply.
    last: Option<(SharedString, usize)>,
    /// Its user sent something that has yet to show.
    sends: bool,
    /// It was read whole once.
    opened: bool,
    /// Where its top lies in the window.
    lies_at: Rc<Cell<Pixels>>,
    _hears: [Subscription; 4],
    _waits: Task<()>,
    _days: Task<()>,
}

/// Whether `message` is a reply that is over.
fn has_ended(message: &Message) -> bool {
    message.is_reply() && !message.is_running()
}

/// About how high a message is, until its pieces are made: the lines of its text, with its room and
/// what stands around them, a bubble and Rewind or a reply's heading and its footer.
fn guess(message: &Message) -> f64 {
    let text = message.blocks.iter().map(|block| match block {
        Block::Markdown { text } => text.len(),
        _ => 0,
    });
    let around = if message.is_reply() { 138. } else { 71. };
    around + (text.sum::<usize>() / 90 + 1) as f64 * 23.
}

impl MessageList {
    pub fn new(chat: Entity<Chat>, lies: Lies, cx: &mut Context<Self>) -> Self {
        let (id, owner) = {
            let chat = chat.read(cx);
            (chat.id.clone(), chat.owner().clone())
        };
        let recalls = Recalls::of(cx);
        // The chat before keeps its place, and this one takes over once it is read.
        let (begins, seen) = recalls.update(cx, |recalls, cx| {
            recalls.show(None);
            let place = recalls.place(&id);
            // Left at its end it is come back to with every reply in its own form.
            if place.is_none() {
                recalls.stand_no_more(&id, &HashSet::new(), cx);
            }
            (place, recalls.seen(&id))
        });
        let standing = cx.model().reservations.clone();
        let mut named = standing.read(cx).names(&id);
        let computer = cx.model().computer.clone();
        let mut concerns = computer.read(cx).concerns(&id);
        let hears = [
            cx.observe(&chat, |list, _, cx| {
                list.follow(cx);
                cx.notify();
            }),
            cx.observe(&recalls, |_, _, cx| cx.notify()),
            // What its reply waits for and has under way on this computer comes and goes while the
            // reply says nothing.
            cx.observe(&standing, move |list, standing, cx| {
                let names = standing.read(cx).names(&list.id);
                if std::mem::replace(&mut named, names) || names {
                    changed(&list.id.clone(), cx);
                }
            }),
            // So do a PowerShell that does not start and a restart of the computer.
            cx.observe(&computer, move |list, computer, cx| {
                let now = computer.read(cx).concerns(&list.id);
                if now != concerns {
                    concerns = now;
                    changed(&list.id.clone(), cx);
                }
            }),
        ];
        let waits = cx.spawn(async move |list, cx| {
            cx.background_executor().timer(PATIENCE).await;
            let _ = list.update(cx, |list: &mut Self, cx| {
                list.slow = true;
                cx.notify();
            });
        });
        let days = cx.spawn(async move |list, cx| {
            loop {
                cx.background_executor().timer(DAYS).await;
                let turned = list.update(cx, |list: &mut Self, cx| {
                    let today = format::start_of_day(cx.now());
                    if std::mem::replace(&mut list.today, today) != today {
                        cx.notify();
                    }
                });
                if turned.is_err() {
                    break;
                }
            }
        });
        cx.on_release(|list, cx| {
            work::let_go(&list.chat, cx);
            // The frames on their way still hold what they draw of it.
            cx.spawn(async move |cx| {
                cx.background_executor().timer(LEFT).await;
                cx.update(text::let_go);
            })
            .detach();
        })
        .detach();
        let handle = Handle::default();
        let focus = cx.focus_handle();
        handle.track_focus(&focus);
        let mut list = Self {
            focus,
            chat,
            id,
            owner,
            handle,
            lies,
            begins,
            seen,
            goes_on: None,
            looks: false,
            today: format::start_of_day(cx.now()),
            look: cx.look(),
            slow: false,
            finder: None,
            ahead: Ahead::default(),
            offers: false,
            left: None,
            folded: None,
            last: None,
            sends: false,
            opened: false,
            lies_at: Rc::default(),
            _hears: hears,
            _waits: waits,
            _days: days,
        };
        list.follow(cx);
        list
    }

    pub fn chat(&self) -> &Entity<Chat> {
        &self.chat
    }

    /// The chat's id.
    pub fn id(&self) -> &SharedString {
        &self.id
    }

    pub fn handle(&self) -> &Handle {
        &self.handle
    }

    #[cfg(test)]
    pub fn finder(&self) -> Option<&Entity<Finder>> {
        self.finder.as_ref().map(|(finder, _)| finder)
    }

    /// The chat was read, and has no message.
    pub fn is_empty(&self, cx: &App) -> bool {
        let chat = self.chat.read(cx);
        chat.reading == Reading::Whole && chat.messages.is_empty()
    }

    /// The pieces of it that show now, by their keys.
    pub fn keys_on_screen(&self) -> impl Iterator<Item = SharedString> + use<> {
        let keys: Vec<SharedString> = self.handle.with(|column| {
            let shown = column.shown().iter();
            shown.map(|(at, _)| column.piece(*at).key.clone()).collect()
        });
        keys.into_iter()
    }

    /// Its reader is at its end, or it follows that.
    pub fn is_at_its_end(&self) -> bool {
        self.handle.with(|column| column.is_at_its_end())
    }

    /// Its reader sends a message, for which the chat goes to its end, quickly.
    pub fn arm_glide(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        self.handle.with(|column| column.hurry_to_end(now));
        self.sends = true;
        cx.notify();
    }

    /// What its reader sent is followed quickly as it shows, which takes a moment where the reply that runs has to
    /// take it, or to give way to it. A message the app sends by itself is followed as slowly as what a reply brings.
    fn follows_sent(&mut self, cx: &App) {
        let last = self.chat.read(cx).messages.last();
        let last = last.map(|message| (message.id.clone(), message.steering.len()));
        let before = std::mem::replace(&mut self.last, last);
        let shows = match (&before, &self.last) {
            (Some((was, before)), Some((id, told))) if was == id => told > before,
            (_, Some(_)) => std::mem::take(&mut self.sends),
            (_, None) => false,
        };
        if shows {
            let now = cx.background_executor().now();
            self.handle.with(|column| column.hurries(now));
        }
    }

    /// Does what a key of Find asks. One that goes on to a match opens the bar too where that is
    /// closed, on the last words.
    pub fn find(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        if self.chat.read(cx).messages.is_empty() {
            return;
        }
        match (&self.finder, ask) {
            (Some((finder, _)), Ask::Go(way)) => {
                finder.update(cx, |finder, cx| finder.go(way, window, cx));
            }
            (Some((finder, _)), Ask::Open) => {
                finder.update(cx, |finder, cx| finder.ask(ask, window, cx));
            }
            (None, _) => {
                let (list, chat) = (cx.weak_entity(), self.chat.clone());
                let handle = self.handle.clone();
                let finder = cx.new(|cx| Finder::new(list, chat, handle, window, cx));
                let hears = cx.observe(&finder, |_, _, cx| cx.notify());
                finder.update(cx, |finder, cx| finder.ask(ask, window, cx));
                self.finder = Some((finder, hears));
            }
        }
        cx.notify();
    }

    /// Closes the bar of Find.
    pub fn stop_finding(&mut self, cx: &mut Context<Self>) {
        self.finder = None;
        self.handle.with(|column| column.looks_away());
        cx.notify();
    }

    /// Takes a key pressed with the keyboard nowhere, which scrolls the messages too.
    pub fn take_key(&self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        const SCROLL: [&str; 7] = ["up", "down", "pageup", "pagedown", "home", "end", "space"];
        if !SCROLL.contains(&key.key.as_str()) {
            return;
        }
        self.focus.focus(window, cx);
        let key = key.clone();
        window.defer(cx, move |window, cx| {
            window.dispatch_keystroke(key, cx);
        });
    }

    /// Has the rows measured again where another font, size or color made them.
    fn follow_look(&mut self, cx: &App) {
        let look = cx.look();
        if Rc::ptr_eq(&self.look, &look) {
            return;
        }
        // The sheet's own values can change how high anything is.
        self.handle.with(|column| column.forget_heights());
        self.look = look;
    }

    /// Notes how far the reply was as its reader went up, by which the way back counts what came since.
    fn count_news(&mut self, cx: &App) {
        let away = self.handle.with(|column| !column.is_at_its_end());
        let now = self.steps(cx);
        self.left = match (&self.left, away) {
            (_, false) => None,
            (Some(left), true) => Some(left.clone()),
            (None, true) => Some(now),
        };
    }

    /// The chat's last reply, and how many steps it took so far.
    fn steps(&self, cx: &App) -> (SharedString, usize) {
        let reply = self.chat.read(cx).latest_work();
        reply.map_or(Default::default(), |reply| {
            (reply.id.clone(), reply.tools().count())
        })
    }

    /// How many steps came since its reader went up.
    fn news(&self, cx: &App) -> usize {
        let Some((id, count)) = &self.left else {
            return 0;
        };
        let (now, steps) = self.steps(cx);
        if *id == now {
            steps.saturating_sub(*count)
        } else {
            steps
        }
    }

    /// A frame was drawn: whoever draws the way back to the end hears that it comes or goes, and what is
    /// done and out of sight folds.
    fn settled(&mut self, cx: &mut Context<Self>) {
        let offers = self.handle.with(|column| column.offers_end());
        if std::mem::replace(&mut self.offers, offers) != offers {
            cx.emit(Moved);
        }
        self.see(cx);
        self.stands_no_more(cx);
        self.fold_behind(cx);
    }

    /// Notes what its reader sees of it, once it is read.
    fn see(&mut self, cx: &mut Context<Self>) {
        if !self.opened {
            return;
        }
        let messages = &self.chat.read(cx).messages;
        let ended = messages.iter().rposition(has_ended);
        let id = |at: usize| Some(messages.get(at)?.id.clone());
        let seen = Seen {
            ended: ended.and_then(id),
            asked: ended.and_then(|at| id(at.checked_sub(1)?)),
        };
        if self.seen.as_ref() == Some(&seen) {
            return;
        }
        let recalls = Recalls::of(cx);
        recalls.update(cx, |recalls, _| recalls.sees(&self.id, seen.clone()));
        self.seen = Some(seen);
    }

    /// Its first reply that ended since its reader saw it last, if they did. What a sub-agent reported is what
    /// one opens it for: seen for the first time, one that is over shows that.
    fn ended_since(&self, cx: &App) -> Option<SharedString> {
        let messages = &self.chat.read(cx).messages;
        if self.seen.is_none() && self.chat.read(cx).within.is_some() {
            let last = messages.last().filter(|own| has_ended(own))?;
            return Some(last.id.clone());
        }
        let seen = self.seen.as_ref()?;
        let at = |id: &Option<SharedString>| {
            let id = id.as_ref()?;
            messages.iter().rposition(|own| own.id == *id)
        };
        let from = match &seen.ended {
            None => 0,
            // One that was tried again gave way to another answer to the same message. A chat that was rewound past
            // both shows nothing new.
            _ => at(&seen.ended).or_else(|| at(&seen.asked))? + 1,
        };
        let reply = messages[from..].iter().find(|own| has_ended(own))?;
        Some(reply.id.clone())
    }

    /// Its message at `at`, as the story of a reply has it.
    fn of(&self, at: usize, cx: &App) -> Option<Of> {
        let messages = &self.chat.read(cx).messages;
        Some(Of {
            chat: self.chat.clone(),
            chat_id: self.owner.clone(),
            message: messages.get(at)?.id.clone(),
            last: at + 1 == messages.len(),
            read_only: false,
        })
    }

    /// What its reader was at in the work of a reply that ended since shows where that stands as it was read alone.
    fn stands_as_left(&self, place: &Place, cx: &mut Context<Self>) {
        let messages = &self.chat.read(cx).messages;
        let own = |message: &Message| message.id == place.message && has_ended(message);
        let at = messages.iter().rposition(own).filter(|_| place.folds);
        if let Some((at, of)) = at.and_then(|at| Some((at, self.of(at, cx)?))) {
            let text = place.text.as_ref().map(|(text, _)| text.clone());
            story::stays_as_read(&of, at, &[(place.row.clone(), text)], cx);
        }
    }

    /// A reply that just ended stands as it was read for a reader who went up in it, and gives way to what it came to for
    /// any other. So does one that something had stopped, as its chat goes on.
    fn stands_as_read(&mut self, cx: &mut Context<Self>) {
        let goes_on = {
            let chat = self.chat.read(cx);
            let stopped = || chat.messages.last().filter(|own| story::is_stopped(own));
            let own = chat.running().or_else(stopped);
            own.map(|reply| reply.id.clone())
        };
        let before = std::mem::replace(&mut self.goes_on, goes_on);
        let Some(ended) = before.filter(|before| self.goes_on.as_ref() != Some(before)) else {
            return;
        };
        let messages = &self.chat.read(cx).messages;
        let at = messages.iter().rposition(|message| message.id == ended);
        let Some((at, of)) = at.and_then(|at| Some((at, self.of(at, cx)?))) else {
            return;
        };
        let column = &self.handle;
        let (looks, left) = column.with(|column| (column.is_looked_at(), column.is_left()));
        let away = left || !self.is_at_its_end();
        self.looks = looks && !away;
        if looks || away {
            let shown: Vec<_> = self.handle.with(|column| {
                let shown = column.shown().iter();
                let own = shown.filter(|(at, _)| *column.id(at.message) == of.message);
                let pieces = own.map(|(at, _)| column.piece(*at));
                pieces
                    .map(|piece| (piece.key.clone(), piece.text.clone()))
                    .collect()
            });
            story::stays_as_read(&of, at, &shown, cx);
        }
    }

    /// One that stands so takes its own form once its reader is back at the end and none of its work shows, so that
    /// nothing they see moves by it.
    fn stands_no_more(&mut self, cx: &mut Context<Self>) {
        if standing(&self.id, cx).is_none() {
            return;
        }
        let looked = self.looks;
        let shown = self.handle.with(|column| {
            if !column.is_at_its_end() || column.is_looked_at() {
                return None;
            }
            let shown = column.shown().iter();
            // Whoever is done with a match goes on to the answer, as they would have.
            let work = shown.filter(|(at, _)| !looked && column.piece(*at).folds);
            Some(work.map(|(at, _)| column.id(at.message).clone()).collect())
        });
        if let Some(shown) = shown {
            self.looks = false;
            Recalls::of(cx).update(cx, |recalls, cx| {
                recalls.stand_no_more(&self.id, &shown, cx);
            });
        }
    }

    /// Its last reply, while that is read as it runs.
    fn latest(&self, cx: &App) -> Option<Of> {
        let message = self.chat.read(cx).messages.last()?;
        message.is_reply().then(|| Of {
            chat: self.chat.clone(),
            chat_id: self.owner.clone(),
            message: message.id.clone(),
            last: true,
            read_only: false,
        })
    }

    /// Folds the steps of the plan its running reply is through with, as one opens it at its end.
    fn fold_done(&mut self, cx: &mut Context<Self>) {
        if let Some(of) = self.latest(cx) {
            story::fold_done(&of, cx);
        }
    }

    /// Folds what its running reply has done above the view, a while after the last time.
    fn fold_behind(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let soon = |at: std::time::Instant| now.saturating_duration_since(at) < FOLDS;
        if self.folded.is_some_and(soon) || !self.is_at_its_end() {
            return;
        }
        let Some((at, key)) = self.handle.with(|column| column.first_in_sight(30.)) else {
            return;
        };
        let of = Of {
            chat: self.chat.clone(),
            chat_id: self.owner.clone(),
            message: match self.chat.read(cx).messages.get(at) {
                Some(message) if message.is_running() => message.id.clone(),
                _ => return,
            },
            last: true,
            read_only: false,
        };
        self.folded = Some(now);
        if story::fold_above(&of, &key, cx) {
            changed(&self.id.clone(), cx);
        }
    }

    /// Goes to the entry of its last reply that began at `at`, in milliseconds into it.
    pub fn go_to_moment(&self, of: &Of, at: u64, cx: &mut Context<Self>) {
        let Some(key) = story::moment(of, at, cx) else {
            return;
        };
        changed(&self.id.clone(), cx);
        self.handle
            .with(|column| column.seek(of.message.clone(), key));
        cx.notify();
    }

    /// Goes to where its reply `reply` begins.
    pub fn go_to_reply(&self, reply: &SharedString, cx: &mut Context<Self>) {
        self.handle
            .with(|column| column.seek(reply.clone(), SharedString::default()));
        cx.notify();
    }

    /// Shows the end and follows it.
    pub fn jump_to_end(&self) {
        self.handle.with(|column| column.follow_end());
    }

    /// Takes the chat's messages as they are now.
    fn follow(&mut self, cx: &mut Context<Self>) {
        self.stands_as_read(cx);
        let chat = self.chat.read(cx);
        let messages = &chat.messages;
        self.handle.with(|column| {
            let same = column.len() == messages.len()
                && (messages.iter().enumerate()).all(|(at, message)| *column.id(at) == message.id);
            if !same {
                let messages = messages.iter();
                column.set_messages(messages.map(|message| (message.id.clone(), guess(message))));
            }
            column.look_again();
        });
        self.follows_sent(cx);
        if self.chat.read(cx).reading != Reading::Whole {
            return;
        }
        // One that was left at its end goes by what came since, whatever room its reader left below that.
        let begins = self.begins.take();
        let begins = begins.filter(|place| !place.follows || self.ended_since(cx).is_none());
        if !std::mem::replace(&mut self.opened, true) && begins.is_none() {
            self.fold_done(cx);
            // Left at its end, it shows what a reply came to since from where that begins.
            if let Some(ended) = self.ended_since(cx) {
                self.handle.with(|column| column.show_answer(ended));
            }
        }
        if let Some(place) = begins {
            self.stands_as_left(&place, cx);
            self.handle.with(|column| column.go_back(place));
        }
        let (recalls, shown) = (Recalls::of(cx), (self.id.clone(), self.handle.clone()));
        recalls.update(cx, |recalls, _| {
            if !recalls.shows(&self.id) {
                recalls.show(Some(shown));
            }
        });
    }

    /// What stands in the messages' place while there are none to show.
    fn waits(&self, error: Option<SharedString>, cx: &mut Context<Self>) -> El {
        let place = el("div.empty").key("messages/waits");
        let Some(error) = error else {
            return place.children(self.slow.then(|| el("i.light.work")));
        };
        let list = cx.entity();
        let again = move |_: &Press, _: &mut Window, cx: &mut App| {
            let id = list.read(cx).owner.clone();
            let workspace = cx.model().workspace.clone();
            workspace.update(cx, |workspace, _| workspace.read_again(&id));
        };
        let why = SharedString::from(format!("This chat could not be read. {error}"));
        place
            .role("alert")
            .child(el("p").put(selectable("why", why)))
            .child(soft("Try again").key("read-again").press(again))
    }

    /// The bar of Find, while it is open.
    pub fn bar(&self) -> Option<Entity<Finder>> {
        self.finder.as_ref().map(|(finder, _)| finder.clone())
    }

    /// Follows its end again, and gives the keyboard to the message box where `by_keys`: the button that
    /// asked goes.
    fn comes_back(&mut self, by_keys: bool, cx: &mut Context<Self>) {
        self.handle.with(|column| column.ride_to_end());
        if by_keys {
            crate::composer::focus(cx);
        }
        cx.notify();
    }
}

/// How a chat goes on by itself, as its user has it.
fn follows(cx: &App) -> Follows {
    let own = cx.own();
    match own.acts.follow {
        Follow::Off => Follows::Off,
        _ if cx.reduce_motion() => Follows::AtOnce,
        Follow::End => Follows::End,
        Follow::Page => Follows::Page,
    }
}

/// The way back to the end, over the message box, while its reader is further up.
pub fn way_back(list: &Entity<MessageList>, cx: &App) -> Option<El> {
    let own = list.read(cx);
    if !own.handle.with(|column| column.offers_end()) {
        return None;
    }
    let live = own.chat.read(cx).running().is_some();
    let news = own.news(cx);
    let list = list.clone();
    let button = el("button.to-end")
        .key("jump-to-latest")
        .class_if(live, "on")
        .title("To the end")
        .may_cover(
            "It comes as one reads further up, and what it lies on scrolls out from under it",
        )
        // It lies over the chat, whose rows answer the pointer as well.
        .block_mouse_except_scroll()
        .child(icon("arrow-down", 15.))
        .children((news > 0).then(|| el("span").child(format!("{news} new"))));
    Some(button.press(move |press, _, cx| {
        let by_keys = press.by_keys();
        list.update(cx, |list, cx| list.comes_back(by_keys, cx));
    }))
}

impl MessageList {
    /// Follows which message has the pointer, on whatever of it that is. It lies beneath them, so that a bar in one
    /// that is dragged hears first where it goes.
    fn points(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (list, handle) = (cx.weak_entity(), self.handle.clone());
        let lies_at = self.lies_at.clone();
        canvas(
            |_, _, _| {},
            move |_, (), window, cx| {
                let tells = move |on: Option<SharedString>, cx: &mut App| {
                    if point_at(on, cx) {
                        let _ = list.update(cx, |_, cx| cx.notify());
                    }
                };
                // What opens over the chat takes it from there, however still it is.
                if !handle.has_pointer(window) && is_any_pointed(cx) {
                    let tells = tells.clone();
                    window.defer(cx, move |_, cx| tells(None, cx));
                }
                let leaves = tells.clone();
                window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                    if phase.bubble() {
                        leaves(None, cx);
                    }
                });
                let comes = move |at: Point<Pixels>, window: &Window, cx: &mut App| {
                    let y = f64::from((at.y - lies_at.get()).as_f32());
                    let on = handle.has_pointer(window);
                    let on = on.then(|| handle.with(|column| column.message_at(y)));
                    tells(on.flatten(), cx);
                };
                let moves = comes.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.bubble() {
                        moves(event.position, window, cx);
                    }
                });
                // A bar that was dragged told nothing of the way there.
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase.bubble() {
                        comes(event.position, window, cx);
                    }
                });
            },
        )
        .absolute()
    }
}

impl Render for MessageList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        draws("messages");
        self.follow_look(cx);
        // What opens in it draws it again.
        let _ = work::opened(cx).read(cx);
        let chat = self.chat.read(cx);
        if chat.messages.is_empty() {
            let error = match &chat.reading {
                Reading::Failed(error) => Some(error.clone()),
                _ => None,
            };
            return self.waits(error, cx).into_any_element();
        }
        let live = chat.running().is_some();
        // A sub-agent's messages are its chat's to go on from, to try again and to take back.
        let within = chat.within.is_some();
        self.look_ahead(window, cx);
        self.count_news(cx);
        let finder = self.finder.as_ref().map(|(finder, _)| finder.clone());
        let shown = Shown {
            today: Some(self.today),
            read_only: within || workflows::read_only(&self.id, cx),
            finder,
            ..shown(&self.chat, cx)
        };
        self.handle.with(|column| {
            column.follow_as(follows(cx));
            column.keep_still(cx.reduce_motion());
        });
        let id = SharedString::from(format!("messages/{}", self.id));
        let messages = column(id, &self.handle, Rc::new(shown), self.lies, live);
        let list = cx.weak_entity();
        // What shows beside the messages goes by where their reader is.
        let lies_at = self.lies_at.clone();
        let tells = canvas(
            move |bounds, _, _| lies_at.set(bounds.origin.y),
            move |_, (), window, _| {
                let list = list.clone();
                window.on_next_frame(move |_, cx| {
                    let _ = list.update(cx, |list, cx| list.settled(cx));
                });
            },
        );
        div()
            .size_full()
            .child(self.points(cx))
            .child(measured("messages", messages))
            .child(tells.absolute().top_0().left_0().size(px(0.)))
            .into_any_element()
    }
}

/// The messages of `chat` where they stand beside those of other chats, as a comparison's runs do:
/// what they show can be read and opened there, nothing of the chat changes, and no day divides
/// them. The view that draws them hears `follow`.
pub fn beside(chat: &Entity<Chat>, cx: &mut App) -> Rc<dyn Messages> {
    Rc::new(shown(chat, cx))
}

/// The messages of `chat` as they can be read, with nothing to do with them.
pub fn shown(chat: &Entity<Chat>, cx: &mut App) -> Shown {
    let (id, owner) = {
        let chat = chat.read(cx);
        (chat.id.clone(), chat.owner().clone())
    };
    Shown {
        chat: chat.clone(),
        owner,
        today: None,
        read_only: true,
        started: sidebar::started(&id, cx),
        recalled: Recalls::of(cx).read(cx).changes(&id),
        finder: None,
    }
}

/// Draws the view again as what a message shows opens or closes, comes or goes.
pub fn follow<T: 'static>(cx: &mut Context<T>) -> Subscription {
    let recalls = Recalls::of(cx);
    cx.observe(&recalls, |_, _, cx| cx.notify())
}

/// The chat, as its column asks for its pieces.
pub struct Shown {
    chat: Entity<Chat>,
    /// The chat it is, or whose sub-agent's it is.
    owner: SharedString,
    /// The day its days are named from, where they divide it.
    today: Option<Millis>,
    read_only: bool,
    /// How many chats its agent started, whose cards its replies show.
    started: usize,
    /// How often something of it was opened or closed, or came and went.
    recalled: Changes,
    /// Marks the words it finds.
    finder: Option<Entity<Finder>>,
}

impl Shown {
    /// The message at `at`, for whoever makes its pieces.
    pub fn of(&self, at: usize, cx: &App) -> Option<Of> {
        let messages = &self.chat.read(cx).messages;
        Some(Of {
            chat: self.chat.clone(),
            chat_id: self.owner.clone(),
            message: messages.get(at)?.id.clone(),
            last: at + 1 == messages.len(),
            read_only: self.read_only,
        })
    }
}

impl Messages for Shown {
    fn generation(&self, at: usize, id: &SharedString, cx: &mut App) -> u64 {
        let mut hash = DefaultHasher::new();
        work::generation(id, cx).hash(&mut hash);
        let chat = self.chat.read(cx);
        let Some(message) = chat.messages.get(at) else {
            return 0;
        };
        message.changes.hash(&mut hash);
        // How its reader has a chat shown.
        cx.own().chat.hash(&mut hash);
        // Its day, and what it ran otherwise than the reply before.
        let before = at.checked_sub(1).map(|before| &chat.messages[before].id);
        before.hash(&mut hash);
        let last = at + 1 == chat.messages.len();
        last.hash(&mut hash);
        let drafts = message.run_id.as_ref();
        let drafts = drafts.and_then(|run| chat.question_drafts.get(run));
        for draft in drafts.into_iter().flatten() {
            (&draft.id, draft.closed).hash(&mut hash);
        }
        (self.today, self.read_only, self.started, self.recalled).hash(&mut hash);
        // What its chat can take now, which changes with other things than the reply.
        let offers = self.of(at, cx).filter(|_| last);
        offers
            .is_some_and(|of| questions::offers_plan(&of, cx))
            .hash(&mut hash);
        hash.finish()
    }

    fn changes(&self, at: usize, id: &SharedString, cx: &mut App) -> u64 {
        let messages = &self.chat.read(cx).messages;
        let own = messages.get(at).map_or(0, |message| message.changes);
        // Each only ever counts up.
        own.wrapping_add(work::came(id, cx))
            .wrapping_add(self.recalled.came)
    }

    fn but_words(&self, cx: &App) -> Option<(EntityId, u64)> {
        Some((self.chat.entity_id(), self.chat.read(cx).but_words()))
    }

    fn opened(&self, _: usize, id: &SharedString, cx: &mut App) -> u64 {
        work::opens(id, cx).wrapping_add(self.recalled.opened)
    }

    fn arrived(&self, _: usize, id: &SharedString, cx: &mut App) -> u64 {
        work::arrived(id, cx)
    }

    fn shows_all(&self, cx: &mut App) {
        let last = self.chat.read(cx).messages.len().checked_sub(1);
        if let Some(of) = last.and_then(|last| self.of(last, cx)) {
            story::shows_all(&of, cx);
        }
    }

    fn found(&self, message: &SharedString, key: &SharedString, cx: &App) -> Option<Found> {
        self.finder.as_ref()?.read(cx).found(message, key)
    }

    fn pieces(&self, at: usize, _: &SharedString, _: &mut Window, cx: &mut App) -> Vec<Piece> {
        let of = self.of(at, cx);
        of.map(|of| message::pieces(&of, at, self.today, cx))
            .unwrap_or_default()
    }
}
