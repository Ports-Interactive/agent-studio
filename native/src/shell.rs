//! What the window holds: the sidebar with the user's chats, and beside it the window's title over
//! the card of what is open. The sidebar's own rows, groups and marks, and the chat itself, come
//! with docs/MIGRATION-2.0.md's part 2; until then the list names the chats and the card is bare.
use crate::{
    chats::{Chats, State},
    look::{self, HasLook},
    settings::Settings,
    ui::{
        Button, Drags, MACOS_BUTTONS, TabStyle, TextStyles, Touchable, Wordmark, error_banner,
        icon, measured, scroll_list, spinner, tabs, title_bar, touch,
    },
    updates::Phase,
    window::{self, Studio},
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, FocusHandle, Focusable,
    IntoElement, ParentElement, Render, Role, SharedString, Styled, UniformListScrollHandle,
    Window, div, prelude::*, px, uniform_list,
};

/// How wide the sidebar is until the user resizes it, `--sidebar-width`'s own default.
const SIDEBAR: f32 = 236.;

/// What the window shows, which outlives a window that is built again.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Place {
    #[default]
    Nothing,
    Chat(SharedString),
    Settings,
}

pub struct Shell {
    place: Place,
    /// Where the button that opened the settings leads back to.
    back: Place,
    history: bool,
    chats: Entity<Chats>,
    settings: Option<Entity<Settings>>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
}

impl Shell {
    pub fn new(place: Place, chats: Entity<Chats>, cx: &mut Context<Self>) -> Self {
        cx.observe(&chats, |_, _, cx| cx.notify()).detach();
        if let Some(studio) = cx.try_global::<Studio>() {
            let status = studio.update_status.clone();
            cx.observe(&status, |_, _, cx| cx.notify()).detach();
        }
        let mut shell = Self {
            place: Place::Nothing,
            back: Place::Nothing,
            history: false,
            chats,
            settings: None,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
        };
        shell.show(place, cx);
        shell
    }

    pub fn place(&self) -> &Place {
        &self.place
    }

    pub fn show(&mut self, place: Place, cx: &mut Context<Self>) {
        if place == Place::Settings {
            if self.settings.is_none() {
                self.settings = Some(cx.new(Settings::new));
            }
            if self.place != Place::Settings {
                self.back = self.place.clone();
            }
        } else {
            self.settings = None;
        }
        self.place = place;
        cx.notify();
    }

    /// Shows what an alert named: a chat's id, or `workflow:<id>`, which has no screen yet.
    pub fn open(&mut self, target: &str, cx: &mut Context<Self>) {
        if !target.starts_with("workflow:") {
            self.show(Place::Chat(target.to_owned().into()), cx);
        }
    }

