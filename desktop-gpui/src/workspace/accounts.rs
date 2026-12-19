//! Apply account changes on the captured identity. Roll back only fields still
//! owned by a failed request, never a workspace snapshot.
use super::*;
use domain::accounts::{AccountEdit, Change};

#[derive(Default)]
pub(super) struct Accounts {
    pub(super) edit: Option<AccountEdit>,
    pub(super) color: &'static str,
    pub(super) rename_everywhere: bool,
    pub(super) removing: Option<String>,
    pub(super) link: Option<String>,
    pub(super) saving: bool,
    pub(super) error: Option<String>,
}

impl Workspace {
    pub(super) fn assign_colors(&mut self) {
        let meta = &self.store.meta;
        if meta.fleet.accounts.is_empty() && meta.list("accountColors").is_empty() {
            return;
        }
        let current = meta.extra.get("accountColors").unwrap_or(&Value::Null);
        match studio_relay::assign_account_colors(current, &json!(meta.fleet)) {
            Ok(colors) if colors != *current => {
                self.store
                    .meta_mut()
                    .extra
                    .insert("accountColors".into(), colors);
            }
            Err(e) => self.warning = Some(e.to_string()),
            _ => {}
        }
    }
    pub(super) fn setup_account(&mut self, panel: &Panel) {
        self.accounts.error = None;
        self.accounts.removing = None;
        self.accounts.link = None;
        self.accounts.edit = None;
        if let Panel::Account(id) = panel {
            match AccountEdit::new(&self.store.meta, id) {
                Ok(edit) => {
                    self.accounts.rename_everywhere = true;
                    self.accounts.color = edit.color;
                    self.accounts.edit = Some(edit);
                }
                Err(e) => self.accounts.error = Some(e),
            }
        }
    }
    pub(super) fn status_installed(&self, env: &str, p: Provider) -> bool {
        if env == self.environment
            && !cfg!(target_family = "wasm")
            && let Some(cli) = self.clis.get(&p)
        {
            return cli["path"].is_string();
        }
        self.store.meta.fleet.connections.iter().any(|c| {
            c.environment_id == env
                && self.provider(&c.id) == Some(p)
                && self.status(&c.id)["installed"] == true
        })
    }
    pub(super) fn editable_place(&self, env: &str, p: Provider) -> bool {
        let fleet = &self.store.meta.fleet;
        let Some(place) = fleet.environment(env) else {
            return false;
        };
        let host = fleet.host_of(env);
        let here = !cfg!(target_family = "wasm") && host == self.environment;
        if p == Provider::Gemini && (!here || place.platform != "windows") {
            return false;
        }
        (here
            || self.link.connected()
                && self
                    .link
                    .computers
                    .get(host)
                    .is_some_and(|peer| peer.accepts_sign_in()))
            && self.status_installed(env, p)
    }

    pub(super) fn account_ids(&self, id: &str) -> (&str, Option<&str>) {
        let f = &self.store.meta.fleet;
        let Some(c) = f.connection(id) else {
            return ("", None);
        };
        let color = self
            .store
            .meta
            .list("accountColors")
            .iter()
            .find(|item| item["accountId"] == c.account_id)
            .and_then(|v| v["color"].as_str());
        (&c.account_id, color)
    }
    #[cfg(not(target_family = "wasm"))]
    fn login_account(&self, env: &str, p: Provider, state: &Value) -> Option<String> {
        let f = &self.store.meta.fleet;
        let identity = state["account"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty() && state["auth"] == "ready");
        if let Some(identity) = identity
            && let Some(other) = f.connections.iter().find(|c| {
                let status = self.status(&c.id);
                c.environment_id != env
                    && self.provider(&c.id) == Some(p)
                    && status["auth"] == "ready"
                    && status["account"].as_str().map(str::trim) == Some(identity)
            })
        {
            return Some(other.account_id.clone());
        }
        let name = format!("{} CLI login", p.name());
        f.accounts
            .iter()
            .find(|a| {
                a.provider == p && a.name == name && f.account_connections(&a.id).next().is_none()
            })
            .map(|a| a.id.clone())
    }
    fn forget_connection(&mut self, id: &str) {
        self.balance.changed();
        self.statuses.remove(id);
        self.models.remove(id);
        self.signing.remove(id);
    }
    pub(super) fn account_busy(&self, id: &str) -> bool {
        self.running.values().any(|t| t.connection == id)
            || self.store.chats().any(|chat| {
                chat.running().is_some_and(|r| {
                    r.settings
                        .as_ref()
                        .unwrap_or(&chat.settings)
                        .connection_id
                        .as_deref()
                        == Some(id)
                })
            })
    }
}

