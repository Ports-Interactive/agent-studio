//! The chat as the window lays it out: its card with the toolbar, the messages and the composer, and
//! beside that its side panel. A comparison's grid takes the card's place while it shows, and a
//! workflow's graph lays the chat out as a card of its own page.
use super::{
    Act,
    banners::next_message,
    column::Lies,
    find::{self, Ask},
    list::MessageList,
    recall::Recalls,
    toolbar::{Actions, Pickers, Shape, ran_agents},
    welcome::welcome,
};
use crate::{
    comparisons,
    composer::{self, Composer},
    look::HasLook,
    model::{Chat, HasModel, Place, Start, Told, replies::Sends},
    panels::{self, Panels},
    sidebar,
    ui::{
        Button, TextStyles, container_height, draws, icon, kept, layered, measured, scroll_box,
        within,
    },
    usage, workflows,
};
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AppContext as _, Context, Corners, Entity, ExternalImages,
    ExternalPaths, ExternalText, Global, InteractiveElement, IntoElement, Keystroke, ParentElement,
    Pixels, Point, Render, ScrollHandle, SharedString, Size, StyleRefinement, Styled, Subscription,
    WeakEntity, Window, canvas, div, prelude::*, px, relative,
};
/// The widths a window is narrow at: its messages' sides, and its toolbar and its side panel.
const NARROW: f32 = 1150.;
const COMPACT: f32 = 1100.;

/// How the chat lies at the left of a workflow's graph, whose page gives it its place, its edge and
/// its surface (`.workflow-chat-card`).
#[derive(Clone)]
pub struct Card {
    /// What its × does: none for a workflow that has yet to be made, whose chat stays.
    pub close: Option<Act>,
    /// In a chat a run started, the way back to the one that leads its workflow: that chat's name
    /// there, `Assistant` or `Orchestrator`, and what shows it.
    pub home: Option<(SharedString, Act)>,
}

pub struct ChatPage {
    composer: Entity<Composer>,
    panels: Entity<Panels>,
    /// The messages of the chat the window shows.
    pub(super) messages: Option<Entity<MessageList>>,
    card: Option<Card>,
    pub(super) pickers: Pickers,
    pub(super) actions: Actions,
    /// Whether the chat shown has a reply that ended, where it is held whole, for its toolbar: that
    /// is not drawn again with everything a reply reports.
    pub(super) ended: Option<bool>,
    /// Whether the chat shown ever ran a sub-agent, for its toolbar too, and what of the chat that was
    /// read from: it goes through every call.
    pub(super) ran_agents: bool,
    agents_in: Option<(SharedString, u64)>,
    /// Something else has the chat's place.
    filled: bool,
    /// Where the welcome of a new chat scrolled to.
    welcome: ScrollHandle,
    window: AnyWindowHandle,
    _hears: [Subscription; 6],
}

/// The page the window shows its chats on.
struct Page(WeakEntity<ChatPage>);

impl Global for Page {}

pub fn shown(cx: &App) -> Option<Entity<ChatPage>> {
    cx.try_global::<Page>()?.0.upgrade()
}

