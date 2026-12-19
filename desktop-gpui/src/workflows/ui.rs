use super::cards::State;
use crate::{
    appearance::*,
    controls::{self, ButtonKind, command},
};
use gpui_kit::{prelude::FluentBuilder as _, *};
use std::{cell::Cell, rc::Rc};

pub(super) fn glyph(key: &str) -> &'static str {
    match key {
        "start" | "trigger:manual" | "event:started" => "play",
        "agent" | "event:agent" => "bot",
        "message" => "message-square-text",
        "read" => "book-open",
        "condition" => "git-branch",
        "loop" => "repeat",
        "merge" => "merge",
        "wait" | "event:wait" => "hourglass",
        "ask" | "event:question" => "message-circle-question-mark",
        "notify" | "event:notify" => "bell",
        "set" => "braces",
        "command" => "terminal",
        "screen" => "layout-dashboard",
        "screenAction" => "square-terminal",
        "screenData" => "database",
        "workflow" | "event:workflow" => "workflow",
        "end" => "flag",
        "orchestrator" | "event:session" => "brain-circuit",
        "task" | "event:plan" => "list-todo",
        "confirm" => "circle-check-big",
        "trigger:schedule" => "clock",
        "trigger:chat" => "messages-square",
        "trigger:workflow" => "waypoints",
        "trigger:webhook" => "webhook",
        "trigger:computer" | "event:computer" => "monitor",
        "trigger:usage" | "event:usage" => "gauge",
        "trigger:watch" => "radar",
        "event:note" => "sticky-note",
        "event:account" => "arrow-left-right",
        "event:error" => "circle-alert",
        "event:command" => "sliders-horizontal",
        "event:driver" => "laptop",
        "event:completed" => "circle-check",
        "event:failed" => "circle-x",
        "event:stopped" => "circle-stop",
        _ => "circle-dashed",
    }
}
pub(super) fn status_mark(state: State, size: Pixels, motion: bool) -> AnyElement {
    let p = palette();
    let (glyph, tint) = match state {
        State::Idle => return div().into_any_element(),
        State::Running => {
            return spinning(motion, p.accent_text)
                .size(size)
                .into_any_element();
        }
        State::Attention => ("message-circle-question-mark", p.orange),
        State::Done => ("circle-check", p.green),
        State::Failed => ("circle-x", p.alert),
        State::Skipped => ("circle-check", p.muted),
        State::Stopped => ("circle-stop", p.muted),
        State::Queued | State::Waiting => ("hourglass", p.muted),
        State::Planned => ("circle-dashed", p.muted),
    };
    icon(glyph, 14., tint).size(size).into_any_element()
}
pub(super) fn inert(d: Stateful<Div>) -> Stateful<Div> {
    d.tab_stop(false)
        .opacity(0.48)
        .cursor_default()
        .aria_description("Unavailable")
}
pub(super) fn checkbox(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    checked: bool,
) -> Stateful<Div> {
    let p = palette();
    let name = name.into();
    command(id, name.clone(), ButtonKind::Quiet)
        .min_h(control_px(if touch_controls() { 40. } else { 26. }))
        .justify_start()
        .gap(zoom_px(9.))
        .role(Role::CheckBox)
        .aria_toggled(if checked {
            Toggled::True
        } else {
            Toggled::False
        })
        .child(
            center()
                .size(control_px(16.))
                .rounded(radius(4.))
                .border_1()
                .flex_none()
                .border_color(rgb(if checked { p.accent_strong } else { p.dim }))
                .when(checked, |d| {
                    d.bg(rgb(p.accent)).child(icon("check", 13., p.accent_fg))
                }),
        )
        .child(label(name, 13., p.sub).flex_1().min_w_0())
}
#[derive(Clone)]
pub(super) struct Item<T> {
    label: String,
    icon: &'static str,
    value: T,
    danger: bool,
    disabled: bool,
    divider: bool,
}
impl<T> Item<T> {
    pub fn new(name: impl Into<String>, icon: &'static str, value: T) -> Self {
        Self {
            label: name.into(),
            icon,
            value,
            danger: false,
            disabled: false,
            divider: false,
        }
    }
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    pub fn disabled(mut self, yes: bool) -> Self {
        self.disabled = yes;
        self
    }
    pub fn divided(mut self) -> Self {
        self.divider = true;
        self
    }
}
/// Keep navigation and focus local to the anchored menu. Capture the target
/// in each choice, so dismissing it cannot recompute the action on a new row.
pub(super) struct Menu<T> {
    at: Point<Pixels>,
    items: Rc<Vec<Item<T>>>,
    index: Rc<Cell<usize>>,
    focus: FocusHandle,
    back: Option<FocusHandle>,
    scroll: ScrollHandle,
}
impl<T: Clone + 'static> Menu<T> {
    pub fn new(at: Point<Pixels>, items: Vec<Item<T>>, w: &mut Window, cx: &mut App) -> Self {
        let focus = cx.focus_handle();
        let back = w.focused(cx);
        focus.focus(w, cx);
        let selected = items.iter().position(|e| !e.disabled).unwrap_or(0);
        Self {
            at,
            items: Rc::new(items),
            index: Rc::new(Cell::new(selected)),
            focus,
            back,
            scroll: ScrollHandle::new(),
        }
    }
    pub fn draw<V: 'static>(
        &self,
        name: &'static str,
        marks: &super::probe::Marks,
        cb: impl Fn(&mut V, Option<T>, &mut Window, &mut Context<V>) + Clone + 'static,
        w: &Window,
        cx: &Context<V>,
    ) -> AnyElement {
        let items = self.items.clone();
        let index = self.index.clone();
        let exit = self.back.clone();
        let scroll = self.scroll.clone();
        let pick = cb.clone();
        let close = cb.clone();
        let pad = zoom_px(8.);
        let visible = w.fully_visible_bounds();
        let width = ui_px(225.).min((visible.size.width - pad * 2.).max(px(1.)));
        let height = (visible.size.height - pad * 2.).max(px(1.));
        let at = point(
            self.at.x.clamp(
                visible.left() + pad,
                (visible.right() - width - pad).max(visible.left() + pad),
            ),
            self.at.y.max(visible.top() + pad),
        );
        let p = palette();
        let mut menu = col()
            .id("flow-menu")
            .role(Role::Menu)
            .aria_label(name)
            .w(width)
            .max_h(height)
            .track_focus(&self.focus)
            .track_scroll(&self.scroll)
            .bg(rgb(p.overlay))
            .border_1()
            .border_color(rgba(token_rgba("border-strong")))
            .p(zoom_px(5.))
            .rounded(radius(10.))
            .shadow_lg()
            .occlude()
            .overflow_y_scroll()
            .on_mouse_down_out(cx.listener(move |s, _, w, cx| close(s, None, w, cx)))
            .capture_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                let key = e.keystroke.key.as_str();
                let n = items.len();
                if n == 0 {
                    return;
                }
                match key {
                    "escape" | "tab" => {
                        if let Some(back) = &exit {
                            back.focus(w, cx);
                        }
                        pick(s, None, w, cx)
                    }
                    "space" | "enter" => {
                        if let Some(item) = items.get(index.get()).filter(|i| !i.disabled) {
                            if let Some(back) = &exit {
                                back.focus(w, cx);
                            }
                            pick(s, Some(item.value.clone()), w, cx)
                        }
                    }
                    "up" | "down" | "left" | "right" | "home" | "end" => {
                        let right = matches!(key, "down" | "right" | "home");
                        let mut next = match key {
                            "home" => n - 1,
                            "end" => 0,
                            _ => index.get(),
                        };
                        for _ in 0..n {
                            next = if right {
                                (next + 1) % n
                            } else {
                                (next + n - 1) % n
                            };
                            if !items[next].disabled {
                                break;
                            }
                        }
                        index.set(next);
                        scroll.scroll_to_item(next);
                        cx.notify()
                    }
                    _ => return,
                }
                w.prevent_default();
                cx.stop_propagation();
            }));
        for (i, item) in self.items.iter().enumerate() {
            let tint = if item.danger { p.alert } else { p.sub };
            let choice = command(("entry", i), item.label.clone(), ButtonKind::Quiet)
                .tab_stop(false)
                .role(Role::MenuItem)
                .children(marks.item("menu", i))
                .w_full()
                .flex_none()
                .justify_start()
                .gap(zoom_px(9.))
                .px(zoom_px(9.))
                .min_h(controls::button_height())
                .aria_selected(self.index.get() == i)
                .when(item.divider, |d| {
                    d.border_t_1().border_color(rgb(p.line)).mt(zoom_px(4.))
                })
                .when(self.index.get() == i, |d| d.bg(rgba(p.hover)))
                .child(icon(item.icon, 15., tint))
                .child(label(item.label.clone(), 13., tint).flex_1());
            menu = menu.child(if item.disabled {
                inert(choice)
            } else {
                let selected = self.index.clone();
                let value = item.value.clone();
                let cb = cb.clone();
                choice
                    .on_hover(cx.listener(move |_, hover: &bool, _, cx| {
                        if *hover && selected.replace(i) != i {
                            cx.notify()
                        }
                    }))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        cb(s, Some(value.clone()), w, cx);
                        cx.stop_propagation();
                    }))
            })
        }
        deferred(
            anchored()
                .position(at)
                .snap_to_window_with_margin(pad)
                .child(menu),
        )
        .with_priority(3)
        .into_any_element()
    }
}
