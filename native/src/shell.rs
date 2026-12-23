//! What the window holds: the sidebar, and beside it the window's title over the card of what is
//! shown, a chat or a page. Each is a screen of its own area (native/SCREENS.md); the shell only says
//! where they go, by `Nav`, and lays over them what any of them opens.
use crate::{
    chat::ChatPage,
    connections, look,
    look::HasLook,
    model::{HasModel, Phase as Opened, Place},
    motion::entering,
    screens, settings,
    sidebar::{self, Sidebar},
    ui::{Button, TextStyles, error_banner, faded, icon, layered, notice, spinner, title_bar},
    usage, window as app_window, workflows,
};
use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Context, Entity, FocusHandle, Focusable,
    IntoElement, KeyDownEvent, ParentElement, Render, SharedString, Styled, Window, div,
    prelude::*, px,
};

pub struct Shell {
    sidebar: Entity<Sidebar>,
    chat: Entity<ChatPage>,
    /// The page shown in the chat's place, made as it is gone to.
    page: Option<(Place, AnyView)>,
    focus: FocusHandle,
}

impl Shell {
    #[cfg(test)]
    pub fn chat(&self) -> &Entity<ChatPage> {
        &self.chat
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        usage::start(cx);
        cx.observe_window_activation(window, |_, window, cx| {
            let rounds = cx.model().rounds.clone();
            let active = window.is_window_active();
            rounds.update(cx, |rounds, cx| rounds.activated(active, cx));
            if active {
                // Its user may have turned the system's animations off or on meanwhile.
                gpui_kit::base::apply_system_reduce_motion(cx);
            }
        })
        .detach();
        cx.on_focus_lost(window, |shell, window, cx| shell.keep_keyboard(window, cx))
            .detach();
        Self {
            sidebar: cx.new(|cx| Sidebar::new(window, cx)),
            chat: cx.new(|cx| ChatPage::new(window, cx)),
            page: None,
            focus: cx.focus_handle(),
        }
    }

    /// What had the keyboard is gone. What takes its place takes that within a frame, as a menu gives
    /// it back; where nothing does, what was around it has it, as in a page: Tab goes on from there,
    /// and the window's keys are still heard.
    fn keep_keyboard(&self, window: &mut Window, cx: &mut Context<Self>) {
        let around = window.focus_lost_restore_target(cx);
        let own = self.focus.clone();
        window.on_next_frame(move |window, _| {
            window.on_next_frame(move |window, cx| {
                // Whoever has it stands in the window, whose own context is around everything.
                let is_lost = |window: &Window| window.context_stack().is_empty();
                for next in around.iter().chain([&own]) {
                    if is_lost(window) {
                        next.focus(window, cx);
                    }
                }
            });
        });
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
                let around = workflows::around(&self.chat, place, window, cx);
                return around.unwrap_or_else(|| self.chat.clone().into());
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

impl Focusable for Shell {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::draws("shell");
        look::follow(window, cx);
        let look = cx.look();
        let nav = cx.model().nav.clone();
        let place = nav.read(cx).place().clone();
        let over: Vec<AnyView> = nav.read(cx).over().map(|(_, view)| view.clone()).collect();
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
            self.card(&place, page, window, cx)
        };
        div()
            .size_full()
            .relative()
            .flex()
            .bg(look.bg_sidebar)
            .interface_text(&look)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|shell, event: &KeyDownEvent, window, cx| {
                if shell.focus.is_focused(window) && cx.model().nav.read(cx).chat().is_some() {
                    let chat = shell.chat.clone();
                    chat.update(cx, |chat, cx| chat.take_key(&event.keystroke, window, cx));
                }
            }))
            .child(self.sidebar.clone())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .child(title_bar(Self::title(&place, cx)))
                    .children(self.banners(cx))
                    .child(shown),
            )
            .children(over)
            .child(app_window::counts_input())
    }
}