impl ChatPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.set_global(Page(cx.weak_entity()));
        find::bind_keys(cx);
        let model = cx.model().clone();
        let hears = [
            // Its toolbar is kept as it was drawn until the page hears of what it was drawn from.
            cx.observe(&model.workspace, Self::forget_pickers),
            cx.observe(&model.accounts, Self::forget_pickers),
            cx.observe(&model.next, Self::forget_pickers),
            cx.observe(&model.nav, Self::forget_pickers),
            cx.subscribe(&model.replies, |page, _, sends: &Sends, cx| {
                // What the user sends from the end glides into view.
                if let Some(messages) = &page.messages
                    && !cx.reduce_motion()
                    && *messages.read(cx).id() == sends.chat
                {
                    messages.read(cx).arm_glide();
                }
            }),
            cx.subscribe(&model.workspace, |page, _, told: &Told, cx| {
                let Told::Removed(gone) = told else { return };
                let recalls = Recalls::of(cx);
                recalls.update(cx, |recalls, _| recalls.forget(gone));
                let shown = page
                    .messages
                    .as_ref()
                    .map(|list| list.read(cx).id().clone());
                if shown.is_some_and(|shown| gone.contains(&shown)) {
                    composer::new_chat(Start::default(), cx);
                }
            }),
        ];
        Self {
            composer: cx.new(|cx| Composer::new(window, cx)),
            panels: cx.new(|cx| Panels::new(window, cx)),
            messages: None,
            card: None,
            pickers: Pickers::default(),
            actions: Actions::new(cx),
            ended: None,
            ran_agents: false,
            agents_in: None,
            filled: false,
            welcome: ScrollHandle::new(),
            window: window.window_handle(),
            _hears: hears,
        }
    }

    fn forget_pickers<T>(&mut self, _: Entity<T>, cx: &mut Context<Self>) {
        self.pickers.forget();
        cx.notify();
    }

    /// Whether a search of the chat shown came to its end, and what its bar says.
    #[cfg(test)]
    pub fn searched(&self, cx: &App) -> Option<(usize, usize)> {
        let finder = self.messages.as_ref()?.read(cx).finder()?.read(cx);
        finder.is_done().then(|| finder.count())
    }

    /// Lays the chat out as a card beside a workflow's graph, or with none as the window's own again.
    /// The workflow's page calls it before it draws the chat, inside the edge and the surface it
    /// gives the card.
    pub fn lie_in(&mut self, card: Option<Card>, cx: &mut Context<Self>) {
        let was = self.card.is_some();
        let is = card.is_some();
        self.card = card;
        if was != is {
            cx.notify();
        }
    }

    pub(super) fn card(&self) -> Option<&Card> {
        self.card.as_ref()
    }

    /// The chat the window shows, held whole.
    pub(super) fn shown_chat<'a>(&self, cx: &'a App) -> Option<&'a Entity<Chat>>
    where
        Self: 'a,
    {
        Some(self.messages.as_ref()?.read(cx).chat())
    }

    pub(super) fn follows_end(&self, cx: &App) -> bool {
        let messages = self.messages.as_ref();
        messages.is_none_or(|messages| messages.read(cx).is_at_its_end())
    }

    /// Looks for sub-agents in the chat shown once more than the words of its reply changed.
    fn look_for_agents(&mut self, cx: &App) {
        let looked = self.shown_chat(cx).map(|chat| {
            let chat = chat.read(cx);
            (chat, (chat.id.clone(), chat.but_words()))
        });
        let Some((chat, read)) = looked else {
            (self.ran_agents, self.agents_in) = (false, None);
            return;
        };
        if self.agents_in.as_ref() != Some(&read) {
            self.ran_agents = ran_agents(chat);
            self.agents_in = Some(read);
        }
    }

    /// Goes to the end of `chat` and follows it, where that shows.
    pub(super) fn show_end(&self, chat: &str, cx: &mut App) {
        let messages = self.messages.as_ref();
        if let Some(messages) = messages.filter(|messages| messages.read(cx).id() == chat) {
            messages.update(cx, |messages, cx| {
                messages.jump_to_end();
                cx.notify();
            });
        }
    }

    /// Does what a key of Find asks, in the chat shown: there is none on a page, and several in a
    /// comparison.
    pub(super) fn find(&self, ask: Ask, cx: &mut App) {
        let nav = cx.model().nav.read(cx);
        let in_card = self.card.is_some();
        let shows = match nav.place() {
            Place::NewChat | Place::Chat(_) => in_card || !self.filled,
            Place::Workflow(_) => in_card,
            _ => false,
        };
        let messages = self.messages.clone().filter(|_| shows);
        let (Some(messages), window) = (messages, self.window) else {
            return;
        };
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                messages.update(cx, |messages, cx| messages.find(ask, window, cx));
            });
        });
    }

    /// Takes a key pressed while nothing in the window has the keyboard: one that scrolls does so
    /// in the chat.
    pub fn take_key(&self, key: &Keystroke, window: &mut Window, cx: &mut App) {
        if let Some(messages) = self.messages.clone() {
            messages.update(cx, |messages, cx| messages.take_key(key, window, cx));
        }
    }

    pub(super) fn pick_account(&mut self, cx: &mut Context<Self>) {
        self.pickers.agent.set(true);
        cx.notify();
    }

    /// The button that closes the chat's card beside a workflow's graph.
    pub(super) fn close_button(&self) -> Option<AnyElement> {
        let close = self.card.as_ref()?.close.clone()?;
        let button = Button::icon("close-chat", icon("x", 16.), "Close the chat").hint("Close");
        let button = button.on_click(move |_, window, cx| close(window, cx));
        Some(button.into_any_element())
    }

    /// Holds the messages of the chat the window shows.
    fn follow(&mut self, lies: Lies, cx: &mut Context<Self>) {
        let model = cx.model().clone();
        let id = model.nav.read(cx).chat().cloned();
        if let Some(messages) = &self.messages
            && Some(messages.read(cx).id()) == id.as_ref()
        {
            let messages = messages.clone();
            return messages.update(cx, |messages, _| messages.lie(lies));
        }
        self.actions.close();
        let chat = id.and_then(|id| {
            model.workspace.update(cx, |workspace, cx| {
                let chat = workspace.hold(&id, cx)?;
                workspace.shown(&chat, cx);
                Some(chat)
            })
        });
        let composer = self.composer.clone();
        self.messages = chat.map(|chat| cx.new(|cx| MessageList::new(chat, &composer, lies, cx)));
        if self.messages.is_none() {
            let recalls = Recalls::of(cx);
            recalls.update(cx, |recalls, _| recalls.show(None));
        }
    }

    /// How the messages and the composer lie: how wide they get, and the room at their sides.
    fn sides(&self, chat: Option<&SharedString>, window: &Window, cx: &App) -> (Pixels, Pixels) {
        let view = window.viewport_size().width;
        let docked = chat.is_some_and(|chat| panels::docked(chat, cx));
        let (messages, composer) = match () {
            () if self.card.is_some() => (16., 12.),
            () if docked && view >= px(COMPACT) => (24., 24.),
            () if view <= px(NARROW) => (28., 28.),
            () => (40., 40.),
        };
        (px(messages), px(composer))
    }

    /// Where the messages lie, or what welcomes to a new chat.
    fn lies(&self, chat: Option<&SharedString>, window: &Window, cx: &App) -> Lies {
        let narrow = window.viewport_size().width <= px(NARROW);
        Lies {
            widest: cx.look().chat_width + px(80.),
            aside: self.sides(chat, window, cx).0,
            above: px(if narrow { 8. } else { 12. }),
            below: px(8.),
        }
    }

    /// The chat's messages, unless it has none to show.
    fn listed(&self, cx: &App) -> Option<&Entity<MessageList>> {
        let messages = self.messages.as_ref();
        messages.filter(|messages| !messages.read(cx).is_empty(cx))
    }

    /// Whether there is more of what the chat shows than its room does at once.
    fn scrolls(&self, cx: &App) -> bool {
        match self.listed(cx) {
            Some(messages) => messages.read(cx).scrolls(),
            None => self.welcome.max_offset() != Point::default(),
        }
    }

    /// The chat in its card, which is `size` large.
    fn lay(
        &mut self,
        size: Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let view = window.viewport_size().width;
        let id = cx.model().nav.read(cx).chat().cloned();
        let composer_aside = self.sides(id.as_ref(), window, cx).1;
        let lies = self.lies(id.as_ref(), window, cx);
        let widest = lies.widest;
        let shape = Shape {
            width: size.width,
            narrow: view <= px(COMPACT),
            card: self.card.is_some(),
            larger: look.text_scale > 1.1,
        };
        let chat = self.shown_chat(cx).cloned();
        let (banners, read_only) = match &chat {
            Some(chat) => {
                let chat = chat.read(cx);
                let banners = self.banners(chat, cx);
                (banners, workflows::read_only(&chat.id, cx))
            }
            None => (Vec::new(), false),
        };
        self.ended = self.has_ended_reply(cx);
        self.look_for_agents(cx);
        let (page, closes) = (cx.entity(), self.close_button().is_some());
        let toolbar = kept(
            "chat/toolbar",
            "chat/toolbar",
            size.width,
            (shape.key(), closes, self.ended, self.ran_agents),
            move |window, cx| page.update(cx, |page, cx| page.toolbar(shape, window, cx)),
            window,
            cx,
        );
        let next = chat
            .as_ref()
            .and_then(|chat| next_message(chat, window, cx));
        let messages = self.listed(cx).cloned();
        // A card beside a graph is on no layer, but for what is on one with messages that scroll.
        let on_layer = self.card.is_some() && self.scrolls(cx);
        let body = match messages {
            Some(messages) => {
                let lies = messages.read(cx).lies().key();
                let filling = StyleRefinement::default().flex_1().min_h(px(0.));
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .child(messages.cached_while(filling, lies))
                    .into_any_element()
            }
            None => {
                let welcome = welcome(&self.offered(cx), window, cx);
                scroll_box("welcome")
                    .track(&self.welcome)
                    .gutter()
                    .flex_1()
                    .min_h(px(0.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_none()
                            .justify_center()
                            .w_full()
                            .max_w(widest)
                            .mx_auto()
                            .min_h(relative(1.))
                            .px(lies.aside)
                            .pt(lies.above)
                            .pb(lies.below)
                            .child(welcome),
                    )
                    .into_any_element()
            }
        };
        // What usage opens over the conversation stays within what there is of it.
        let (above, measures) = container_height(&"conversation".into(), window, cx);
        let body = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(measures)
            .child(body);
        let foot = div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .max_w(widest)
            .mx_auto()
            .px(composer_aside)
            .pt(px(10.))
            .pb(px(if view <= px(NARROW) { 12. } else { 14. }));
        let foot = match chat.as_ref().filter(|_| read_only) {
            Some(chat) => {
                let chat = chat.read(cx);
                foot.child(self.owned(chat, cx))
            }
            None => {
                let details = usage::details(composer_aside, above, window, cx);
                let width = size.width.min(widest) - composer_aside * 2.;
                let panel = kept(
                    "chat/usage",
                    "chat/usage",
                    width,
                    (),
                    |window, cx| match usage::panel(window, cx) {
                        Some(panel) => panel,
                        None => div().into_any_element(),
                    },
                    window,
                    cx,
                );
                foot.child(self.composer.clone().kept(width, 0))
                    .child(panel)
                    .children(details)
            }
        };
        let takes_drops = !read_only && self.composer.read(cx).takes_drops(cx);
        let drops = (takes_drops && cx.has_active_drag()).then(|| self.drops(cx));
        let below = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(body)
            .child(foot);
        let below = match on_layer {
            true => layered(below).into_any_element(),
            false => below.into_any_element(),
        };
        div()
            .id("chat")
            .role(gpui_kit::Role::Region)
            .aria_label("Chat")
            .relative()
            .flex()
            .flex_col()
            .size_full()
            // A field under the pointer takes the text before the chat does.
            .can_drop(move |_, _, _| takes_drops)
            .on_drop(cx.listener(|page, text: &ExternalText, window, cx| {
                page.composer
                    .update(cx, |composer, cx| composer.drop_text(text, window, cx));
            }))
            .children(banners)
            .child(toolbar)
            .children(next)
            .child(below)
            .children(drops)
            .into_any_element()
    }

    /// Takes the files and the pictures dragged over the chat, and says so (`.image-drop-overlay`).
    fn drops(&self, cx: &mut Context<Self>) -> AnyElement {
        const OVER: &str = "chat/drops";
        let look = cx.look();
        let says = self.composer.read(cx).takes_files(cx);
        let surface = look.bg.opacity(0.88);
        let corners = Corners::all(look.radius_2xl);
        let blurred = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                window.paint_backdrop_blur(bounds, corners, px(6.), surface);
            },
        );
        let words = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(12.))
            .child(icon("paperclip", 28.).color(look.accent_strong))
            .child(
                div()
                    .text_size(look.text_lg)
                    .weight(600.)
                    .text_center()
                    .child(says),
            );
        let overlay = div()
            .absolute()
            .inset(px(12.))
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.))
            .border_1()
            .border_dashed()
            .border_color(look.accent_border)
            .rounded(look.radius_2xl)
            .invisible()
            .group_drag_over::<ExternalPaths>(OVER, |style| style.visible())
            .group_drag_over::<ExternalImages>(OVER, |style| style.visible())
            .child(blurred.absolute().size_full())
            .child(words);
        div()
            .id(OVER)
            .group(OVER)
            .absolute()
            .inset_0()
            .on_drop(cx.listener(|page, files: &ExternalPaths, window, cx| {
                let files = files.paths().to_vec();
                page.composer
                    .update(cx, |composer, cx| composer.drop_files(files, window, cx));
            }))
            .on_drop(cx.listener(|page, images: &ExternalImages, window, cx| {
                page.composer
                    .update(cx, |composer, cx| composer.drop_images(images, window, cx));
            }))
            .child(overlay)
            .into_any_element()
    }
}

