//! The composer as the window holds it: the text being written with what goes with it, kept as the
//! draft of its chat (drafts/), and everything that moves with the chat it is in. How it is drawn
//! is in area.rs, above.rs, row.rs, engine/, offers.rs and limits.rs, what changes the text in
//! writing.rs, and what sending does in sending.rs.
use super::{
    asked::{Answering, Asks},
    assist::Assist,
    balance::{self, Balance},
    drafts::{
        Drafts, Told,
        saved::{Content, Key},
    },
    images::Images,
    queue,
    standing::{self, Standing},
    steer::Steers,
    talk::Tells,
};
use crate::{
    frame, kit,
    model::{
        self, Chat, ChatSettings, Goal, HasModel, Place, Start,
        accounts::ModelInfo,
        next::ScratchesChanged,
        settings::{QueuedMessage, list_of},
    },
    ui::{self, Item},
    usage::{self, Filled},
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, Global, Pixels, ScrollHandle,
    SharedString, Subscription, Task, WeakEntity, Window,
    base::input::{InputEvent, TextareaState},
};
use std::{cell::Cell, collections::HashSet, rc::Rc, time::Duration};

/// Sending turns the arrow into Stop under the same pointer, so Stop answers only once it has shown
/// for as long as a double click lasts: its second half never stops the reply.
const DOUBLE_CLICK: Duration = Duration::from_millis(500);

/// How the button that sends stands while it is the one that stops.
#[derive(Default)]
pub(super) struct Stops {
    shows: Option<Task<()>>,
    pub(super) answers: bool,
}

/// Where the button of who answers lies, whose menu a command opens.
#[derive(Clone, Default)]
pub(super) struct Opens {
    pub engine: Rc<Cell<Bounds<Pixels>>>,
}

pub struct Composer {
    pub(super) field: Entity<TextareaState>,
    pub(super) assist: Entity<Assist>,
    pub(super) drafts: Entity<Drafts>,
    /// What is written, with what goes with it. The field holds the text too.
    pub(super) content: Content,
    /// Whose draft that is.
    pub(super) key: Option<Key>,
    /// It went on with what was written before the app started.
    went_on: bool,
    /// What was being written in a chat another device deleted, until a new chat shows.
    orphaned: Option<Content>,
    pub(super) standing: Option<Standing>,
    /// Its chat, held whole for the goal its replies tell of.
    chat: Option<Entity<Chat>>,
    follows_chat: Option<Subscription>,
    pub(super) goal: Option<Goal>,
    /// How much of its context the chat uses.
    pub(super) context: Option<Filled>,
    pub(super) models: Vec<ModelInfo>,
    pub(super) steers: Steers,
    pub(super) tells: Tells,
    balance: Balance,
    /// Why something did not go, or an image was not attached.
    pub(super) trouble: Option<SharedString>,
    /// How many images are being read, for the draft it shows.
    pub(super) reading: usize,
    /// Counts the drafts shown: images read for one that was left are not attached.
    pub(super) round: u64,
    /// The images of a message are being kept, or its commands read, before it goes.
    pub(super) keeping: bool,
    pub(super) submitting: bool,
    /// What was sent while its agent was still looked for: it goes once that is found, unless something else
    /// is written by then.
    pub(super) awaits: Option<(Key, Content)>,
    /// New chats that begin once their start is prepared (worktrees).
    pub(super) starting: HashSet<SharedString>,
    /// Queued messages on their way back.
    pub(super) taking: HashSet<SharedString>,
    pub(super) stops: Stops,
    pub(super) opens: Opens,
    /// Where its text lies.
    pub(super) lies: Rc<Cell<Bounds<Pixels>>>,
    /// How far on what completes the text is scrolled.
    pub(super) offered: ScrollHandle,
    /// A queued message that comes back with the next frame.
    pub(super) takes_back: Option<QueuedMessage>,
    /// The queued message that is on its way to the running reply.
    pub(super) steering_queued: Option<SharedString>,
    /// What its running reply waits for, and the words that go as an answer to that.
    pub(super) asks: Option<Asks>,
    pub(super) answering: Option<Answering>,
}

/// The composer the window shows, for what the rest of the window asks of it.
#[derive(Default)]
pub(super) struct Shown {
    pub composer: Option<(AnyWindowHandle, WeakEntity<Composer>)>,
}

impl Global for Shown {}

