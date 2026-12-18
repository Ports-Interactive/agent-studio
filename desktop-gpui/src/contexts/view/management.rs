use super::*;

impl Contexts {
    fn server(&mut self, action: Mcp, w: &mut Window, cx: &mut Context<Self>) {
        self.state.server(action);
        self.flush(w, cx)
    }
    pub(super) fn add_server(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let name = self.editors.value(Field::Name, cx).to_string();
        let endpoint = self.editors.value(Field::Endpoint, cx).to_string();
        let server = match self.editors.transport.as_str() {
            "stdio" => {
                let input = self.editors.value(Field::Args, cx);
                let values = if input.is_empty() {
                    "[]"
                } else {
                    input.as_ref()
                };
                let Ok(args) = serde_json::from_str::<Vec<String>>(values) else {
                    self.state.servers.error =
                        "Enter a command with arguments as a JSON array.".into();
                    cx.notify();
                    return;
                };
                Server::Stdio {
                    command: endpoint,
                    args,
                }
            }
            "sse" => Server::Sse { url: endpoint },
            _ => Server::Http { url: endpoint },
        };
        self.server(Mcp::Add { name, server }, w, cx);
    }
    fn set_servers(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let body = self.editors.value(Field::Definitions, cx);
        match serde_json::from_str::<BTreeMap<String, Server>>(&body) {
            Ok(servers) => self.server(Mcp::SetServers { servers }, w, cx),
            Err(_) => {
                self.state.servers.error =
                    "Use named HTTP, SSE, or stdio definitions. The agent_studio name is reserved."
                        .into();
                cx.notify()
            }
        }
    }
    pub(super) fn submit_callback(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(op) = self.state.servers.pending() else {
            return;
        };
        let callback_url = self.editors.value(Field::Callback, cx).to_string();
        if callback_url.is_empty() {
            return;
        }
        self.server(
            Mcp::Callback {
                operation_id: op.to_owned(),
                callback_url,
            },
            w,
            cx,
        )
    }
    fn server_form(&self, editable: bool, cx: &Context<Self>) -> Div {
        let mut body = card()
            .child(title("Add to this CLI profile", 13., palette().txt))
            .child(muted("Only add servers you trust."))
            .child(self.field(Field::Name, !editable, cx));
        if let Some(picker) = self.editors.picker.as_ref() {
            body = body.child(
                col()
                    .relative()
                    .gap(zoom_px(6.))
                    .my(zoom_px(5.))
                    .w_full()
                    .child(
                        label("Server transport", 13., palette().sub)
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .child(
                        div()
                            .w_full()
                            .relative()
                            .children(self.at("transport"))
                            .child(picker.clone()),
                    ),
            );
        }
        body = body.child(self.field(Field::Endpoint, !editable, cx));
        if self.editors.stdio() {
            body = body.child(self.field(Field::Args, !editable, cx))
        }
        body.child(
            strip()
                .child(self.bind(
                    text_button("save-server", "Save server", ButtonKind::Primary),
                    "save-server",
                    editable,
                    cx,
                    Self::add_server,
                ))
                .child(self.button("close-server", "Cancel", true, cx, |s, _, cx| {
                    s.state.servers.adding = false;
                    cx.notify()
                })),
        )
    }
    fn operation(&self, cx: &Context<Self>) -> Option<Div> {
        let state = &self.state.servers;
        let result = state.result.as_ref()?;
        let color = if result.status == Stage::Failed {
            token("danger")
        } else {
            palette().muted
        };
        let mut operation = card().child(
            label(result.message.clone(), 13., color)
                .min_w_0()
                .id("operation-status")
                .role(Role::Status),
        );
        if result.pending().is_none() {
            return Some(operation);
        }
        if self.state.selection.settings.provider == Provider::Codex {
            operation = operation.child(muted("On a remote computer, open the link there."));
        }
        let mut buttons = strip();
        if state.url().is_some() {
            buttons = buttons
                .child(self.bind(
                    text_button("open-authorization", "Open sign-in", ButtonKind::Primary),
                    "open-authorization",
                    true,
                    cx,
                    |s, _, cx| {
                        if let Some(url) = s.state.servers.url() {
                            cx.emit(Event::OpenUrl(url.to_owned()))
                        }
                    },
                ))
                .child(self.button(
                    "copy-authorization",
                    "Copy sign-in link",
                    true,
                    cx,
                    |s, _, cx| s.copy(CopyTarget::Authorization, cx),
                ));
        }
        buttons = buttons.child(self.button(
            "cancel-auth",
            "Cancel sign-in",
            state.accepts_input(),
            cx,
            |s, w, cx| {
                if let Some(op) = s.state.servers.pending() {
                    s.server(
                        Mcp::Cancel {
                            operation_id: op.to_owned(),
                        },
                        w,
                        cx,
                    );
                }
            },
        ));
        operation = operation.child(buttons);
        if result.callback_allowed {
            let mut form = col()
                .min_w_0()
                .w_full()
                .items_start()
                .gap(zoom_px(6.))
                .child(self.disclosure(
                    "callback-option",
                    "Browser callback could not reach this computer?",
                    state.callback,
                    cx,
                    |s, w, cx| {
                        s.state.servers.callback = !s.state.servers.callback;
                        if !s.state.servers.callback {
                            s.editors.replace(Field::Callback, String::new(), w, cx);
                        }
                        cx.notify();
                    },
                ));
            if state.callback {
                let empty = self.editors.value(Field::Callback, cx).is_empty();
                form = form
                    .child(self.field(Field::Callback, !state.accepts_input(), cx))
                    .child(self.button(
                        "complete-auth",
                        "Complete sign-in",
                        state.accepts_input() && !empty,
                        cx,
                        Self::submit_callback,
                    ))
            }
            operation = operation.child(form)
        }
        Some(operation)
    }
    fn live_servers(&self, editable: bool, cx: &Context<Self>) -> Div {
        let mut body = card().items_start().child(self.disclosure(
            "live",
            "Live session servers",
            self.edit.live,
            cx,
            |s, _, cx| {
                s.edit.live = !s.edit.live;
                cx.notify()
            },
        ));
        if self.edit.live {
            let enabled = editable && self.state.selection.conversation_id.is_some();
            body = body
                .child(self.field(Field::Definitions, !enabled, cx))
                .child(self.button(
                    "apply-live",
                    "Apply session servers",
                    enabled,
                    cx,
                    Self::set_servers,
                ))
        }
        body
    }
    fn server_item(
        &self,
        i: usize,
        entry: ServerRow<'_>,
        editable: bool,
        cx: &Context<Self>,
    ) -> Div {
        let ServerRow {
            name,
            scope,
            status,
            detail,
        } = entry;
        let p = palette();
        let mut item = card().child(
            strip()
                .child(title(name.to_owned(), 13., p.txt).min_w_0())
                .child(muted(scope.to_owned()))
                .child(muted(status.label())),
        );
        if !detail.is_empty() {
            item = item.child(label(detail.to_owned(), 13., p.muted).min_w_0())
        }
        if name == "agent_studio" {
            return item;
        }
        let link = |id: &str, label: &'static str, enabled: bool, act: fn(String) -> Mcp| {
            let server = name.to_owned();
            self.link(&format!("{id}-{i}"), label, enabled, cx, move |s, w, cx| {
                s.server(act(server.clone()), w, cx)
            })
        };
        let mut actions = strip().child(link(
            "auth",
            "Sign in",
            editable && status != Status::Disabled,
            |name| Mcp::Authenticate { name },
        ));
        if self.state.selection.settings.provider == Provider::Claude {
            let live = editable && self.state.selection.conversation_id.is_some();
            let enable = status == Status::Disabled;
            let toggle = name.to_owned();
            actions = actions
                .child(link("reconnect", "Reconnect", live, |name| {
                    Mcp::Reconnect { name }
                }))
                .child(self.link(
                    &format!("toggle-server-{i}"),
                    if enable { "Enable" } else { "Disable" },
                    live,
                    cx,
                    move |s, w, cx| {
                        s.server(
                            Mcp::Toggle {
                                name: toggle.clone(),
                                enabled: enable,
                            },
                            w,
                            cx,
                        )
                    },
                ))
                .child(link("login", "Sign in on computer", editable, |name| {
                    Mcp::Login { name }
                }));
        }
        let logout = name.to_owned();
        actions = actions.child(self.link(
            &format!("logout-{i}"),
            "Sign out",
            editable,
            cx,
            move |s, _, cx| {
                s.state.servers.logout = logout.clone();
                cx.notify()
            },
        ));
        item = item.child(actions);
        if self.state.servers.logout == name {
            let target = name.to_owned();
            item = item.child(
                card()
                    .child(label(
                        "Clear this server’s saved sign-in for this profile?",
                        13.,
                        p.txt,
                    ))
                    .child(
                        strip()
                            .child(self.button(
                                "confirm-logout",
                                "Confirm sign out",
                                editable,
                                cx,
                                move |s, w, cx| {
                                    s.server(
                                        Mcp::Logout {
                                            name: target.clone(),
                                        },
                                        w,
                                        cx,
                                    )
                                },
                            ))
                            .child(self.button(
                                "keep-login",
                                "Keep signed in",
                                true,
                                cx,
                                |s, _, cx| {
                                    s.state.servers.logout.clear();
                                    cx.notify()
                                },
                            )),
                    ),
            )
        }
        item
    }
    pub(super) fn servers(&self, cx: &Context<Self>) -> Div {
        let mut body = col().min_w_0().w_full().gap(zoom_px(12.)).pt(zoom_px(12.));
        let provider = self.state.selection.settings.provider;
        if provider == Provider::Gemini {
            return body.child(muted("Unavailable for this agent."));
        }
        let state = &self.state.servers;
        let running = self.state.selection.running;
        let editable = !running
            && !state.busy
            && state.pending().is_none()
            && self.state.selection.settings.connection_id.is_some();
        if running {
            body = body.child(muted("Wait for the reply to finish."))
        }
        let mut actions = strip()
            .child(self.button("add", "Add server", editable, cx, |s, _, cx| {
                s.state.servers.adding = !s.state.servers.adding;
                cx.notify()
            }))
            .child(self.button(
                "status",
                "Refresh server status",
                editable,
                cx,
                |s, w, cx| s.server(Mcp::Status {}, w, cx),
            ));
        if provider == Provider::Codex {
            actions = actions.child(self.button(
                "reload",
                "Reload configuration",
                editable,
                cx,
                |s, w, cx| s.server(Mcp::Reload {}, w, cx),
            ));
        }
        body = body.child(actions);
        if state.adding {
            body = body.child(self.server_form(editable, cx))
        }
        body = body
            .children(error(&state.error))
            .children(self.operation(cx));

        let mut seen = HashSet::new();
        let live = state
            .result
            .as_ref()
            .map_or(&[][..], |s| s.servers.as_slice());
        let statuses = live
            .iter()
            .map(|server| (server.name.as_str(), server.status))
            .collect::<HashMap<_, _>>();
        let configured = self
            .peek()
            .into_iter()
            .flat_map(|s| &s.entries)
            .filter(|e| e.kind == Kind::Mcps)
            .map(|e| ServerRow {
                name: &e.name,
                scope: &e.scope,
                detail: &e.detail,
                status: statuses.get(e.name.as_str()).copied().unwrap_or(e.status),
            });
        let additional = live.iter().map(|s| ServerRow {
            name: &s.name,
            scope: "Live session",
            detail: "",
            status: s.status,
        });
        let mut any = false;
        for (i, row) in configured.chain(additional).enumerate() {
            if seen.insert(row.name) && row.matches(&self.query) {
                any = true;
                body = body.child(self.server_item(i, row, editable, cx));
            }
        }
        if !any {
            body = body.child(muted(if self.query.is_empty() {
                "No MCP servers found."
            } else {
                "No sources match this filter."
            }));
        }
        if provider == Provider::Claude {
            body = body.child(self.live_servers(editable, cx)).child(muted(
                "Reconnect, Enable/Disable and session servers need an idle chat.",
            ))
        }
        body
    }
}

struct ServerRow<'a> {
    name: &'a str,
    scope: &'a str,
    status: Status,
    detail: &'a str,
}
impl ServerRow<'_> {
    fn matches(&self, search: &str) -> bool {
        search.is_empty()
            || format!(
                "{} {} {:?} {} {}",
                self.name,
                self.scope,
                self.status,
                self.status.label(),
                self.detail
            )
            .to_lowercase()
            .contains(search)
    }
}
