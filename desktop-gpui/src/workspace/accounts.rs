//! Apply account changes on the captured identity. Roll back only fields still
//! owned by a failed request, never a workspace snapshot.
use super::*;
use domain::accounts::{AccountEdit, Change};
mod created;
mod defaults;
mod grouping;
mod sharing;
#[cfg(not(target_family = "wasm"))]
mod terminal;
#[cfg(not(target_family = "wasm"))]
mod transfer;

#[derive(Default)]
pub(super) struct Accounts {
    pub(super) edit: Option<AccountEdit>,
    pub(super) color: &'static str,
    pub(super) rename_everywhere: bool,
    pub(super) removing: Option<String>,
    pub(super) link: Option<String>,
    pub(super) unassigned_open: bool,
    group: Option<grouping::Selection>,
    #[cfg(windows)]
    asking_links: Option<String>,
    #[cfg(windows)]
    link_error: Option<(String, String)>,
    #[cfg(not(target_family = "wasm"))]
    terminal: terminal::Selection,
    #[cfg(not(target_family = "wasm"))]
    transfers: transfer::Transfers,
    generation: u64,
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
        self.accounts.generation = self.accounts.generation.wrapping_add(1);
        self.accounts.edit = None;
        self.accounts.group = None;
        #[cfg(not(target_family = "wasm"))]
        {
            self.accounts.terminal = terminal::Selection::default();
        }
        let opening = match panel {
            Panel::Account(id) => AccountEdit::new(&self.store.meta, id),
            Panel::Detached(id) => AccountEdit::unassigned(&self.store.meta, id),
            _ => return,
        };
        match opening {
            Ok(edit) => {
                self.accounts.rename_everywhere =
                    edit.rename_together(|id| self.status(self.login_target(id)));
                self.accounts.color = edit.color;
                self.accounts.edit = Some(edit);
            }
            Err(error) => self.accounts.error = Some(error),
        }
    }
    pub(super) fn can_disconnect(&self, id: &str) -> bool {
        let fleet = &self.store.meta.fleet;
        let Some(c) = fleet.connection(id) else {
            return false;
        };
        self.local(id)
            || self.link.connected()
                && self
                    .link
                    .computers
                    .get(fleet.host_of(&c.environment_id))
                    .is_some_and(|host| host.features.iter().any(|s| s == "signIn"))
    }

    pub(super) fn connect_targets(&self, edit: &AccountEdit) -> Vec<(String, String)> {
        let f = &self.store.meta.fleet;
        let mut shown: HashSet<_> = f
            .account_connections(&edit.account.id)
            .filter_map(|c| f.environment(&c.environment_id))
            .map(domain::accounts::display_id)
            .collect();
        let mut targets = Vec::new();
        // When grouped, the local installation is the first choice.
        for local in [true, false] {
            for env in &f.environments {
                if self.local_inventory(env) != local
                    || !self.editable_place(&env.id, edit.account.provider)
                    || !shown.insert(domain::accounts::display_id(env))
                {
                    continue;
                }
                targets.push((
                    env.id.clone(),
                    domain::accounts::display_name(f, env).to_owned(),
                ));
            }
        }
        targets
    }
    pub(super) fn editable_place(&self, env: &str, p: Provider) -> bool {
        let fleet = &self.store.meta.fleet;
        let Some(place) = fleet.environment(env) else {
            return false;
        };
        let host = fleet.host_of(env);
        let here = !cfg!(target_family = "wasm") && host == self.environment;
        if !here && !place.string("discoveredOn").is_empty() {
            return false;
        }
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
    pub(super) fn forget_connection(&mut self, id: &str) {
        self.balance.changed();
        self.statuses.remove(id);
        self.usage.retire_login(id);
        self.store.models.remove(id);
        self.forget_login(id);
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
        #[cfg(not(target_family = "wasm"))]
        let terminal = ws.accounts.terminal.enabled();
        #[cfg(target_family = "wasm")]
        let terminal = false;
        #[cfg(not(target_family = "wasm"))]
        if terminal && !ws.can_add_terminal(&env, p) {
            return self.account_error("This terminal login is unavailable.".into(), cx);
        }
        let host = ws.environment.clone();
        let meta = self.ws_mut().store.meta_mut();
        let result = if terminal && env != host {
            Change::connect_distribution_terminal(meta, &host, &env, account.as_deref(), name, p)
        } else if terminal {
            Change::connect_terminal(meta, &env, account.as_deref(), name, p)
        } else {
            Change::connect(meta, &env, account.as_deref(), name, p, false)
        };
        let (change, id) = match result {
            Ok(items) => items,
            Err(e) => return self.account_error(e, cx),
        };
        // Do not start a login if a concurrent save reassigned this ID.
        let added = meta.fleet.connection(&id).cloned();
        self.ws_mut().assign_colors();
        #[cfg(not(target_family = "wasm"))]
        let approval = self.ws().terminal_change(&id, None);
        self.persist_account(change, w, cx, move |s, w, cx| {
            let ws = s.ws();
            let Some(c) = ws.store.meta.fleet.connection(&id) else {
                return;
            };
            if added.as_ref() != Some(c) || c.environment_id != env || ws.provider(&id) != Some(p) {
                return;
            }
            if terminal {
                #[cfg(not(target_family = "wasm"))]
                if let Some(update) = approval {
                    update.submit(s, w, cx);
                }
                return;
            }
            if ws.store.meta.fleet.lender(c).is_some() {
                s.check_account(id, w, cx);
                return;
            }
            if ws.local(&id) {
                let status = json!({
                    "id":p, "installed":true, "auth":"login",
                    "detail":"Sign in to connect this account."
                });
                s.ws_mut().balance.changed();
                s.ws_mut().statuses.insert(id.clone(), status);
            } else if created::unreported(c, ws.status(&id), ws.link.computers.get(&env))
                && ws.editable_place(&env, p)
            {
                // Only this post-save callback owns the newly created login.
                // Discard the placeholder and wait for actual remote status.
                s.ws_mut().statuses.remove(&id);
            }
            s.sign_in(&id, w, cx);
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
        #[cfg(not(target_family = "wasm"))]
        let previous = state.account.id.clone();
        #[cfg(not(target_family = "wasm"))]
        if ws.accounts.terminal.loading() {
            return self.account_error("Wait for terminal permissions.".into(), cx);
        }
        #[cfg(not(target_family = "wasm"))]
        if ws.terminal_busy(connection) {
            return self.account_error(
                "Finish the terminal account’s active work first.".into(),
                cx,
            );
        }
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
                #[cfg(not(target_family = "wasm"))]
                let approval = self.ws().terminal_change(connection, Some(&previous));
                self.persist_account(change, w, cx, move |s, _w, cx| {
                    s.ws().workflow_catalog(cx);
                    #[cfg(not(target_family = "wasm"))]
                    if let Some(update) = approval {
                        update.submit(s, _w, cx);
                    }
                })
            }
        }
    }
    pub(super) fn remove_account_label(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        let Some(Panel::Detached(id)) = &ws.panel else {
            return;
        };
        let Some(edit) = ws
            .accounts
            .edit
            .as_ref()
            .filter(|e| e.account.id == *id && !ws.accounts.saving)
        else {
            return;
        };
        match edit.remove_label(ws.store.meta_mut()) {
            Ok(change) => {
                self.persist_account(change, w, cx, |s, _, cx| s.ws().workflow_catalog(cx))
            }
            Err(error) => self.account_error(error, cx),
        }
    }
    pub(super) fn reconnect_label(&mut self, env: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        let Some(edit) = ws.accounts.edit.as_ref().filter(|_| !ws.accounts.saving) else {
            return;
        };
        if let Err(error) = edit.check(&ws.store.meta) {
            return self.account_error(error, cx);
        }
        if !ws.connect_targets(edit).iter().any(|(id, _)| id == env) {
            return self.account_error("Refresh Connections.".into(), cx);
        }
        let account = edit.account.clone();
        self.show_panel(Panel::Add(account.provider, env.to_owned()), w, cx);
        self.ws_mut().accounts.link = Some(account.id);
        self.overlay_focus.focus(w, cx);
    }
    pub(super) fn disconnect_account(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        if ws.accounts.saving || ws.accounts.removing.as_deref() != Some(id) {
            return;
        }
        let Some(c) = ws.store.meta.fleet.connection(id).cloned() else {
            return;
        };
        let Some(edit) = ws
            .accounts
            .edit
            .as_ref()
            .filter(|a| a.account.id == c.account_id && a.here.iter().any(|v| v == id))
        else {
            return self.account_error("This connection changed.".into(), cx);
        };
        if let Err(error) = edit.check(&ws.store.meta) {
            return self.account_error(error, cx);
        }
        if !ws.can_disconnect(id) {
            return self.account_error("Manage this connection on its computer.".into(), cx);
        }
        let fleet = &ws.store.meta.fleet;
        if fleet.connections.iter().any(|v| {
            v.extra
                .get("sharedContextConnectionId")
                .is_some_and(|source| source == id)
        }) {
            return self.account_error(
                "Choose a new source for accounts sharing this context first.".into(),
                cx,
            );
        }
        if fleet
            .connections
            .iter()
            .any(|v| fleet.login_owner(v).id == id && v.id != id && ws.account_busy(&v.id))
        {
            return self.account_error(
                "Finish the running replies using this login first.".into(),
                cx,
            );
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
            // A failed save rolls back with the account's readings intact.
            s.prune_usage(cx);
            s.ws().workflow_catalog(cx);
            if s.ws().selected().is_none() && s.ws().connection() == c.id {
                // An unsent draft is pinned to its original login. Even a
                // newly connected profile under the same name is different.
                let key = s.ws().key();
                if s.ws().scratch_draft(&key).is_some()
                    || s.ws().uploads.get(&key).is_some_and(|n| *n > 0)
                    || !s.compose.read(cx).value().is_empty()
                    || s.compose.read(cx).is_composing()
                {
                    s.ws_mut().pin_balance();
                    return;
                }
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
        let generation = ws.accounts.generation;
        ws.accounts.saving = true;
        ws.accounts.error = None;
        self.after_save(
            w,
            cx,
            Box::new(move |s, r, w, cx| {
                let ws = s.ws_mut();
                ws.accounts.saving = false;
                let editing =
                    panel.is_some() && ws.panel == panel && ws.accounts.generation == generation;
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
