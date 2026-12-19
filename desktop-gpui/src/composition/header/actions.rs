//! The actions retain their tab order and accessible names when they fold
//! into the three-column menu beside the chat pickers.
use super::*;

#[derive(Default)]
pub(super) struct Overflow {
    for_chat: Option<String>,
    anchor: Rc<Cell<Bounds<Pixels>>>,
    trigger: Option<FocusHandle>,
}
impl Overflow {
    pub(super) fn visible(&self) -> bool {
        self.for_chat.is_some()
    }
    pub(super) fn hide(&mut self) {
        self.for_chat = None;
    }
    pub(super) fn setup(&mut self, active: &str, cx: &mut App) {
        self.trigger.get_or_insert_with(|| cx.focus_handle());
        if self.for_chat.as_deref().is_some_and(|id| id != active) {
            self.hide();
        }
    }
}

fn disabled(id: &'static str, name: &'static str, glyph: &'static str) -> Stateful<Div> {
    center()
        .id(id)
        .role(Role::Button)
        .aria_label(name)
        .opacity(0.48)
        .flex_none()
        .child(icon(glyph, 16., palette().muted))
}
fn dot(color: u32) -> Div {
    div()
        .absolute()
        .right(zoom_px(5.))
        .top(zoom_px(6.))
        .size(zoom_px(7.))
        .rounded_full()
        .bg(rgb(color))
}
fn settings_changed(before: &Settings, next: &Settings) -> bool {
    before.provider != next.provider
        || before.model != next.model
        || before.flag("persistent") != next.flag("persistent")
        || (!next.flag("persistent") && before.reasoning != next.reasoning)
        || before.flag("fastMode") != next.flag("fastMode")
}
impl Studio {
    pub(super) fn close_actions(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let actions = &mut self.ws_mut().writing.header.actions;
        actions.hide();
        if let Some(focus) = &actions.trigger {
            focus.focus(w, cx);
        }
        cx.notify();
    }
    fn conversation_actions(&self, folded: bool, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        // The actions stop propagation. A click handler on the grid never
        // hears them. Close on the item itself after mouse or key activation,
        // without moving focus back out of the newly opened dialog.
        let item = |button: Stateful<Div>| {
            button.when(folded, |d| {
                d.on_click(cx.listener(|s, _, _, cx| {
                    s.ws_mut().writing.header.actions.hide();
                    cx.notify();
                }))
            })
        };
        let ws = self.ws();
        let mut buttons = vec![];
        let busy = ws.active_run().is_some() || ws.starting() || ws.revisions.locked(&ws.active);
        let read_only = ws.worker(cx);
        if let Some(chat) = ws.selected() {
            if !read_only && !ws.workflow_mode() && !ws.owned_by_flow(&chat.id, cx) {
                if !chat.archived() {
                    let key = ("chat-history", "Move to history", "archive");
                    buttons.push(if busy {
                        disabled(key.0, key.1, key.2)
                    } else {
                        item(self.symbol(key.0, key.1, key.2, cx, |s, w, cx| {
                            let id = s.ws().active.clone();
                            s.archive_chat(&id, false, w, cx)
                        }))
                    });
                }
                let held = ws.store.snooze(&chat.id, 0).is_some();
                let hint = if held {
                    "Cancel snooze"
                } else {
                    "Snooze until the app restarts"
                };
                let pinned = ws
                    .store
                    .meta
                    .list("pins")
                    .iter()
                    .any(|p| p["conversationId"] == chat.id);
                for (id, key, label, tip, glyph, lit) in [
                    (
                        "chat-snooze",
                        "snoozes",
                        "Snooze",
                        hint,
                        "alarm-clock",
                        held,
                    ),
                    (
                        "chat-pin",
                        "pins",
                        "Pin",
                        if pinned { "Unpin" } else { "Pin" },
                        "pin",
                        pinned,
                    ),
                ] {
                    let b = if busy && key == "snoozes" {
                        disabled(id, label, glyph)
                    } else {
                        item(
                            self.action(id, label, cx, move |s, w, cx| {
                                let id = s.ws().active.clone();
                                s.toggle_mark(key, &id, w, cx)
                            })
                            .justify_center()
                            .child(icon(
                                glyph,
                                16.,
                                if lit {
                                    palette().accent
                                } else {
                                    palette().muted
                                },
                            ))
                            .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx)),
                        )
                    };
                    buttons.push(b);
                }
            }
            if let Some(convert) = ws
                .workflow_view()
                .filter(|_| !ws.workflow_mode())
                .and_then(|v| crate::workflows::conversion(v, &ws.store.snapshot(&ws.active)?, cx))
            {
                // The conversion submenu lives inside its button until selection.
                buttons.push(convert);
            }
            if !read_only {
                buttons.push(
                    if !self.can_fork(None)
                        || ws.revisions.locked(&ws.active)
                        || ws.uploads.contains_key(&ws.key())
                    {
                        disabled("chat-fork", "Fork conversation", "git-fork")
                    } else {
                        item(self.symbol(
                            "chat-fork",
                            "Fork conversation",
                            "git-fork",
                            cx,
                            |s, w, cx| s.fork_chat(None, w, cx),
                        ))
                    },
                );
            }
            if chat
                .messages
                .iter()
                .rev()
                .any(|m| m.role == domain::Role::Assistant && !m.running())
            {
                buttons.push(item(self.symbol(
                    "chat-time",
                    "Time report",
                    "chart-no-axes-gantt",
                    cx,
                    |s, w, cx| {
                        let id = s.ws().active.clone();
                        s.show_times(&id, None, w, cx);
                    },
                )));
            }
            buttons.push(item(self.symbol(
                "go-first",
                "First message",
                "arrow-up",
                cx,
                |s, _, _| {
                    s.chat().scroll.pause_following_tail();
                    s.chat().scroll.scroll_to_reveal_item(0);
                },
            )));
        }
        buttons.push(
            if !ws.ready
                || ws.writing.header.pending.is_some()
                || (!cfg!(target_family = "wasm")
                    && ws.location().is_none()
                    && ws.selected().is_none())
            {
                disabled("model-context", "Model context", "book-open")
            } else {
                item(self.context_button(cx))
            },
        );
        buttons.push(if !ws.ready || busy || read_only {
            disabled("chat-settings", "Chat instructions", "sliders-horizontal")
        } else {
            item(self.symbol(
                "chat-settings",
                "Chat instructions",
                "sliders-horizontal",
                cx,
                |s, w, cx| s.show_panel(Panel::Configure, w, cx),
            ))
        });
        buttons
    }
    pub(super) fn header_actions(
        &self,
        space: f32,
        phone: bool,
        w: &Window,
        cx: &Context<Self>,
    ) -> (Div, f32) {
        let ws = self.ws();
        let p = palette();
        let actions = &ws.writing.header.actions;
        let close = self.flow_close(cx);
        let side = if phone { zoom_px(44.) } else { control_px(32.) };
        let extra = if close.is_some() {
            side + zoom_px(4.)
        } else {
            px(0.)
        };
        let bigger = ui_px(13.) >= zoom_px(15.);
        let gap = if space <= f32::from(zoom_px(1100.)) {
            px(0.)
        } else {
            zoom_px(2.)
        };
        let mut controls = row().relative().flex_none();
        // Above 760px the 1.x chat card folds its actions by container
        // width. In the narrow pinned layout leave the actions inline as
        // long as the location buttons retain room for their icons.
        let action_space = side * 9. + extra;
        let locations = zoom_px(20. + 14. + 3. * 32.);
        let inline = Self::unframed_chat(w) && !bigger && px(space) >= action_space + locations;
        // The container inherits the 14px base (--text-md), with one
        // physical border on each side of the framed chat.
        let fold =
            phone || (!inline && px(space) <= ui_px(14.) * if bigger { 55. } else { 40. } + px(2.));
        if !fold {
            let buttons = self.conversation_actions(false, cx);
            let n = buttons.len() as f32;
            let width = side * n + gap * (n - 1.).max(0.) + extra;
            return (
                controls
                    .gap(gap)
                    .children(buttons.into_iter().map(|d| d.size(side)))
                    .children(close),
                width.into(),
            );
        }
        let open = actions.visible();
        let marker = ws.sources.as_ref().and_then(|s| s.view.read(cx).badge());
        let anchor = actions.anchor.clone();
        let toggle = self
            .action(
                "conversation-actions",
                "Conversation actions",
                cx,
                |s, w, cx| {
                    if s.ws().writing.header.actions.visible() {
                        s.close_actions(w, cx);
                    } else {
                        s.ws_mut().writing.header.actions.for_chat = Some(s.ws().active.clone());
                    }
                },
            )
            .size(side)
            .relative()
            .justify_center()
            .aria_expanded(open)
            .when_some(actions.trigger.as_ref(), |d, f| d.track_focus(f))
            .tooltip(|w, cx| Tooltip::new("Conversation actions").build(w, cx))
            .child(crate::controls::press_icon("ellipsis", 21., p.muted))
            .child(
                canvas(|_, _, _| (), move |bounds, _, _, _| anchor.set(bounds))
                    .absolute()
                    .inset_0(),
            )
            .when_some(marker, |d, b| {
                d.aria_description(b.description()).child(dot(
                    if b == crate::contexts::Badge::Cut {
                        p.alert
                    } else {
                        p.orange
                    },
                ))
            });
        controls = controls.gap(zoom_px(4.)).child(toggle).children(close);
        if open {
            let buttons = self.conversation_actions(true, cx);
            let n = buttons.len().min(3) as f32;
            let gap = zoom_px(if phone { 4. } else { 2. });
            let width = n * side + (n - 1.).max(0.) * gap + zoom_px(12.) + px(2.);
            let b = actions.anchor.get();
            let pos = point(
                b.right() - width,
                b.bottom() + zoom_px(if phone { 4. } else { 6. }),
            );
            let panel = row()
                .id("chat-actions-grid")
                .role(Role::Group)
                .aria_label("Conversation actions")
                .occlude()
                .children(crate::controls::pan::popover())
                .flex_wrap()
                .gap(gap)
                .p(zoom_px(6.))
                .w(width)
                .border_1()
                .border_color(rgba(token_rgba("border-strong")))
                .rounded(radius(12.))
                .bg(rgb(p.overlay))
                .shadow_lg()
                .on_mouse_down_out(cx.listener(|s, e: &MouseDownEvent, _, cx| {
                    if !s
                        .ws()
                        .writing
                        .header
                        .actions
                        .anchor
                        .get()
                        .contains(&e.position)
                    {
                        s.ws_mut().writing.header.actions.hide();
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(|s, _, _, cx| {
                    s.ws_mut().writing.header.actions.hide();
                    cx.notify();
                }))
                .children(buttons.into_iter().map(|button| button.size(side)));
            controls = controls.child(
                deferred(
                    anchored()
                        .position(pos)
                        .snap_to_window_with_margin(zoom_px(6.))
                        .child(fade(panel, "chat-actions", self.motion)),
                )
                .with_priority(2),
            );
        }
        (controls, (side + extra).into())
    }
    pub(super) fn next_reply_line(&self, cx: &Context<Self>) -> Option<Div> {
        let ws = self.ws();
        let chat = ws.selected()?;
        let current = ws.settings();
        let running = chat.running().and_then(|m| m.settings.as_ref());
        let prev = chat.messages.iter().rev().find_map(|m| {
            if m.role != domain::Role::Assistant {
                return None;
            }
            m.settings.as_ref()?.connection_id.as_deref()
        });
        let changed = running.filter(|r| settings_changed(r, current));
        let switched = prev.is_some_and(|id| !ws.connection().is_empty() && ws.connection() != id);
        if !switched && changed.is_none() {
            return None;
        }
        let p = palette();
        let persistent =
            running.is_some_and(|s| s.provider == Provider::Codex && s.flag("persistent"));
        let mut line = row()
            .flex_none()
            .min_w_0()
            .w_full()
            .justify_center()
            .gap(zoom_px(4.))
            .py(zoom_px(5.))
            .px(zoom_px(12.))
            .bg(rgb(p.layer))
            .child(
                label(
                    if persistent {
                        "Next reply:"
                    } else {
                        "Next message:"
                    },
                    12.,
                    p.sub,
                )
                .flex_none(),
            );
        if switched {
            let name = ws
                .store
                .meta
                .fleet
                .owner(ws.connection())
                .map_or("Another", |a| a.name.as_str());
            let hue = crate::appearance::account_color(ws.account_color().unwrap_or("blue"));
            let account = row()
                .min_w_0()
                .gap(zoom_px(5.))
                .child(
                    div()
                        .flex_none()
                        .size(zoom_px(8.))
                        .rounded_full()
                        .bg(rgb(hue)),
                )
                .child(
                    label(format!("{name} account"), 12., p.txt)
                        .min_w_0()
                        .truncate(),
                );
            line = line.child(if ws.agent_enabled(cx) {
                self.action(
                    "next-account",
                    "Switch account",
                    cx,
                    Self::open_agent_picker,
                )
                .min_w_0()
                .flex_shrink(1.)
                .child(account)
                .into_any_element()
            } else {
                account.into_any_element()
            });
        }
        if let Some(previous) = changed {
            let sep = if switched { " · " } else { "" };
            let speed = if current.flag("fastMode") == previous.flag("fastMode") {
                ""
            } else if current.flag("fastMode") {
                " · Fast mode"
            } else {
                " · Standard speed"
            };
            line = line.child(
                label(
                    format!(
                        "{sep}{} · {}{speed}",
                        ws.model_label(),
                        domain::replies::effort_name(current)
                    ),
                    12.,
                    p.txt,
                )
                .min_w_0()
                .truncate(),
            );
        }
        Some(line)
    }
}
