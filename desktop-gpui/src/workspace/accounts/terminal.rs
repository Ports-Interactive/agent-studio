//! The desktop grants permission after the selected connection is durable.
//! A paired Viewer can never offer, renew or revoke the local permission.
use super::*;
use studio_host::{Client, TerminalPermissions};

#[derive(Default, Clone)]
pub(super) struct Selection {
    loading: bool,
    before: Option<TerminalPermissions>,
    enabled: bool,
    permissions: TerminalPermissions,
}

impl Selection {
    pub(super) fn enabled(&self) -> bool {
        self.enabled
    }
    pub(super) fn loading(&self) -> bool {
        self.loading
    }
    fn value(&self) -> Option<TerminalPermissions> {
        self.enabled.then_some(self.permissions)
    }
}

impl Workspace {
    fn terminal_client(&self) -> Option<Client> {
        self.native
            .as_ref()
            .filter(|host| !host.server && host.client.terminal_login_supported())
            .map(|host| host.client.clone())
    }

    pub(in crate::workspace) fn can_add_terminal(&self, env: &str, provider: Provider) -> bool {
        let fleet = &self.store.meta.fleet;
        self.terminal_client().is_some()
            && if env == self.environment {
                fleet.offers_terminal(env, provider)
            } else {
                fleet.offers_distribution_terminal(&self.environment, env, provider)
            }
    }

    fn owns_terminal(&self, id: &str) -> bool {
        self.store.meta.fleet.connection(id).is_some_and(|c| {
            c.terminal_login()
                && (c.environment_id == self.environment
                    || domain::providers::managed_by(
                        &self.store.meta.fleet,
                        &self.environment,
                        &c.environment_id,
                    )
                    .is_some())
                && self.terminal_client().is_some()
        })
    }

    pub(super) fn terminal_busy(&self, id: &str) -> bool {
        self.owns_terminal(id)
            && (self.account_busy(id)
                || self.signing.get(id).is_some_and(|v| {
                    matches!(
                        v["phase"].as_str(),
                        Some("starting" | "waiting" | "connected")
                    )
                }))
    }

    pub(super) fn terminal_change(&self, id: &str, previous: Option<&str>) -> Option<Update> {
        let selected = &self.accounts.terminal;
        let current = selected.value();
        if !self.owns_terminal(id) {
            return None;
        }
        let connection = self.store.meta.fleet.connection(id)?;
        if selected.before == current
            && (current.is_none() || previous == Some(connection.account_id.as_str()))
        {
            return None;
        }
        Some(Update {
            client: self.terminal_client()?,
            id: id.into(),
            account: connection.account_id.clone(),
            provider: self.provider(id)?,
            permissions: current,
            distribution: domain::providers::managed_by(
                &self.store.meta.fleet,
                &self.environment,
                &connection.environment_id,
            )
            .map(|env| (env.id.clone(), env.string("distribution").to_owned())),
        })
    }
}

pub(super) struct Update {
    client: Client,
    id: String,
    account: String,
    provider: Provider,
    distribution: Option<(String, String)>,
    permissions: Option<TerminalPermissions>,
}

impl Update {
    pub(super) fn submit(self, s: &mut Studio, w: &mut Window, cx: &mut Context<Studio>) {
        let ws = s.ws_mut();
        ws.accounts.saving = true;
        let identity = ws.environment.clone();
        let Self {
            client,
            id,
            account,
            provider,
            distribution,
            permissions,
        } = self;
        let revoked = permissions.is_none();
        cx.spawn_in(w, async move |weak, app| {
            let request = id.clone();
            let owner = account.clone();
            let result = app
                .background_executor()
                .spawn(async move {
                    if let Some(place) = distribution {
                        client.set_distribution_permissions(
                            &request,
                            &owner,
                            provider.id(),
                            place,
                            permissions,
                        )
                    } else {
                        client.set_terminal_permissions(
                            &request,
                            &owner,
                            provider.id(),
                            permissions,
                        )
                    }
                })
                .await;
            let _ = weak.update_in(app, |s, w, cx| {
                if s.ws().environment != identity {
                    return;
                }
                let ws = s.ws_mut();
                ws.accounts.saving = false;
                if !ws.ready
                    || ws.sync.closing
                    || !ws.owns_terminal(&id)
                    || ws
                        .store
                        .meta
                        .fleet
                        .connection(&id)
                        .is_none_or(|c| c.account_id != account)
                {
                    cx.notify();
                    return;
                }
                ws.balance.changed();
                ws.statuses.remove(&id);
                ws.store.models.remove(&id);
                if let Err(error) = result {
                    s.warn(error, cx);
                } else if revoked {
                    // Permissions can change without a roster edit. Retire the
                    // existing login's meter but keep the user's draft pinned.
                    ws.usage.retire_login(&id);
                    s.prune_usage(cx);
                }
                s.check_account(id, w, cx);
                cx.notify()
            });
        })
        .detach();
    }
}

