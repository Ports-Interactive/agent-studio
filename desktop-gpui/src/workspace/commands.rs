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
        self.request_with_id(new_id(), method, args, w, cx, done)
    }
    pub(super) fn request_with_id(
        &mut self,
        id: String,
        method: &str,
        args: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Reply, &mut Window, &mut Context<Self>) + 'static,
    ) {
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
                                    if let Ok(state) = result {
                                        s.attach_login(&host, provider, &state, w, cx);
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
            if s.ws().statuses.get(&id) != Some(&status) {
                let ws = s.ws_mut();
                ws.statuses.insert(id.clone(),status);
                ws.balance.changed();
            }
            #[cfg(not(target_family="wasm"))]
            s.ws().advertise();
            if s.ws().authenticated(&id){
                if let Some(state)=s.ws().signing.get(&id)&&state["phase"]=="connected"{
                    s.ws_mut().signing.remove(&id);
                    if s.ws().panel.as_ref()==Some(&Panel::SignIn(id.clone())){s.dismiss_panel(w,cx);}
                }
                s.account_info(id,w,cx);
                s.reconcile_queues(w,cx);
                s.check_limits(w,cx);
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
            let original = self.ws().store.meta.fleet.connection(&id).cloned();
            self.query(
                "list_models",
                json!({"provider":provider,"connectionId":id}),
                w,
                cx,
                move |s, result, w, cx| {
                    if s.ws().store.meta.fleet.connection(&account) != original.as_ref()
                        || s.ws().provider(&account) != Some(provider)
                        || !s.ws().authenticated(&account)
                    {
                        return;
                    }
                    match result {
                        Ok(mut items) => {
                            if let Some(models) = items[provider.id()].as_array_mut() {
                                let list = domain::catalog::normalize(std::mem::take(models));
                                let selected = s.ws().connection() == account;
                                s.ws_mut().models.insert(account, list);
                                if selected {
                                    s.leave_unlisted_model(w, cx);
                                }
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
        if current
            || self.ws().page == Page::Connections
            || self.ws().agent_picker_open(cx)
            || self.ws().panel == Some(Panel::Usage)
        {
            self.poll_usage(self.ws().usage_settings(&id), false, None, w, cx);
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
            "studio-pc" => self.pc_snapshot(data, w, cx),
            "studio-background-work" => self.work_event(data, w, cx),
            "studio-peer-reply" => self.peer_event(data, w, cx),
            "studio-account-update" => self.live_usage(&self.ws().environment.clone(), data, w, cx),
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
                if let Some(target) = data.as_str().and_then(studio_alerts::Target::native) {
                    self.open_alert(target, w, cx);
                }
            }
            _ => {}
        }
    }
}
