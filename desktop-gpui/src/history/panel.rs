//! The host supplies the dock, phone drawer and divider. Reading state stays
//! here so switching chats or delegating deeper cannot move another transcript.
use super::{
    History, Row, Style, View,
    agents::Conversation,
    field,
    groups::{Calls, Outcome},
    ui::*,
};
use crate::{appearance::*, prose, scroll::SeenEnd};
use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::{base::Scrollbar, component::tooltip::Tooltip, prelude::FluentBuilder as _, *};
#[cfg(not(target_family = "wasm"))]
use std::time::Instant;
use std::{cell::RefCell, rc::Rc};
use studio_domain::{Chat, Status};
#[cfg(target_family = "wasm")]
use web_time::Instant;

const NEAR_END: f32 = 8.;

#[derive(Default)]
struct Reading {
    placed: bool,
    following: bool,
    at: Pixels,
    end: Pixels,
    seen: SeenEnd,
    requested: bool,
    moved: bool,
}
impl Reading {
    fn gesture(&mut self, down: bool, now: Instant) {
        self.moved = true;
        self.requested = true;
        if down {
            self.seen.down(f32::from(self.end), now);
            if self.end - self.at < px(NEAR_END) {
                self.following = true;
            }
        } else {
            self.following = false;
            self.seen.up();
        }
    }

