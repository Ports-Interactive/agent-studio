//! Scoped optional notices and reset-credit attempts shared by the Usage
//! panel and Connections. No notices, replies or retry keys go into storage.
use super::*;
use quota::{ResetCredit, ResetReceipt};

pub(super) struct View {
    pub(super) token: String,
    pub(super) notices: Vec<String>,
}

pub(super) struct Account {
    host: String,
    owner: String,
    scope: String,
    pub(super) view: Option<View>,
    pub(super) reset: ResetCredit,
    pub(super) refreshing: usize,
    refresh_token: String,
}
impl Account {
    fn new(ws: &Workspace, id: &str) -> Option<Self> {
        let (host, owner) = ws.usage_identity(id)?;
        Some(Self {
            host: host.to_owned(),
            owner: owner.to_owned(),
            scope: ws.usage.stamp.clone(),
            view: None,
            reset: ResetCredit::default(),
            refreshing: 0,
            refresh_token: String::new(),
        })
    }
    fn matches(&self, ws: &Workspace, id: &str) -> bool {
        self.scope == ws.usage.stamp
            && ws.provider(id) == Some(Provider::Codex)
            && ws.usage_identity(id) == Some((&self.host, &self.owner))
    }
    fn visible(&self, token: &str) -> bool {
        self.view.as_ref().is_some_and(|v| v.token == token)
    }
    fn update(&mut self, token: &str, notices: Vec<String>) -> bool {
        let Some(view) = self.view.as_mut().filter(|v| v.token == token) else {
            return false;
        };
        view.notices = notices;
        true
    }
    fn unmount(&mut self) -> bool {
        self.view = None;
        self.reset.pending() || self.reset.retry() || self.refreshing > 0
    }
    pub(super) fn enabled(&self, snap: Option<&UsageSnapshot>) -> bool {
        self.view.is_some()
            && !self.reset.pending()
            && self.refreshing == 0
            && self.reset.eligible(snap)
    }
}

impl Workspace {
    fn account_visible(&self, id: &str) -> bool {
        self.ready
            && !self.sync.closing
            && (self.page == Page::Connections
                || (self.connection() == id
                    && matches!(
                        self.panel,
                        Some(Panel::Usage | Panel::ResetCredit { usage: true, .. })
                    )))
    }
    fn can_query_account(&self, id: &str) -> bool {
        #[cfg(not(target_family = "wasm"))]
        if native::installed_verification().is_some()
            || (self.local(id) && self.recovery.disconnected())
        {
            return false;
        }
        self.account_visible(id)
            && (self.page == Page::Connections || self.usage_error(self.settings()).is_none())
            && self.provider(id) == Some(Provider::Codex)
            && self.authenticated(id)
            && self.send_route_ready(id)
    }
    pub(super) fn account_view(&self, id: &str) -> Option<&Account> {
        self.usage.accounts.get(id).filter(|a| a.matches(self, id))
    }
    fn credit_reading(&self, id: &str, usage: bool) -> Option<UsageSnapshot> {
        let mut settings = self.usage_settings(id);
        if !usage {
            settings.model.clear();
        }
        self.reading(&settings)
    }
    pub(super) fn credit_available(&self, id: &str, token: &str, usage: bool) -> bool {
        self.can_query_account(id)
            && if usage {
                self.connection() == id
            } else {
                self.page == Page::Connections
            }
            && self.account_view(id).is_some_and(|a| {
                a.visible(token) && a.enabled(self.credit_reading(id, usage).as_ref())
            })
    }
    pub(in crate::workspace) fn resetting(&self) -> bool {
        if let Some(Panel::ResetCredit { id, token, .. }) = &self.panel {
            self.can_query_account(id)
                && self
                    .account_view(id)
                    .is_some_and(|a| a.visible(token) && a.reset.pending())
        } else {
            false
        }
    }
    pub(super) fn control_probe(&self, snap: Option<&UsageSnapshot>) -> Value {
        let account = self.account_view(self.connection());
        json!({
            "notices":account.and_then(|a|a.view.as_ref()).map_or(0,|v|v.notices.len()),
            "retry":account.is_some_and(|a|a.reset.retry()),
            "pending":account.is_some_and(|a|a.reset.pending() || a.refreshing>0),
            "result":account.is_some_and(|a|a.reset.message().is_some() && !a.reset.retry()),
            "eligible":quota::can_reset_usage(snap),
        })
    }
}

impl Studio {
    pub(in crate::workspace) fn sync_account_controls(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ws_mut().inspect_spend();
        let ws = self.ws();
        let mounted = ws.ready
            && !ws.sync.closing
            && (ws.page == Page::Connections
                || matches!(ws.panel, Some(Panel::Usage | Panel::ResetCredit { .. })));
        if !mounted && ws.usage.accounts.values().all(|a| a.view.is_none()) {
            return;
        }
        // Closing a panel drops notices. Keep an uncertain or ongoing
        // operation with the same account until its outcome is known.
        let mut accounts = std::mem::take(&mut self.ws_mut().usage.accounts);
        let ws = self.ws();
        accounts.retain(|id, a| a.matches(ws, id) && (ws.can_query_account(id) || a.unmount()));
        let mut requests = Vec::new();
        if mounted {
            for c in &ws.store.meta.fleet.connections {
                let id = &c.id;
                if !ws.can_query_account(id) {
                    continue;
                }
                if !accounts.contains_key(id)
                    && let Some(entry) = Account::new(ws, id)
                {
                    accounts.insert(id.clone(), entry);
                }
                let Some(entry) = accounts.get_mut(id) else {
                    continue;
                };
                if entry.view.is_some() {
                    continue;
                }
                let token = new_id();
                entry.view = Some(View {
                    token: token.clone(),
                    notices: Vec::new(),
                });
                requests.push((id.clone(), token));
            }
        }
        self.ws_mut().usage.accounts = accounts;
        for (id, token) in requests {
            self.request(
                "manage_account",
                json!({"connectionId":id,"input":{"action":"workspaceMessages"}}),
                w,
                cx,
                move |s, r, _, cx| {
                    if let Ok(body) = r
                        && s.ws().can_query_account(&id)
                        && s.ws().account_view(&id).is_some()
                        && s.ws_mut()
                            .usage
                            .accounts
                            .get_mut(&id)
                            .is_some_and(|a| a.update(&token, quota::workspace_notices(body)))
                    {
                        cx.notify();
                    }
                },
            );
        }
        if let Some(Panel::ResetCredit { id, token, usage }) = &self.ws().panel
            && !self.ws().resetting()
            && !self.ws().credit_available(id, token, *usage)
        {
            self.dismiss_panel(w, cx);
        }
    }

