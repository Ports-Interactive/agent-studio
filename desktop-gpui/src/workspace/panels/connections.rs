use super::*;
impl Studio {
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
            return details.child(label(
                ws.accounts
                    .error
                    .clone()
                    .unwrap_or_else(|| "Account unavailable.".into()),
                13.,
                p.muted,
            ));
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
                .role(Role::CheckBox)
                .aria_toggled(if everywhere {
                    Toggled::True
                } else {
                    Toggled::False
                })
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
        if edit.here.iter().any(|cid| {
            ws.store
                .meta
                .fleet
                .connection(cid)
                .is_some_and(|c| !c.terminal_login())
        }) && edit.account.provider != Provider::Gemini
        {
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
            let profile = if c.terminal_login() {
                "Terminal login"
            } else if c.profile == "existing" {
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
            #[cfg(not(target_family = "wasm"))]
            if c.terminal_login() && ws.accounts.removing.is_none() {
                part = part.child(self.terminal_permissions_view(Some(cid), cx));
            }
            if !ws.can_disconnect(cid) {
                part = part.child(label(
                    "Manage this connection on its computer.",
                    12.,
                    p.muted,
                ));
            } else if ws.accounts.removing.as_ref() == Some(cid) {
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
        if ws.accounts.removing.is_none() {
            for (env, name) in ws.connect_targets(edit) {
                details = details.child(self.line_button(
                    format!("connect-{env}"),
                    format!("Connect on {name}"),
                    "link",
                    false,
                    cx,
                    move |s, w, cx| s.reconnect_label(&env, w, cx),
                ));
            }
            if edit.here.is_empty() {
                details = details.child(
                    row().child(
                        self.action(
                            "remove-label",
                            "Remove account label",
                            cx,
                            Self::remove_account_label,
                        )
                        .min_h(control_px(32.))
                        .child(label("Remove account label", 13., p.alert)),
                    ),
                );
            }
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
        #[cfg(not(target_family = "wasm"))]
        if ws.can_add_terminal(env, provider) {
            body = body.child(self.terminal_permissions_view(None, cx));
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
    fn connection_row(&self, id: &str, width: f32, cx: &Context<Self>) -> Div {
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
        } else if status["offline"] == true {
            "Offline"
        } else if ws.confirmed_missing(id) {
            "Install the CLI to sign in"
        } else if status["auth"] == "login" {
            "Sign-in needed"
        } else {
            "Could not check this account"
        };
        let chat = id.to_owned();
        let manage = id.to_owned();
        let login = ws.login_target(id).to_owned();
        let waiting = ws
            .signing
            .get(&login)
            .is_some_and(|v| v["phase"] == "waiting");
        let info = col()
            .min_w_0()
            .flex_1()
            .child(title(account.name.clone(), 13., p.txt).truncate())
            .child(label(message, 11.5, if ready { p.green } else { p.orange }))
            .when_some(
                ws.store
                    .meta
                    .fleet
                    .connection(id)
                    .and_then(|c| ws.borrowed_login(c)),
                |d, name| d.child(label(format!("Login on {name}"), 11.5, p.muted).truncate()),
            );
        let actions = row()
            .gap(zoom_px(5.))
            .when(ready, |d| {
                d.child(
                    self.pill(format!("chat-{id}"), "Chat", false, cx, move |s, w, cx| {
                        s.chat_from_connections(&chat, w, cx)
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
        let line = row()
            .w_full()
            .gap(zoom_px(10.))
            .child(provider_mark(account.provider.id(), color, 26.))
            .child(info);
        let unavailable = if ready && ws.send_route_ready(id) {
            None
        } else if status["offline"] == true || !ws.send_route_ready(id) {
            Some("Computer offline.")
        } else if status.is_null() {
            Some("Checking…")
        } else if ws.confirmed_missing(id) {
            Some("Install the CLI to read usage.")
        } else if status["auth"] == "login" {
            Some("Sign in to read usage.")
        } else {
            Some("Refresh to read usage.")
        };
        let controls = col()
            .min_w_0()
            .gap(zoom_px(8.))
            .child(line)
            .child(actions.flex_wrap());
        let usage = self.usage_row(id, width < f32::from(ui_px(540.)), unavailable, cx);
        let base = if width <= f32::from(ui_px(1000.)) {
            col()
                .gap(zoom_px(14.))
                .w_full()
                .child(controls.w_full())
                .child(usage)
        } else {
            row()
                .items_start()
                .w_full()
                .gap(zoom_px(24.))
                .child(controls.w(relative(0.26)).flex_none())
                .child(div().flex_1().min_w_0().child(usage))
        };
        if let Some(warning) = self.sharing_notice(id, cx) {
            col().w_full().gap(zoom_px(7.)).child(base).child(warning)
        } else {
            base
        }
    }

    fn detached_accounts(&self, cx: &Context<Self>) -> Option<Div> {
        let ws = self.ws();
        let f = &ws.store.meta.fleet;
        let rows = f
            .accounts
            .iter()
            .filter(|a| f.account_connections(&a.id).next().is_none())
            .collect::<Vec<_>>();
        if rows.is_empty() {
            return None;
        }
        let p = palette();
        let shown = ws.accounts.unassigned_open;
        let mut section = col().gap(zoom_px(8.)).w_full().child(
            self.action(
                "show-detached",
                "Accounts without a computer",
                cx,
                |s, _, _| {
                    let ws = s.ws_mut();
                    ws.accounts.unassigned_open = !ws.accounts.unassigned_open;
                },
            )
            .gap(zoom_px(6.))
            .min_h(control_px(36.))
            .w_full()
            .child(icon(
                if shown {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                14.,
                p.muted,
            ))
            .child(title("Accounts without a computer", 13., p.sub).min_w_0())
            .child(label(rows.len().to_string(), 12., p.muted)),
        );
        if shown {
            for account in rows {
                let color = ws
                    .store
                    .meta
                    .list("accountColors")
                    .iter()
                    .find(|r| r["accountId"] == account.id)
                    .and_then(|r| r["color"].as_str());
                let id = account.id.clone();
                section = section.child(
                    row()
                        .w_full()
                        .gap(zoom_px(10.))
                        .p(zoom_px(12.))
                        .rounded(radius(10.))
                        .border_1()
                        .border_color(rgb(p.line))
                        .bg(rgb(p.sheet))
                        .child(provider_mark(account.provider.id(), color, 26.))
                        .child(
                            col()
                                .flex_1()
                                .min_w_0()
                                .child(title(account.name.clone(), 13., p.txt).truncate())
                                .child(label(account.provider.name(), 11.5, p.muted)),
                        )
                        .child(self.symbol(
                            format!("label-{id}"),
                            "Manage account",
                            "settings",
                            cx,
                            move |s, w, cx| s.show_panel(Panel::Detached(id.clone()), w, cx),
                        )),
                );
            }
        }
        Some(section)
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
                    .w_full()
                    .gap(zoom_px(8.))
                    .child(ws.inventory_place(env).min_w_0().flex_1())
                    .when(here, |d| {
                        d.child(self.symbol(
                            "manage-computer",
                            "Manage computer",
                            "settings",
                            cx,
                            |s, w, cx| s.show_panel(Panel::Computer, w, cx),
                        ))
                    }),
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
                let Some((installed, path)) = ws.inventory_label(env, provider, &ids) else {
                    continue;
                };
                let name = provider.name();
                let environment = env.id.clone();
                let subtitle = match ids.len() {
                    0 => match provider {
                        Provider::Claude => "Anthropic".into(),
                        Provider::Codex => "OpenAI".into(),
                        Provider::Gemini => "Google · Antigravity CLI".into(),
                    },
                    1 => "1 account".into(),
                    n => format!("{n} accounts"),
                };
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
                            .w_full()
                            .flex_wrap()
                            .gap(zoom_px(9.))
                            .child(provider_mark(provider.id(), None, 25.))
                            .child(
                                col()
                                    .min_w_0()
                                    .child(title(name, 14., p.txt).truncate())
                                    .child(label(subtitle, 11.5, p.muted).truncate()),
                            )
                            .child(label(
                                installed,
                                11.5,
                                if installed == "Installed" {
                                    p.green
                                } else {
                                    p.muted
                                },
                            ))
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
                    let path = path.to_owned();
                    card = card.child(
                        row()
                            .w_full()
                            .gap(zoom_px(10.))
                            .child(label("CLI path", 12., p.muted).flex_none())
                            .child(
                                label(path.clone(), 12., p.sub)
                                    .font_family(code_font())
                                    .min_w_0()
                                    .flex_1()
                                    .truncate()
                                    .id(format!("path-{}-{}", env.id, provider.id()))
                                    .tooltip(move |w, cx| Tooltip::new(path.clone()).build(w, cx)),
                            ),
                    );
                }
                #[cfg(not(target_family = "wasm"))]
                let update = ws.cli_version(env, provider);
                #[cfg(target_family = "wasm")]
                let update: Option<Div> = None;
                if let Some(row) = update {
                    card = card.child(row);
                } else if ws.local_inventory(env)
                    && let Some(version) = ids
                        .iter()
                        .find_map(|id| ws.status(id)["version"].as_str().filter(|s| !s.is_empty()))
                {
                    card = card.child(
                        row()
                            .w_full()
                            .gap(zoom_px(10.))
                            .child(label("Version", 12., p.muted).flex_none())
                            .child(
                                label(version.to_owned(), 12., p.sub)
                                    .font_family(code_font())
                                    .min_w_0()
                                    .truncate(),
                            ),
                    );
                }
                #[cfg(not(target_family = "wasm"))]
                if let Some(view) = self.install_row(env, provider, cx) {
                    card = card.child(view);
                }
                card = card.children(self.overall_usage(provider, &[&env.id], width));
                for id in ids {
                    card = card.child(
                        self.connection_row(id, width, cx)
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
        if let Some(detached) = self.detached_accounts(cx) {
            body = body.child(detached);
        }
        // Measure the viewport. Children of the scroller move with its contents.
        col()
            .size_full()
            .relative()
            .when_some(ws.inspect.as_ref(), |d, probe| {
                d.child(probe.bounds("connections-scroll".into()))
            })
            .child(
                col()
                    .id("accounts-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .items_center()
                    .child(body),
            )
    }
}