pub(super) fn shown(cx: &mut App) -> &mut Shown {
    if !cx.has_global::<Shown>() {
        cx.set_global(Shown::default());
    }
    cx.global_mut::<Shown>()
}

impl Composer {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = cx.model().clone();
        let drafts = Drafts::of(cx);
        let assist = Assist::new(cx);
        let field = cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 3));
        cx.subscribe_in(&field, window, |composer, _, event, _, cx| match event {
            InputEvent::Change => composer.typed(cx),
            InputEvent::Focus => composer.look_again(cx),
            InputEvent::Blur => {
                let assist = composer.assist.clone();
                assist.update(cx, |assist, cx| assist.close(cx));
            }
            InputEvent::PressEnter { .. } => {}
        })
        .detach();
        // As all of the box around it, which the menu of the text would hide.
        let customizes = Item::new("customize", "Customize this", "paintbrush", |_, cx| {
            frame::customize("composer", cx)
        });
        ui::field_menu_ends_with(&field, customizes, cx);
        // The caret moves without a change of the text.
        cx.observe(&field, |composer, _, cx| composer.look(true, cx))
            .detach();
        cx.observe(&assist, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(
            &drafts,
            window,
            |composer, _, told, window, cx| match told {
                Told::Loaded => {
                    // What was typed before them follows what was there.
                    composer.key = None;
                    composer.follow(window, cx);
                }
                Told::Changed => composer.show_draft(false, window, cx),
            },
        )
        .detach();
        cx.observe_in(&model.workspace, window, |it, _, window, cx| {
            it.follow(window, cx)
        })
        .detach();
        cx.observe_in(&model.nav, window, |it, _, window, cx| {
            it.follow(window, cx)
        })
        .detach();
        cx.observe_in(&model.accounts, window, |it, _, window, cx| {
            it.follow(window, cx)
        })
        .detach();
        // Each poll of the relay tells of itself, and only what it says of the relay matters here.
        let mut reached = None;
        cx.observe_in(&model.link, window, move |it, link, window, cx| {
            let link = link.read(cx);
            let now = (link.pairing().clone(), link.error.is_some());
            if reached.as_ref() != Some(&now) {
                reached = Some(now);
                it.follow(window, cx);
            }
        })
        .detach();
        cx.observe_in(&model.replies, window, |it, _, window, cx| {
            it.follow(window, cx)
        })
        .detach();
        cx.subscribe_in(
            &model.next,
            window,
            |it, _, _: &ScratchesChanged, window, cx| {
                it.follow(window, cx);
            },
        )
        .detach();
        cx.observe_in(&model.next, window, |it, _, window, cx| {
            it.follow(window, cx)
        })
        .detach();
        // The sub-agent that shows on its page, whom the box writes to there.
        let on_page = crate::chat::on_page(cx);
        cx.observe_in(&on_page, window, |it, _, window, cx| it.follow(window, cx))
            .detach();
        let images = Images::of(cx);
        cx.observe(&images, |_, _, cx| cx.notify()).detach();
        // A deleted chat's queued messages go with it.
        cx.subscribe(&model.workspace, |composer, workspace, told, cx| {
            if let model::Told::Removed(chats) = told {
                composer.leaves_deleted(chats, cx);
                workspace.update(cx, |workspace, cx| {
                    workspace.change_settings(
                        |raw| queue::remove_chats(list_of(raw, "queuedMessages"), chats),
                        cx,
                    );
                });
            }
        })
        .detach();
        let client = model.client.clone();
        cx.subscribe(client.events(), |composer, _, told, cx| {
            if &*told.event == "studio-queued-waits" {
                composer.hear_wait(told, cx);
            }
        })
        .detach();
        cx.observe_window_activation(window, |composer, window, cx| {
            match window.is_window_active() {
                true => composer.comes_back(cx),
                false => composer.leaves(cx),
            }
        })
        .detach();
        shown(cx).composer = Some((window.window_handle(), cx.entity().downgrade()));
        let mut composer = Self {
            field,
            assist,
            drafts,
            content: Content::default(),
            key: None,
            went_on: false,
            orphaned: None,
            standing: None,
            chat: None,
            follows_chat: None,
            goal: None,
            context: None,
            models: Vec::new(),
            steers: Steers::default(),
            tells: Tells::default(),
            balance: Balance::default(),
            trouble: None,
            reading: 0,
            round: 0,
            keeping: false,
            submitting: false,
            awaits: None,
            starting: HashSet::new(),
            taking: HashSet::new(),
            stops: Stops::default(),
            opens: Opens::default(),
            lies: Rc::default(),
            offered: ScrollHandle::new(),
            takes_back: None,
            steering_queued: None,
            asks: None,
            answering: None,
        };
        composer.follow(window, cx);
        composer
    }

    /// Goes on as the app opens, once its drafts are read, with the new chat that showed, or the one written last.
    fn goes_on(&mut self, cx: &mut Context<Self>) {
        let model = cx.model().clone();
        let place = model.nav.read(cx).place().clone();
        let unwritten = model.next.read(cx).scratch();
        let unwritten = unwritten.is_none_or(|scratch| !scratch.filled);
        let went_on = std::mem::replace(&mut self.went_on, true);
        if went_on || place != Place::NewChat || !unwritten {
            return;
        }
        // Its tab is open again by now, or is yet to be.
        let showed = crate::frame::showed(cx).filter(|own| own.place == place);
        let shown = showed.map_or_else(|| model.nav.read(cx).page(&place), |own| own.page);
        let mut kept = model.next.read(cx).scratches().iter();
        let last = match kept.any(|scratch| scratch.id == shown) {
            true => Some(shown),
            false => self.drafts.read(cx).last_scratch(cx),
        };
        if let Some(last) = last {
            model.next.update(cx, |next, cx| next.go_on(&last, cx));
        }
    }

    /// What is typed is saved as the window is left, and shown on the device its user goes on to.
    fn leaves(&mut self, cx: &mut Context<Self>) {
        self.drafts.update(cx, |drafts, cx| {
            drop(drafts.save(cx));
            drafts.exchange_now(cx);
        });
    }

    /// The accounts were used while the window was left, here or elsewhere: a new chat nothing is
    /// written in compares them again.
    fn comes_back(&mut self, cx: &mut Context<Self>) {
        crate::worktrees::look_again(cx);
        if self.content.is_empty() {
            self.balance.read_again();
            self.weigh(cx);
        }
    }

    /// Follows the chat the window shows, and what it goes with now.
    pub(super) fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let model = cx.model().clone();
        let ready = model.workspace.read(cx).is_ready() && self.drafts.read(cx).is_loaded();
        if ready {
            self.goes_on(cx);
            self.replaces_gone(cx);
        }
        let Some(standing) = Standing::of(cx) else {
            self.standing = None;
            return cx.notify();
        };
        let settings = &standing.settings;
        self.models = model.accounts.update(cx, |accounts, cx| {
            accounts.models(settings.provider, settings.connection_id.as_ref(), cx)
        });
        let held = self.chat.as_ref().map(|chat| chat.read(cx).id.clone());
        if held != standing.chat {
            let chat = standing.chat.as_ref().and_then(|chat| {
                model
                    .workspace
                    .update(cx, |workspace, cx| workspace.hold(chat, cx))
            });
            let observed = chat.as_ref();
            let observed = observed.map(|chat| cx.observe(chat, |it, _, cx| it.read_chat(cx)));
            (self.follows_chat, self.chat) = (observed, chat);
        }
        self.tells.follow(&standing);
        let another = self.key.as_ref() != Some(&standing.key);
        let moved = !another && self.content.scope != standing.scope;
        let scope = standing.scope.clone();
        self.standing = Some(standing);
        self.read_chat(cx);
        if another {
            self.switch(window, cx);
        } else if moved {
            self.chosen_elsewhere(scope, cx);
        }
        self.look(false, cx);
        self.weigh(cx);
        self.take_held(window, cx);
        self.goes_as_found(window, cx);
        self.watch_stop(cx);
        cx.notify();
    }

    /// Its chat says something new many times a second while a reply runs, and the box is drawn again
    /// only for what of it shows here.
    fn read_chat(&mut self, cx: &mut Context<Self>) {
        let chat = self.chat.clone();
        // On the page of a sub-agent nothing written answers what its chat asks.
        let asks = chat.as_ref().filter(|_| self.talk().is_none());
        self.read_asked(asks, cx);
        let chat = chat.as_ref().map(|chat| chat.read(cx));
        let goal = chat.and_then(|chat| standing::goal(chat)).cloned();
        let of = self.standing.as_ref();
        let of = of.and_then(|own| Some((own.chat.clone()?, own.settings.clone())));
        let context = of.and_then(|(chat, settings)| usage::context_of(&chat, &settings, cx));
        if (&goal, &context) != (&self.goal, &self.context) {
            (self.goal, self.context) = (goal, context);
            cx.notify();
        }
    }

    /// A chat the window shows that another device deleted gives its place to a new one, where nothing
    /// else took that, and no new chat to another. One deleted here gives way as that is done.
    fn replaces_gone(&mut self, cx: &mut Context<Self>) {
        let model = cx.model().clone();
        let chat = model.nav.read(cx).of_chat().cloned();
        let place = model.nav.read(cx).place().clone();
        let gone = chat.filter(|chat| {
            let workspace = model.workspace.read(cx);
            workspace.row(chat).is_none() && !workspace.deleted_here(chat)
        });
        let none = place == Place::NewChat && model.next.read(cx).scratch().is_none();
        if gone.is_some() || none {
            let start = Start {
                quiet: true,
                ..Start::default()
            };
            model.next.update(cx, |next, cx| next.start(start, cx));
        }
        if let Some(gone) = gone.map(Place::Chat) {
            let by = Place::NewChat;
            model.nav.update(cx, |nav, cx| nav.replace(&gone, by, cx));
        }
    }

    /// The chats `gone` were deleted, and what is written in them with them. But what was being
    /// written in one another device deleted goes on in the new chat that takes its place, whoever
    /// opens that.
    fn leaves_deleted(&mut self, gone: &[SharedString], cx: &mut Context<Self>) {
        let written_in = self.key.as_ref().and_then(Key::of_chat);
        let Some(chat) = written_in.filter(|chat| gone.iter().any(|gone| gone == chat)) else {
            return;
        };
        let here = cx.model().workspace.read(cx).deleted_here(chat);
        let written = std::mem::take(&mut self.content);
        if let Some(key) = self.key.take() {
            self.drafts.update(cx, |drafts, cx| drafts.forget(&key, cx));
        }
        self.orphaned = Some(written).filter(|written| !here && !written.is_empty());
    }

    /// Shows the draft of another chat. The one left keeps its own.
    fn switch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(standing) = &self.standing else {
            return;
        };
        let (key, scope) = (standing.key.clone(), standing.scope.clone());
        self.key = Some(key.clone());
        self.round += 1;
        (self.reading, self.trouble) = (0, None);
        let is_new = standing.scratch.is_some();
        self.drafts.update(cx, |drafts, cx| {
            if is_new
                && drafts.content(&key).is_empty()
                && let Some(written) = self.orphaned.take()
            {
                drafts.keep(&key, written, cx);
            }
            drafts.show(key, scope.clone());
        });
        self.show_draft(true, window, cx);
        self.chosen_elsewhere(scope, cx);
    }

    /// Shows the draft as it is kept: the one of `another` chat, or this one's as another device
    /// left it.
    fn show_draft(&mut self, another: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = &self.key else {
            return;
        };
        let content = self.drafts.read(cx).content(key);
        let text = content.text.clone();
        self.content = content;
        if self.field.read(cx).value() != text {
            // The caret stays where the text before it did.
            let field = self.field.read(cx);
            let (caret, before) = (field.cursor(), field.value());
            let same = !another && !before.is_empty() && before.get(..caret) == text.get(..caret);
            let caret = if same { caret } else { text.len() };
            self.set_text(text, caret, window, cx);
        }
        self.look(false, cx);
        self.watch_stop(cx);
        cx.notify();
    }

    /// Mentions chosen under another account or in another folder are chosen again.
    fn chosen_elsewhere(&mut self, scope: SharedString, cx: &mut Context<Self>) {
        if self.content.scope == scope {
            return;
        }
        let chosen = std::mem::take(&mut self.content.mentions);
        self.content
            .stale
            .extend(chosen.into_iter().map(|mention| mention.token));
        self.content.scope = scope.clone();
        if let Some(key) = self.key.clone() {
            self.drafts.update(cx, |drafts, _| drafts.show(key, scope));
        }
        if !self.content.is_empty() {
            self.keep(cx);
        }
    }

    /// Has the lists look at the field again. `typed`: a change of the text or the caret, if there
    /// is one, is its user's.
    pub(super) fn look(&mut self, typed: bool, cx: &mut Context<Self>) {
        let field = self.field.read(cx);
        let (text, caret) = (field.value(), field.cursor());
        let typed = typed && self.assist.read(cx).differs(&text, caret);
        self.show_lists(text, caret, typed, cx);
    }

    /// Its user went to the field, which opens the list of what they left there half written.
    pub(super) fn look_again(&mut self, cx: &mut Context<Self>) {
        let field = self.field.read(cx);
        let (text, caret) = (field.value(), field.cursor());
        self.show_lists(text, caret, true, cx);
    }

    fn show_lists(
        &mut self,
        text: SharedString,
        caret: usize,
        typed: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(standing) = self.standing.clone() else {
            return;
        };
        // A sub-agent takes no command, and nothing is named to it.
        if standing.talk.is_some() {
            return self.assist.update(cx, |assist, cx| assist.close(cx));
        }
        let persistent = self.offers_persistent();
        self.assist.update(cx, |assist, cx| {
            assist.see(&standing, text, caret, persistent, typed, cx);
        });
    }

    /// The new chat's account follows the accounts' limits, where Settings has it so.
    pub(super) fn weigh(&mut self, cx: &mut Context<Self>) {
        // The accounts stay as they are under the pointer, whatever their usage does.
        let menu = kit::open_menu(cx);
        let draft = balance::Draft {
            picking: menu.is_some_and(|menu| menu.read(cx).kind() == super::engine::MENU),
            filled: !self.content.is_empty(),
            mentions: !self.content.mentions.is_empty() || !self.content.stale.is_empty(),
        };
        self.balance.weigh(draft, cx);
    }

    /// Whether the button that sends stops the reply instead: nothing is written, or what is
    /// written is already on its way to the reply.
    pub(super) fn stops_reply(&self) -> bool {
        if self.talk().is_some() {
            return self.ends_agent();
        }
        let running = self.standing.as_ref().and_then(|it| it.running.as_ref());
        let Some(running) = running else {
            return false;
        };
        let text = self.content.text.trim();
        let going = self.steers.going(running.run.as_ref());
        let nothing = text.is_empty() || going.is_some_and(|going| going == text);
        let images = !self.content.images.is_empty() || self.reading > 0 || self.keeping;
        running.stopping || nothing && !images
    }

    pub(super) fn watch_stop(&mut self, cx: &mut Context<Self>) {
        if !self.stops_reply() {
            self.stops = Stops::default();
        } else if self.stops.shows.is_none() {
            self.stops.shows = Some(cx.spawn(async move |composer, cx| {
                cx.background_executor().timer(DOUBLE_CLICK).await;
                let _ = composer.update(cx, |composer, cx| {
                    composer.stops.answers = true;
                    cx.notify();
                });
            }));
        }
    }

    /// The model the next message goes to, as its account lists it.
    pub(super) fn model(&self) -> Option<&ModelInfo> {
        let settings = &self.standing.as_ref()?.settings;
        self.models.iter().find(|model| model.id == settings.model)
    }

    /// Whether the chat drives a dynamic workflow, whose turns end for it to be woken.
    pub(super) fn orchestrates(&self, cx: &App) -> bool {
        let Some(standing) = &self.standing else {
            return false;
        };
        let drives = |chat: &SharedString| {
            let role = crate::workflows::role(chat, cx);
            matches!(role, Some(crate::workflows::Role::Orchestrator(_)))
        };
        let begins = standing.flow.as_ref();
        standing.chat.as_ref().is_some_and(drives)
            || begins.is_some_and(|flow| flow.mission && flow.id.is_none())
    }

    /// Whether Codex's Persistent mode can be chosen: the model offers it, or the chat is in it.
    pub(super) fn offers_persistent(&self) -> bool {
        let Some(standing) = &self.standing else {
            return false;
        };
        let offered = self.model().is_some_and(|model| model.persistent);
        standing.settings.provider == crate::model::Provider::Codex
            && (standing.settings.persists() || offered)
    }

    /// Changes what the next message goes with.
    pub(super) fn change(
        &mut self,
        change: impl FnOnce(&mut ChatSettings),
        cx: &mut Context<Self>,
    ) {
        let next = cx.model().next.clone();
        next.update(cx, |next, cx| {
            let mut settings = next.settings(cx);
            change(&mut settings);
            next.change(settings, None, cx);
        });
    }

    /// Whether the start of the new chat it writes is being prepared.
    pub(super) fn is_starting(&self) -> bool {
        let scratch = self.standing.as_ref().and_then(|it| it.scratch.as_ref());
        scratch.is_some_and(|scratch| self.starting.contains(scratch))
    }
}
