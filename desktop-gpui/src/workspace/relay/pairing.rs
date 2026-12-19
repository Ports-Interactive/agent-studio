use super::*;
impl Workspace {
    pub(in crate::workspace) fn relay_origin(&self) -> String {
        self.link
            .binding
            .as_ref()
            .map(|b| b.origin.clone())
            .unwrap_or_default()
    }
    fn connection_status(&self) -> &'static str {
        match self.link.phase {
            Some(Phase::Restoring) => "Connecting…",
            Some(Phase::Connected) => "Connected",
            Some(Phase::Pairing) => "Signing in…",
            Some(Phase::Reconnecting) => "Reconnecting…",
            Some(Phase::SigningOut) => "Signing out…",
            _ => "Disconnected",
        }
    }
}
impl Studio {
    pub(in crate::workspace) fn discard_secret(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let signing = matches!(self.ws().panel, Some(Panel::SignIn(_)));
        let field = cx.new(|cx| {
            InputState::new(w, cx).masked(true).placeholder(if signing {
                "Sign-in code"
            } else {
                "Enter your private workspace key"
            })
        });
        cx.subscribe_in(&field, w, |s, _, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                s.accept_panel(w, cx);
            }
            cx.notify();
        })
        .detach();
        self.ws_mut().key_field = field;
        self.overlay_focus.focus(w, cx);
    }
    pub(in crate::workspace) fn pair(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        #[cfg(target_family = "wasm")]
        if !browser::online()
            || self.install_open()
            || matches!(
                ws.link.phase,
                None | Some(Phase::Restoring | Phase::Reconnecting)
            )
        {
            return;
        }
        if ws.link.connected() || matches!(ws.link.phase, Some(Phase::SigningOut | Phase::Pairing))
        {
            return;
        }
        let mut origin = String::new();
        if !cfg!(target_family = "wasm") {
            origin = ws
                .field
                .read(cx)
                .value()
                .trim()
                .trim_end_matches('/')
                .to_owned();
            if origin.is_empty() {
                self.ws_mut().link.detail = "Enter the workspace address.".into();
                return;
            }
        }
        let key = ws.key_field.read(cx).value().trim().to_string();
        if key.is_empty() {
            self.ws_mut().link.detail = "Enter the workspace key.".into();
            return;
        }
        self.discard_secret(w, cx);
        let ws = self.ws_mut();
        ws.link.phase = Some(Phase::Pairing);
        ws.link.detail.clear();
        if let Err(e) = ws.link.send(Command::Pair { origin, key }) {
            ws.link.phase = Some(Phase::Disconnected);
            ws.link.detail = e;
        }
        cx.notify();
    }
    fn unpair(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.ws_mut().cancel_login_sessions();
        let result = self.ws().link.send(Command::Disconnect);
        if let Err(e) = result {
            self.warn(e, cx);
            return;
        }
        self.ws_mut().link.phase = Some(Phase::SigningOut);
        #[cfg(target_family = "wasm")]
        self.clear_viewer(w, cx);
        #[cfg(not(target_family = "wasm"))]
        self.dismiss_panel(w, cx);
    }
    pub(in crate::workspace) fn relay_summary(&self, cx: &Context<Self>) -> Div {
        let p = palette();
        let ws = self.ws();
        let status = ws.connection_status();
        let color = if ws.link.connected() {
            p.green
        } else {
            p.muted
        };
        row()
            .w_full()
            .gap(zoom_px(10.))
            .py(zoom_px(6.))
            .border_b_1()
            .border_color(rgb(p.line))
            .child(div().size(zoom_px(7.)).bg(rgb(color)).rounded_full())
            .child(
                col()
                    .min_w_0()
                    .flex_1()
                    .child(title("Workspace", 13., p.txt))
                    .child(label(status, 12., color)),
            )
            .child(self.pill(
                "relay-configure",
                if ws.link.connected() {
                    "Manage"
                } else {
                    "Connect"
                },
                false,
                cx,
                |s, w, cx| s.show_panel(Panel::Relay, w, cx),
            ))
    }
    pub(in crate::workspace) fn relay_panel(&self, cx: &Context<Self>) -> Div {
        let ws = self.ws();
        let p = palette();
        let mut content = col().w_full().gap(zoom_px(10.));
        if let Some(binding) = &ws.link.binding {
            content = content
                .child(label(binding.origin.clone(), 13., p.sub))
                .child(label(ws.connection_status(), 12., p.muted))
                .child(self.pill(
                    "sign-out",
                    if cfg!(target_family = "wasm") {
                        "Sign out"
                    } else {
                        "Disconnect"
                    },
                    false,
                    cx,
                    Self::unpair,
                ));
        } else if matches!(
            ws.link.phase,
            Some(Phase::Pairing | Phase::Restoring | Phase::SigningOut)
        ) {
            content = content.child(
                row()
                    .gap(zoom_px(7.))
                    .child(spinning(self.motion, p.accent))
                    .child(label(ws.connection_status(), 13., p.sub)),
            );
        } else {
            if !cfg!(target_family = "wasm") {
                content = content
                    .child(title("Workspace address", 13., p.txt))
                    .child(self.input_box(&ws.field, "Workspace address"));
            }
            content = content
                .child(title("Workspace key", 13., p.txt))
                .child(self.input_box(&ws.key_field, "Workspace key"))
                .child(
                    self.pill("pair", "Sign in", true, cx, Self::pair)
                        .w_full()
                        .h(control_px(40.)),
                );
        }
        if !ws.link.detail.is_empty() {
            content = content.child(label(ws.link.detail.clone(), 13., p.orange));
        }
        if ws.link.phase == Some(Phase::Reconnecting) {
            content = content.child(label(ws.connection_status(), 13., p.muted));
        }
        content
    }
}
