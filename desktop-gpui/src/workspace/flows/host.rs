use super::*;

fn required<'a>(args: &'a Value, name: &str) -> Result<&'a str, String> {
    args[name]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| format!("Missing {name}."))
}

impl Studio {
    fn flow_result(&mut self, id: String, result: Reply, cx: &mut Context<Self>) {
        if self
            .ws_mut()
            .flows
            .as_mut()
            .is_some_and(|f| f.calls.remove(&id))
            && let Err(e) = self.ws().workflow_action(Action::HostResult { id, result })
        {
            self.warn(e, cx)
        }
    }
    pub(super) fn flow_host(
        &mut self,
        id: String,
        method: String,
        args: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(f) = self.ws_mut().flows.as_mut() {
            f.calls.insert(id.clone());
        }
        if let Err(e) = self.flow_call(&id, &method, args, w, cx) {
            self.flow_result(id, Err(e), cx)
        }
    }
    pub(in crate::workspace) fn flow_loaded(
        &mut self,
        id: &str,
        result: &Result<(), String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(f) = &mut self.ws_mut().flows else {
            return;
        };
        let calls = f.held.remove(id).unwrap_or_default();
        if result.is_err() {
            f.view.update(cx, |v, cx| v.chat_unavailable(id, cx));
        } else {
            self.supply_flow_chat(id, cx);
        }
        for (key, method, args) in calls {
            match result {
                Ok(()) => self.flow_host(key, method, args, w, cx),
                Err(e) => self.flow_result(key, Err(e.clone()), cx),
            }
        }
    }
    fn flow_call(
        &mut self,
        key: &str,
        method: &str,
        args: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let ws = self.ws();
        if !ws.ready || ws.sync.closing || cfg!(target_family = "wasm") {
            return Err("The host is unavailable.".into());
        }
        let key = key.to_owned();
        if method == "screens" {
            let env = required(&args, "environmentId")?;
            ws.store
                .meta
                .fleet
                .environment(env)
                .ok_or("The computer is unavailable.")?;
            self.request("manage_screen", args, w, cx, move |s, r, _, cx| {
                s.flow_result(key, r, cx)
            });
            return Ok(());
        }
        if method == "refreshUsage" {
            let provider: Provider = decode(args["provider"].clone())?;
            let Some(connection) = args["connectionId"].as_str().map(str::to_owned) else {
                for c in ws
                    .store
                    .meta
                    .fleet
                    .connections
                    .iter()
                    .filter(|c| ws.provider(&c.id) == Some(provider) && ws.authenticated(&c.id))
                    .map(|c| c.id.clone())
                    .collect::<Vec<_>>()
                {
                    self.refresh_flow_usage(c, provider, None, w, cx);
                }
                self.flow_result(key, Ok(Value::Null), cx);
                return Ok(());
            };
            if ws.provider(&connection) != Some(provider) || !ws.authenticated(&connection) {
                return Err("Account unavailable.".into());
            }
            self.refresh_flow_usage(connection, provider, Some(key), w, cx);
            return Ok(());
        }
        let id = required(
            &args,
            if method == "startChat" {
                "id"
            } else {
                "conversationId"
            },
        )?
        .to_string();
        if matches!(method, "startChat" | "sendToChat") && ws.store.is_light(&id) {
            self.ws_mut()
                .flows
                .as_mut()
                .unwrap()
                .held
                .entry(id.clone())
                .or_default()
                .push((key, method.into(), args));
            self.hydrate(id, cx);
            return Ok(());
        }
        let chat = ws.store.get(&id);
        match method {
            "startChat" | "sendToChat" => {
                let input = Submission::from(required(&args, "text")?);
                let mut options = ws.flow_options(&id, cx);
                options.workflow_input = true;
                if let Some(m) = args.get("mission").filter(|v| !v.is_null()) {
                    options.mission = Some(m.clone())
                }
                let new = chat.is_none();
                if new {
                    if method != "startChat" {
                        return Err("That chat is no longer here.".into());
                    }
                    let settings: Settings = decode(args["settings"].clone())?;
                    let location: Option<domain::Location> = decode(args["location"].clone())?;
                    let conn = ws
                        .store
                        .meta
                        .fleet
                        .validate_selection(&settings, location.as_ref())?;
                    if let Some(e) = ws.reason(&conn.id) {
                        return Err(e);
                    }
                    input.validate(&settings)?;
                    let mut chat = Conversation::new(settings, location, millis());
                    chat.id = id.clone();
                    chat.title = args["title"].as_str().unwrap_or_default().into();
                    chat.extra.insert("titleStatus".into(), json!("fallback"));
                    self.ws_mut().store.insert(chat)?;
                    self.ws_mut()
                        .flows
                        .as_mut()
                        .unwrap()
                        .starting
                        .insert(id.clone());
                }
                let started = self.check_send(&id).and_then(|_| {
                    self.ws_mut()
                        .store
                        .start(&id, Some(input), options, millis())
                });
                let run = match started {
                    Ok(run) => run,
                    Err(e) => {
                        if new {
                            self.ws_mut().flows.as_mut().unwrap().starting.remove(&id);
                            self.ws_mut().store.remove(&id)?;
                        }
                        return Err(e);
                    }
                };
                let reply = run.chat.running().ok_or("Missing reply.")?.id.clone();
                self.start_send(run, false, w, cx);
                self.after_save(
                    w,
                    cx,
                    Box::new(move |s, r, _, cx| {
                        s.flow_result(key, r.map(|_| json!({"replyId":reply})), cx)
                    }),
                );
            }
            "steerChat" | "stopChat" => {
                let Some(reply) = chat.and_then(Conversation::running) else {
                    if method == "stopChat" {
                        self.flow_result(key, Ok(Value::Null), cx);
                        return Ok(());
                    }
                    return Err("Its reply has ended.".into());
                };
                let run = reply.run_id.clone().ok_or("Its reply has ended.")?;
                let conn = reply
                    .settings
                    .as_ref()
                    .and_then(|s| s.connection_id.clone())
                    .ok_or("Account unavailable.")?;
                if method == "steerChat" {
                    let text = required(&args, "text")?;
                    self.request("steer_run",json!({"connectionId":conn,"runId":run,"input":{"id":new_id(),"text":text}}),w,cx,move|s,r,_,cx|s.flow_result(key,r,cx));
                } else {
                    if !ws.local(&conn) {
                        let result = ws.link.send(studio_bridge::Command::Cancel(run.clone()));
                        if result.is_ok()
                            && let Some(task) = self.ws_mut().running.get_mut(&run)
                        {
                            task.stopping = true;
                        }
                        self.flow_result(key, result.map(|_| Value::Null), cx);
                    } else {
                        if let Some(task) = self.ws_mut().running.get_mut(&run) {
                            task.stopping = true;
                        }
                        self.request(
                            "cancel_run",
                            json!({"runId":run}),
                            w,
                            cx,
                            move |s, r, _, cx| {
                                if r.is_err()
                                    && let Some(task) = s.ws_mut().running.get_mut(&run)
                                {
                                    task.stopping = false;
                                }
                                s.flow_result(key, r, cx)
                            },
                        );
                    }
                }
            }
            "releaseChat" => {
                let close = args["closed"] == true;
                if let Some(f) = &mut self.ws_mut().flows {
                    *f.releases.entry(id.clone()).or_default() |= close;
                }
                self.finish_releases(&id, w, cx);
                self.flow_result(key, Ok(Value::Null), cx);
            }
            "switchAccount" => {
                let mut settings = chat.ok_or("That chat is no longer here.")?.settings.clone();
                let connection = required(&args, "connectionId")?;
                settings.connection_id = Some(connection.into());
                ws.store
                    .meta
                    .fleet
                    .validate_selection(&settings, chat.and_then(|c| c.location.as_ref()))?;
                if let Some(e) = ws.reason(connection) {
                    return Err(e);
                }
                self.ws_mut().store.edit(&id).unwrap().settings = settings;
                if self.ws().active == id {
                    self.update_hint(w, cx)
                }
                self.after_save(
                    w,
                    cx,
                    Box::new(move |s, r, _, cx| s.flow_result(key, r, cx)),
                );
            }
            _ => return Err("Unsupported workflow request.".into()),
        }
        Ok(())
    }
    fn refresh_flow_usage(
        &mut self,
        connection: String,
        provider: Provider,
        key: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.request(
            "read_usage",
            json!({"provider":provider,"connectionId":connection,"model":"","force":true}),
            w,
            cx,
            move |s, result, _, cx| {
                if let Ok(data) = &result
                    && s.ws().provider(&connection) == Some(provider)
                {
                    s.ws_mut().usage.insert(connection.clone(), data.clone());
                    let _ = s.ws().workflow_action(Action::Usage {
                        connection_id: connection,
                        snapshot: data.clone(),
                    });
                }
                if let Some(key) = key {
                    s.flow_result(key, result.map(|_| Value::Null), cx)
                }
            },
        )
    }
    pub(in crate::workspace) fn finish_releases(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        if ws.store.get(id).and_then(Conversation::running).is_some()
            || ws.store.queue(id).any(|q| !q.flag("held"))
        {
            return;
        }
        let Some(closed) = self
            .ws_mut()
            .flows
            .as_mut()
            .and_then(|f| f.releases.remove(id))
        else {
            return;
        };
        let Some(conn) = self
            .ws()
            .store
            .get(id)
            .and_then(|c| c.settings.connection_id.clone())
        else {
            return;
        };
        let mut args = json!({"connectionId":conn,"conversationId":id});
        if closed {
            args["closed"] = json!(true)
        }
        self.request("release_conversation", args, w, cx, |s, r, _, cx| {
            if let Err(e) = r {
                s.warn(e, cx)
            }
        });
    }
}
