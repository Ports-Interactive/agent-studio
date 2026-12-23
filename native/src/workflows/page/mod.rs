//! A workflow's page: its graph, in the place of the chat, and its chat as a card at the graph's left
//! while that is open (`.chat-workspace.graph-first` in src/routes/+page.svelte). A new workflow shows
//! the graph it starts with beside its chat until its first message makes it, and a workflow or run
//! without a chat shows alone.
mod dialogs;
mod draft;
mod editor;
mod editor_view;
mod header;
mod menu;
pub mod panel;
mod run_view;
pub mod runs;
mod settings;
pub mod side;
mod start;
mod trouble;
mod view;

pub use editor::{Editor, triggers};
pub use menu::{Item as MenuItem, MenuAt, Opened as OpenedMenu, menu};

use super::going;
use crate::{
    chat::{Card, ChatPage},
    look::HasLook,
    model::{HasModel, Place},
    ui::{PanelEdge, PanelWidth, divider, measured, within},
};
use draft::Draft;
use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Context, Entity, IntoElement, ParentElement, Pixels,
    Render, SharedString, Size, Styled, Window, div, px,
};
use std::rc::Rc;
use view::View;

/// The gap between the chat's card and the graph, which resizes the card.
const GUTTER: Pixels = px(16.);

/// What a workflow's page shows.
#[derive(Clone, Debug, PartialEq)]
enum Shows {
    /// A workflow about to be made, beside the chat that describes it.
    New { dynamic: bool },
    /// A workflow or a run, `beside` its chat where the window is at one, or as a page of its own.
    Workflow { id: SharedString, beside: bool },
}

impl Shows {
    /// What the page around `place` shows, or none where the chat shows alone.
    fn of(place: &Place, cx: &App) -> Option<Self> {
        let model = cx.model();
        match place {
            Place::Workflow(id) => Some(Self::Workflow {
                id: id.clone(),
                beside: false,
            }),
            Place::Chat(chat) => {
                let id = model.flows.read(cx).shown_in(chat)?;
                Some(Self::Workflow {
                    id: id.clone(),
                    beside: true,
                })
            }
            Place::NewChat => {
                let flow = model.next.read(cx).scratch()?.flow.clone()?;
                Some(match flow.id {
                    Some(id) => Self::Workflow { id, beside: true },
                    None => Self::New {
                        dynamic: flow.mission,
                    },
                })
            }
            _ => None,
        }
    }
}

/// How a workflow lies on its page: whether its chat's card is open at its left, and whether it has a
/// chat its own button opens and closes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lies {
    pub open: bool,
    /// Whether the chat shows, for a workflow that has one.
    pub chat: Option<bool>,
    /// It stands beside its chat's place rather than on a page of its own.
    pub beside: bool,
}

pub struct Around {
    chat: Entity<ChatPage>,
    card: Entity<PanelWidth>,
    shows: Shows,
    view: Option<Entity<View>>,
    draft: Option<Entity<Draft>>,
}

/// See `workflows::around`.
pub fn around(
    chat: &Entity<ChatPage>,
    place: &Place,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyView> {
    let Some(shows) = Shows::of(place, cx) else {
        chat.update(cx, |chat, cx| chat.lie_in(None, cx));
        return None;
    };
    let first = (chat.clone(), shows.clone());
    let around = window.use_keyed_state("workflow", cx, move |_, cx| Around {
        chat: first.0,
        card: PanelWidth::share("agent-studio.workflow-chat-share", 0.36, cx),
        shows: first.1,
        view: None,
        draft: None,
    });
    around.update(cx, |around, _| around.shows = shows);
    Some(around.into())
}

impl Around {
    /// Whether the chat's card is open, and how the workflow lies beside it.
    fn lies(&self, cx: &App) -> Lies {
        let (id, beside) = match &self.shows {
            Shows::New { .. } => {
                return Lies {
                    open: true,
                    chat: None,
                    beside: true,
                };
            }
            Shows::Workflow { id, beside } => (id, *beside),
        };
        if !beside {
            // From a page of its own, its button goes to its chat.
            let summary = cx.model().flows.read(cx).summary(id);
            let has = summary.is_some_and(|summary| going::leads_to_chat(summary));
            return Lies {
                open: false,
                chat: has.then_some(false),
                beside: false,
            };
        }
        let open = going::chat_card_open(id, cx);
        Lies {
            open,
            chat: going::has_chat(id, cx).then_some(open),
            beside: true,
        }
    }

    /// Lays the window's chat out as the card beside the graph.
    fn hold_chat(&self, cx: &mut Context<Self>) {
        let card = match &self.shows {
            Shows::New { .. } => Card {
                close: None,
                home: None,
            },
            Shows::Workflow { id, .. } => {
                let closed = id.clone();
                let close = move |_: &mut Window, cx: &mut App| going::close_chat(&closed, cx);
                let home = going::home(id, cx).map(|(name, chat)| {
                    let go = move |_: &mut Window, cx: &mut App| going::open_chat(&chat, cx);
                    (SharedString::from(name), Rc::new(go) as _)
                });
                Card {
                    close: Some(Rc::new(close)),
                    home,
                }
            }
        };
        self.chat.update(cx, |chat, cx| chat.lie_in(Some(card), cx));
    }

    /// What stands beside the chat, or alone.
    fn main(&mut self, lies: Lies, window: &mut Window, cx: &mut Context<Self>) -> AnyView {
        match self.shows.clone() {
            Shows::New { dynamic } => {
                self.view = None;
                let draft = match &self.draft {
                    Some(draft) => draft.clone(),
                    None => cx.new(|_| Draft::default()),
                };
                draft.update(cx, |draft, cx| draft.show(dynamic, window, cx));
                self.draft = Some(draft.clone());
                draft.into()
            }
            Shows::Workflow { id, .. } => {
                self.draft = None;
                let known = self.view.clone().filter(|view| *view.read(cx).id() == id);
                let view = known.unwrap_or_else(|| cx.new(|cx| View::new(&id, cx)));
                view.update(cx, |view, cx| view.lie(lies, cx));
                self.view = Some(view.clone());
                view.into()
            }
        }
    }

    fn lay(
        &mut self,
        size: Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let lies = self.lies(cx);
        let main = self.main(lies, window, cx);
        let mut whole = div().flex().size_full();
        if lies.open {
            self.hold_chat(cx);
            let room = size.width - GUTTER;
            let width = self.card.read(cx).within(f64::from(room));
            let card = div()
                .flex()
                .flex_none()
                .w(px(width as f32))
                .mt(px(4.))
                .mb(px(12.))
                .ml(px(12.))
                .border_1()
                .border_color(look.border)
                .rounded(look.radius_xl)
                .bg(look.bg)
                .shadow(look.shadow_md.clone())
                .overflow_hidden()
                .child(self.chat.clone());
            let gap = divider("chat-width", "Resize chat", &self.card, room).edge(PanelEdge::Right);
            whole = whole
                .child(measured("chat-card", card))
                .child(div().flex_none().w(GUTTER).h_full().child(gap));
        }
        whole
            .child(div().flex().flex_1().min_w(px(0.)).h_full().child(main))
            .into_any_element()
    }
}

impl Render for Around {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let whole = within(move |size, window, cx| {
            this.update(cx, |around, cx| around.lay(size, window, cx))
        });
        div()
            .flex()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .child(whole)
    }
}
