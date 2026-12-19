use super::*;
#[cfg(target_family = "wasm")]
use studio_alerts::browser::Action;

impl Studio {
    pub(in crate::workspace) fn notifications_card(&self, width: f32, cx: &Context<Self>) -> Div {
        let p = palette();
        let mut card = self.setting("bell", "Notifications", width);
        let a = &self.ws().alerts;
        let platform = &a.platform;
        #[cfg(not(target_family = "wasm"))]
        let (busy, enabled, error) = {
            if !platform.desktop.active() {
                return card.child(label("Unavailable in a test profile.", 13., p.muted));
            }
            let Some(settings) = platform.settings.as_ref() else {
                return card.child(label(
                    a.error.clone().unwrap_or_else(|| "Checking…".into()),
                    13.,
                    p.muted,
                ));
            };
            let sound = settings.sound;
            let on = settings.enabled;
            let busy = platform.busy;
            let name = "Play the Agent Studio chime";
            card = card
                .child(label(
                    if on {
                        "Enabled on this computer"
                    } else {
                        "Off on this computer"
                    },
                    13.,
                    p.muted,
                ))
                .child(
                    self.action("alerts-sound", name, cx, move |s, w, cx| {
                        if !busy {
                            let action = s.ws().alerts.platform.desktop.set(on, !sound);
                            s.change_alert(action, false, w, cx);
                        }
                    })
                    .role(Role::CheckBox)
                    .aria_toggled(if sound { Toggled::True } else { Toggled::False })
                    .min_h(control_px(28.))
                    .gap(zoom_px(8.))
                    .w_full()
                    .when(busy, |d| crate::controls::unavailable(d).opacity(0.55))
                    .child(
                        center()
                            .size(control_px(16.))
                            .rounded(radius(4.))
                            .border_1()
                            .border_color(rgb(if sound { p.accent_strong } else { p.dim }))
                            .when(sound, |d| {
                                d.bg(rgb(p.accent)).child(icon("check", 13., p.accent_fg))
                            }),
                    )
                    .child(label(name, 13., p.sub).flex_1().min_w_0()),
                );
            (
                busy,
                on,
                a.error.as_deref().or(settings.last_error.as_deref()),
            )
        };
        #[cfg(target_family = "wasm")]
        let (busy, enabled, error, denied) = {
            if !self.ws().link.connected() {
                return card.child(label("Connect to workspace sync first.", 13., p.muted));
            }
            if !platform.browser.supported() {
                return card.child(label(
                    "Not supported here. On iPhone or iPad, open it from the Home Screen.",
                    13.,
                    p.muted,
                ));
            }
            let settings = platform.settings.as_ref();
            let permission = platform.browser.permission();
            let denied = permission == "denied";
            let enabled = permission == "granted" && settings.is_some_and(|v| v.enabled);
            let state = if enabled {
                "Enabled on this device"
            } else if denied {
                "Blocked in device settings"
            } else {
                "Off on this device"
            };
            card = card.child(label(state, 13., p.muted));
            let error = a
                .error
                .as_deref()
                .or_else(|| settings.and_then(|v| v.warning))
                .or_else(|| {
                    if settings.is_some_and(|v| v.expired) {
                        Some("Subscription expired. Enable notifications again.")
                    } else if settings.is_some_and(|v| v.unavailable || v.delivery_failed) {
                        Some("Delivery temporarily unavailable.")
                    } else {
                        None
                    }
                });
            (platform.browser.busy(), enabled, error, denied)
        };
        let mut actions = row().w_full().flex_wrap().gap(zoom_px(6.));
        for (id, text) in [
            ("alerts-test", "Send test notification"),
            (
                "alerts-toggle",
                if enabled {
                    "Disable notifications"
                } else {
                    "Enable notifications"
                },
            ),
            ("alerts-retry", "Check again"),
        ] {
            let testing = id == "alerts-test";
            if (testing && !enabled) || (id == "alerts-retry" && error.is_none()) {
                continue;
            }
            #[cfg(target_family = "wasm")]
            let busy = busy || (id == "alerts-toggle" && denied);
            #[cfg(target_family = "wasm")]
            let text = if id == "alerts-toggle" && platform.changing == Some(Action::Enable) {
                "Enabling…"
            } else {
                text
            };
            actions = actions.child(
                self.action(id, text, cx, move |s, w, cx| {
                    if busy {
                        return;
                    }
                    if id == "alerts-retry" {
                        s.refresh_alert_settings(true, w, cx);
                        return;
                    }
                    #[cfg(not(target_family = "wasm"))]
                    {
                        let p = &s.ws().alerts.platform;
                        let job = if testing {
                            p.desktop.test()
                        } else {
                            p.desktop
                                .set(!enabled, p.settings.as_ref().is_some_and(|v| v.sound))
                        };
                        s.change_alert(job, testing, w, cx);
                    }
                    #[cfg(target_family = "wasm")]
                    s.change_alert(
                        if testing {
                            Action::Test
                        } else if enabled {
                            Action::Disable
                        } else {
                            Action::Enable
                        },
                        w,
                        cx,
                    );
                })
                .h(control_px(32.))
                .px(zoom_px(10.))
                .when(testing || !enabled, |d| {
                    d.border_1().border_color(rgb(p.line))
                })
                .when(busy, |d| {
                    d.opacity(0.55)
                        .cursor_default()
                        .tab_stop(false)
                        .aria_disabled(true)
                })
                .child(label(text, 12.5, p.txt)),
            );
        }
        card = card.child(actions);
        if let Some(error) = error {
            card = card.child(label(error.to_owned(), 12., p.orange));
        } else if let Some(feedback) = a.feedback {
            card = card.child(label(feedback, 12., p.accent));
        }
        card
    }
}
