//! Sign-in pages and codes live only within the issuing workspace. Local commands
//! use the existing native SignIns service. A remote sign-in keeps its job open
//! until completion, with a separate relay job for an explicit code submission.
use super::*;
use domain::accounts::sign_in_update;
use studio_bridge::Command;

#[derive(Default)]
pub(super) struct Logins {
    /// Keyed by connection. Values are the owning request ticket.
    remote: HashMap<String, String>,
    submitting: HashSet<String>,
    errors: HashMap<String, String>,
    opened: bool,
}
impl Workspace {
    pub(super) fn can_sign_in(&self, id: &str) -> bool {
        let id = self.login_target(id);
        let status = self.status(id);
        if status["installed"] == false && (!self.local(id) || status["checkFailed"] != true) {
            return false;
        }
        self.store.meta.fleet.connection(id).is_some_and(|c| {
            self.local(id)
                || self.provider(id) != Some(Provider::Gemini)
                    && self.link.connected()
                    && self
                        .link
                        .computers
                        .get(self.store.meta.fleet.host_of(&c.environment_id))
                        .is_some_and(|h| h.accepts_sign_in())
        })
    }
    pub(super) fn sign_in_report(&self) -> Value {
        let key = if let Some(Panel::SignIn(id)) = &self.panel {
            Some(id)
        } else {
            None
        };
        let view = key.and_then(|k| self.signing.get(k));
        json!({"phase":view.map(|v|&v["phase"]), "code":view.is_some_and(|v|v["code"]==true),
         "device":view.is_some_and(|v|v["userCode"].is_string()),
         "pending":self.logins.remote.len(), "error":key.is_some_and(|id|self.logins.errors.contains_key(id)),
         "opened":self.logins.opened})
    }
    pub(super) fn cancel_login_sessions(&mut self) {
        for (id, ticket) in std::mem::take(&mut self.logins.remote) {
            let _ = self.link.send(Command::Cancel(ticket.clone()));
            self.calls.remove(&ticket);
            self.signing.remove(&id);
            self.logins.errors.remove(&id);
        }
    }
}
impl Studio {
    pub(super) fn sign_in(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        let id = ws.login_target(id);
        let Some(provider) = ws.provider(id) else {
            return;
        };
        if !ws.can_sign_in(id) {
            return self.warn("Sign in on the account’s computer.", cx);
        }
        if ws.signing.get(id).is_some_and(|s| {
            matches!(
                s["phase"].as_str(),
                Some("waiting" | "starting" | "connected")
            )
        }) {
            return self.show_panel(Panel::SignIn(id.to_owned()), w, cx);
        }
        let id = id.to_owned();
        let args = json!({"provider":provider,"connectionId":id});
        let local = ws.local(&id);
        self.ws_mut().logins.errors.remove(&id);
        self.ws_mut().signing.insert(
            id.clone(),
            json!({"provider":provider,"connectionId":id,"phase":"starting"}),
        );
        self.show_panel(Panel::SignIn(id.clone()), w, cx);
        if local {
            self.request("sign_in", args, w, cx, move |s, r, w, cx| {
                s.login_result(&id, provider, r, w, cx);
            });
        } else {
            let ticket = new_id();
            let ws = self.ws_mut();
            if let Err(e) = ws.remote_request(ticket.clone(), "sign_in", args) {
                return self.login_result(&id, provider, Err(e), w, cx);
            }
            ws.logins.remote.insert(id.clone(), ticket.clone());
            ws.calls.insert(
                ticket.clone(),
                Box::new(move |s, r, w, cx| {
                    if s.ws().logins.remote.get(&id) == Some(&ticket) {
                        s.ws_mut().logins.remote.remove(&id);
                        s.login_result(&id, provider, r, w, cx);
                    }
                }),
            );
        }
    }
    fn login_result(
        &mut self,
        id: &str,
        provider: Provider,
        result: Reply,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ws().provider(id) != Some(provider) {
            return;
        }
        match result {
            Ok(data) if data["connectionId"] == id => self.sign_in_event(data, w, cx),
            Ok(Value::Null) if provider == Provider::Gemini && self.ws().local(id) => {
                self.ws_mut().signing.insert(id.into(),json!({"id":new_id(),"provider":provider,"connectionId":id,"phase":"connected","message":"Finish signing in through Gemini."}));
                self.follow_login(id, w, cx);
            }
            Err(e) => self.login_failed(id, e, cx),
            _ => self.login_failed(id, "Sign-in ended.".into(), cx),
        }
    }
    fn login_failed(&mut self, id: &str, reason: String, cx: &mut Context<Self>) {
        self.ws_mut()
            .signing
            .insert(id.into(), json!({"phase":"failed","message":reason}));
        cx.notify()
    }
    // Antigravity uses its terminal, and provider status can lag a successful callback.
    // Observe this exact operation while active. Closing a dialog leaves the CLI alone.
    fn follow_login(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.ws().signing.get(id) else {
            return;
        };
        let token = view["id"].clone();
        let account = id.to_owned();
        let instance = self.ws().instance.clone();
        self.check_account(account.clone(), w, cx);
        cx.spawn_in(w, async move |weak, app| {
            loop {
                app.background_executor()
                    .timer(Duration::from_secs(3))
                    .await;
                let active = weak
                    .update_in(app, |s, w, cx| {
                        let ws = s.ws();
                        if ws.instance != instance
                            || ws.sync.closing
                            || !ws.local(&account)
                            || ws.provider(&account).is_none()
                            || !ws
                                .signing
                                .get(&account)
                                .is_some_and(|v| v["id"] == token && v["phase"] == "connected")
                        {
                            return false;
                        }
                        if !ws
                            .requests
                            .contains_key(&format!("detect_connection-{}-null", json!(account)))
                        {
                            s.check_account(account.clone(), w, cx);
                        }
                        true
                    })
                    .unwrap_or(false);
                if !active {
                    break;
                }
            }
        })
        .detach()
    }
    pub(super) fn sign_in_event(&mut self, view: Value, w: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = view["connectionId"].as_str().map(str::to_owned) else {
            return;
        };
        let ws = self.ws();
        let Some(provider) = ws.provider(&id) else {
            return;
        };
        if view["provider"] != provider.id() || !sign_in_update(ws.signing.get(&id), &view) {
            return;
        }
        let phase = view["phase"].as_str().unwrap_or_default();
        let showing = ws.panel.as_ref() == Some(&Panel::SignIn(id.clone()));
        let local = ws.local(&id);
        let connected = phase == "connected";
        let clear = connected && !local
            || phase == "cancelled" && view["message"].as_str().is_none_or(str::is_empty);
        let ended = phase != "waiting";
        if ended && showing {
            self.discard_secret(w, cx);
        }
        if clear {
            self.ws_mut().signing.remove(&id);
            if showing {
                self.dismiss_panel(w, cx)
            }
        } else {
            let changed = self.ws().signing.get(&id) != Some(&view);
            self.ws_mut().signing.insert(id.clone(), view);
            if changed && connected && local {
                self.follow_login(&id, w, cx)
            }
        }
        if ended {
            self.ws_mut().logins.errors.remove(&id);
        }
        cx.notify()
    }
    pub(super) fn remote_login_event(
        &mut self,
        ticket: &str,
        data: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if data["connectionId"]
            .as_str()
            .and_then(|id| self.ws().logins.remote.get(id))
            .is_some_and(|v| v == ticket)
        {
            self.sign_in_event(data, w, cx)
        }
    }
    pub(super) fn sign_in_code(
        &mut self,
        connection: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        let Some(view) = ws.signing.get(&connection) else {
            return;
        };
        let Some(id) = view["id"].as_str().map(str::to_owned) else {
            return;
        };
        if view["phase"] != "waiting" || view["code"] != true || ws.logins.submitting.contains(&id)
        {
            return;
        }
        let code = ws.key_field.read(cx).value();
        if code.trim().is_empty() {
            return;
        }
        let mut args = json!({"id":id,"code":code.trim()});
        if !ws.local(&connection) {
            if !ws.logins.remote.contains_key(&connection) {
                return;
            }
            args["connectionId"] = json!(connection);
        }
        self.discard_secret(w, cx);
        self.ws_mut().logins.errors.remove(&connection);
        self.ws_mut().logins.submitting.insert(id.clone());
        self.request("sign_in_code", args, w, cx, move |s, r, w, cx| {
            s.ws_mut().logins.submitting.remove(&id);
            if !s
                .ws()
                .signing
                .get(&connection)
                .is_some_and(|v| v["id"] == id && v["phase"] == "waiting")
            {
                return;
            }
            match r {
                Ok(view) if view["id"] == id && view["connectionId"] == connection => {
                    s.sign_in_event(view, w, cx)
                }
                Ok(_) => s.login_failed(&connection, "Sign-in changed.".into(), cx),
                Err(e) => {
                    s.ws_mut().logins.errors.insert(connection, e);
                }
            }
            cx.notify()
        })
    }

