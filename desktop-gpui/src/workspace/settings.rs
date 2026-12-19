//! Preference reads and writes follow the device. Workspace-scoped settings
//! are edited in the domain and go through the ordinary save path.
use super::*;

#[derive(Default)]
pub(super) struct Preferences {
    width: Option<f32>,
    before: Option<f32>,
    resized: bool,
    #[cfg(not(target_family = "wasm"))]
    tray_busy: bool,
}

const WIDTH: &str = "sidebar-width";
impl Studio {
    pub(super) fn load_preferences(&self, cx: &mut Context<Self>) {
        let read = device_prefs::Store::device().read(WIDTH);
        cx.spawn(async move |weak, app| {
            let result = read.await;
            let _ = weak.update(app, |s, cx| {
                if s.ws().prefs.resized {
                    return;
                }
                match result {
                    Err(e) => s.warn(e, cx),
                    Ok(Some(value)) => {
                        if let Some(width) = value.as_f64().filter(|n| n.is_finite() && *n > 0.) {
                            s.ws_mut().prefs.width = Some(width as f32);
                            cx.notify();
                        }
                    }
                    _ => {}
                }
            });
        })
        .detach();
    }
    fn save_width(&self, cx: &mut Context<Self>) {
        let prefs = device_prefs::Store::device();
        let width = self.ws().prefs.width;
        cx.spawn(async move |weak, app| {
            let result = if let Some(value) = width {
                prefs.write(WIDTH, json!(value.round())).await
            } else {
                prefs.remove(WIDTH).await
            };
            if let Err(e) = result {
                let _ = weak.update(app, |s, cx| s.warn(e, cx));
            }
        })
        .detach();
    }
    fn side_range(width: f32) -> (f32, f32) {
        let scale = (f32::from(ui_px(1.)) / zoom()).max(1.);
        let min = (180. * scale).round();
        let max = (width / zoom() - 600.).min((480. * scale).round()).max(min);
        (min, max)
    }
    pub(super) fn preferred_sidebar(&self, width: f32) -> f32 {
        let (min, max) = Self::side_range(width);
        let available = width / zoom();
        let default = if available <= 900. {
            190.
        } else if available <= 1150. {
            210.
        } else {
            236.
        };
        let preferred = self
            .ws()
            .prefs
            .width
            .unwrap_or_else(|| (f32::from(control_px(default)) / zoom()).round());
        (preferred.clamp(min, max) * zoom()).min(width * 0.48)
    }
    pub(super) fn resize_sidebar(&mut self, x: f32, w: &Window) {
        let (min, max) = Self::side_range(w.viewport_size().width.into());
        self.ws_mut().prefs.width = Some((x / zoom()).round().clamp(min, max));
    }
    pub(super) fn finish_sidebar(&mut self, cancel: bool, cx: &mut Context<Self>) {
        if self.drag != 1 {
            return;
        }
        self.drag = 0;
        let prefs = &mut self.ws_mut().prefs;
        if cancel {
            prefs.width = prefs.before;
        } else {
            self.save_width(cx);
        }
        cx.notify();
    }
    pub(super) fn sidebar_divider(&self, cx: &Context<Self>) -> Stateful<Div> {
        let p = palette();
        div()
            .id("sidebar-width")
            .w(px(4.))
            .h_full()
            .flex_none()
            .cursor_col_resize()
            .track_focus(&self.ws().sidebar_focus)
            .tab_stop(true)
            .aria_label("Resize sidebar")
            .hover(move |d| d.bg(rgba(p.active)))
            .focus_visible(move |d| d.bg(rgb(p.accent)))
            .when_some(self.ws().inspect.as_ref(), |d, probe| {
                d.child(probe.bounds("sidebar-width".into()))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, w, cx| {
                    s.ws().sidebar_focus.focus(w, cx);
                    let prefs = &mut s.ws_mut().prefs;
                    prefs.before = prefs.width;
                    prefs.resized = true;
                    if e.click_count >= 2 {
                        prefs.width = None;
                        s.drag = 0;
                        s.save_width(cx);
                    } else {
                        s.drag = 1;
                    }
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if s.drag == 1 {
                    if e.keystroke.key == "escape" {
                        s.finish_sidebar(true, cx);
                        cx.stop_propagation();
                    }
                    return;
                }
                let width = f32::from(w.viewport_size().width);
                let (min, max) = Self::side_range(width);
                let step = if e.keystroke.modifiers.shift {
                    50.
                } else {
                    10.
                };
                let value = s.preferred_sidebar(width) / zoom();
                let next = match e.keystroke.key.as_str() {
                    "left" => Some((value - step).clamp(min, max)),
                    "right" => Some((value + step).clamp(min, max)),
                    "home" => Some(min),
                    "end" => Some(max),
                    "enter" => None,
                    _ => return,
                };
                let prefs = &mut s.ws_mut().prefs;
                prefs.resized = true;
                prefs.width = next;
                s.save_width(cx);
                cx.notify();
                w.prevent_default();
                cx.stop_propagation();
            }))
    }

