//! The messages of the chat shown, in their column (column/): which there are, when one is made
//! again, and where their reader is among them.
use super::{
    Of, Piece,
    ahead::Ahead,
    changed,
    column::{Handle, Lies, Messages, Place, column},
    find::{Ask, Finder},
    message,
    readable::readable,
    recall::Recalls,
    started,
};
use crate::{
    composer::Composer,
    format::{self, Millis},
    look::{HasLook, Tokens},
    model::{Block, Chat, HasModel, Message, Reading},
    motion::{entering, fading},
    questions,
    text::{self, Found},
    ui::{
        Button, Held, Hinted, TextStyles, Touchable, bar_room, draws, faded, icon, measured,
        ringed, spinner,
    },
    work, workflows,
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, EntityId, FocusHandle, InteractiveElement,
    IntoElement, Keystroke, ParentElement, Render, Role, SharedString, StatefulInteractiveElement,
    Styled, Subscription, Task, WeakEntity, Window, base, div, px,
};
use std::{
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

pub struct MessageList {
    focus: FocusHandle,
    chat: Entity<Chat>,
    id: SharedString,
    handle: Handle,
    composer: WeakEntity<Composer>,
    lies: Lies,
    /// Where its reader was, until the chat is read.
    begins: Option<Place>,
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
    _hears: [Subscription; 3],
    _waits: Task<()>,
    _days: Task<()>,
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
    pub fn new(
        chat: Entity<Chat>,
        composer: &Entity<Composer>,
        lies: Lies,
        cx: &mut Context<Self>,
    ) -> Self {
        let id = chat.read(cx).id.clone();
        let recalls = Recalls::of(cx);
        // The chat before keeps its place, and this one takes over once it is read.
        let begins = recalls.update(cx, |recalls, _| {
            recalls.show(None);
            recalls.place(&id)
        });
        let standing = cx.model().reservations.clone();
        let mut named = standing.read(cx).names(&id);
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
                    let today = format::start_of_day(cx.model().clock.read(cx).now());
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
            handle,
            composer: composer.downgrade(),
            lies,
            begins,
            today: format::start_of_day(cx.model().clock.read(cx).now()),
            look: cx.look(),
            slow: false,
            finder: None,
            ahead: Ahead::default(),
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

    /// Where its messages lie from now on.
    pub fn lie(&mut self, lies: Lies) {
        self.lies = lies;
    }

    /// Where they lie, which whoever keeps the view as it was drawn goes by too.
    pub fn lies(&self) -> Lies {
        self.lies
    }

    /// There is more of it than fits.
    pub fn scrolls(&self) -> bool {
        self.handle.with(|column| column.scrolls())
    }

    /// Its reader is at its end, or it follows that.
    pub fn is_at_its_end(&self) -> bool {
        self.handle.with(|column| column.is_at_its_end())
    }

    /// The next message glides into view, where its reader is at the end.
    pub fn arm_glide(&self) {
        self.handle.with(|column| column.arm_glide());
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

    /// Goes to the end and follows it.
    pub fn jump_to_end(&self) {
        self.handle.with(|column| column.follow_end());
    }

    /// Takes the chat's messages as they are now.
    fn follow(&mut self, cx: &mut Context<Self>) {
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
        if chat.reading != Reading::Whole {
            return;
        }
        if let Some(place) = self.begins.take() {
            self.handle.with(|column| column.go_back(place));
        }
        let (recalls, shown) = (Recalls::of(cx), (self.id.clone(), self.handle.clone()));
        recalls.update(cx, |recalls, _| {
            if !recalls.shows(&self.id) {
                recalls.show(Some(shown));
            }
        });
    }

    /// Has the rows measured again where another font, size or color made them.
    fn follow_look(&mut self, cx: &App) {
        let look = cx.look();
        if Rc::ptr_eq(&self.look, &look) {
            return;
        }
        let shape = |look: &Tokens| {
            let faces = [&look.interface, &look.chat, &look.code].map(|face| face.family.clone());
            let sizes = [
                look.text_scale,
                look.chat_scale,
                look.code_scale,
                look.leading_prose,
            ];
            (faces, sizes, look.scale)
        };
        if shape(&self.look) != shape(&look) {
            self.handle.with(|column| column.forget_heights());
        }
        self.look = look;
    }

    /// The way back to the latest messages, at the lower left of the view, in the avatars' column
    /// rather than over the prose.
    fn jump(&self, live: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let held = Held::new("jump-to-latest", None, true, window, cx);
        let hovered = held.hovered();
        let (color, border) = match (live, hovered) {
            // The chat's reply still runs below.
            (true, _) => (look.accent_text, look.accent_border),
            (false, true) => (look.text, look.border_hover),
            (false, false) => (look.text_secondary, look.border_strong),
        };
        let background = if hovered {
            look.surface_3
        } else {
            look.surface_overlay
        };
        let background = fading(&held.id, "background", background, window, cx);
        let border = fading(&held.id, "border", border, window, cx);
        let color = fading(&held.id, "color", color, window, cx);
        let shown = entering(&held.id, look.duration_fast, window, cx);
        let side = look.control_md.min(px(40.));
        let button = base::Button::new(held.id.clone())
            .track_focus(&held.focus)
            .touches(&held.touch)
            .accessibility_label("Jump to latest")
            .hint("Jump to latest")
            .flex()
            .items_center()
            .justify_center()
            .size(side)
            .border_1()
            .border_color(border)
            .rounded_full()
            .bg(background)
            .shadow(look.shadow_md.clone())
            .cursor_pointer()
            .child(icon("arrow-down", 16.).color(color))
            .on_click(
                cx.listener(|list, event: &gpui_kit::ClickEvent, window, cx| {
                    list.jump_to_end();
                    // A key press leaves no button to keep the keyboard on.
                    if event.is_keyboard() {
                        let _ = list
                            .composer
                            .update(cx, |composer, cx| composer.focus(window, cx));
                    }
                    cx.notify();
                }),
            );
        let button = ringed(button, &held, side / 2.);
        // Beside the scrollbar's room, as the messages are.
        div()
            .absolute()
            .left_0()
            .right(bar_room(window))
            .bottom(px(8.))
            .child(
                div()
                    .flex()
                    .w_full()
                    .max_w(self.lies.widest)
                    .mx_auto()
                    .px(self.lies.aside)
                    .child(faded(button, shown).reaching(px(16.))),
            )
            .into_any_element()
    }

    /// What stands in the messages' place while there are none to show.
    fn waits(&self, error: Option<SharedString>, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let place = div()
            .flex()
            .flex_col()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .px(self.lies.aside);
        let Some(error) = error else {
            let slow = self.slow;
            let turns = slow.then(|| spinner(18., look.text_faint, cx));
            return place.children(turns).into_any_element();
        };
        let again = cx.listener(|list, _: &gpui_kit::ClickEvent, _, cx| {
            let workspace = cx.model().workspace.clone();
            workspace.update(cx, |workspace, _| workspace.read_again(&list.id));
        });
        let why = format!("This chat could not be read. {error}");
        place
            .child(
                div()
                    .id("unread")
                    .role(Role::Alert)
                    .text_size(look.text_base)
                    .leading(look.leading_normal)
                    .text_color(look.danger)
                    .child(readable("why", why)),
            )
            .child(Button::new("read-again", "Try again").on_click(again))
            .into_any_element()
    }
}

impl Render for MessageList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        draws("messages");
        self.follow_look(cx);
        let chat = self.chat.read(cx);
        if chat.messages.is_empty() {
            let error = match &chat.reading {
                Reading::Failed(error) => Some(error.clone()),
                _ => None,
            };
            return self.waits(error, cx);
        }
        let live = chat.running().is_some();
        self.look_ahead(window, cx);
        let finder = self.finder.as_ref().map(|(finder, _)| finder.clone());
        let shown = Shown {
            today: Some(self.today),
            read_only: workflows::read_only(&self.id, cx),
            finder: finder.clone(),
            ..shown(&self.chat, cx)
        };
        let id = SharedString::from(format!("messages/{}", self.id));
        let messages = column(id, &self.handle, Rc::new(shown), self.lies, live);
        let offers = self.handle.with(|column| column.offers_end());
        let jump = offers.then(|| self.jump(live, window, cx));
        div()
            .relative()
            .size_full()
            .child(measured("messages", messages))
            .children(jump)
            .children(finder)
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
    let id = chat.read(cx).id.clone();
    Shown {
        chat: chat.clone(),
        today: None,
        read_only: true,
        started: started::count(&id, cx),
        recalled: Recalls::of(cx).read(cx).changes(&id),
        finder: None,
        id,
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
    id: SharedString,
    /// The day its days are named from, where they divide it.
    today: Option<Millis>,
    read_only: bool,
    /// How many chats its agent started, whose cards its replies show.
    started: usize,
    /// How often something of it was opened or closed, or came and went.
    recalled: u64,
    /// Marks the words it finds.
    finder: Option<Entity<Finder>>,
}

impl Shown {
    /// The message at `at`, for whoever makes its pieces.
    pub fn of(&self, at: usize, cx: &App) -> Option<Of> {
        let messages = &self.chat.read(cx).messages;
        Some(Of {
            chat: self.chat.clone(),
            chat_id: self.id.clone(),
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
        // Its day, and what it ran otherwise than the reply before.
        let before = at.checked_sub(1).map(|before| &chat.messages[before].id);
        before.hash(&mut hash);
        let last = at + 1 == chat.messages.len();
        last.hash(&mut hash);
        if work::lists_whole_chat(id, cx) {
            chat.but_words().hash(&mut hash);
        }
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

    fn changes(&self, at: usize, _: &SharedString, cx: &mut App) -> u64 {
        let messages = &self.chat.read(cx).messages;
        messages.get(at).map_or(0, |message| message.changes)
    }

    fn but_words(&self, cx: &App) -> Option<(EntityId, u64)> {
        Some((self.chat.entity_id(), self.chat.read(cx).but_words()))
    }

    fn opened(&self, _: usize, id: &SharedString, cx: &mut App) -> u64 {
        // Each only ever counts up.
        work::generation(id, cx).wrapping_add(self.recalled)
    }

    fn arrived(&self, _: usize, id: &SharedString, cx: &mut App) -> u64 {
        work::arrived(id, cx)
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