impl Render for ChatPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        draws("chat");
        let look = cx.look();
        let chat = cx.model().nav.read(cx).chat().cloned();
        let compared = chat.as_ref().filter(|_| self.card.is_none());
        let compared = compared.and_then(|chat| comparisons::grid(chat, window, cx));
        let compares = compared.is_some();
        if !compares {
            let lies = self.lies(chat.as_ref(), window, cx);
            self.follow(lies, cx);
        }
        let filled = self.card.is_some() || compares;
        if filled != self.filled {
            self.filled = filled;
            let panels = self.panels.clone();
            panels.update(cx, |panels, cx| panels.fill(filled, cx));
        }
        let page = cx.entity();
        let chat =
            within(move |size, window, cx| page.update(cx, |page, cx| page.lay(size, window, cx)));
        if self.card.is_some() {
            return div().size_full().child(chat).into_any_element();
        }
        let card = div()
            .size_full()
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_xl)
            .bg(look.bg)
            .shadow(look.shadow_md.clone())
            .overflow_hidden()
            .map(|this| match compared {
                Some(grid) => this.child(grid),
                None => this.child(chat),
            });
        let panels = self.panels.clone();
        let row = panels::beside(&panels, measured("chat", card), window, cx);
        let whole = div()
            .flex()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .px(px(12.))
            .pb(px(12.))
            .child(row);
        // A browser has all of it on a layer while the messages scroll in it, or the sidebar's list
        // beside it. A comparison has its columns on one of their own.
        match sidebar::scrolls(cx) || (!compares && self.scrolls(cx)) {
            true => layered(whole).into_any_element(),
            false => whole.into_any_element(),
        }
    }
}
