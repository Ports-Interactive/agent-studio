//! The top of the sidebar: the wordmark, the Agent and Workflow modes with the button that starts a
//! chat or a workflow, the search, and the tabs of the chats and screens.
use super::{
    state::{Mode, Scope, lists, switch_mode},
    tool::tool,
    watch::watch,
};
use crate::{
    composer,
    look::HasLook,
    model::{HasModel, Start},
    motion::{EASE, fading, moving},
    screens,
    ui::{
        Drags, Held, Hinted, MACOS_BUTTONS, TextStyles, Touchable, Wordmark, cut, editing, glowing,
        icon, measured, ringed,
    },
    workflows,
};
use gpui_kit::{
    AnyElement, App, AppContext as _, BoxShadow, Context, ElementId, Entity, FocusHandle,
    Focusable, IntoElement, KeyDownEvent, Live, MouseButton, ParentElement, Pixels, Render, Role,
    SharedString, Styled, Window,
    base::input::{InputAccessibility, InputState},
    div, point,
    prelude::*,
    px, size,
};

/// How wide the modes are, in their own text's height, where they leave out their icons and then
/// narrow the room between them.
const NO_ICONS: f32 = 17.9;
const NARROW: f32 = 14.3;
/// And where Screens stands by its icon alone.
const SCREENS_ICON: f32 = 24.3;

pub struct Top {
    search: Entity<InputState>,
    modes: [FocusHandle; 2],
    scopes: [FocusHandle; 3],
    /// The tab the list under it belongs to, which takes the keyboard where no row is left.
    current: FocusHandle,
    pub(super) width: Pixels,
}

/// The tab a key moves to from `at`, around the ends.
fn stepped(key: &str, at: usize, count: usize) -> Option<usize> {
    Some(match key {
        "left" => (at + count - 1) % count,
        "right" => (at + 1) % count,
        "home" => 0,
        "end" => count - 1,
        _ => return None,
    })
}

