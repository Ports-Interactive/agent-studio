//! The chat as the window shows it: its head, its messages, and under them what is over the message box,
//! that box and what is left of its account. A comparison's grid takes their place while it shows, and
//! a workflow's page lays the chat out as a part of its own. A sub-agent of a chat has the same page, over
//! the conversation its chat records of it (`work::within`).
#[cfg(feature = "checks")]
use super::column::Column;
use super::{
    column::Lies,
    find::{self, Ask},
    head::{self, Naming},
    list::{MessageList, Moved, way_back},
    recall::Recalls,
    start, whose,
};
use crate::{
    comparisons,
    composer::{self, Composer},
    customize,
    frame::{self, Fit},
    kit::{El, el, icon, keeps, standing},
    model::{Chat, HasModel, Place, Told, Within, replies::Sends},
    panel, sidebar,
    ui::draws,
    work::within::Inside,
    workflows,
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, ExternalText, Global, IntoElement,
    Keystroke, Render, ScrollHandle, SharedString, StyleRefinement, Subscription, WeakEntity,
    Window, prelude::*, px,
};

pub struct ChatPage {
    composer: Entity<Composer>,
    /// The messages of the chat the window shows, or of the sub-agent of one.
    pub(super) messages: Option<Entity<MessageList>>,
    moved: Option<Subscription>,
    /// The conversation of that sub-agent, which goes on as its chat does.
    inside: Option<(Inside, Subscription)>,
    /// It lies beside a workflow's graph, whose page gives it its place.
    beside: bool,
    /// The name of the chat, while that is being changed.
    pub(super) naming: Option<Naming>,
    /// Something else has the chat's place.
    filled: bool,
    /// Where the welcome of a new chat scrolled to.
    welcome: ScrollHandle,
    window: AnyWindowHandle,
    _hears: [Subscription; 2],
}

/// The page the window shows its chats on.
struct Page(WeakEntity<ChatPage>);

impl Global for Page {}

pub fn shown(cx: &App) -> Option<Entity<ChatPage>> {
    cx.try_global::<Page>()?.0.upgrade()
}

/// How far the chat the window shows is short of its end as it was drawn last, and the names of its rows on screen,
/// for the checks in a window.
#[cfg(feature = "checks")]
pub fn stands(cx: &App) -> Option<(f64, Vec<SharedString>)> {
    let page = shown(cx)?;
    let messages = page.read(cx).messages.as_ref()?.read(cx);
    let stands = |column: &mut Column| {
        let rows = column.shown().iter();
        let names = rows.map(|(at, _)| column.piece(*at).key.clone()).collect();
        (column.short_of_end(), names)
    };
    Some(messages.handle().with(stands))
}

