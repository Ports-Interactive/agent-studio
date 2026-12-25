//! The chat as the window shows it: its head, its messages, and under them what is over the message box,
//! that box and what is left of its account. A comparison's grid takes their place while it shows, and
//! a workflow's page lays the chat out as a part of its own.
use super::{
    Act,
    column::Lies,
    find::{self, Ask},
    head::{self, Naming},
    list::{MessageList, Moved, way_back},
    recall::Recalls,
    toolbar::Pickers,
    welcome::welcome,
};
use crate::{
    comparisons,
    composer::{self, Composer},
    frame,
    kit::{El, el, icon, standing},
    look::HasLook,
    model::{Chat, HasModel, Place, Start, Told, replies::Sends},
    ui::{container_height, draws, scroll_box},
    usage, workflows,
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, ExternalImages,
    ExternalPaths, ExternalText, Global, IntoElement, Keystroke, Render, ScrollHandle,
    SharedString, StyleRefinement, Subscription, WeakEntity, Window, div, prelude::*, px, relative,
};

/// How the chat lies beside a workflow's graph, whose page gives it its place.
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
    /// The messages of the chat the window shows.
    pub(super) messages: Option<Entity<MessageList>>,
    moved: Option<Subscription>,
    card: Option<Card>,
    pub(super) pickers: Pickers,
    /// The name of the chat, while that is being changed.
    pub(super) naming: Option<Naming>,
    /// Something else has the chat's place.
    filled: bool,
    /// Where the welcome of a new chat scrolled to.
    welcome: ScrollHandle,
    window: AnyWindowHandle,
    _hears: [Subscription; 7],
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
            // Its head is kept as it was drawn until the page hears of what it was drawn from.
            cx.observe(&model.workspace, Self::forget_pickers),
            cx.observe(&model.accounts, Self::forget_pickers),
            cx.observe(&model.next, Self::forget_pickers),
            cx.observe(&model.nav, Self::forget_pickers),
            cx.observe(&model.frame, Self::forget_pickers),
            cx.subscribe(&model.replies, |page, _, sends: &Sends, cx| {
                // What the user sends from the end comes into view as they look.
                if let Some(messages) = &page.messages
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
            messages: None,
            moved: None,
            card: None,
            pickers: Pickers::default(),
            naming: None,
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

    /// Lays the chat out as a part of a workflow's page, or with none as the window's own again. That
    /// page calls it before it draws the chat.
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

    /// What stands in the message box's place in a chat that takes nothing from the user: whose it is, or
    /// the way back to the chat that leads its workflow.
    fn owned(&self, chat: &Chat, cx: &App) -> El {
        let run = workflows::run_of(&chat.id, cx);
        let title = run.as_ref().map(|run| run.title.clone());
        let line = el("div.strip").role("note");
        if let Some((name, go)) = self.card().and_then(|card| card.home.clone()) {
            let back = el("button.quiet").key("workflow-home").child(icon("arrow-left", 14.));
            let back = back.child(name).press(move |_, window, cx| go(window, cx));
            let of = title.map_or(String::new(), |title| title.to_string());
            return line.child(back).child(el("span").child(of));
        }
        let mark = match run.is_some_and(|run| run.dynamic) {
            true => "target",
            false => "workflow",
        };
        let words = title.map_or("Part of a workflow".into(), |title| format!("Part of {title}"));
        line.child(icon(mark, 15.)).child(el("span").child(words))
    }

    /// Holds the messages of the chat the window shows.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let model = cx.model().clone();
        let id = model.nav.read(cx).chat().cloned();
        if let Some(messages) = &self.messages
            && Some(messages.read(cx).id()) == id.as_ref()
        {
            return;
        }
        let chat = id.and_then(|id| {
            model.workspace.update(cx, |workspace, cx| {
                let chat = workspace.hold(&id, cx)?;
                workspace.shown(&chat, cx);
                Some(chat)
            })
        });
        self.messages = chat.map(|chat| cx.new(|cx| MessageList::new(chat, LIES, cx)));
        // The way back to the end stands in the page.
        self.moved = self
            .messages
            .as_ref()
            .map(|list| cx.subscribe(list, |_, _, _: &Moved, cx| cx.notify()));
        if self.messages.is_none() {
            let recalls = Recalls::of(cx);
            recalls.update(cx, |recalls, _| recalls.show(None));
        }
    }

    /// The chat's messages, unless it has none to show.
    fn listed(&self, cx: &App) -> Option<&Entity<MessageList>> {
        let messages = self.messages.as_ref();
        messages.filter(|messages| !messages.read(cx).is_empty(cx))
    }

    /// What welcomes to a new chat, in the messages' place.
    fn welcomes(&mut self, window: &mut Window, cx: &mut Context<Self>) -> El {
        let look = cx.look();
        let welcome = welcome(&self.offered(cx), window, cx);
        let inside = scroll_box("welcome")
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
                    .max_w(look.chat_width + px(80.))
                    .mx_auto()
                    .min_h(relative(1.))
                    .px(px(28.))
                    .child(welcome),
            );
        el("div.chat").put(div().flex().flex_col().size_full().child(inside))
    }

    /// Takes the files and the pictures dragged over the chat, and says so.
    fn drops(&self, cx: &mut Context<Self>) -> El {
        const OVER: &str = "chat/drops";
        let says = self.composer.read(cx).takes_files(cx);
        let inside = div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .invisible()
            .group_drag_over::<ExternalPaths>(OVER, |style| style.visible())
            .group_drag_over::<ExternalImages>(OVER, |style| style.visible())
            .child(says);
        let own = div()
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
            .child(inside);
        el("div.dropping").put(own)
    }

    /// What is under the messages: what is over the message box, that box, and what is left of its
    /// account.
    fn below(
        &mut self,
        chat: Option<&Entity<Chat>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> El {
        let read_only = chat.is_some_and(|chat| workflows::read_only(&chat.read(cx).id, cx));
        let column = el("div.col");
        let (above, measures) = container_height(&"conversation".into(), window, cx);
        let column = match chat.filter(|_| read_only) {
            Some(chat) => {
                let chat = chat.read(cx);
                column.child(self.owned(chat, cx))
            }
            None => {
                let strip = chat.and_then(|chat| super::strip::strip(chat, window, cx));
                let wide = frame::page_wide(window, cx);
                let width = px(frame::column_wide(wide, window, cx));
                let details = usage::details(px(0.), above, window, cx);
                let limits = usage::panel(window, cx);
                let mut column = column
                    .children(strip)
                    .put(self.composer.clone().kept(width, standing(cx)));
                if let Some(limits) = limits {
                    column = column.put(limits);
                }
                if let Some(details) = details {
                    column = column.put(details);
                }
                column
            }
        };
        el("div.below").put(measures).child(column)
    }
}

