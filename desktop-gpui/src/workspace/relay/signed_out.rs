//! The only page shown before a same-origin workspace is verified. Installation
//! is also available here, outside workspace state, and in the signed-in drawer.
use super::*;
use wasm_bindgen::{JsCast, closure::Closure, prelude::wasm_bindgen};
use wasm_bindgen_futures::JsFuture;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace=studioHost)]
    fn observe_viewer(callback: &js_sys::Function);
}

#[derive(Default)]
pub(super) struct Install {
    open: bool,
    generation: u64,
    probing: bool,
    available: Option<bool>,
    prompting: bool,
    help: bool,
    failed: bool,
}

impl Studio {
    pub(in crate::workspace) fn viewer_events(&self, w: &mut Window, cx: &mut Context<Self>) {
        let (tx, rx) = async_channel::unbounded();
        let callback = Closure::wrap(Box::new(move |event: String| {
            let _ = tx.try_send(event);
        }) as Box<dyn FnMut(String)>);
        observe_viewer(callback.as_ref().unchecked_ref());
        cx.spawn_in(w, async move |weak, app| {
            let _listener = callback;
            while let Ok(event) = rx.recv().await {
                if weak
                    .update_in(app, |s, _, cx| {
                        match event.as_str() {
                            "installed" => {
                                let install = &mut s.ws_mut().link.install;
                                *install = Install {
                                    generation: install.generation.wrapping_add(1),
                                    ..Install::default()
                                };
                            }
                            "available" => {
                                let install = &mut s.ws_mut().link.install;
                                if !install.prompting {
                                    install.help = false;
                                    install.failed = false;
                                }
                            }
                            "online" if browser::online() => {
                                let ws = s.ws();
                                if ws.ready && ws.link.connected() {
                                    let _ = ws.link.send(Command::Flush);
                                } else if !ws.ready && ws.link.phase == Some(Phase::Reconnecting) {
                                    let _ = ws.link.send(Command::Restore);
                                }
                            }
                            _ => {}
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn install_probe(&self) -> Value {
        let state = &self.ws().link.install;
        json!({"pending":state.probing,"prompting":state.prompting,"failed":state.failed,
            "help":state.help,"offline":!browser::online(),"installed":browser::standalone()})
    }

    pub(in crate::workspace) fn viewer_status(
        &self,
        width: f32,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let ws = self.ws();
        let offline = !browser::online();
        if !offline && ws.link.phase != Some(Phase::Reconnecting) {
            return None;
        }
        let p = palette();
        let phone = width <= f32::from(zoom_px(650.));
        let label_text = if offline {
            "Offline"
        } else {
            "Server unavailable"
        };
        Some(
            row()
                .flex_none()
                .w_full()
                .gap(zoom_px(8.))
                .py(zoom_px(if phone { 4. } else { 7. }))
                .px(zoom_px(if phone { 14. } else { 20. }))
                .bg(rgb(p.sheet))
                .border_b_1()
                .border_color(rgb(p.line))
                .child(icon("wifi-off", 15., p.muted))
                .child(
                    label(label_text, 12., p.muted)
                        .flex_1()
                        .min_w_0()
                        .id("viewer-status")
                        .role(gpui_kit::Role::Status),
                )
                .when(!offline, |d| {
                    d.child(
                        self.action("reconnect-viewer", "Reconnect", cx, |s, w, cx| {
                            let _ = s.ws().link.send(Command::Flush);
                            s.visit(Page::Connections, w, cx);
                        })
                        .min_h(control_px(if phone { 36. } else { 22. }))
                        .px(zoom_px(2.))
                        .child(
                            label("Reconnect", 12., p.accent_text).font_weight(FontWeight::MEDIUM),
                        ),
                    )
                }),
        )
    }

    pub(in crate::workspace) fn login(
        &self,
        width: f32,
        height: f32,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let p = palette();
        let ws = self.ws();
        let offline = !browser::online();
        let pending = matches!(
            ws.link.phase,
            None | Some(
                Phase::Restoring | Phase::Reconnecting | Phase::Connected | Phase::SigningOut
            )
        );
        let busy = ws.link.phase == Some(Phase::Pairing);
        let field = &ws.key_field;
        let masked = field.read(cx).presentation().is_masked();
        let enabled = !offline && !pending && !busy;
        let has_key = !field.read(cx).value().trim().is_empty();
        let focused = field.focus_handle(cx).is_focused(w);
        let narrow = width <= f32::from(zoom_px(650.));
        let content_width =
            f32::from(ui_px(400.)).min((width - if narrow { 40. } else { 48. }).max(1.));
        let mut page = col()
            .w(px(content_width))
            .flex_none()
            .child(
                row()
                    .gap(zoom_px(10.))
                    .mb(zoom_px(if narrow { 28. } else { 36. }))
                    .child(mark(20., p.accent))
                    .child(
                        row()
                            .child(title("Agent ", 16., p.txt))
                            .child(label("Studio", 16., p.muted)),
                    )
                    .child(
                        label("Viewer", 10., p.muted)
                            .font_weight(FontWeight::MEDIUM)
                            .line_height(ui_px(13.))
                            .px(zoom_px(6.))
                            .py(zoom_px(1.))
                            .border_1()
                            .border_color(rgb(p.strong))
                            .rounded_full(),
                    ),
            )
            .child(
                title(
                    "Sign in to your workspace",
                    if width < 360. { 22. } else { 26. },
                    p.txt,
                )
                .id("login-heading")
                .role(Role::Heading)
                .aria_label("Sign in to your workspace")
                .aria_level(1)
                .line_height(ui_px(31.2))
                .mb(zoom_px(24.)),
            );
        if pending || offline {
            let message = if offline {
                "You’re offline."
            } else if ws.link.phase == Some(Phase::Reconnecting) {
                "Server unavailable. Reconnecting…"
            } else if ws.link.phase == Some(Phase::SigningOut) {
                "Signing out…"
            } else {
                "Checking your workspace session…"
            };
            page = page.child(
                row()
                    .id("sign-in-status")
                    .role(Role::Status)
                    .aria_label(message)
                    .gap(zoom_px(10.))
                    .mb(zoom_px(18.))
                    .child(if offline {
                        icon("wifi-off", 17., p.muted)
                    } else {
                        spinning(self.motion, p.accent)
                    })
                    .child(label(message, 13., p.sub).flex_1().min_w_0()),
            );
        }
        let error = ws
            .error
            .as_deref()
            .or_else(|| (!ws.link.detail.is_empty()).then_some(ws.link.detail.as_str()));
        if let Some(error) = error {
            let retry = ws.error.is_some() || ws.link.phase == Some(Phase::Reconnecting);
            page = page.child(
                col()
                    .gap(zoom_px(6.))
                    .mb(zoom_px(18.))
                    .py(zoom_px(10.))
                    .px(zoom_px(12.))
                    .rounded(radius(10.))
                    .border_1()
                    .border_color(rgba(token_rgba("warning-border")))
                    .bg(rgba(token_rgba("warning-soft")))
                    .child(
                        label(error.to_owned(), 13., p.txt)
                            .id("login-error")
                            .role(Role::Alert)
                            .aria_label(error.to_owned()),
                    )
                    .when(retry && !offline, |d| {
                        d.child(
                            self.pill("retry-session", "Try again", false, cx, |s, _, cx| {
                                if let Err(e) = s.ws().link.send(Command::Restore) {
                                    s.warn(e, cx);
                                }
                            }),
                        )
                    }),
            );
        }
        let toggle = if masked {
            "Show workspace key"
        } else {
            "Hide workspace key"
        };
        let input = row()
            .w_full()
            .min_w_0()
            .min_h(control_px(44.))
            .pl(zoom_px(12.))
            .pr(zoom_px(2.))
            .gap(zoom_px(3.))
            .rounded(radius(8.))
            .border_1()
            .border_color(rgb(if focused { p.accent } else { p.strong }))
            .bg(rgb(p.layer))
            .child(icon("key-round", 17., p.muted))
            .child(
                fill_space().child(
                    Input::new(field)
                        // Keep accessibility and IME redaction even during
                        // the explicit visual reveal.
                        .content_type(gpui_kit::component::input::InputContentType::Password)
                        .appearance(false)
                        .with_size(ControlSize::Size(ui_px(16.)))
                        .aria_label("Workspace key"),
                ),
            )
            .child(
                self.symbol(
                    "toggle-key",
                    toggle,
                    if masked { "eye" } else { "eye-off" },
                    cx,
                    move |s, w, cx| {
                        if !enabled {
                            return;
                        }
                        s.ws()
                            .key_field
                            .update(cx, |e, cx| e.set_masked(!masked, w, cx));
                    },
                )
                .size(control_px(40.)),
            );
        let enter = enabled && has_key;
        let sign_in = if enter {
            self.action_base("pair", "Sign in", cx, Self::pair)
        } else {
            row()
                .id("pair")
                .when_some(ws.inspect.as_ref(), |d, probe| {
                    d.child(probe.bounds("pair".into()))
                })
                .role(Role::Button)
                .aria_disabled(true)
                .aria_label("Sign in")
                .flex_none()
        };
        let sign_in = sign_in
            .active_text_scale(0.97)
            .w_full()
            .mt(zoom_px(8.))
            .h(control_px(42.))
            .justify_center()
            .gap(zoom_px(8.))
            .bg(if enter {
                rgb(p.accent)
            } else {
                rgb(p.sheet).blend(rgb(p.accent).alpha(0.45))
            })
            .rounded(radius(8.))
            .when(enter, |d| d.hover(move |d| d.bg(rgb(p.accent_strong))))
            .when(!enter, |d| d.cursor_default())
            .when(busy, |d| d.child(spinning(self.motion, p.accent_fg)))
            .child(
                label(
                    if busy { "Signing in…" } else { "Sign in" },
                    13.,
                    p.accent_fg,
                )
                .font_weight(FontWeight::MEDIUM),
            )
            .when(!busy, |d| d.child(icon("arrow-right", 16., p.accent_fg)));
        let form = col()
            .w_full()
            .gap(zoom_px(8.))
            .p(zoom_px(20.))
            .bg(rgb(p.sheet))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(radius(16.))
            .shadow_md()
            .child(
                label("Workspace key", 12., p.sub)
                    .line_height(ui_px(16.))
                    .font_weight(FontWeight::MEDIUM),
            )
            .child(
                div()
                    .relative()
                    .child(input)
                    .when(!enabled, |d| d.child(div().absolute().inset_0().occlude())),
            )
            .child(sign_in);
        page = page.child(form);
        if !browser::standalone() {
            page = page.child(
                row().justify_end().mt(zoom_px(16.)).child(
                    self.action("install", "Install app", cx, Self::show_install)
                        .active_text_scale(0.97)
                        .gap(zoom_px(5.))
                        .min_h(control_px(if narrow { 36. } else { 22. }))
                        .px(zoom_px(2.))
                        .child(icon("download", 14., p.accent_text))
                        .child(
                            label("Install app", 12., p.accent_text)
                                .font_weight(FontWeight::MEDIUM),
                        ),
                ),
            );
        }
        center()
            .size_full()
            .bg(rgb(p.bg))
            .relative()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(zoom_px(245.))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(rgb(p.bg).blend(rgb(p.accent).alpha(0.055)), 0.),
                        linear_color_stop(rgb(p.bg), 1.),
                    )),
            )
            .child(
                col()
                    .id("viewer-sign-in")
                    .w_full()
                    .max_h(px(height))
                    .overflow_y_scroll()
                    .items_center()
                    .py(zoom_px(if narrow { 28. } else { 40. }))
                    .child(page),
            )
    }

    pub(in crate::workspace) fn install_open(&self) -> bool {
        self.ws().link.install.open
    }
    pub(in crate::workspace) fn close_install(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.ws().link.install.prompting {
            return;
        }
        let install = &mut self.ws_mut().link.install;
        install.open = false;
        install.probing = false;
        if !self.ws_mut().installer_focus.restore(w, cx) {
            self.overlay_focus.focus(w, cx);
        }
        cx.notify();
    }
    pub(in crate::workspace) fn show_install(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if browser::standalone() || self.ws().link.install.prompting {
            return;
        }
        self.ws_mut().installer_focus.enter(w, cx);
        let mobile = browser::mobile();
        let state = &mut self.ws_mut().link.install;
        let generation = state.generation.wrapping_add(1);
        *state = Install {
            open: true,
            generation,
            probing: !mobile,
            ..Install::default()
        };
        cx.notify();
        if mobile {
            return;
        }
        let session = self.session;
        // Attach rejection handlers before yielding. WebKit reports immediate
        // failures as unhandled before GPUI polls the spawned future.
        let probe = browser::has_installer().map(JsFuture::from);
        cx.spawn(async move |weak, app| {
            let available = match probe {
                Ok(p) => p.await.ok().and_then(|v| v.as_bool()),
                Err(_) => None,
            };
            let _ = weak.update(app, |s, cx| {
                if s.session != session {
                    return;
                }
                let state = &mut s.ws_mut().link.install;
                if generation == state.generation && state.open {
                    state.probing = false;
                    state.available = available;
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn prompt_install(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.ws().link.install.prompting {
            return;
        }
        // Call prompt synchronously while the tap still carries user activation.
        let request = browser::install().map(JsFuture::from);
        let generation = self.ws().link.install.generation;
        let session = self.session;
        let install = &mut self.ws_mut().link.install;
        install.prompting = true;
        install.help = false;
        install.failed = false;
        cx.spawn(async move |weak, app| {
            let result = match request {
                Ok(p) => p.await.ok().and_then(|v| v.as_bool()),
                Err(_) => None,
            };
            let _ = weak.update(app, |s, cx| {
                if s.session != session {
                    return;
                }
                let state = &mut s.ws_mut().link.install;
                if generation != state.generation || !state.open {
                    return;
                }
                state.prompting = false;
                state.failed = result.is_none();
                state.help = result == Some(false);
                if result == Some(true) {
                    state.open = false;
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(in crate::workspace) fn install_sheet(
        &self,
        width: f32,
        height: f32,
        cx: &Context<Self>,
    ) -> Div {
        let p = palette();
        let install = &self.ws().link.install;
        let mobile = browser::mobile();
        let download = |windows: bool| {
            use crate::controls::{self, ButtonKind};
            let (id, text, kind, tint) = if windows {
                (
                    "windows-installer",
                    "Download for Windows",
                    ButtonKind::Secondary,
                    p.txt,
                )
            } else {
                (
                    "install-viewer",
                    if install.prompting {
                        "Opening installation…"
                    } else {
                        "Install Viewer"
                    },
                    ButtonKind::Primary,
                    p.accent_fg,
                )
            };
            let blocked = install.prompting;
            controls::command(id, text, kind)
                .active_text_scale(0.97)
                .relative()
                .w_full()
                .min_h(control_px(40.))
                .px(zoom_px(10.))
                .gap(zoom_px(8.))
                .when_some(self.ws().inspect.as_ref(), |d, probe| {
                    d.child(probe.bounds(id.into()))
                })
                .when(blocked, |d| {
                    d.cursor_default()
                        .tab_stop(false)
                        .aria_disabled(true)
                        .opacity(0.62)
                })
                .child(icon("download", 16., tint))
                .child(
                    div()
                        .relative()
                        .min_w_0()
                        .text_center()
                        .when_some(self.ws().inspect.as_ref(), |d, probe| {
                            d.child(probe.bounds(format!("{id}-label").into()))
                        })
                        .child(text),
                )
                .on_click(cx.listener(move |s, _: &ClickEvent, w, cx| {
                    if !blocked && s.install_open() && !s.ws().link.install.prompting {
                        if windows {
                            browser::windows_download()
                        } else {
                            s.prompt_install(w, cx)
                        }
                    }
                    cx.notify();
                    cx.stop_propagation();
                }))
        };
        let mut content = col()
            .w_full()
            .gap(zoom_px(12.))
            .child(
                row()
                    .gap(zoom_px(10.))
                    .child(icon("smartphone", 20., p.sub))
                    .child(title("Viewer", 14., p.txt))
                    .child(label("PWA", 11., p.muted)),
            )
            .child(download(false));
        if install.help {
            let help = if mobile {
                "iPhone: Share → Add to Home Screen. Android: browser menu → Install app."
            } else {
                "Use your browser’s install option."
            };
            content = content.child(
                label(help, 13., p.muted)
                    .line_height(ui_px(20.8))
                    .id("install-help")
                    .role(Role::Status)
                    .aria_label(help),
            );
        }
        if install.failed {
            let message =
                "The browser could not open installation. Try again or use its install menu.";
            content = content.child(
                label(message, 13., p.orange)
                    .id("install-failed")
                    .role(Role::Alert)
                    .aria_label(message),
            );
        }
        if !mobile {
            content = content.child(rule().my(zoom_px(10.))).child(
                row()
                    .gap(zoom_px(10.))
                    .child(icon("monitor", 20., p.sub))
                    .child(title("Desktop app", 14., p.txt)),
            );
            content = match (install.probing, install.available) {
                (true, _) => content.child(label("Checking installer availability…", 13., p.muted)),
                (_, Some(true)) => content.child(download(true)).child(
                    label("Windows · 64-bit installer", 13., p.muted)
                        .line_height(ui_px(20.8))
                        .w_full()
                        .text_center(),
                ),
                (_, Some(false)) => content.child(label(
                    "Installer not available on this server.",
                    13.,
                    p.muted,
                )),
                _ => content
                    .child(label("Could not check desktop downloads.", 13., p.orange))
                    .child(self.pill(
                        "retry-installer",
                        "Try again",
                        false,
                        cx,
                        Self::show_install,
                    )),
            }
        }
        let narrow = width <= f32::from(zoom_px(600.));
        let card = col()
            .id("install-dialog")
            .role(Role::Dialog)
            .aria_label("Install Agent Studio")
            .relative()
            .w(px(f32::from(ui_px(560.)).min((width - 32.).max(1.))))
            .max_h(px((height - 48.).max(1.)))
            .when_some(self.ws().inspect.as_ref(), |d, probe| {
                d.child(probe.bounds("install-dialog".into()))
            })
            .rounded(radius(16.))
            .border_1()
            .border_color(rgb(p.strong))
            .shadow_xl()
            .bg(rgb(p.overlay))
            .gap(zoom_px(18.))
            .px(zoom_px(if narrow { 18. } else { 24. }))
            .py(zoom_px(if narrow { 18. } else { 22. }))
            .child(
                row()
                    .w_full()
                    .child(title("Install Agent Studio", 18., p.txt).min_w_0())
                    .child(fill_space())
                    .child(
                        self.symbol("close-install", "Close", "x", cx, Self::close_install)
                            .track_focus(&self.ws().installer_focus.close)
                            .mr(zoom_px(-6.))
                            .when(install.prompting, |d| {
                                d.cursor_default()
                                    .tab_stop(false)
                                    .aria_disabled(true)
                                    .opacity(0.48)
                            }),
                    ),
            )
            .child(
                col()
                    .id("install-scroll")
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .child(content),
            );
        center()
            .absolute()
            .inset_0()
            .occlude()
            .child(
                div()
                    .id("install-backdrop")
                    .absolute()
                    .inset_0()
                    .bg(rgba(token_rgba("backdrop")))
                    .on_click(cx.listener(|s, _, w, cx| s.close_install(w, cx))),
            )
            .child(self.ws().installer_focus.enclose("install-dialog", card))
    }
}