impl Studio {
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn attach_login(
        &mut self,
        env: &str,
        p: Provider,
        state: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        if state["installed"] != true
            || ws
                .store
                .meta
                .fleet
                .connections
                .iter()
                .any(|c| c.environment_id == env && ws.provider(&c.id) == Some(p))
        {
            return;
        }
        let account = ws.login_account(env, p, state);
        let name = format!("{} CLI login", p.name());
        let Ok((change, id)) = Change::connect(
            self.ws_mut().store.meta_mut(),
            env,
            account.as_deref(),
            &name,
            p,
            true,
        ) else {
            return;
        };
        self.ws_mut().assign_colors();
        let here = env == self.ws().environment;
        self.after_save(
            w,
            cx,
            Box::new(move |s, result, w, cx| {
                if let Err(e) = result {
                    change.rollback(s.ws_mut().store.meta_mut());
                    return s.warn(e, cx);
                }
                if s.ws().provider(&id) != Some(p) {
                    return;
                }
                if s.ws().connection().is_empty()
                    && s.ws().selected().is_none()
                    && s.ws().settings().provider == p
                    && s.ws().location().is_none_or(|l| {
                        l.target()
                            == s.ws()
                                .store
                                .meta
                                .fleet
                                .connection(&id)
                                .map_or("", |c| &c.environment_id)
                    })
                    && here
                {
                    s.choose_account(&id, w, cx);
                }
                s.check_account(id, w, cx);
            }),
        )
    }
    pub(super) fn connect_account(
        &mut self,
        env: String,
        p: Provider,
        name: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        if ws.accounts.saving {
            return;
        }
        if !ws.editable_place(&env, p) {
            return self.account_error(
                "Install this CLI on the selected computer, then refresh Connections.".into(),
                cx,
            );
        }
        let account = ws.accounts.link.clone();
        let result = Change::connect(
            self.ws_mut().store.meta_mut(),
            &env,
            account.as_deref(),
            name,
            p,
            false,
        );
        let (change, id) = match result {
            Ok(items) => items,
            Err(e) => return self.account_error(e, cx),
        };
        self.ws_mut().assign_colors();
        self.persist_account(change,w,cx,move|s,w,cx|{
            let ws=s.ws();
            let Some(c)=ws.store.meta.fleet.connection(&id) else{return;};
            if c.environment_id!=env||ws.provider(&id)!=Some(p){return;}
            if ws.store.meta.fleet.lender(c).is_some(){
                s.check_account(id,w,cx);
                return;
            }
            if ws.local(&id){
               s.ws_mut().balance.changed();
               s.ws_mut().statuses.insert(id.clone(),json!({"id":p,"installed":true,"auth":"login","detail":"Sign in to connect this account."}));
            }
            s.sign_in(&id,w,cx);
        });
    }
    pub(super) fn edit_account(
        &mut self,
        connection: &str,
        name: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        if ws.accounts.saving || ws.accounts.removing.is_some() {
            return;
        }
        let Some(state) = ws
            .accounts
            .edit
            .as_ref()
            .filter(|a| a.connection == connection)
        else {
            return;
        };
        let result = state.apply(
            ws.store.meta_mut(),
            name,
            ws.accounts.color,
            ws.accounts.rename_everywhere,
            &domain::iso(millis()),
        );
        match result {
            Err(e) => self.account_error(e, cx),
            Ok(change) => {
                self.persist_account(change, w, cx, |s, _, cx| s.ws().workflow_catalog(cx))
            }
        }
    }
    pub(super) fn disconnect_account(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        if ws.accounts.saving || ws.accounts.removing.as_deref() != Some(id) {
            return;
        }
        let Some(c) = ws.store.meta.fleet.connection(id).cloned() else {
            return;
        };
        if !ws
            .accounts
            .edit
            .as_ref()
            .is_some_and(|a| a.account.id == c.account_id && a.here.iter().any(|v| v == id))
        {
            return self.account_error("This connection changed.".into(), cx);
        }
        if ws.account_busy(id) {
            return self.account_error("Finish the account’s running replies first.".into(), cx);
        }
        if ws.signing.get(id).is_some_and(|v| {
            matches!(
                v["phase"].as_str(),
                Some("starting" | "waiting" | "connected")
            )
        }) {
            return self.account_error("Finish or cancel sign-in first.".into(), cx);
        }
        let result = Change::disconnect(self.ws_mut().store.meta_mut(), &c);
        let change = match result {
            Ok(change) => change,
            Err(e) => return self.account_error(e, cx),
        };
        self.persist_account(change, w, cx, move |s, w, cx| {
            if s.ws().store.meta.fleet.connection(&c.id).is_some() {
                return;
            }
            s.ws_mut().forget_connection(&c.id);
            s.ws().workflow_catalog(cx);
            if s.ws().selected().is_none() && s.ws().connection() == c.id {
                if let Some(location) = s.ws().location() {
                    let settings = s.ws().settings_at_location(location);
                    s.update_settings(settings, false, w, cx);
                } else {
                    let mut settings = s.ws().settings().clone();
                    settings.connection_id = None;
                    s.update_settings(settings, false, w, cx);
                }
            }
        });
    }
    fn account_error(&mut self, error: String, cx: &mut Context<Self>) {
        self.ws_mut().accounts.error = Some(error);
        cx.notify();
    }
    fn persist_account(
        &mut self,
        change: Change,
        w: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let ws = self.ws_mut();
        let panel = ws.panel.clone();
        ws.accounts.saving = true;
        ws.accounts.error = None;
        self.after_save(
            w,
            cx,
            Box::new(move |s, r, w, cx| {
                let ws = s.ws_mut();
                ws.accounts.saving = false;
                let editing = panel.is_some() && ws.panel == panel;
                if let Err(e) = r {
                    change.rollback(ws.store.meta_mut());
                    if editing {
                        s.account_error(e, cx)
                    } else {
                        s.warn(e, cx);
                    }
                    return;
                }
                if editing {
                    s.dismiss_panel(w, cx);
                }
                done(s, w, cx);
                s.flush(w, cx);
                cx.notify()
            }),
        );
    }
}