/// The messages have the whole width: their column takes its own by the sheet.
const LIES: Lies = Lies {
    widest: px(1e5),
    aside: px(0.),
    above: px(0.),
    below: px(0.),
};

impl Render for ChatPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        draws("chat");
        let id = cx.model().nav.read(cx).chat().cloned();
        let compared = id.as_ref().filter(|_| self.card.is_none());
        let compared = compared.and_then(|chat| comparisons::grid(chat, window, cx));
        let compares = compared.is_some();
        if !compares {
            self.follow(cx);
        }
        self.filled = self.card.is_some() || compares;
        let view = el("div.view").key("chat").role("region").says("Chat");
        if let Some(grid) = compared {
            return view.put(grid);
        }
        let chat = self.shown_chat(cx).cloned();
        let head = chat.as_ref().filter(|_| self.card.is_none()).and_then(|chat| {
            let id = chat.read(cx).id.clone();
            let row = cx.model().workspace.read(cx).row(&id)?.clone();
            let naming = head::naming(&mut self.naming, &row, window, cx);
            Some(head::head(&row, naming, window, cx))
        });
        let messages = self.listed(cx).cloned();
        let list = match &messages {
            Some(messages) => {
                let filling = StyleRefinement::default().size_full();
                let own = el("div.chat.pages").key("messages/box");
                own.put(messages.clone().cached_while(filling, standing(cx)))
            }
            None => self.welcomes(window, cx),
        };
        let finder = messages.as_ref().and_then(|list| list.read(cx).bar());
        let back = messages.as_ref().and_then(|list| way_back(list, cx));
        let below = self.below(chat.as_ref(), window, cx);
        let read_only = chat.is_some_and(|chat| workflows::read_only(&chat.read(cx).id, cx));
        let takes = !read_only && self.composer.read(cx).takes_drops(cx);
        let drops = (takes && cx.has_active_drag()).then(|| self.drops(cx));
        let view = view.children(head);
        let view = match finder {
            Some(finder) => view.put(finder),
            None => view,
        };
        view.child(list.children(drops))
            .child(below.children(back))
            // A field under the pointer takes the text before the chat does.
            .can_drop(move |_, _, _| takes)
            .on_drop(cx.listener(|page, text: &ExternalText, window, cx| {
                page.composer
                    .update(cx, |composer, cx| composer.drop_text(text, window, cx));
            }))
    }
}
