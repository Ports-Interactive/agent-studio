use super::*;
use crate::workspace::composer::meter;
impl Studio {
    pub(super) fn account_options(&self, computers: bool, cx: &Context<Self>) -> Div {
        let p = palette();
        let ws = self.ws();
        let fleet = &ws.store.meta.fleet;
        let mut list = col().w_full().gap(zoom_px(3.));
        let current = fleet
            .connection(ws.connection())
            .map(|c| c.environment_id.as_str());
        for env in &fleet.environments {
            if !computers && current.is_some_and(|id| id != env.id) {
                continue;
            }
            let group = || {
                fleet
                    .connections
                    .iter()
                    .filter(|c| c.environment_id == env.id)
            };
            if computers {
                let id = env.id.clone();
                list = list.child(self.line_button(
                    format!("env-{id}"),
                    env.name.clone(),
                    "laptop",
                    current == Some(&id),
                    cx,
                    move |s, w, cx| {
                        let ws = s.ws();
                        let selected = ws.store.meta.fleet.connection(ws.connection());
                        if selected.is_some_and(|c| c.environment_id == id) {
                            s.dismiss_panel(w, cx);
                            return;
                        }
                        if ws.selected().is_some() {
                            s.dismiss_panel(w, cx);
                            s.warn("Choose a computer in a new chat.", cx);
                            return;
                        }
                        let target = ws
                            .store
                            .meta
                            .fleet
                            .connections
                            .iter()
                            .filter(|c| c.environment_id == id)
                            .min_by_key(|c| {
                                (
                                    !selected.is_some_and(|old| old.account_id == c.account_id),
                                    ws.provider(&c.id) != Some(ws.settings().provider),
                                    !ws.authenticated(&c.id),
                                )
                            })
                            .map(|c| c.id.clone());
                        if let Some(target) = target {
                            s.ws_mut().fresh.location = None;
                            s.choose_account(&target, w, cx);
                            s.dismiss_panel(w, cx);
                        } else {
                            s.visit(Page::Connections, w, cx);
                        }
                    },
                ));
            } else {
                if current.is_none() && group().next().is_some() {
                    list = list.child(title(env.name.clone(), 12., p.sub));
                }
                for connection in group() {
                    let id = connection.id.clone();
                    let Some(account) = fleet.owner(&id) else {
                        continue;
                    };
                    let need = ws.status(&id)["auth"] == "login";
                    let name = format!("{} · {}", account.provider.name(), account.name);
                    let color = ws
                        .store
                        .meta
                        .list("accountColors")
                        .iter()
                        .find(|c| c["accountId"] == account.id)
                        .and_then(|v| v["color"].as_str());
                    let chosen = ws.connection() == id;
                    list = list.child(
                        self.action(
                            format!("agent-{id}"),
                            if need {
                                format!("{name} · Sign-in needed")
                            } else {
                                name.clone()
                            },
                            cx,
                            move |s, w, cx| {
                                s.choose_account(&id, w, cx);
                                s.dismiss_panel(w, cx);
                                if need {
                                    s.visit(Page::Connections, w, cx);
                                }
                            },
                        )
                        .gap(zoom_px(10.))
                        .p(zoom_px(8.))
                        .w_full()
                        .min_h(control_px(43.))
                        .child(provider_mark(account.provider.id(), color, 27.))
                        .child(
                            col()
                                .min_w_0()
                                .flex_1()
                                .child(title(name, 13., p.txt).truncate())
                                .when(need, |d| d.child(label("Sign-in needed", 12., p.orange))),
                        )
                        .when(chosen, |d| {
                            d.bg(rgba(p.active)).child(icon("check", 15., p.accent))
                        }),
                    );
                }
            }
        }
        list.child(self.line_button(
            "manage-agent".into(),
            "Connections",
            "plug",
            false,
            cx,
            |s, w, cx| s.visit(Page::Connections, w, cx),
        ))
    }
    pub(super) fn account_details(&self, id: &str, _cx: &Context<Self>) -> Div {
        let p = palette();
        let ws = self.ws();
        let mut details = col()
            .w_full()
            .gap(zoom_px(10.))
            .child(label("Account name", 12., p.sub))
            .child(self.input_box(&ws.field, "Account name"));
        if let Some(c) = ws.store.meta.fleet.connection(id) {
            let profile = if c.profile == "existing" {
                "CLI login"
            } else {
                "Separate profile"
            };
            details = details.child(label(profile, 12., p.muted));
            let others = ws
                .store
                .meta
                .fleet
                .connections
                .iter()
                .filter(|x| x.account_id == c.account_id && x.id != id)
                .filter_map(|x| {
                    ws.store
                        .meta
                        .fleet
                        .environment(&x.environment_id)
                        .map(|e| e.name.clone())
                })
                .collect::<Vec<_>>();
            if !others.is_empty() {
                details = details.child(label(
                    format!("Also rename on {}", others.join(", ")),
                    12.,
                    p.muted,
                ));
            }
        }
        details
    }
    pub(super) fn sign_in_code(
        &mut self,
        connection: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.ws().signing.get(&connection) else {
            return;
        };
        if view["phase"] != "waiting" || view["code"] != true {
            return;
        }
        let code = self.ws().key_field.read(cx).value();
        if code.trim().is_empty() {
            return;
        }
        let args = json!({"id":view["id"],"code":code.trim()});
        self.discard_secret(w, cx);
        self.request("sign_in_code", args, w, cx, move |s, r, w, cx| match r {
            Ok(view) => s.sign_in_event(view, w, cx),
            Err(e) => s.warn(e, cx),
        });
    }
    pub(super) fn sign_in_view(&self, connection: &str, cx: &Context<Self>) -> Div {
        let p = palette();
        let ws = self.ws();
        let state = ws.signing.get(connection).unwrap_or(&Value::Null);
        let phase = state["phase"].as_str().unwrap_or("failed");
        let caption = state["detail"]
            .as_str()
            .or_else(|| state["error"].as_str())
            .unwrap_or(match phase {
                "starting" => "Opening sign-in…",
                "waiting" => "Waiting for sign-in…",
                "connected" => "Checking account…",
                "cancelled" => "Cancelled",
                _ => "Could not open sign-in.",
            });
        let mut content =
            col()
                .w_full()
                .gap(zoom_px(12.))
                .child(label(caption.to_owned(), 13., p.sub));
        if phase == "waiting" {
            if let Some(url) = state["url"]
                .as_str()
                .filter(|u| u.starts_with("https://"))
                .map(str::to_owned)
            {
                content = content.child(self.pill(
                    "open-auth",
                    "Open sign-in page",
                    false,
                    cx,
                    move |_, _, cx| cx.open_url(&url),
                ));
            }
            if let Some(code) = state["userCode"].as_str() {
                content = content.child(title(code.to_owned(), 18., p.txt));
            }
            if state["code"] == true {
                content = content
                    .child(self.input_box(&ws.key_field, "Sign-in code"))
                    .child(self.pill("signin-code", "Submit code", true, cx, Self::accept_panel));
            }
            let args = json!({"id":state["id"]});
            content =
                content.child(
                    self.pill("cancel-login", "Cancel", false, cx, move |s, w, cx| {
                        s.request(
                            "cancel_sign_in",
                            args.clone(),
                            w,
                            cx,
                            |s, r, w, cx| match r {
                                Ok(_) => s.dismiss_panel(w, cx),
                                Err(e) => s.warn(e, cx),
                            },
                        );
                    }),
                );
        } else if phase == "failed" || phase == "cancelled" {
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
    fn usage_row(&self, id: &str) -> Div {
        let ws = self.ws();
        let mut row = row().w_full().gap(zoom_px(14.)).flex_wrap();
        let mut empty = true;
        for (item, used) in ws.limits(id) {
            empty = false;
            let label = item["label"].as_str().unwrap_or("Usage");
            row = row.child(
                meter(label.into(), format!("{used:.0}%"), Some(used), false).min_w(ui_px(106.)),
            );
        }
        if empty {
            row = row.child(label(
                if ws.usage.contains_key(id) {
                    "No limits reported."
                } else {
                    "No reading yet."
                },
                12.,
                palette().dim,
            ));
        }
        row
    }
    pub(super) fn usage_panel(&self, cx: &Context<Self>) -> Div {
        let ws = self.ws();
        let p = palette();
        let mut content = col().w_full().gap(zoom_px(12.));
        for c in &ws.store.meta.fleet.connections {
            let Some(account) = ws.store.meta.fleet.owner(&c.id) else {
                continue;
            };
            let machine = ws
                .store
                .meta
                .fleet
                .environment(&c.environment_id)
                .map_or("", |e| e.name.as_str());
            let text = format!("{} · {} · {machine}", account.provider.name(), account.name);
            content = content
                .child(title(text, 13., p.txt))
                .child(self.usage_row(&c.id));
        }
        content.child(row().justify_end().child(self.pill(
            "refresh-usage",
            "Refresh",
            false,
            cx,
            Self::refresh_accounts,
        )))
    }
    fn connection_row(&self, id: &str, narrow: bool, cx: &Context<Self>) -> Div {
        let p = palette();
        let ws = self.ws();
        let Some(account) = ws.store.meta.fleet.owner(id) else {
            return div();
        };
        let ready = ws.authenticated(id);
        let status = ws.status(id);
        let message = if ready {
            "Connected"
        } else if status.is_null() {
            "Checking…"
        } else if status["auth"] == "login" {
            "Sign-in needed"
        } else {
            "Could not check this account"
        };
        let chat = id.to_owned();
        let manage = id.to_owned();
        let login = id.to_owned();
        let waiting = ws.signing.get(id).is_some_and(|v| v["phase"] == "waiting");
        let info = col()
            .min_w_0()
            .flex_1()
            .child(title(account.name.clone(), 13., p.txt).truncate())
            .child(label(message, 11.5, if ready { p.green } else { p.orange }));
        let actions = row()
            .gap(zoom_px(5.))
            .when(ready, |d| {
                d.child(
                    self.pill(format!("chat-{id}"), "Chat", false, cx, move |s, w, cx| {
                        s.new_chat(Some(&chat), w, cx)
                    }),
                )
            })
            .when(ws.local(id), |d| {
                d.child(self.pill(
                    format!("sign-in-{id}"),
                    if waiting { "Sign in" } else { "Open sign-in" },
                    false,
                    cx,
                    move |s, w, cx| {
                        if waiting {
                            s.show_panel(Panel::SignIn(login.clone()), w, cx);
                        } else {
                            s.sign_in(&login, w, cx);
                        }
                    },
                ))
            })
            .child(self.symbol(
                format!("manage-{id}"),
                "Manage account",
                "settings",
                cx,
                move |s, w, cx| s.show_panel(Panel::Account(manage.clone()), w, cx),
            ));
        let mut line = row().w_full().gap(zoom_px(12.)).child(info);
        if ready && !narrow {
            line = line.child(div().flex_1().min_w_0().child(self.usage_row(id)));
        }
        if narrow {
            col()
                .gap(zoom_px(8.))
                .w_full()
                .child(line)
                .when(ready, |d| d.child(self.usage_row(id)))
                .child(actions)
        } else {
            line.child(actions)
        }
    }
    pub(in crate::workspace) fn accounts(
        &self,
        width: f32,
        _w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let p = palette();
        let ws = self.ws();
        let narrow = width < f32::from(ui_px(744.));
        let mut body = col()
            .w_full()
            .max_w(ui_px(936.))
            .gap(zoom_px(16.))
            .p(zoom_px(if narrow { 16. } else { 28. }))
            .child(
                row()
                    .w_full()
                    .child(title("Connections", 21., p.txt))
                    .child(fill_space())
                    .child(self.symbol(
                        "refresh-accounts",
                        "Refresh connections",
                        "refresh-cw",
                        cx,
                        Self::refresh_accounts,
                    ))
                    .child(
                        self.symbol("exit-connections", "Close", "x", cx, |s, w, cx| {
                            s.visit(Page::Chats, w, cx)
                        }),
                    ),
            );
        body = body.child(self.relay_summary(cx));
        for env in &ws.store.meta.fleet.environments {
            let here = env.id == ws.environment && !cfg!(target_family = "wasm");
            let mut group = col().gap(zoom_px(13.)).w_full().child(
                row()
                    .gap(zoom_px(8.))
                    .child(icon("laptop", 16., p.sub))
                    .child(title(env.name.clone(), 16., p.txt)),
            );
            for provider in Provider::ALL {
                let ids = ws
                    .store
                    .meta
                    .fleet
                    .connections
                    .iter()
                    .filter(|c| c.environment_id == env.id && ws.provider(&c.id) == Some(provider))
                    .map(|c| &c.id)
                    .collect::<Vec<_>>();
                if !here && ids.is_empty() {
                    continue;
                }
                let cli = if here { ws.clis.get(&provider) } else { None };
                let path = cli.and_then(|v| v["path"].as_str());
                let installed =
                    if path.is_some() || ids.iter().any(|id| ws.status(id)["installed"] == true) {
                        "Installed"
                    } else if cli.is_some() {
                        "Not installed"
                    } else {
                        "Unknown"
                    };
                let name = provider.name();
                let mut card = col()
                    .w_full()
                    .flex_none()
                    .rounded(radius(12.))
                    .border_1()
                    .border_color(rgb(p.line))
                    .bg(rgb(p.sheet))
                    .p(zoom_px(15.))
                    .gap(zoom_px(12.))
                    .child(
                        row()
                            .gap(zoom_px(9.))
                            .child(provider_mark(provider.id(), None, 25.))
                            .child(title(name, 14., p.txt))
                            .child(label(installed, 11.5, p.muted))
                            .child(fill_space())
                            .when(
                                here && path.is_some()
                                    && (provider != Provider::Gemini
                                        || cfg!(target_os = "windows")),
                                |d| {
                                    d.child(self.pill(
                                        format!("add-{name}"),
                                        "Add account",
                                        false,
                                        cx,
                                        move |s, w, cx| s.show_panel(Panel::Add(provider), w, cx),
                                    ))
                                },
                            ),
                    );
                if let Some(path) = path {
                    card = card.child(label(path.to_owned(), 12., p.muted).w_full().truncate());
                }
                for id in ids {
                    card = card.child(
                        self.connection_row(id, narrow, cx)
                            .pt(zoom_px(12.))
                            .border_t_1()
                            .border_color(rgb(p.line)),
                    );
                }
                group = group.child(card);
            }
            body = body.child(group);
        }
        col().size_full().child(
            col()
                .id("accounts-scroll")
                .size_full()
                .overflow_y_scroll()
                .items_center()
                .child(body),
        )
    }
}