    pub(crate) fn settings_heading(&self, glyph: &'static str, name: &'static str) -> Div {
        let p = palette();
        row()
            .gap(zoom_px(8.))
            .child(icon(glyph, 18., p.muted))
            .child(title(name, 14., p.txt))
    }
    pub(super) fn settings_card(&self, card: Div, width: f32) -> Div {
        let p = palette();
        card.flex_none()
            .w(px(width))
            .min_w_0()
            .rounded(radius(12.))
            .bg(rgb(p.sheet))
            .border_1()
            .border_color(rgb(p.line))
    }
    pub(super) fn setting(&self, glyph: &'static str, name: &'static str, width: f32) -> Div {
        self.settings_card(
            col()
                .gap(zoom_px(14.))
                .p(zoom_px(if width < 480. { 14. } else { 20. }))
                .child(self.settings_heading(glyph, name)),
            width,
        )
    }
    pub(crate) fn settings_sections(
        &self,
        appearance: Div,
        width: f32,
        outer: f32,
        _cx: &mut Context<Self>,
    ) -> Div {
        let p = palette();
        let body = col()
            .items_center()
            .gap(zoom_px(18.))
            .py(px(outer))
            .flex_none()
            .w_full()
            .child(self.settings_card(appearance, width))
            .child(self.notifications_card(width, _cx))
            .child(self.balance_settings(width, _cx))
            .children(self.administration_card(width, _cx))
            .children(self.instruction_sections(width, _cx))
            .children(self.compaction_settings(width, _cx))
            .child(self.workspace_data(width, _cx));
        #[cfg(not(target_family = "wasm"))]
        let body = {
            let section = self.ws().repos.view.update(_cx, |r, cx| r.settings(cx));
            body.child(self.settings_card(col().w_full().child(section), width))
                .children(
                    crate::capacity::settings(&self.ws().capacity.view, _cx).map(|card| {
                        self.settings_card(
                            card.p(zoom_px(if width < 480. { 14. } else { 20. })),
                            width,
                        )
                    }),
                )
                .children(self.cli_update_card(width, _cx))
                .child(self.background_card(width, _cx))
        };
        body.child(
            self.setting("info", "About", width).child(
                row()
                    .gap(zoom_px(8.))
                    .child(mark(17., p.accent))
                    .child(label(
                        format!("Agent Studio {}", env!("CARGO_PKG_VERSION")),
                        13.,
                        p.txt,
                    )),
            ),
        )
    }
    #[cfg(not(target_family = "wasm"))]
    fn background_card(&self, width: f32, cx: &Context<Self>) -> Div {
        let p = palette();
        let mut card = self.setting("app-window", "Background", width);
        let Some(native) = self.ws().native.as_ref() else {
            return card;
        };
        let behavior = native.window.shell.window_behavior();
        let name = if behavior.area == "menuBar" {
            "Keep running in the menu bar when the window closes"
        } else {
            "Keep running in the system tray when the window closes"
        };
        let checked = behavior.close_to_tray && behavior.unavailable.is_none();
        let disabled = self.ws().prefs.tray_busy || behavior.unavailable.is_some();
        card = card.child(
            self.action("tray-close", name, cx, move |s, _, cx| {
                if !disabled {
                    s.change_tray(!checked, cx);
                }
            })
            .role(Role::CheckBox)
            .aria_toggled(if checked {
                Toggled::True
            } else {
                Toggled::False
            })
            .min_h(control_px(28.))
            .gap(zoom_px(8.))
            .w_full()
            .when(disabled, |d| d.opacity(0.55).cursor_default())
            .child(
                center()
                    .size(control_px(16.))
                    .rounded(radius(4.))
                    .border_1()
                    .border_color(rgb(if checked { p.accent_strong } else { p.dim }))
                    .when(checked, |d| {
                        d.bg(rgb(p.accent)).child(icon("check", 13., p.accent_fg))
                    }),
            )
            .child(label(name, 13., p.sub).flex_1().min_w_0()),
        );
        if let Some(reason) = behavior.unavailable {
            card = card.child(label(reason, 12., p.muted));
        }
        card.child(
            row()
                .gap(zoom_px(8.))
                .child(
                    self.pill("reload-window", "Reload window", false, cx, |s, _, _| {
                        if let Some(host) = &s.ws().native {
                            host.window.shell.reload();
                        }
                    }),
                )
                .child(label("Ctrl+R", 12., p.muted)),
        )
    }
    #[cfg(not(target_family = "wasm"))]
    fn change_tray(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.ws().prefs.tray_busy {
            return;
        }
        let Some(host) = &self.ws().native else {
            return;
        };
        let result = host.window.shell.set_close_to_tray(enabled);
        self.ws_mut().prefs.tray_busy = true;
        cx.spawn(async move |weak, app| {
            let saved = app
                .background_executor()
                .spawn(async move {
                    result
                        .recv()
                        .map_err(|_| "Window services stopped.".to_string())?
                })
                .await;
            let _ = weak.update(app, |s, cx| {
                s.ws_mut().prefs.tray_busy = false;
                if let Err(e) = saved {
                    s.warn(e, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}
