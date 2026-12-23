//! What the window shows beside its sidebar: its title over the card of a chat or of a page. One gives
//! way to the next only once that can be seen as it will be: a chat that is still read and a page whose
//! first answers are on their way have what was there before stand until they came, as a browser leaves
//! a page until the next one has something to paint. Nobody sees a place empty, or its parts come one
//! after another.
use crate::{
    chat::ChatPage,
    connections,
    look::HasLook,
    model::{Chat, HasModel, Phase as Opened, Place, Reading},
    motion::entering,
    screens, settings, sidebar,
    ui::{
        Button, bar_room, error_banner, faded, hairline, icon, layered, measured, notice, spinner,
        title_bar,
    },
    usage, workflows,
};
use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Context, Entity, IntoElement, ParentElement, Pixels,
    Render, SharedString, Styled, Task, Window, div, px,
};
use std::time::Duration;

/// How long the place before stands at most. What takes longer comes with what says that it loads.
const STANDS: Duration = Duration::from_millis(250);

/// How wide what scrolls in a page is, beside its scrollbar, for what goes by that before it is laid
/// out.
pub fn page_width(window: &Window, cx: &App) -> Pixels {
    let look = cx.look();
    let around = (px(12.) + hairline(&look)) * 2. + bar_room(window);
    window.viewport_size().width - sidebar::width(window, cx) - around
}

pub struct Shown {
    chat: Entity<ChatPage>,
    /// The page shown in the chat's place, made as it is gone to.
    page: Option<(Place, AnyView)>,
    /// What shows, none before the first place did.
    place: Option<Place>,
    goes: Option<Goes>,
}

/// A place that is gone to and does not show yet.
struct Goes {
    place: Place,
    /// The chat it shows, held while it is read.
    chat: Option<Entity<Chat>>,
    /// It took too long.
    late: bool,
    _late: Task<()>,
}