impl ChatPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.set_global(Page(cx.weak_entity()));
        find::bind_keys(cx);
        whose::on_page(cx);
        let model = cx.model().clone();
        let hears = [
            cx.subscribe(&model.replies, |page, _, sends: &Sends, cx| {
                // What the user sends comes into view as they look.
                if let Some(messages) = &page.messages
                    && *messages.read(cx).id() == sends.chat
                {
                    messages.update(cx, |messages, cx| messages.arm_glide(cx));
                }
            }),
            cx.subscribe(&model.workspace, |page, _, told: &Told, cx| {
                let Told::Removed(gone) = told else { return };
                let recalls = Recalls::of(cx);
                recalls.update(cx, |recalls, _| recalls.forget(gone));
                whose::forget(gone, cx);
                let shown = page.shown_chat(cx);
                let shown = shown.map(|chat| chat.read(cx).owner().clone());
                // One deleted here gives way as that is done. What is being written in one another
                // device deleted goes on in a new chat, which the message box opens.
                let here = |id: &SharedString| cx.model().workspace.read(cx).deleted_here(id);
                if let Some(shown) = shown.filter(|id| gone.contains(id) && !here(id))
                    && composer::is_empty(cx)
                {
                    sidebar::leaves(&shown, gone, cx);
                }
            }),
        ];
        Self {
            composer: cx.new(|cx| Composer::new(window, cx)),
            messages: None,
            moved: None,
            inside: None,
            beside: false,
            naming: None,
            filled: false,
            welcome: ScrollHandle::new(),
            window: window.window_handle(),
            _hears: hears,
        }
    }

    /// Whether a search of the chat shown came to its end, and what its bar says.
    #[cfg(test)]
    pub fn searched(&self, cx: &App) -> Option<(usize, usize)> {
        let finder = self.messages.as_ref()?.read(cx).finder()?.read(cx);
        finder.is_done().then(|| finder.count())
    }

    /// Lays the chat out beside a workflow's graph, or as the window's own again. The workflow's page
    /// calls it before it draws the chat.
    pub fn lies_beside(&mut self, beside: bool, cx: &mut Context<Self>) {
        if self.beside != beside {
            self.beside = beside;
            cx.notify();
        }
    }

    /// The chat the window shows, held whole.
    pub(super) fn shown_chat<'a>(&self, cx: &'a App) -> Option<&'a Entity<Chat>>
    where
        Self: 'a,
    {
        Some(self.messages.as_ref()?.read(cx).chat())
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
        let shows = match nav.place() {
            Place::NewChat | Place::Chat(_) | Place::Agent { .. } => self.beside || !self.filled,
            Place::Workflow(_) => self.beside,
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

    /// What stands in the message box's place in a chat that takes nothing from the user, and in its
    /// sub-agents: whose it is.
    fn owned(&self, chat: &Chat, cx: &App) -> El {
        let run = workflows::run_of(chat.owner(), cx);
        let title = run.as_ref().map(|run| run.title.clone());
        let line = el("div.strip").role("note");
        let mark = match run.is_some_and(|run| run.dynamic) {
            true => "target",
            false => "workflow",
        };
        let words = title.map_or("Part of a workflow".into(), |title| {
            format!("Part of {title}")
        });
        line.child(icon(mark, 15.)).child(el("span").child(words))
    }

    /// Holds the messages of the chat the window shows, or of the sub-agent of one.
    pub(super) fn follow(&mut self, cx: &mut Context<Self>) {
        let model = cx.model().clone();
        let place = model.nav.read(cx).place().clone();
        let within = match &place {
            Place::Agent { chat, id } => Some(Within {
                chat: chat.clone(),
                agent: id.clone(),
            }),
            _ => None,
        };
        let id = place.of_chat().cloned();
        let shows = within.as_ref().map(Within::id).or(id.clone());
        if let Some(messages) = &self.messages
            && Some(messages.read(cx).id()) == shows.as_ref()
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
        self.inside = None;
        let chat = match within {
            None => chat,
            Some(within) => chat.map(|of| {
                let inside = Inside::new(of.clone(), within.agent, cx);
                let own = inside.chat().clone();
                let hears = cx.observe(&of, |page, _, cx| {
                    if let Some((inside, _)) = &mut page.inside {
                        inside.follow(cx);
                    }
                });
                self.inside = Some((inside, hears));
                own
            }),
        };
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

    /// How wide the column is that its message box stands in, as the sheet has it: `.col` on the page, and
    /// `.w-side .col` in the panel beside a workflow's graph.
    fn column(&self, window: &Window, cx: &App) -> f32 {
        match self.beside {
            true => (workflows::panel_wide(window, cx) - 24.).max(0.),
            false => frame::column_wide(frame::page_wide(window, cx), window, cx),
        }
    }

    /// What is under the messages: what is over the message box, that box, and what is left of its
    /// account.
    fn below(&mut self, chat: &Entity<Chat>, window: &mut Window, cx: &mut Context<Self>) -> El {
        let column = el("div.col");
        if whose::is_gone(chat, cx) {
            return el("div.below");
        }
        if workflows::read_only(chat.read(cx).owner(), cx) {
            let chat = chat.read(cx);
            return el("div.below").child(column.child(self.owned(chat, cx)));
        }
        let wide = self.column(window, cx);
        let strip = super::strip::strip(chat, self.messages.as_ref(), wide, window, cx);
        let below = composer::below(wide, window, cx);
        el("div.below").child(column.children(strip).children(below))
    }
}

/// The messages have the whole width: their column takes its own by the sheet. Its end stands a little
/// above what is under them.
const LIES: Lies = Lies {
    widest: px(1e5),
    aside: px(0.),
    above: px(0.),
    below: px(10.),
};

impl Render for ChatPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        draws("chat");
        let place = cx.model().nav.read(cx).place().clone();
        let id = cx.model().nav.read(cx).chat().cloned();
        let compared = id.as_ref().filter(|_| !self.beside);
        let compared = compared.and_then(|chat| comparisons::grid(chat, window, cx));
        let compares = compared.is_some();
        if !compares {
            self.follow(cx);
        }
        self.filled = self.beside || compares;
        let view = el("div.view").key("chat").role("region").says("Chat");
        if let Some(grid) = compared {
            let lead = id.as_ref().map(|id| comparisons::listed_by(id, cx));
            let row = lead.and_then(|id| cx.model().workspace.read(cx).row(&id).cloned());
            let head = row.map(|row| {
                let naming = head::naming(&mut self.naming, &row, window, cx);
                let acts = comparisons::acts(&row.id, cx);
                head::head_of_runs(&row, naming, acts, window, cx)
            });
            return view.children(head).put(grid);
        }
        let Some(chat) = self.shown_chat(cx).cloned() else {
            let (composer, wide) = (&self.composer, self.column(window, cx));
            return match self.beside {
                true => {
                    let begins = start::begin(composer, wide, &self.welcome, window, cx);
                    start::taking(view.child(begins), composer, cx)
                }
                false => start::start(composer, wide, &self.welcome, window, cx),
            };
        };
        // What the chat used and its reader opened has its place until that is put away, and that of a
        // sub-agent's page, beside which the chat's panel stands.
        let owner = chat.read(cx).owner().clone();
        let whole = cx.model().workspace.read(cx).held(&owner);
        if !self.beside
            && let Some(opened) = whole.and_then(|whole| panel::large(&whole, window, cx))
        {
            return view.child(opened);
        }
        let id = owner;
        let listed = cx.model().workspace.read(cx).row(&id).is_some();
        let heads = !self.beside && listed;
        let wide = px(frame::page_wide(window, cx));
        let head = heads.then(|| {
            // What it is drawn from beside what it reads.
            let fit = Fit::of(window);
            // A chat is heard of with every word its reply writes, none of which its head tells.
            let agent = {
                let own = chat.read(cx);
                let within = own.within.as_ref();
                within.map(|within| (within.agent.clone(), own.title.clone()))
            };
            let of = (
                (id.clone(), agent.clone()),
                (fit.phone(), fit.slim()),
                frame::tabbed(window, cx),
                frame::mac_buttons::beside_page(window, cx).to_bits(),
                window.is_maximized(),
                cx.has_active_drag(),
            );
            let draw = move |page: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                let row = cx.model().workspace.read(cx).row(&id).cloned();
                let head = row.map(|row| match &agent {
                    Some((id, name)) => head::head_of_agent(&row, id, name.clone(), window, cx),
                    None => {
                        let naming = head::naming(&mut page.naming, &row, window, cx);
                        head::head(&row, naming, window, cx)
                    }
                });
                head.unwrap_or_else(|| el("header.head")).into_any_element()
            };
            keeps("chat/head", "chat/head", wide, of, draw, window, cx)
        });
        // Whose it is, where it works for another chat.
        let whose = whose::works_for(&place, cx).filter(|_| heads);
        let whose = whose.map(|_| {
            let shown = chat.read(cx).id.clone();
            let draw = move |_: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                let line = whose::line(&place, cx);
                line.unwrap_or_else(|| el("div.whose")).into_any_element()
            };
            keeps("chat/whose", "chat/whose", wide, shown, draw, window, cx)
        });
        let messages = self.listed(cx).cloned();
        let list = match &messages {
            Some(messages) => {
                let filling = StyleRefinement::default().size_full();
                let own = el("div.chat.pages").key("messages/box");
                customize::part(own, "messages", 0, true)
                    .put(messages.clone().cached_while(filling, standing(cx)))
            }
            None if whose::is_gone(&chat, cx) => {
                let says = el("p").child("This sub-agent is no longer in its chat.");
                el("div.chat")
                    .key("messages/box")
                    .child(el("div.empty").role("note").child(says))
            }
            // It is being read.
            None => el("div.chat").key("messages/box"),
        };
        let finder = messages.as_ref().and_then(|list| list.read(cx).bar());
        let back = messages.as_ref().and_then(|list| way_back(list, cx));
        let below = self.below(&chat, window, cx);
        let read_only = workflows::read_only(chat.read(cx).owner(), cx);
        let takes = !read_only && self.composer.read(cx).takes_drops(cx);
        let drops = (takes && cx.has_active_drag()).then(|| start::drops(&self.composer, cx));
        let view = view.children(head).children(whose);
        let view = match finder {
            Some(finder) => view.put(finder),
            None => view,
        };
        view.child(list)
            .child(below.children(back))
            .children(drops)
            // A field under the pointer takes the text before the chat does.
            .can_drop(move |_, _, _| takes)
            .on_drop(cx.listener(|page, text: &ExternalText, window, cx| {
                page.composer
                    .update(cx, |composer, cx| composer.drop_text(text, window, cx));
            }))
    }
}
