use super::*;

impl Studio {
    pub(super) fn request(
        &mut self,
        method: &str,
        args: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Reply, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let id = new_id();
        #[cfg(not(target_family = "wasm"))]
        let here = args["connectionId"]
            .as_str()
            .map(|connection| self.ws().local(connection))
            .or_else(|| {
                args["environmentId"]
                    .as_str()
                    .map(|env| self.ws().store.meta.fleet.host_of(env) == self.ws().environment)
            })
            .unwrap_or(true);
        let ws = self.ws_mut();
        #[cfg(not(target_family = "wasm"))]
        let result = if here {
            ws.native
                .as_ref()
                .ok_or_else(|| "Host unavailable.".to_string())
                .and_then(|host| host.request(id.clone(), method, args))
        } else {
            ws.remote_request(id.clone(), method, args)
        };
        #[cfg(target_family = "wasm")]
        let result = ws.remote_request(id.clone(), method, args);
        match result {
            Ok(()) => {
                ws.calls.insert(id, Box::new(done));
            }
            Err(e) => done(self, Err(e), w, cx),
        }
    }
    pub(super) fn query(
        &mut self,
        method: &str,
        args: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Reply, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let scope = format!(
            "{}-{}-{}",
            method, args["connectionId"], args["environmentId"]
        );
        let stamp = new_id();
        self.ws_mut().requests.insert(scope.clone(), stamp.clone());
        self.request(method, args, w, cx, move |s, result, w, cx| {
            if s.ws().requests.get(&scope) != Some(&stamp) {
                return;
            }
            s.ws_mut().requests.remove(&scope);
            done(s, result, w, cx);
        });
    }
    pub(super) fn refresh_accounts(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.ws().ready {
            return;
        }
        let meta = self.ws().store.meta.clone();
        #[cfg(not(target_family = "wasm"))]
        if native::installed_verification().is_none() {
            let env = self.ws().environment.clone();
            self.query(
                "inspect_environment_clis",
                json!({"environmentId":env}),
                w,
                cx,
                move |s, result, w, cx| match result {
                    Ok(list) => {
                        for cli in list.as_array().into_iter().flatten() {
                            let Ok(provider) = decode::<Provider>(cli["id"].clone()) else {
                                continue;
                            };
                            s.ws_mut().clis.insert(provider, cli.clone());
                            if cli["path"].is_null()
                                || s.ws().store.meta.fleet.connections.iter().any(|c| {
                                    c.environment_id == env
                                        && s.ws().provider(&c.id) == Some(provider)
                                })
                            {
                                continue;
                            }
                            let host = env.clone();
                            s.request(
                                "detect_environment_login",
                                json!({"provider":provider,"environmentId":env}),
                                w,
                                cx,
                                move |s, result, w, cx| {
                                    if let Ok(state) = result
                                        && state["installed"] == true
                                        && state["auth"] == "ready"
                                        && !s.ws().store.meta.fleet.connections.iter().any(|c| {
                                            c.environment_id == host
                                                && s.ws().provider(&c.id) == Some(provider)
                                        })
                                    {
                                        let name = state["account"]
                                            .as_str()
                                            .filter(|n| !n.is_empty())
                                            .unwrap_or("CLI login")
                                            .to_owned();
                                        s.add_account(name, provider, true, w, cx);
                                    }
                                },
                            );
                        }
                    }
                    Err(e) => s.warn(e, cx),
                },
            );
            self.query("sign_ins", json!({}), w, cx, |s, result, w, cx| {
                if let Ok(items) = result {
                    for item in items.as_array().into_iter().flatten() {
                        s.sign_in_event(item.clone(), w, cx);
                    }
                }
            });
        }
        for c in &meta.fleet.connections {
            if self.ws().local(&c.id) {
                self.check_account(c.id.clone(), w, cx);
            } else if self.ws().authenticated(&c.id) {
                self.account_info(c.id.clone(), w, cx);
            }
        }
    }
    pub(super) fn check_account(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        let Some(provider) = self.ws().provider(&id) else {
            return;
        };
        self.query("detect_connection",json!({"provider":provider,"connectionId":id}),w,cx,move|s,result,w,cx|{
            if s.ws().provider(&id)!=Some(provider){return}
            let status=result.unwrap_or_else(|detail|json!({"id":provider,"installed":false,"checkFailed":true,"detail":detail,"auth":"unknown"}));
            s.ws_mut().statuses.insert(id.clone(),status);
            #[cfg(not(target_family="wasm"))]
            s.ws().advertise();
            if s.ws().authenticated(&id){
                if let Some(state)=s.ws().signing.get(&id)&&state["phase"]=="connected"{
                    s.ws_mut().signing.remove(&id);
                    if s.ws().panel.as_ref()==Some(&Panel::SignIn(id.clone())){s.dismiss_panel(w,cx);}
                }
                s.account_info(id,w,cx);
            }
        });
    }
    pub(super) fn account_info(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        let Some(provider) = self.ws().provider(&id) else {
            return;
        };
        if !self.ws().authenticated(&id) {
            return;
        }
        let current = self.ws().connection() == id;
        if current {
            let account = id.clone();
            self.query(
                "list_models",
                json!({"provider":provider,"connectionId":id}),
                w,
                cx,
                move |s, result, _, cx| {
                    if s.ws().provider(&account) != Some(provider)
                        || !s.ws().authenticated(&account)
                    {
                        return;
                    }
                    match result {
                        Ok(mut items) => {
                            if let Some(models) = items[provider.id()].as_array_mut() {
                                s.ws_mut().models.insert(account, std::mem::take(models));
                                s.ws().workflow_catalog(cx);
                            }
                        }
                        Err(e) => {
                            if s.ws().connection() == account {
                                s.warn(e, cx);
                            }
                        }
                    }
                },
            );
        }
        if current || self.ws().page == Page::Connections {
            let model = if current {
                self.ws().settings().model.clone()
            } else {
                String::new()
            };
            self.query(
                "read_usage",
                json!({"provider":provider,"connectionId":id,"model":model,"force":false}),
                w,
                cx,
                move |s, result, _, _| {
                    if let Ok(data) = result
                        && s.ws().provider(&id) == Some(provider)
                    {
                        let _ = s
                            .ws()
                            .workflow_action(studio_workflow::WorkflowAction::Usage {
                                connection_id: id.clone(),
                                snapshot: data.clone(),
                            });
                        s.ws_mut().usage.insert(id, data);
                    }
                },
            );
        }
    }
    pub(super) fn add_account(
        &mut self,
        name: String,
        provider: Provider,
        existing: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if name.trim().is_empty() {
            self.warn("Enter an account name.", cx);
            return;
        }
        let account_id = new_id();
        let id = new_id();
        let env = self.ws().environment.clone();
        let switch = !existing
            || self.ws().connection().is_empty() && self.ws().settings().provider == provider;
        let fleet = &mut self.ws_mut().store.meta_mut().fleet;
        if !fleet.environments.iter().any(|v| v.id == env) {
            self.warn("Computer unavailable.", cx);
            return;
        }
        let mut extra = domain::Fields::new();
        if !existing && provider != Provider::Gemini {
            extra.insert("sharedContext".into(), json!("none"));
        }
        fleet.accounts.push(domain::Account {
            id: account_id.clone(),
            provider,
            name: name.trim().to_owned(),
            purpose: "personal".into(),
            extra: domain::Fields::new(),
        });
        fleet.connections.push(domain::Connection {
            id: id.clone(),
            account_id,
            environment_id: env,
            profile: if existing { "existing" } else { "isolated" }.into(),
            extra,
        });
        if switch {
            self.choose_account(&id, w, cx);
        }
        if !existing {
            self.dismiss_panel(w, cx);
        }
        self.after_save(
            w,
            cx,
            Box::new(move |s, saved, w, cx| {
                if saved.is_err() {
                    return;
                }
                if existing {
                    s.check_account(id, w, cx);
                } else {
                    s.sign_in(&id, w, cx);
                }
            }),
        );
    }
    pub(super) fn sign_in(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(provider) = self.ws().provider(id) else {
            return;
        };
        let id = id.to_owned();
        self.ws_mut()
            .signing
            .insert(id.clone(), json!({"connectionId":id,"phase":"starting"}));
        self.show_panel(Panel::SignIn(id.clone()), w, cx);
        self.request(
            "open_sign_in",
            json!({"provider":provider,"connectionId":id}),
            w,
            cx,
            move |s, result, w, cx| match result {
                Ok(data) if !data.is_null() => s.sign_in_event(data, w, cx),
                Ok(_) => {
                    s.ws_mut().signing.remove(&id);
                    s.check_account(id, w, cx);
                }
                Err(e) => {
                    s.ws_mut().signing.remove(&id);
                    s.warn(e, cx);
                }
            },
        );
    }
    pub(super) fn sign_in_event(&mut self, state: Value, w: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = state["connectionId"].as_str().map(str::to_owned) else {
            return;
        };
        if self.ws().provider(&id).is_none() {
            return;
        }
        let phase = state["phase"].as_str().unwrap_or_default().to_owned();
        if self.ws().signing.get(&id).is_some_and(|prior| {
            prior["id"] == state["id"] && prior["phase"] != "waiting" && phase == "waiting"
        }) {
            return;
        }
        self.ws_mut().signing.insert(id.clone(), state);
        if phase == "connected" {
            self.check_account(id, w, cx);
        }
    }
    pub(super) fn host_event(
        &mut self,
        name: &str,
        data: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match name {
            "studio-workflow-call" => {
                if let Err(e) = self
                    .ws()
                    .workflow_action(studio_workflow::WorkflowAction::Tool(data))
                {
                    self.warn(e, cx)
                }
            }
            "studio-sign-in" => self.sign_in_event(data, w, cx),
            "studio-show-window" => {
                #[cfg(not(target_family = "wasm"))]
                if let Some(host) = &self.ws().native {
                    host.window.shell.show();
                }
                #[cfg(target_family = "wasm")]
                w.activate_window();
            }
            "studio-notification-open" => {
                if let Some(id) = data.as_str()
                    && self.ws().store.get(id).is_some()
                {
                    self.select_chat(id, w, cx);
                    w.activate_window();
                }
            }
            _ => {}
        }
    }
}
