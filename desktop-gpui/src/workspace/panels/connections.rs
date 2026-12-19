use super::*;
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
                        let Some(env) = ws.store.meta.fleet.environment(&id) else {
                            return;
                        };
                        let location = domain::Location {
                            environment_id: id.clone(),
                            computer_id: env.computer_id.clone(),
                            ..Default::default()
                        };
                        let settings = ws.settings_at_location(&location);
                        let fresh = &mut s.ws_mut().fresh;
                        fresh.computer_id.clone_from(&location.computer_id);
                        fresh.location = Some(location);
                        fresh.extra.remove("branch");
                        fresh.extra.remove("worktree");
                        s.update_settings(settings, false, w, cx);
                        s.dismiss_panel(w, cx);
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
                    if ws.selected().is_some() && account.provider != ws.settings().provider {
                        continue;
                    }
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
                                    s.open_connections(&id, w, cx);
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
                        .when(!need, |d| d.children(self.picker_limits(&connection.id)))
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
    fn account_name_field(&self) -> Div {
        let ws = self.ws();
        self.input_box(&ws.field, "Account name")
            .relative()
            .when_some(ws.inspect.as_ref(), |d, probe| {
                d.child(probe.bounds("account-name".into()))
            })
    }

    pub(super) fn account_details(&self, id: &str, cx: &Context<Self>) -> Div {
        let ws = self.ws();
        let p = palette();
        let mut details = col().w_full().gap(zoom_px(12.));
        let Some(edit) = &ws.accounts.edit else {
            return details.child(label("Account unavailable.", 13., p.muted));
        };
        details = details
            .child(label("Account name", 12., p.sub))
            .child(self.account_name_field());
        if !edit.elsewhere.is_empty() {
            let everywhere = ws.accounts.rename_everywhere;
            details = details.child(
                self.action(
                    "rename-everywhere",
                    "Also rename on other computers",
                    cx,
                    move |s, _, _| {
                        s.ws_mut().accounts.rename_everywhere = !everywhere;
                    },
                )
                .w_full()
                .gap(zoom_px(7.))
                .min_h(control_px(30.))
                .child(icon(
                    if everywhere { "check" } else { "square" },
                    16.,
                    if everywhere { p.accent_text } else { p.muted },
                ))
                .child(
                    label(
                        format!("Also rename on {}", edit.elsewhere.join(", ")),
                        13.,
                        p.txt,
                    )
                    .flex_1(),
                ),
            );
        }
        let mut colors = row().w_full().gap(zoom_px(4.)).flex_wrap();
        for color in domain::accounts::COLORS {
            let value = crate::appearance::account_color(color);
            let selected = ws.accounts.color == color;
            let name = format!("{}{}", color[..1].to_uppercase(), &color[1..]);
            colors = colors.child(
                self.action_base(
                    format!("color-{color}"),
                    name.clone(),
                    cx,
                    move |s, _, _| s.ws_mut().accounts.color = color,
                )
                .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx))
                .rounded_full()
                .justify_center()
                .size(control_px(29.))
                .border_2()
                .border_color(rgb(if selected { value } else { p.sheet }))
                .hover(move |d| d.border_color(rgb(value)))
                .child(div().size(control_px(21.)).rounded_full().bg(rgb(value))),
            );
        }
        details = details.child(label("Color", 12., p.sub)).child(colors);
        if edit.account.provider != Provider::Gemini {
            let target = id.to_owned();
            details = details.child(self.line_button(
                "shared-context".into(),
                "Shared context",
                "layers",
                false,
                cx,
                move |s, w, cx| s.open_sharing(&target, w, cx),
            ));
        }
        for cid in &edit.here {
            let Some(c) = ws.store.meta.fleet.connection(cid) else {
                continue;
            };
            let profile = if c.profile == "existing" {
                "CLI login"
            } else {
                "Separate profile"
            };
            let target = cid.clone();
            let title = ws
                .store
                .meta
                .fleet
                .environment(&c.environment_id)
                .map_or(profile.to_owned(), |env| {
                    format!("{} · {profile}", env.name)
                });
            let mut part = col()
                .w_full()
                .gap(zoom_px(8.))
                .pt(zoom_px(10.))
                .border_t_1()
                .border_color(rgb(p.line))
                .child(label(title, 12., p.muted));
            if ws.accounts.removing.as_ref() == Some(cid) {
                part = part
                    .child(label(
                        "Remove this connection? Chats and login files are kept.",
                        13.,
                        p.txt,
                    ))
                    .child(
                        row()
                            .w_full()
                            .flex_wrap()
                            .gap(zoom_px(6.))
                            .child(self.pill(
                                "remove-connection",
                                "Remove connection",
                                false,
                                cx,
                                move |s, w, cx| s.disconnect_account(&target, w, cx),
                            ))
                            .child(self.pill(
                                "keep-connection",
                                "Keep connection",
                                false,
                                cx,
                                |s, _, _| s.ws_mut().accounts.removing = None,
                            )),
                    );
            } else {
                part = part.child(
                    row().child(
                        self.action(
                            format!("disconnect-{cid}"),
                            "Disconnect account",
                            cx,
                            move |s, _, _| {
                                s.ws_mut().accounts.removing = Some(target.clone());
                            },
                        )
                        .min_h(control_px(30.))
                        .child(label("Disconnect account", 13., p.alert)),
                    ),
                );
            }
            details = details.child(part);
        }
        details = details.when_some(ws.accounts.error.clone(), |d, e| {
            d.child(label(e, 12., p.alert))
        });
        if ws.accounts.removing.is_none() {
            details = details.child(
                row()
                    .w_full()
                    .justify_end()
                    .gap(zoom_px(8.))
                    .child(self.pill("keep-account", "Cancel", false, cx, Self::dismiss_panel))
                    .child(self.pill(
                        "save-panel",
                        if ws.accounts.saving {
                            "Saving…"
                        } else {
                            "Save"
                        },
                        true,
                        cx,
                        Self::accept_panel,
                    )),
            );
        }
        details
    }

    pub(super) fn add_account_panel(
        &self,
        provider: Provider,
        env: &str,
        cx: &Context<Self>,
    ) -> Div {
        let ws = self.ws();
        let p = palette();
        let fleet = &ws.store.meta.fleet;
        let mut body = col()
            .w_full()
            .gap(zoom_px(10.))
            .child(title(provider.name(), 14., p.txt));
        let mut options = col().w_full().gap(zoom_px(3.));
        let mut any = false;
        for account in &fleet.accounts {
            if account.provider != provider
                || fleet
                    .account_connections(&account.id)
                    .any(|c| c.environment_id == env)
            {
                continue;
            }
            any = true;
            let key = account.id.clone();
            options = options.child(self.line_button(
                format!("link-{key}"),
                account.name.clone(),
                "link",
                ws.accounts.link.as_ref() == Some(&key),
                cx,
                move |s, _, _| s.ws_mut().accounts.link = Some(key.clone()),
            ));
        }
        if any {
            body = body.child(options.child(self.line_button(
                "link-new".into(),
                "New account",
                "plus",
                ws.accounts.link.is_none(),
                cx,
                |s, w, cx| {
                    s.ws_mut().accounts.link = None;
                    s.ws().field.update(cx, |field, cx| field.focus(w, cx));
                },
            )));
        }
        body.when(ws.accounts.link.is_none(), |d| {
            d.child(label("Account name", 12., p.sub))
                .child(self.account_name_field())
        })
        .when_some(ws.accounts.error.clone(), |d, e| {
            d.child(label(e, 12., p.alert))
        })
        .child(row().justify_end().child(self.pill(
            "add-account",
            if ws.accounts.saving {
                "Saving…"
            } else {
                "Add account"
            },
            true,
            cx,
            Self::accept_panel,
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
            .when(ws.can_sign_in(id), |d| {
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
        let (_, color) = ws.account_ids(id);
        let mut line = row()
            .w_full()
            .gap(zoom_px(10.))
            .child(provider_mark(account.provider.id(), color, 26.))
            .child(info);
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
                    .child(title(
                        domain::accounts::display_name(&ws.store.meta.fleet, env).to_owned(),
                        16.,
                        p.txt,
                    )),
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
                let environment = env.id.clone();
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
                            .when(ws.editable_place(&environment, provider), |d| {
                                d.child(self.pill(
                                    if here {
                                        format!("add-{name}")
                                    } else {
                                        format!("add-{name}-{environment}")
                                    },
                                    "Add account",
                                    false,
                                    cx,
                                    move |s, w, cx| {
                                        s.show_panel(
                                            Panel::Add(provider, environment.clone()),
                                            w,
                                            cx,
                                        )
                                    },
                                ))
                            }),
                    );
                if let Some(path) = path {
                    card = card.child(label(path.to_owned(), 12., p.muted).w_full().truncate());
                }
                for id in ids {
                    card = card.child(
                        self.connection_row(id, narrow, cx)
                            .pt(zoom_px(12.))
                            .border_t_1()
                            .border_color(rgb(p.line))
                            .when(ws.connection_focus == *id, |d| d.bg(rgba(p.active))),
                    );
                }
                group = group.child(card);
            }
            body = body.child(group);
        }
        col().size_full().child(
            col()
                .id("accounts-scroll")
                .relative()
                .when_some(ws.inspect.as_ref(), |d, probe| {
                    d.child(probe.bounds("connections-scroll".into()))
                })
                .size_full()
                .overflow_y_scroll()
                .items_center()
                .child(body),
        )
    }
}