impl Top {
    pub fn new(current: &FocusHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx));
        let known = lists(cx);
        cx.observe(&search, move |_, search, cx| {
            let text = search.read(cx).value();
            known.update(cx, |lists, cx| lists.search_for(text, cx));
        })
        .detach();
        let known = lists(cx);
        cx.observe_in(&known, window, |top, lists, window, cx| {
            // What opens a chat elsewhere ends the search.
            let text = lists.read(cx).search().clone();
            if top.search.read(cx).value() != text {
                let search = top.search.clone();
                search.update(cx, |search, cx| search.set_value(text, window, cx));
            }
            cx.notify();
        })
        .detach();
        Self {
            search,
            modes: [cx.focus_handle(), cx.focus_handle()],
            scopes: [cx.focus_handle(), cx.focus_handle(), cx.focus_handle()],
            current: current.clone(),
            width: px(0.),
        }
    }

    /// The tab of `mode`, for the keyboard.
    pub fn mode_focus(&self, mode: Mode) -> &FocusHandle {
        &self.modes[usize::from(mode == Mode::Workflow)]
    }

    fn brand(window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let back = |cx: &mut App| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| {
                if nav.chat().is_none() {
                    nav.back(cx);
                }
            });
        };
        let look = cx.look();
        // A narrow window has it nearer the edge.
        let aside = match window.viewport_size().width <= px(900.) {
            true => 4.,
            false => 8.,
        };
        let held = Held::new("brand", None, true, window, cx);
        let brand = div()
            .id(held.id.clone())
            .drags_window()
            .role(Role::Button)
            .aria_label("Back to conversation")
            .hint("Back to conversation")
            .track_focus(&held.focus.clone().tab_stop(true))
            // Moving the window by it leaves the keyboard where it is.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(move |_, _, cx| back(cx))
            .flex()
            .flex_none()
            .items_center()
            .h(px(52.))
            .pl(px(aside + MACOS_BUTTONS))
            .pr(px(8.))
            .text_color(look.text)
            .child(Wordmark);
        ringed(brand, &held, px(0.))
    }

    fn mode(
        &self,
        mode: Mode,
        ready: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let em = look.text_md.as_f32();
        let (plain, narrow) = (
            self.width.as_f32() <= NO_ICONS * em,
            self.width.as_f32() <= NARROW * em,
        );
        let lists = lists(cx);
        let chosen = lists.read(cx).mode() == mode;
        let (id, glyph, name) = match mode {
            Mode::Agent => ("mode-agent", "bot", "Agent"),
            Mode::Workflow => ("mode-workflow", "workflow", "Workflow"),
        };
        let count = match mode {
            Mode::Agent => Some(watch(cx).read(cx).pending()).filter(|count| *count > 0),
            Mode::Workflow => {
                let board = lists.update(cx, |lists, cx| lists.drawn(cx));
                let count = board.borrow().in_progress();
                Some(count).filter(|count| *count > 0)
            }
        };
        let asks = {
            let board = lists.update(cx, |lists, cx| lists.drawn(cx));
            board.borrow().asks()
        };
        let held = Held::new(id, Some(self.mode_focus(mode)), ready, window, cx);
        let lit = chosen || held.hovered();
        let ink = if lit { look.text } else { look.text_muted };
        let ink = fading(&held.id, "color", ink, window, cx);
        let raised = if chosen { 1. } else { 0. };
        let raised = moving(
            &held.id,
            "raised",
            raised,
            look.duration_fast,
            EASE,
            window,
            cx,
        );
        let badge = count.map(|count| {
            let text = SharedString::from(count.to_string());
            let base = div()
                .id(SharedString::from(format!("{id}-count")))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                // It comes and goes with chats and workflows. Higher than the label, it would make the
                // tabs so, and move everything beneath them.
                .my(-look.text_px(2.))
                .rounded_full()
                .sized(look.text_2xs, &look)
                .weight(600.)
                .font_features(look.interface.with(&[("tnum", 1)]));
            match mode {
                Mode::Agent => base
                    .hint("Pending chats")
                    .min_w(look.text_px(17.))
                    .h(look.text_px(17.))
                    .px(px(5.))
                    .bg(look.notification)
                    .text_color(look.on_solid)
                    .child(text),
                Mode::Workflow => {
                    let (ground, ink) = if asks {
                        (look.warning_soft, look.warning)
                    } else {
                        (look.accent_soft, look.accent_text)
                    };
                    base.hint(if asks {
                        "Waiting for you"
                    } else {
                        "In progress"
                    })
                    .min_w(look.text_px(18.))
                    .h(look.text_px(18.))
                    .px(px(6.))
                    .bg(ground)
                    .text_color(ink)
                    .child(text)
                }
            }
        });
        let about = count.map(|count| match mode {
            Mode::Agent => format!("{count} pending chats"),
            Mode::Workflow => format!("{count} in progress"),
        });
        let (gap, side) = match (plain, narrow) {
            (_, true) => (4., 2.),
            (true, _) => (6., 4.),
            _ => (7., 8.),
        };
        let other = match mode {
            Mode::Agent => Mode::Workflow,
            Mode::Workflow => Mode::Agent,
        };
        let next = self.mode_focus(other).clone();
        let tab = div()
            .id(held.id.clone())
            .touches(&held.touch)
            // One tab is a stop of the keyboard's, and the arrows go along the others.
            .track_focus(&held.focus.clone().tab_stop(chosen && ready))
            .role(Role::Tab)
            .aria_label(name)
            .when_some(about, |tab, about| tab.aria_description(about))
            .aria_selected(chosen)
            .aria_position_in_set(usize::from(mode == Mode::Workflow) + 1)
            .aria_size_of_set(2)
            .relative()
            .flex()
            .flex_1()
            .min_w(px(0.))
            .items_center()
            .justify_center()
            .gap(px(gap))
            .px(px(side))
            .pt(px(9.))
            .pb(px(10.))
            .mb(px(-1.))
            .border_b_2()
            .border_color(look.accent_strong.opacity(raised))
            .text_color(ink)
            .sized(look.text_sm, &look)
            .weight(500.)
            .when(ready, |tab| {
                tab.cursor_pointer()
                    .on_click(move |_, _, cx| switch_mode(mode, cx))
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let at = usize::from(mode == Mode::Workflow);
                        let Some(to) = stepped(&event.keystroke.key, at, 2) else {
                            return;
                        };
                        if to != at {
                            switch_mode(other, cx);
                            // Once the composer of a new workflow's chat took the keyboard.
                            let next = next.clone();
                            window.defer(cx, move |window, cx| next.focus(window, cx));
                        }
                        cx.stop_propagation();
                    })
            })
            .children((!plain).then(|| icon(glyph, 15.).color(ink)))
            .child(div().min_w(px(0.)).child(cut(name)))
            .children(badge);
        ringed(tab, &held, px(0.)).into_any_element()
    }

    fn modes(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let ready = cx.model().workspace.read(cx).is_ready();
        let narrow = self.width.as_f32() <= NARROW * look.text_md.as_f32();
        let workflow = lists(cx).read(cx).mode() == Mode::Workflow;
        let side = size(look.control_sm, look.control_sm);
        let (id, name) = if workflow {
            ("new-workflow", "New workflow")
        } else {
            ("new-conversation", "New conversation")
        };
        let new = tool(id, icon("plus", 15.), side, name)
            .hint_of(if workflow {
                "New workflow"
            } else if cfg!(target_os = "macos") {
                "New conversation (⌘N)"
            } else {
                "New conversation (Ctrl+N)"
            })
            .disabled(!ready)
            .act(move |_, cx| {
                if workflow {
                    workflows::new_chat(cx);
                } else {
                    composer::new_chat(Start::default(), cx);
                }
            });
        let tabs = [Mode::Agent, Mode::Workflow].map(|mode| self.mode(mode, ready, window, cx));
        div()
            .flex()
            .flex_none()
            .items_stretch()
            .gap(px(4.))
            .mt(px(2.))
            .border_b_1()
            .border_color(look.border)
            .child(
                div()
                    .id("modes")
                    .role(Role::TabList)
                    .aria_label("Mode")
                    .flex()
                    .flex_1()
                    .self_end()
                    .min_w(px(0.))
                    .gap(px(if narrow { 2. } else { 4. }))
                    .children(tabs),
            )
            .child(div().flex_none().self_center().child(measured("new", new)))
            // Told by assistive technology as it changes, whatever the sidebar shows
            // (`.pending-chats-status`).
            .child(
                div()
                    .id("pending-chats")
                    .role(Role::Status)
                    .aria_live(Live::Polite)
                    .aria_label(format!("{} pending chats", watch(cx).read(cx).pending()))
                    .absolute()
                    .size_0(),
            )
    }

    fn search(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let (mode, scope) = {
            let lists = lists(cx);
            let lists = lists.read(cx);
            (lists.mode(), lists.scope())
        };
        let (name, asks) = match (mode, scope) {
            (Mode::Workflow, _) => ("Search workflows", "Search workflows"),
            (_, Scope::Screens) => ("Search conversations", "Search screens"),
            _ => ("Search conversations", "Search conversations"),
        };
        let focus = self.search.focus_handle(cx);
        let focused = focus.is_focused(window);
        self.search.update(cx, |search, cx| {
            // Each time it is set the field counts as changed, and all of this with it.
            if *search.presentation().placeholder() != *asks {
                search.set_placeholder(asks, window, cx);
            }
            let read = InputAccessibility::new(Some(Role::SearchInput));
            search.set_accessibility(read.with_label(Some(name.into())));
        });
        let id = ElementId::from("search");
        let border = if focused {
            look.accent_border
        } else {
            look.border
        };
        let border = fading(&id, "border", border, window, cx);
        let glow = if focused { 1. } else { 0. };
        let glow = moving(&id, "glow", glow, look.duration_fast, EASE, window, cx);
        let ink = if focused {
            look.text_muted
        } else {
            look.text_faint
        };
        let written = !self.search.read(cx).value().is_empty();
        let cleared = self.search.clone();
        let clear = written.then(|| {
            let side = size(look.control_px(24.), look.control_px(24.));
            tool("clear-search", icon("x", 12.), side, "Clear search").act(move |window, cx| {
                cleared.update(cx, |search, cx| search.set_value("", window, cx));
                cleared.focus_handle(cx).focus(window, cx);
            })
        });
        let field = div()
            .id(id.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .mt(px(12.))
            .min_h(look.control_md)
            .pl(px(10.))
            .pr(px(4.))
            .border_1()
            .border_color(border)
            .rounded(look.radius_md)
            .bg(look.hover)
            .cursor_text()
            .on_click(move |_, window, cx| focus.focus(window, cx))
            .child(icon("search", 14.).color(ink))
            .child(
                editing(&self.search, look.text_sm, cx)
                    .leading(1.45)
                    .py(px(6.)),
            )
            .children(clear);
        glowing(&id, field, glow, look.radius_md)
    }

    fn scopes(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let lists = lists(cx);
        let board = lists.update(cx, |lists, cx| lists.drawn(cx));
        let shown = lists.read(cx).scope();
        let counts = {
            let board = board.borrow();
            let screens = screens::count(cx);
            [
                Some(board.groups.active.count),
                Some(board.groups.history.count),
                screens,
            ]
        };
        let icon_alone = self.width.as_f32() <= SCREENS_ICON * look.text_md.as_f32();
        let handles: Vec<FocusHandle> = (0..3)
            .map(|at| {
                if Scope::ALL[at] == shown {
                    self.current.clone()
                } else {
                    self.scopes[at].clone()
                }
            })
            .collect();
        let tabs: Vec<AnyElement> = Scope::ALL
            .into_iter()
            .enumerate()
            .map(|(at, scope)| {
                let chosen = scope == shown;
                let id = SharedString::from(format!("tab-{}", scope.id()));
                let held = Held::new(id, Some(&handles[at]), true, window, cx);
                let ink = if chosen || held.hovered() {
                    look.text
                } else {
                    look.text_muted
                };
                let ink = fading(&held.id, "color", ink, window, cx);
                let raised = if chosen { 1. } else { 0. };
                let raised = moving(
                    &held.id,
                    "raised",
                    raised,
                    look.duration_fast,
                    EASE,
                    window,
                    cx,
                );
                let thumb = if chosen {
                    look.surface_3
                } else {
                    look.surface_3.opacity(0.)
                };
                let thumb = fading(&held.id, "background", thumb, window, cx);
                let edge = BoxShadow {
                    color: look.border,
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(1.),
                    inset: true,
                };
                let mut shadows = look.shadow_sm.clone();
                shadows.push(edge);
                for shadow in &mut shadows {
                    shadow.color = shadow.color.opacity(raised);
                }
                let alone = icon_alone && scope == Scope::Screens;
                let count = counts[at].map(|count| {
                    let ink = if chosen {
                        look.text_muted
                    } else {
                        look.text_faint
                    };
                    div()
                        .flex_none()
                        .sized(look.text_xs, &look)
                        .font_features(look.interface.with(&[("tnum", 1)]))
                        .text_color(ink)
                        .child(count.to_string())
                });
                let keyed = lists.clone();
                let tab = div()
                    .id(held.id.clone())
                    .touches(&held.touch)
                    .track_focus(&held.focus.clone().tab_stop(chosen))
                    .role(Role::Tab)
                    .aria_label(match counts[at] {
                        Some(count) => format!("{} {count}", scope.name()),
                        None => scope.name().to_owned(),
                    })
                    .aria_selected(chosen)
                    .aria_position_in_set(at + 1)
                    .aria_size_of_set(3)
                    .when(scope == Scope::Screens, |tab| tab.hint("Screens"))
                    .flex()
                    .map(|tab| match alone {
                        true => tab.flex_none().px(px(8.)),
                        false => tab.flex_1().min_w(px(0.)).px(px(9.)),
                    })
                    .items_center()
                    .justify_center()
                    .gap(px(6.))
                    .min_h(px(26.))
                    .py(px(3.))
                    .rounded(look.radius_sm)
                    .bg(thumb)
                    .shadow(shadows)
                    .text_color(ink)
                    .sized(look.text_sm, &look)
                    .weight(500.)
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .on_click(cx.listener({
                        let lists = lists.clone();
                        move |top, _, window, cx| {
                            lists.update(cx, |lists, cx| lists.show(scope, cx));
                            top.current.focus(window, cx);
                        }
                    }))
                    .on_key_down(cx.listener(move |top, event: &KeyDownEvent, window, cx| {
                        let Some(to) = stepped(&event.keystroke.key, at, 3) else {
                            return;
                        };
                        keyed.update(cx, |lists, cx| lists.show(Scope::ALL[to], cx));
                        // The tab shown is the one with the keyboard's stop.
                        top.current.focus(window, cx);
                        cx.stop_propagation();
                    }))
                    .map(|tab| match alone {
                        true => tab.child(icon("layout-dashboard", 14.).color(ink)),
                        false => tab.child(scope.name()),
                    })
                    .children(count);
                ringed(tab, &held, look.radius_sm).into_any_element()
            })
            .collect();
        div()
            .id("scopes")
            .role(Role::TabList)
            .aria_label("Conversations and screens")
            .flex()
            .flex_none()
            .gap(px(2.))
            .mt(px(10.))
            .mb(px(8.))
            .p(px(2.))
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_md)
            .bg(look.hover)
            .children(tabs)
    }
}

impl Render for Top {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::draws("sidebar/top");
        let agent = lists(cx).read(cx).mode() == Mode::Agent;
        let brand = Self::brand(window, cx);
        let modes = self.modes(window, cx);
        let search = self.search(window, cx);
        let scopes = agent.then(|| measured("scopes", self.scopes(window, cx)));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .child(brand)
            .child(measured("modes", modes))
            .child(search)
            .children(scopes)
    }
}