    fn cancel_sign_in(&mut self, connection: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.ws().signing.get(connection) else {
            return;
        };
        if view["phase"] != "waiting" {
            return;
        }
        let id = view["id"].clone();
        if let Some(ticket) = self.ws().logins.remote.get(connection).cloned() {
            if let Err(e) = self.ws().link.send(Command::Cancel(ticket.clone())) {
                return self.warn(e, cx);
            }
            self.ws_mut().calls.remove(&ticket);
            self.ws_mut().logins.remote.remove(connection);
            self.ws_mut().signing.remove(connection);
            self.dismiss_panel(w, cx);
        } else if self.ws().local(connection) {
            let connection = connection.to_owned();
            self.request(
                "cancel_sign_in",
                json!({"id":id}),
                w,
                cx,
                move |s, r, w, cx| match r {
                    Ok(_) => {
                        if s.ws()
                            .signing
                            .get(&connection)
                            .is_some_and(|v| v["id"] == id)
                        {
                            s.ws_mut().signing.remove(&connection);
                        }
                        if s.ws().panel == Some(Panel::SignIn(connection)) {
                            s.dismiss_panel(w, cx);
                        }
                    }
                    Err(e) => s.warn(e, cx),
                },
            );
        }
    }
    pub(super) fn sign_in_view(&self, connection: &str, cx: &Context<Self>) -> Div {
        let p = palette();
        let ws = self.ws();
        let view = ws.signing.get(connection).unwrap_or(&Value::Null);
        let phase = view["phase"].as_str().unwrap_or("failed");
        let caption = view["message"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(match phase {
                "starting" => "Opening sign-in…",
                "waiting" => "Waiting for sign-in…",
                "connected" => "Checking account…",
                "cancelled" => "Cancelled",
                "expired" => "Sign-in expired.",
                _ => "Could not open sign-in.",
            });
        let mut content =
            col()
                .w_full()
                .gap(zoom_px(12.))
                .child(label(caption.to_owned(), 13., p.sub));
        if phase == "waiting" {
            if let Some(url) = view["url"]
                .as_str()
                .filter(|url| {
                    reqwest::Url::parse(url).is_ok_and(|u| {
                        u.scheme() == "https"
                            && u.host().is_some()
                            && u.username().is_empty()
                            && u.password().is_none()
                    })
                })
                .map(str::to_owned)
            {
                content = content.child(self.pill(
                    "open-auth",
                    "Open sign-in page",
                    false,
                    cx,
                    move |s, _, cx| {
                        if s.ws().inspect.is_some() {
                            s.ws_mut().logins.opened = true;
                            cx.notify()
                        } else {
                            cx.open_url(&url)
                        }
                    },
                ));
            }
            if let Some(code) = view["userCode"].as_str() {
                content = content.child(title(code.to_owned(), 18., p.txt));
            }
            if view["code"] == true {
                content = content
                    .child(label("Sign-in code", 12., p.sub))
                    .child(
                        self.input_box(&ws.key_field, "Sign-in code")
                            .relative()
                            .children(
                                ws.inspect
                                    .as_ref()
                                    .map(|probe| probe.bounds("login-code".into())),
                            ),
                    )
                    .child(self.pill("signin-code", "Submit code", true, cx, Self::accept_panel));
            }
            if let Some(error) = ws.logins.errors.get(connection) {
                content = content.child(label(error.clone(), 12., p.alert));
            }
            let id = connection.to_owned();
            content =
                content.child(
                    self.pill("cancel-login", "Cancel", false, cx, move |s, w, cx| {
                        s.cancel_sign_in(&id, w, cx)
                    }),
                );
        } else if matches!(phase, "failed" | "cancelled" | "expired") {
            let id = connection.to_owned();
            content =
                content.child(
                    self.pill("retry-login", "Retry", true, cx, move |s, w, cx| {
                        s.sign_in(&id, w, cx)
                    }),
                );
        }
        content
    }
}