impl Studio {
    pub(in crate::workspace) fn read_terminal_permissions(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        if !ws.owns_terminal(id) {
            return;
        }
        let Some(client) = ws.terminal_client() else {
            return;
        };
        let generation = ws.accounts.generation;
        let id = id.to_owned();
        ws.accounts.terminal.loading = true;
        cx.spawn_in(w, async move |weak, app| {
            let request = id.clone();
            let result = app
                .background_executor()
                .spawn(async move { client.terminal_permissions(&request) })
                .await;
            let _ = weak.update_in(app, |s, _, cx| {
                let ws = s.ws_mut();
                if ws.accounts.generation != generation || ws.panel != Some(Panel::Account(id)) {
                    return;
                }
                ws.accounts.terminal = Selection::default();
                match result {
                    Ok(before) => {
                        ws.accounts.terminal = Selection {
                            loading: false,
                            before,
                            enabled: before.is_some(),
                            permissions: before.unwrap_or_default(),
                        }
                    }
                    Err(error) => ws.accounts.error = Some(error),
                }
                cx.notify()
            });
        })
        .detach();
    }

    pub(in crate::workspace) fn terminal_permissions_view(
        &self,
        id: Option<&str>,
        cx: &Context<Self>,
    ) -> Div {
        let ws = self.ws();
        let p = palette();
        let mut view = col().w_full().gap(zoom_px(4.));
        if id.is_some_and(|id| {
            !ws.owns_terminal(id)
                || !matches!(ws.panel.as_ref(),Some(Panel::Account(focus)) if focus==id)
        }) {
            return view.child(label(
                "Manage terminal permissions on this computer’s desktop.",
                12.,
                p.muted,
            ));
        }
        let selected = &ws.accounts.terminal;
        if selected.loading {
            return view.child(label("Reading permissions…", 12., p.muted));
        }
        let check =
            |id: &'static str, name: &'static str, enabled: bool, toggle: fn(&mut Selection)| {
                self.action(id, name, cx, move |s, _, cx| {
                    let ws = s.ws_mut();
                    if !ws.accounts.saving {
                        toggle(&mut ws.accounts.terminal);
                        cx.notify()
                    }
                })
                .w_full()
                .role(Role::CheckBox)
                .aria_toggled(if enabled {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .gap(zoom_px(8.))
                .min_h(control_px(30.))
                .child(icon(
                    if enabled { "check" } else { "square" },
                    16.,
                    if enabled { p.accent_text } else { p.muted },
                ))
                .child(label(name, 13., p.txt).flex_1())
            };
        let distro = matches!(ws.panel.as_ref(),Some(Panel::Add(_,env)) if env!=&ws.environment)
            || id
                .and_then(|id| ws.store.meta.fleet.connection(id))
                .is_some_and(|c| c.environment_id != ws.environment);
        view = view.child(check(
            "use-terminal-login",
            if distro {
                "Use this distribution’s terminal login"
            } else {
                "Use this computer’s terminal login"
            },
            selected.enabled,
            |s| {
                s.enabled = !s.enabled;
                if !s.enabled {
                    s.permissions = TerminalPermissions::default();
                }
            },
        ));
        if selected.enabled {
            view = view
                .child(label(
                    "The CLI can use its existing account and paid credits.",
                    12.,
                    p.muted,
                ))
                .child(check(
                    "allow-terminal-signin",
                    "Allow sign-in and account changes",
                    selected.permissions.account_changes,
                    |s| s.permissions.account_changes = !s.permissions.account_changes,
                ))
                .child(check(
                    "allow-terminal-tools",
                    "Allow plugin, skill and MCP changes",
                    selected.permissions.extension_changes,
                    |s| s.permissions.extension_changes = !s.permissions.extension_changes,
                ))
        }
        view
    }
}
