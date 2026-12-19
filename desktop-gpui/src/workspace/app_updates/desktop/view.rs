use super::*;

impl Studio {
    fn channels(&self, status: &Reading, cx: &Context<Self>) -> Div {
        let p = palette();
        let disabled = self.ws().updates.app.busy || status.phase == Phase::Installing;
        let mut switches = row()
            .id("app-update-channels")
            .role(Role::RadioGroup)
            .aria_label("Update channel")
            .bg(rgb(p.layer))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(radius(9.))
            .p(zoom_px(3.))
            .gap(zoom_px(2.))
            .when(disabled, |d| d.opacity(0.55));
        for (channel, id, label) in [
            (Channel::Stable, "app-channel-stable", "Stable"),
            (Channel::Beta, "app-channel-beta", "Beta"),
        ] {
            let selected = status.channel == channel;
            switches = switches.child(
                self.action_base(id, label, cx, move |s, w, cx| {
                    if !disabled {
                        s.app_action(Action::Change(channel), w, cx);
                    }
                })
                .role(Role::RadioButton)
                .aria_toggled(if selected {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .tab_stop(selected && !disabled)
                .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                    if disabled {
                        return;
                    }
                    let next = match e.keystroke.key.as_str() {
                        "left" | "up" | "right" | "down" => {
                            match s.ws().updates.app.current.as_ref().map(|r| r.channel) {
                                Some(Channel::Stable) => Channel::Beta,
                                _ => Channel::Stable,
                            }
                        }
                        "home" => Channel::Stable,
                        "end" => Channel::Beta,
                        _ => return,
                    };
                    cx.stop_propagation();
                    s.app_action(Action::Change(next), w, cx);
                    cx.notify();
                }))
                .when(disabled, crate::controls::unavailable)
                .when(selected, |d| d.bg(rgb(p.fill)))
                .when(!disabled && !selected, |d| {
                    d.hover(move |d| d.bg(rgba(p.hover)))
                })
                .h(control_px(28.))
                .px(control_px(14.))
                .justify_center()
                .child(title(label, 12., if selected { p.txt } else { p.muted })),
            );
        }
        row()
            .w_full()
            .flex_wrap()
            .gap(zoom_px(12.))
            .child(label("Channel", 13., p.sub))
            .child(switches)
    }

    fn restart_button(&self, sidebar: bool, cx: &Context<Self>) -> Div {
        let ws = self.ws();
        let p = palette();
        let id = if sidebar {
            "sidebar-update"
        } else {
            "restart-update"
        };
        let reason = ws.restart_blocked(cx);
        let spinning_now = reason == Some(INSTALLING) || ws.updates.app.busy;
        let text = if spinning_now {
            "Restarting…"
        } else {
            "Restart to update"
        };
        let disabled = reason.is_some();
        let button = self
            .action_base(id, text, cx, move |s, w, cx| {
                if !disabled {
                    s.restart_to_update(w, cx);
                }
            })
            .min_w_0()
            .max_w_full()
            .h(control_px(32.))
            .px(control_px(12.))
            .gap(zoom_px(7.))
            .justify_center()
            .when(sidebar, |d| d.w_full())
            .bg(rgb(p.accent))
            .when(!disabled, |d| d.hover(move |d| d.bg(rgb(p.accent_strong))))
            .when_some(reason, |d, message| {
                d.cursor_default()
                    .opacity(0.55)
                    .tab_stop(false)
                    .aria_disabled(true)
                    .tooltip(move |w, cx| Tooltip::new(message).build(w, cx))
            })
            .when(spinning_now, |d| {
                d.child(spinning(self.motion, p.accent_fg).size(control_px(13.)))
            })
            .when(!spinning_now && sidebar, |d| {
                d.child(icon("refresh-cw", 14., p.accent_fg))
            })
            .child(title(text, 12., p.accent_fg).min_w_0().truncate());
        row()
            .w_full()
            .min_w_0()
            .flex_wrap()
            .gap(zoom_px(8.))
            .child(button)
            .when(!sidebar && !spinning_now, |d| {
                d.when_some(reason, |d, hint| {
                    d.child(label(hint, 12., p.muted).min_w_0())
                })
            })
    }
    pub(in crate::workspace) fn update_in_sidebar(&self, cx: &Context<Self>) -> Option<Div> {
        let status = self.ws().updates.app.current.as_ref()?;
        if !matches!(status.phase, Phase::Ready | Phase::Installing) {
            return None;
        }
        Some(
            self.restart_button(true, cx)
                .px(zoom_px(8.))
                .py(zoom_px(6.))
                .flex_none(),
        )
    }
    pub(in crate::workspace) fn app_update_card(
        &self,
        width: f32,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let ws = self.ws();
        if ws.native.as_ref().is_none_or(|host| host.server)
            || native::installed_verification().is_some()
        {
            return None;
        }
        let app = &ws.updates.app;
        let p = palette();
        let mut card = self.setting("refresh-cw", "App updates", width);
        let mut message = app.error.as_deref();
        if let Some(status) = &app.current {
            card = card.child(title(
                format!("Current version {}", status.current_version),
                13.,
                p.txt,
            ));
            if status.phase != Phase::Unavailable {
                card = card.child(self.channels(status, cx));
                message = message.or(status.message.as_deref());
            }
            let checked = status.checked_at.filter(|n| *n > 0);
            let mut text = status.summary();
            if status.phase == Phase::Current
                && let Some(ms) = checked
            {
                let time = ws.calendar.time(&domain::iso(ms));
                if !time.is_empty() {
                    text.push_str(&format!(" Checked {time}."));
                }
            }
            let date = checked.map(|ms| ws.calendar.session_title(ms, millis(), true));
            card = card.child(
                label(text, 13., p.sub)
                    .id("app-update-summary")
                    .w_full()
                    .role(Role::Status)
                    .when_some(date, |d, date| {
                        d.tooltip(move |w, cx| Tooltip::new(date.clone()).build(w, cx))
                    }),
            );
            if matches!(status.phase, Phase::Ready | Phase::Downloading)
                && let Some(notes) = status.notes.as_deref().filter(|s| !s.is_empty())
            {
                let text = status
                    .version
                    .as_ref()
                    .map_or_else(|| "What’s new".to_owned(), |v| format!("What’s new in {v}"));
                let summary = self
                    .action("app-notes", text.clone(), cx, |s, _, _| {
                        let app = &mut s.ws_mut().updates.app;
                        app.expanded = !app.expanded;
                    })
                    .min_h(control_px(28.))
                    .w_full()
                    .aria_expanded(app.expanded)
                    .gap(zoom_px(6.))
                    .child(icon(
                        if app.expanded {
                            "chevron-down"
                        } else {
                            "chevron-right"
                        },
                        13.,
                        p.muted,
                    ))
                    .child(title(text, 13., p.sub).min_w_0());
                card = card.child(summary);
                if app.expanded {
                    card = card.child(
                        label(notes.to_owned(), 13., p.sub)
                            .w_full()
                            .min_w_0()
                            .pl(zoom_px(18.))
                            .line_height(ui_px(20.)),
                    );
                }
            }
            if matches!(status.phase, Phase::Ready | Phase::Installing) {
                card = card.child(self.restart_button(false, cx));
            } else if status.phase != Phase::Unavailable {
                let action =
                    if app.busy || matches!(status.phase, Phase::Checking | Phase::Downloading) {
                        row()
                            .gap(zoom_px(8.))
                            .h(control_px(32.))
                            .child(spinning(self.motion, p.muted).size(control_px(13.)))
                            .child(label(
                                if status.phase == Phase::Downloading {
                                    "Downloading…"
                                } else {
                                    "Checking…"
                                },
                                13.,
                                p.muted,
                            ))
                    } else {
                        row().child(self.pill(
                            "check-app-update",
                            "Check for updates",
                            false,
                            cx,
                            |s, w, cx| s.app_action(Action::Check, w, cx),
                        ))
                    };
                card = card.child(action);
            }
        } else if app.reading {
            card = card.child(label("Checking…", 12., p.muted));
        }
        Some(card.when_some(message, |d, error| {
            d.child(
                label(error.to_owned(), 13., p.alert)
                    .id("app-update-error")
                    .role(Role::Alert)
                    .w_full(),
            )
        }))
    }
}