    fn title(&self, cx: &App) -> SharedString {
        match &self.place {
            Place::Nothing => "Conversation".into(),
            Place::Settings => "Settings".into(),
            Place::Chat(id) => {
                let chats = self.chats.read(cx);
                let row = chats.row(id);
                row.map(|row| row.title.clone()).unwrap_or_default()
            }
        }
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let chats = self.chats.read(cx);
        let count = |history| chats.listed(history).count();
        let scopes = vec![
            ("active".into(), format!("Active {}", count(false)).into()),
            ("history".into(), format!("History {}", count(true)).into()),
        ];
        let scope = if self.history { "history" } else { "active" };
        let choose = cx.processor(|shell: &mut Self, id: SharedString, _, cx| {
            shell.history = id == "history";
            cx.notify();
        });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(SIDEBAR))
            .min_h(px(0.))
            .px(px(10.))
            .bg(look.bg_sidebar)
            .child(
                div()
                    .id("brand")
                    .drags_window()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(52.))
                    .pl(px(8. + MACOS_BUTTONS))
                    .pr(px(8.))
                    .child(measured("brand", Wordmark)),
            )
            .child(
                div().my(px(8.)).child(
                    tabs("scopes", "Conversations", scopes, scope)
                        .style(TabStyle::Tray)
                        .fill()
                        .on_change(move |id, window, cx| choose(id.clone(), window, cx)),
                ),
            )
            .child(self.list(cx))
            .child(self.tools(cx))
    }

    fn list(&self, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let chats = self.chats.read(cx);
        if let Some(error) = chats.error.clone() {
            return div()
                .flex_1()
                .child(error_banner(error, None, cx))
                .into_any_element();
        }
        if !chats.loaded {
            return div()
                .flex()
                .flex_1()
                .justify_center()
                .pt(px(24.))
                .child(spinner(16., look.text_faint, cx))
                .into_any_element();
        }
        let ids: Vec<SharedString> = chats
            .listed(self.history)
            .map(|row| row.id.clone())
            .collect();
        let shell = cx.entity();
        let list = uniform_list("chats", ids.len(), move |range, window, cx| {
            let rows = ids[range].iter();
            rows.map(|id| row(&shell, id, window, cx)).collect()
        })
        .track_scroll(&self.scroll)
        .size_full()
        .px(px(4.))
        .pb(px(8.));
        scroll_list("chats", &self.scroll, list)
            .flex_1()
            .min_h(px(0.))
            .mx(px(-4.))
            .into_any_element()
    }

    /// The buttons at the sidebar's foot, under a ready update's own.
    fn tools(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let in_settings = self.place == Place::Settings;
        let settings = Button::icon("settings", icon("settings", 17.), "Settings")
            .pressed(in_settings)
            .side(look.control_px(34.))
            .on_click(cx.listener(move |shell, _, _, cx| {
                let next = if in_settings {
                    shell.back.clone()
                } else {
                    Place::Settings
                };
                shell.show(next, cx);
            }));
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(2.))
            .pt(px(8.))
            .pb(px(10.))
            .border_t_1()
            .border_color(look.border)
            .children(self.ready_update(cx))
            .child(settings)
    }

    fn ready_update(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let studio = cx.try_global::<Studio>()?;
        let phase = studio.update_status.read(cx).phase;
        let running = studio.updates.replies_running();
        let installing = phase == Phase::Installing;
        (phase == Phase::Ready || installing).then(|| {
            let label = if installing {
                "Restarting…"
            } else {
                "Restart to update"
            };
            div().w_full().mb(px(4.)).child(
                Button::new("sidebar-update", label)
                    .leading(icon("refresh-cw", 14.))
                    .disabled(installing || running)
                    .on_click(|_, _, cx| {
                        let _ = window::restart_to_update(cx);
                    }),
            )
        })
    }

    fn card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        div()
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
            .children(self.settings.clone())
    }
}

/// A chat of the list.
fn row(shell: &Entity<Shell>, id: &SharedString, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let (current, chats) = {
        let shell = shell.read(cx);
        (shell.place == Place::Chat(id.clone()), shell.chats.clone())
    };
    let Some(row) = chats.read(cx).row(id).cloned() else {
        return div().into_any_element();
    };
    let element = ElementId::from(id.clone());
    let touch = touch(&element, window, cx);
    let hovered = touch.read(cx).hovered;
    let color = if current || hovered {
        look.text
    } else {
        look.text_secondary
    };
    let mark = match row.state {
        State::Idle => None,
        State::Running => Some(spinner(12., look.text_muted, cx)),
        State::Waiting => {
            let mark = icon("message-circle-question-mark", 14.);
            Some(mark.color(look.accent_text).into_any_element())
        }
    };
    let open = shell.clone();
    let id = id.clone();
    div()
        .id(element)
        .role(Role::Button)
        .aria_label(row.title.clone())
        .touches(&touch)
        .relative()
        .w_full()
        .flex()
        .items_center()
        .gap(px(8.))
        .h(px(30.).max(look.line(look.text_base) + px(10.)))
        .px(px(10.))
        .rounded(look.radius_sm)
        .sized(look.text_base, &look)
        .weight(if current { 500. } else { 400. })
        .text_color(color)
        .when(current, |row| row.bg(look.selected))
        .when(hovered && !current, |row| row.bg(look.hover))
        .child(div().flex_1().one_line().child(row.title.clone()))
        .children(mark)
        .on_click(move |_, _, cx| {
            let id = id.clone();
            open.update(cx, |shell, cx| shell.show(Place::Chat(id), cx));
        })
        .into_any_element()
}

impl Focusable for Shell {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        look::follow(window, cx);
        let look = cx.look();
        let title = self.title(cx);
        div()
            .size_full()
            .flex()
            .bg(look.bg_sidebar)
            .interface_text(&look)
            .track_focus(&self.focus)
            .child(self.sidebar(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .child(title_bar(title))
                    .child(self.card(cx)),
            )
            .child(window::counts_input())
    }
}