    pub(super) fn confirm_credit(
        &mut self,
        expected: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Panel::ResetCredit { id, token, usage }) = self.ws().panel.clone() else {
            return;
        };
        if token != expected || !self.ws().credit_available(&id, &token, usage) {
            return;
        }
        let snap = self.ws().credit_reading(&id, usage);
        let ticket = new_id();
        let Some(input) = self
            .ws_mut()
            .usage
            .accounts
            .get_mut(&id)
            .and_then(|a| a.reset.confirmed(snap.as_ref(), ticket.clone()))
        else {
            return;
        };
        self.request_with_id(
            ticket.clone(),
            "manage_account",
            json!({"connectionId":id,"input":input}),
            w,
            cx,
            move |s, result, w, cx| {
                if s.ws().account_view(&id).is_none() {
                    return;
                }
                let Some(receipt) = s
                    .ws_mut()
                    .usage
                    .accounts
                    .get_mut(&id)
                    .and_then(|a| a.reset.receive(&ticket, result))
                else {
                    return;
                };
                if matches!(&s.ws().panel,Some(Panel::ResetCredit{token:t,..}) if *t==token) {
                    s.dismiss_panel(w, cx);
                }
                if receipt == ResetReceipt::RefreshLimits {
                    s.refresh_after_credit(&id, w, cx);
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    fn refresh_after_credit(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let settings = self.ws().usage_settings(id);
        let mut targets = vec![settings.clone()];
        if !settings.model.is_empty() {
            targets.push(Settings {
                model: String::new(),
                ..settings
            });
        }
        let Some(account) = self.ws_mut().usage.accounts.get_mut(id) else {
            return;
        };
        account.refreshing = targets.len();
        let token = new_id();
        account.refresh_token = token.clone();
        for settings in targets {
            let id = id.to_owned();
            // An in-flight forced read could still predate this reset. Its
            // callbacks all need a fresh answer from the same account.
            if let Some(pending) = self.ws_mut().usage.current(&usage_key(&settings)) {
                pending.again = true;
            }
            let token = token.clone();
            self.poll_usage(
                settings,
                true,
                Some(Box::new(move |s, _, _, cx| {
                    if let Some(account) = s.ws_mut().usage.accounts.get_mut(&id)
                        && account.refresh_token == token
                    {
                        account.refreshing = account.refreshing.saturating_sub(1);
                        cx.notify();
                    }
                })),
                w,
                cx,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Account, LimitWindow, Provider, ResetCredit, UsageSnapshot, View};
    use serde_json::json;

    fn entry(token: &str) -> Account {
        Account {
            host: "pc".into(),
            owner: "codex".into(),
            scope: "workspace".into(),
            view: Some(View {
                token: token.to_owned(),
                notices: vec![],
            }),
            reset: ResetCredit::default(),
            refreshing: 0,
            refresh_token: String::new(),
        }
    }

    #[test]
    fn retiring_and_remounting_rejects_late_workspace_notices() {
        let mut account = entry("current");
        assert!(account.update("current", vec!["shown".into()]));
        assert!(!account.update("old", vec!["retired".into()]));
        assert_eq!(account.view.as_ref().unwrap().notices, ["shown"]);
        assert!(!account.unmount());
        assert!(!account.update("current", vec!["hidden".into()]));
    }

    #[test]
    fn closing_preserves_an_unconfirmed_request_but_another_login_cannot_finish_it() {
        let snap = UsageSnapshot {
            provider: Provider::Codex,
            credits: Some(json!({"kind":"codex","resetCredits":1})),
            windows: vec![LimitWindow {
                bucket: "codex".into(),
                window_minutes: Some(10080),
                used_percent: Some(95.),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut account = entry("one");
        let args = account
            .reset
            .confirmed(Some(&snap), "ticket".into())
            .unwrap();
        assert!(account.unmount());
        let mut other = entry("two");
        assert!(
            other
                .reset
                .receive("ticket", Ok(json!({"outcome":"alreadyRedeemed"})))
                .is_none()
        );
        assert!(!other.reset.retry());
        assert!(
            account
                .reset
                .receive("ticket", Err("Disconnected".into()))
                .is_some()
        );
        assert!(account.unmount());
        assert!(!account.enabled(Some(&snap)));
        account.view = other.view;
        assert!(account.enabled(None));
        assert_eq!(
            account.reset.confirmed(None, "new-ticket".into()),
            Some(args)
        );
        assert!(!account.enabled(Some(&snap)));
    }
}