impl Shown {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            chat: cx.new(|cx| ChatPage::new(window, cx)),
            page: None,
            place: None,
            goes: None,
        }
    }

    pub fn chat(&self) -> &Entity<ChatPage> {
        &self.chat
    }

    /// Whether what it shows stands until the place that is gone to can be seen.
    pub fn stands(&self) -> bool {
        self.goes.is_some()
    }

    /// Sees to it that `place` shows as soon as it can, and answers whether what was there stands
    /// until then.
    pub fn follow(&mut self, place: &Place, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.place.as_ref() == Some(place) {
            self.goes = None;
            return false;
        }
        if self.goes.as_ref().is_none_or(|goes| goes.place != *place) {
            // It asks for what it shows as it is made.
            self.page(place, window, cx);
            let chat = match place {
                Place::Chat(id) => {
                    let workspace = cx.model().workspace.clone();
                    workspace.update(cx, |workspace, cx| workspace.hold(id, cx))
                }
                _ => None,
            };
            let late = cx.spawn(async move |shown, cx| {
                cx.background_executor().timer(STANDS).await;
                let _ = shown.update(cx, |shown: &mut Self, cx| {
                    if let Some(goes) = &mut shown.goes {
                        goes.late = true;
                        cx.notify();
                    }
                });
            });
            self.goes = Some(Goes {
                place: place.clone(),
                chat,
                late: false,
                _late: late,
            });
        }
        let is_read = |chat: &Entity<Chat>| chat.read(cx).reading != Reading::Reading;
        let came = self.goes.as_ref().is_none_or(|goes| {
            goes.late
                || (goes.chat.as_ref().is_none_or(is_read) && !cx.model().nav.read(cx).awaits())
        });
        if came || self.place.is_none() {
            self.place = Some(place.clone());
            self.goes = None;
        }
        self.stands()
    }

    /// The page of `place`, which stays as it is while the window shows it.
    fn page(&mut self, place: &Place, window: &mut Window, cx: &mut Context<Self>) -> AnyView {
        if let Some((shown, page)) = &self.page
            && shown == place
        {
            return page.clone();
        }
        let page = match place {
            // Not kept: a chat may become a workflow's while it shows.
            Place::NewChat | Place::Chat(_) | Place::Workflow(_) => {
                return self.chat.clone().into();
            }
            Place::Connections => connections::page(window, cx),
            Place::Settings => settings::page(window, cx),
            Place::Costs => usage::cost_report(window, cx),
            Place::Screen { environment, id } => {
                screens::page(environment.clone(), id.clone(), window, cx)
            }
        };
        self.page = Some((place.clone(), page.clone()));
        page
    }

    fn title(place: &Place, cx: &App) -> SharedString {
        let workspace = cx.model().workspace.read(cx);
        match place {
            Place::NewChat => {
                workflows::title_around(None, cx).unwrap_or_else(|| "New conversation".into())
            }
            Place::Chat(id) => workflows::title_around(Some(id), cx)
                .or_else(|| workspace.row(id).map(|row| row.title.clone()))
                .unwrap_or_default(),
            Place::Connections => "Connections".into(),
            Place::Settings => "Settings".into(),
            Place::Costs => "Cost report".into(),
            Place::Workflow(id) => workflows::name(id, cx),
            Place::Screen { id, .. } => screens::title(id, cx),
        }
    }

    /// What the window has to say above what it shows.
    fn banners(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let model = cx.model().clone();
        let workspace = model.workspace.read(cx);
        let mut banners = Vec::new();
        if let Opened::Failed(error) = workspace.phase() {
            let again = Button::new("open-again", "Try again").on_click(cx.listener({
                let workspace = model.workspace.clone();
                move |_, _, _, cx| workspace.update(cx, |workspace, cx| workspace.open(cx))
            }));
            let said = format!("Could not load your workspace. {error}");
            banners.push(error_banner(said, Some(again), cx).into_any_element());
        }
        if let Some(trouble) = workspace.trouble.clone() {
            banners.push(error_banner(trouble, None, cx).into_any_element());
        }
        if let Some(told) = model.nav.read(cx).notice().cloned() {
            let nav = model.nav.clone();
            let dismiss = Button::icon("dismiss-notice", icon("x", 16.), "Dismiss notification")
                .side(cx.look().control_sm)
                .on_click(move |_, _, cx| nav.update(cx, |nav, cx| nav.dismiss(cx)));
            banners.push(notice(told, Some(dismiss.into_any_element()), cx).into_any_element());
        }
        banners
    }

    /// The card of a page (`.page-card`). The chat brings its own, beside its side panel, and so
    /// does a workflow, beside its graph.
    fn card(&self, place: &Place, page: AnyView, window: &mut Window, cx: &mut App) -> AnyElement {
        let look = cx.look();
        // The two stand in one workspace, which fades in as the window comes to it. From one to the
        // other, and to another of each, they open in place.
        if matches!(place, Place::NewChat | Place::Chat(_) | Place::Workflow(_)) {
            let shown = entering(&"workspace".into(), look.duration, window, cx);
            return faded(page, shown).reaching(px(24.)).into_any_element();
        }
        // A screen stands on the window's own ground, its page in a frame.
        if matches!(place, Place::Screen { .. }) {
            let id = SharedString::from(format!("{place:?}"));
            let shown = entering(&id.into(), look.duration, window, cx);
            let page = div().flex().flex_col().flex_1().min_h(px(0.)).child(page);
            return faded(page, shown).into_any_element();
        }
        let id = SharedString::from(format!("{place:?}"));
        let shown = entering(&id.into(), look.duration, window, cx);
        let card = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .mx(px(12.))
            .mb(px(12.))
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_xl)
            .bg(look.bg)
            .shadow(look.shadow_md.clone())
            .overflow_hidden()
            .child(page);
        // A page puts what scrolls in it on a layer by itself, and the sidebar's list all that comes
        // after it.
        let card = match sidebar::scrolls(cx) {
            true => layered(card).into_any_element(),
            false => card.into_any_element(),
        };
        faded(card, shown).into_any_element()
    }
}

impl Render for Shown {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let place = cx.model().nav.read(cx).place().clone();
        let opening = *cx.model().workspace.read(cx).phase() == Opened::Opening;
        let shown = if opening {
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .child(spinner(18., look.text_faint, cx))
                .into_any_element()
        } else {
            let page = self.page(&place, window, cx);
            let page = workflows::around(&self.chat, &place, window, cx).unwrap_or(page);
            self.card(&place, page, window, cx)
        };
        let whole = div()
            .flex()
            .flex_col()
            .size_full()
            .child(title_bar(Self::title(&place, cx)))
            .children(self.banners(cx))
            .child(shown);
        measured(format!("shown {place:?}"), whole)
    }
}