    fn note(&mut self, at: Pixels, end: Pixels, now: Instant) -> Option<Pixels> {
        let at = at.max(px(0.)).min(end);
        // A shorter view can clamp a prior offset. It says nothing about
        // where the reader intends to be. A positive scrollbar drag, on
        // the other hand, is also a request to continue reading.
        let delta = at - self.at.min(end);
        if self.placed && self.moved && delta != px(0.) {
            if !self.requested {
                self.gesture(delta > px(0.), now);
            }
            self.following = delta > px(0.)
                && (at > end - px(NEAR_END) || self.seen.reached(f32::from(at), now));
        }
        self.requested = false;
        self.seen.note(f32::from(end), now);
        self.moved = false;
        self.at = if self.following { end } else { at };
        self.end = end;
        self.placed = true;
        (at != self.at).then_some(self.at)
    }
}
#[derive(Clone, Default)]
pub(super) struct Position {
    requested: bool,
    placed: bool,
    back: Option<FocusHandle>,
    close: Option<FocusHandle>,
    area: Option<FocusHandle>,
    trap: Option<FocusHandle>,
    scroll: ScrollHandle,
    reading: Rc<RefCell<Reading>>,
}
impl Position {
    pub fn request(&mut self, previous: Option<&Self>) {
        self.requested = true;
        self.back = previous.and_then(|old| old.back.clone());
    }
    pub fn toggled(&mut self) {
        let mut r = self.reading.borrow_mut();
        r.following = false;
        r.seen.toggled(Instant::now());
    }
    fn next(&mut self, live: bool, compact: bool, w: &mut Window, cx: &mut App) {
        if !self.placed {
            self.reading.borrow_mut().following = live;
            self.placed = true;
        }
        let close = self
            .close
            .get_or_insert_with(|| cx.focus_handle().tab_stop(true));
        self.area
            .get_or_insert_with(|| cx.focus_handle().tab_stop(true));
        if compact {
            self.trap.get_or_insert_with(|| cx.focus_handle());
        } else {
            self.trap = None;
        }
        let showing_drawer = self.trap.as_ref().is_some_and(|f| !f.is_rendered(w));
        if self.requested || showing_drawer {
            self.requested = false;
            if self.back.is_none()
                || showing_drawer && self.back.as_ref().is_some_and(|f| !f.is_rendered(w))
            {
                self.back = w.focused(cx);
            }
            let target = close.clone();
            w.on_next_frame(move |w, cx| {
                if target.is_rendered(w) {
                    target.focus(w, cx);
                }
            });
        }
    }
}
fn restore(back: &Option<FocusHandle>, w: &mut Window, cx: &mut App) {
    if let Some(handle) = back
        && handle.is_rendered(w)
    {
        handle.focus(w, cx);
    }
}
impl History {
    pub fn panel(
        &mut self,
        chat: &Chat,
        style: Style,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let scope = self.active(&chat.id)?.clone();
        let id = scope.agent.as_deref()?;
        let Some(index) = chat.messages.iter().position(|m| m.id == scope.message) else {
            self.close_panel(&chat.id, cx);
            return None;
        };
        let handovers = self.observe(chat, index);
        let message = &chat.messages[index];
        let carried = handovers.carried(index);
        let Some(agent) = Conversation::find(message, id, carried) else {
            self.close_panel(&chat.id, cx);
            return None;
        };
        let tools = agent.tools();
        self.position(&scope).next(agent.live, style.compact, w, cx);
        let position = self.position(&scope).clone();
        let mut context = View {
            history: self,
            chat,
            message,
            index,
            scope,
            style,
            status: agent.reply,
            carried,
            handovers,
            calls: Calls::new(&tools),
            tools: &tools,
            w,
            cx,
        };
        Some(context.conversation(&agent, position))
    }
}
impl View<'_, '_> {
    fn conversation(&mut self, agent: &Conversation<'_>, position: Position) -> Div {
        let p = palette();
        let avatar = if let Some(model) = &agent.model {
            model_mark(
                model,
                agent.provider,
                None,
                if self.style.compact {
                    MarkShape::PhoneTile
                } else {
                    MarkShape::Tile
                },
            )
        } else {
            center()
                .size(control_px(34.))
                .bg(rgb(p.layer))
                .rounded(radius(9.))
                .child(icon("bot", 18., p.sub))
        };
        let status_label = if agent.status == Outcome::Background {
            "Running in the background"
        } else {
            agent.status.label()
        };
        let mut meta = row()
            .w_full()
            .min_w_0()
            .gap(zoom_px(7.))
            .flex_wrap()
            .text_size(ui_px(11.))
            .line_height(ui_px(16.))
            .child(if agent.live {
                spinning(self.style.motion, p.accent_strong)
            } else if agent.status == Outcome::Complete {
                icon("check", 13., p.green)
            } else if agent.status == Outcome::Left {
                icon("layers", 13., p.muted)
            } else {
                icon("circle-alert", 13., p.muted)
            })
            .child(
                small(status_label)
                    .when(agent.status.failure(), |d| {
                        d.text_color(rgb(token("danger")))
                    })
                    .when(agent.live, |d| d.text_color(rgb(p.accent_strong))),
            );
        if let Some(model) = &agent.model {
            meta = meta.child(small(model.clone()));
        }
        if let Some(reasoning) = &agent.reasoning {
            meta = meta
                .child(icon("brain", 13., p.muted))
                .child(small(reasoning.clone()));
        }
        if let Some(parent) = agent.parent {
            let id = field(parent, "id");
            let name = field(parent, "name");
            meta = meta.child(
                self.agent_button(&self.message.id, id, name)
                    .w_auto()
                    .min_h(ui_px(18.))
                    .p_0()
                    .child(small(format!("Delegated by {name}"))),
            );
        } else {
            meta = meta.child(small("Sub-agent"));
        }
        meta = meta.child(small(if agent.calls.len() == 1 {
            "1 call".to_owned()
        } else {
            format!("{} calls", agent.calls.len())
        }));
        let title = field(agent.agent, "name").to_owned();
        let chat = self.chat.id.clone();
        let back = position.back.clone();
        let close = button("close-agent", "Close sub-agent")
            .children(self.history.mark(&self.scope, "CloseAgent"))
            .when_some(position.close.as_ref(), |d, focus| {
                d.track_focus(focus).when(focus.is_focused(self.w), |d| {
                    d.children(self.history.mark(&self.scope, "AgentCloseFocus"))
                })
            })
            .size(crate::controls::button_height())
            .flex_none()
            .tooltip(|w, cx| Tooltip::new("Close").build(w, cx))
            .child(crate::controls::press_icon("x", 19., p.muted))
            .on_click(self.cx.listener(move |state, _, w, cx| {
                cx.stop_propagation();
                state.close_panel(&chat, cx);
                restore(&back, w, cx);
            }));
        let header = row()
            .w_full()
            .min_w_0()
            .flex_none()
            .px(zoom_px(16.))
            .py(zoom_px(14.))
            .gap(zoom_px(10.))
            .border_b_1()
            .border_color(rgb(p.line))
            .child(avatar)
            .child(
                col()
                    .min_w_0()
                    .flex_1()
                    .gap(zoom_px(3.))
                    .child(
                        line(title.clone())
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(ui_px(14.))
                            .text_color(rgb(p.txt)),
                    )
                    .child(meta),
            )
            .child(close);
        let mut content = body()
            .p(zoom_px(if self.style.compact { 14. } else { 20. }))
            .gap(zoom_px(10.));
        if let Some(task) = agent.agent["task"].as_str().filter(|s| !s.is_empty()) {
            content = content.child(
                body()
                    .gap(zoom_px(5.))
                    .child(small("Task").font_weight(FontWeight::MEDIUM))
                    .child(
                        plain("task", task.to_owned())
                            .text_color(rgb(p.sub))
                            .text_size(ui_px(13.))
                            .line_height(ui_px(20.)),
                    ),
            );
        }
        self.scope.live = agent.reply == Status::Running;
        let groups = agent.groups();
        for item in self.activity(&groups, true, false, false) {
            if let Row::View(div) = item {
                content = content.child(div);
            }
        }
        if agent.live && groups.is_empty() {
            content = content.child(note("Waiting for the sub-agent’s first update…"));
        }
        if agent.agent["messagesTruncated"] == true {
            content = content.child(note("Older versions kept only 16 of its messages."));
        }
        if agent.interrupted {
            content = content.child(note("A message stopped before it finished."));
        }
        if !agent.live {
            if let Some(result) = &agent.result {
                content = content.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .when(!groups.is_empty(), |d| {
                            d.pt(zoom_px(14.)).border_t_1().border_color(rgb(p.line))
                        })
                        .child(prose::markdown(
                            self.scope.id("result"),
                            result.to_string(),
                            self.style.compact,
                            self.style.size,
                            false,
                        )),
                );
            } else {
                content = content.child(note("No result was reported for this sub-agent."));
            }
        }
        let scroll = position.scroll.clone();
        let read = position.reading.clone();
        let observe = scroll.clone();
        let keys = position.clone();
        let move_read = position.reading.clone();
        let area = div()
            .w_full()
            .min_h_0()
            .flex_1()
            .child(content)
            .on_children_prepainted(move |_, w, _| {
                let end = observe.max_offset().y.max(px(0.));
                if let Some(next) = read
                    .borrow_mut()
                    .note(-observe.offset().y, end, Instant::now())
                {
                    observe.set_offset(point(px(0.), -next));
                    w.request_animation_frame();
                }
            })
            .id("agent-scroll")
            .role(Role::Group)
            .aria_label(title.clone())
            .tab_index(0)
            .when_some(position.area.as_ref(), |d, focus| {
                d.track_focus(focus).when(focus.is_focused(self.w), |d| {
                    d.children(self.history.mark(&self.scope, "AgentScrollFocus"))
                })
            })
            .focus_visible(crate::controls::focus_ring)
            .track_scroll(&scroll)
            .overflow_y_scroll()
            .on_scroll(move |event, _, _| {
                let delta = event.delta.pixel_delta(zoom_px(21.)).y;
                let mut r = move_read.borrow_mut();
                if delta != px(0.) && r.end > px(0.) {
                    r.gesture(delta < px(0.), Instant::now());
                }
            })
            .on_key_down(move |event, w, cx| {
                let scroll = &keys.scroll;
                let end = scroll.max_offset().y;
                let page = scroll.bounds().size.height;
                let top = -scroll.offset().y;
                let target = match event.keystroke.key.as_str() {
                    "home" => px(0.),
                    "end" => end,
                    "up" => top - zoom_px(34.),
                    "down" => top + zoom_px(34.),
                    "pageup" => top - page,
                    "pagedown" => top + page,
                    _ => return,
                }
                .clamp(px(0.), end);
                let mut r = keys.reading.borrow_mut();
                r.gesture(target >= top, Instant::now());
                r.following = target >= end;
                scroll.set_offset(point(px(0.), -target));
                w.request_animation_frame();
                cx.stop_propagation();
            });
        let chat = self.chat.id.clone();
        let back = position.back.clone();
        let pointer = position.reading.clone();
        let frame = col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .bg(rgb(if self.style.compact { p.overlay } else { p.nav }))
            .text_color(rgb(p.txt))
            .font_family(interface_font())
            .when(self.style.compact, |d| {
                d.border_l_1().border_color(rgb(p.strong))
            })
            .child(header)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(area)
                    .child(Scrollbar::vertical(&scroll)),
            )
            .id(SharedString::from(self.scope.id("panel")))
            .role(if self.style.compact {
                Role::Dialog
            } else {
                Role::Group
            })
            .aria_label(title)
            .tab_group()
            .on_mouse_move(move |e, _, _| {
                if e.pressed_button.is_some() {
                    pointer.borrow_mut().moved = true;
                }
            })
            .on_key_down(self.cx.listener(move |state, event: &KeyDownEvent, w, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    state.close_panel(&chat, cx);
                    restore(&back, w, cx);
                }
            }));
        let layer = div().size_full().min_w_0().min_h_0();
        if let Some(trap) = &position.trap {
            let frame = frame.when(trap.contains_focused(self.w, self.cx), |d| {
                d.children(self.history.mark(&self.scope, "AgentFocus"))
            });
            layer.child(frame.focus_trap(SharedString::from(self.scope.id("panel")), trap))
        } else {
            layer.child(frame)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Instant, Position, Reading, px};
    use std::time::Duration;

    #[test]
    fn a_recent_end_survives_growth_only_after_requesting_down() {
        let now = Instant::now();
        let mut view = Reading::default();
        view.note(px(120.), px(400.), now);
        view.note(px(120.), px(440.), now + Duration::from_millis(500));
        view.gesture(true, now + Duration::from_millis(720));
        assert_eq!(
            view.note(px(400.), px(620.), now + Duration::from_millis(760)),
            None
        );
        assert!(!view.following);
        view.gesture(true, now + Duration::from_millis(780));
        assert_eq!(
            view.note(px(440.), px(620.), now + Duration::from_millis(810)),
            Some(px(620.))
        );
    }

    #[test]
    fn live_follows_but_expansion_and_scrolling_hold_the_reading_position() {
        let state = Position::default();
        let now = Instant::now();
        let mut view = state.reading.borrow_mut();
        view.following = true;
        assert_eq!(view.note(px(0.), px(480.), now), Some(px(480.)));
        assert_eq!(view.note(px(480.), px(505.), now), Some(px(505.)));
        view.moved = true;
        assert_eq!(view.note(px(290.), px(505.), now), None);
        assert!(!view.following);
        assert_eq!(view.note(px(290.), px(560.), now), None);
        view.moved = true;
        assert_eq!(view.note(px(480.), px(560.), now), Some(px(560.)));
        drop(view);
        state.clone().toggled();
        let mut view = state.reading.borrow_mut();
        assert_eq!(view.note(px(560.), px(710.), now), None);
        assert!(!view.following);
        // Shrinking the display clamps the offset without resuming follow.
        assert_eq!(view.note(px(455.), px(455.), now), None);
        assert!(!view.following);
    }
    #[test]
    fn finished_opens_at_task_and_an_old_end_expires_after_one_second() {
        let now = Instant::now();
        let mut view = Reading::default();
        assert_eq!(view.note(px(0.), px(300.), now), None);
        assert_eq!(view.note(px(0.), px(640.), now), None);
        view.moved = true;
        assert_eq!(
            view.note(px(300.), px(640.), now + Duration::from_secs(2)),
            None
        );
        assert!(!view.following);
        view.moved = true;
        assert_eq!(
            view.note(px(635.), px(640.), now + Duration::from_secs(2)),
            Some(px(640.))
        );
    }
}
