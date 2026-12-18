//! The only page shown before a same-origin workspace is verified. Installation
//! is also available here, outside workspace state, and in the signed-in drawer.
use super::*;
use wasm_bindgen_futures::JsFuture;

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
        let content_width =
            f32::from(ui_px(400.)).min((width - if width < 580. { 40. } else { 48. }).max(1.));
        let mut page = col()
            .w(px(content_width))
            .flex_none()
            .child(
                row()
                    .gap(zoom_px(10.))
                    .mb(zoom_px(30.))
                    .child(mark(20., p.accent))
                    .child(
                        row()
                            .child(label("Agent ", 16., p.txt))
                            .child(label("Studio", 16., p.muted)),
                    )
                    .child(
                        label("Viewer", 10., p.muted)
                            .px(zoom_px(7.))
                            .border_1()
                            .border_color(rgb(p.strong))
                            .rounded_full(),
                    ),
            )
            .child(
                label(
                    "Sign in to your workspace",
                    if width < 360. { 22. } else { 26. },
                    p.txt,
                )
                .line_height(ui_px(32.))
                .mb(zoom_px(24.)),
            );
        if pending || offline {
            let message = if offline {
                "You’re offline."
            } else if ws.link.phase == Some(Phase::Reconnecting) {
                "Reconnecting…"
            } else if ws.link.phase == Some(Phase::SigningOut) {
                "Signing out…"
            } else {
                "Checking your workspace session…"
            };
            page = page.child(
                row()
                    .gap(zoom_px(8.))
                    .mb(zoom_px(12.))
                    .child(if offline {
                        icon("wifi-off", 17., p.muted)
                    } else {
                        spinning(self.motion, p.accent)
                    })
                    .child(label(message, 13., p.sub)),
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
                    .mb(zoom_px(12.))
                    .child(label(error.to_owned(), 13., p.orange))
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
            .gap(zoom_px(9.))
            .rounded(radius(8.))
            .border_1()
            .border_color(rgb(if focused { p.accent } else { p.strong }))
            .bg(rgb(p.layer))
            .child(icon("key-round", 17., p.muted))
            .child(
                fill_space().child(
                    Input::new(field)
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
        let sign_in = self
            .action_base("pair", "Sign in", cx, move |s, w, cx| {
                if enter {
                    s.pair(w, cx)
                }
            })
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
            .child(label("Workspace key", 12., p.sub))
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
                row().justify_end().mt(zoom_px(15.)).child(
                    self.action("install", "Install app", cx, Self::show_install)
                        .gap(zoom_px(5.))
                        .h(control_px(36.))
                        .px(zoom_px(2.))
                        .child(icon("download", 13., p.accent_text))
                        .child(label("Install app", 12., p.accent_text)),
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
                    .py(zoom_px(40.))
                    .child(page),
            )
    }

    pub(in crate::workspace) fn install_open(&self) -> bool {
        self.ws().link.install.open
    }
    pub(in crate::workspace) fn close_install(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.ws_mut().link.install.open = false;
        cx.notify();
    }
    pub(in crate::workspace) fn show_install(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.overlay_focus.focus(w, cx);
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
        let probe = browser::has_installer();
        cx.spawn(async move |weak, app| {
            let available = match probe {
                Ok(p) => JsFuture::from(p).await.ok().and_then(|v| v.as_bool()),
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
        let request = browser::install();
        let generation = self.ws().link.install.generation;
        let session = self.session;
        self.ws_mut().link.install.prompting = true;
        cx.spawn(async move |weak, app| {
            let result = match request {
                Ok(p) => JsFuture::from(p).await.ok().and_then(|v| v.as_bool()),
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
        let mut content = col()
            .w_full()
            .gap(zoom_px(13.))
            .child(
                row()
                    .gap(zoom_px(8.))
                    .child(icon("smartphone", 19., p.sub))
                    .child(title("Viewer", 14., p.txt))
                    .child(label("PWA", 11., p.muted)),
            )
            .child(
                self.pill(
                    "install-viewer",
                    if install.prompting {
                        "Opening installation…"
                    } else {
                        "Install Viewer"
                    },
                    true,
                    cx,
                    Self::prompt_install,
                )
                .h(control_px(40.))
                .w_full(),
            );
        if install.help {
            let help = if mobile {
                "On iPhone, open Share and choose Add to Home Screen. On Android, open the browser menu and choose Install app."
            } else {
                "Use your browser’s install option."
            };
            content = content.child(label(help, 13., p.sub));
        }
        if install.failed {
            content = content.child(label(
                "Could not open installation. Try again or use the browser menu.",
                13.,
                p.orange,
            ));
        }
        if !mobile {
            content = content.child(rule()).child(
                row()
                    .gap(zoom_px(8.))
                    .child(icon("monitor", 19., p.sub))
                    .child(title("Desktop app", 14., p.txt)),
            );
            content = match (install.probing, install.available) {
                (true, _) => content.child(label("Checking installer availability…", 13., p.muted)),
                (_, Some(true)) => content
                    .child(
                        self.pill(
                            "windows-installer",
                            "Download for Windows",
                            false,
                            cx,
                            |_, _, _| browser::windows_download(),
                        )
                        .w_full()
                        .h(control_px(40.)),
                    )
                    .child(label("Windows · 64-bit installer", 12., p.sub)),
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
        let card = col()
            .relative()
            .w(px(f32::from(ui_px(420.)).min((width - 32.).max(1.))))
            .max_h(px((height - 28.).max(1.)))
            .rounded(radius(16.))
            .border_1()
            .border_color(rgb(p.strong))
            .shadow_lg()
            .bg(rgb(p.overlay))
            .gap(zoom_px(16.))
            .p(zoom_px(18.))
            .child(
                row()
                    .w_full()
                    .child(title("Install Agent Studio", 16., p.txt))
                    .child(fill_space())
                    .child(self.symbol("close-install", "Close", "x", cx, Self::close_install)),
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
                    .bg(rgba(0x00000085))
                    .on_click(cx.listener(|s, _, w, cx| s.close_install(w, cx))),
            )
            .child(card)
    }
}
