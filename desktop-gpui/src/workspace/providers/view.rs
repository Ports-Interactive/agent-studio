use super::*;

impl Workspace {
    pub(super) fn distribution_state(&self, env: &Environment) -> Option<&'static str> {
        managed_by(&self.store.meta.fleet, &self.environment, &env.id)?;
        if cfg!(target_family = "wasm") {
            return None;
        }
        if self.clis.warning.is_some() {
            return Some("WSL state unavailable");
        }
        Some(match &self.clis.discovery {
            None => "Checking WSL…",
            Some(found) => match found.state(env).map(|d| d.running) {
                None => "Not detected in Windows",
                Some(None) => "WSL state unavailable",
                Some(Some(true)) => "WSL running",
                Some(Some(false)) => "WSL stopped",
            },
        })
    }

    pub(in crate::workspace) fn inventory_place(&self, env: &Environment) -> Div {
        let f = &self.store.meta.fleet;
        let p = palette();
        let mut status = self.distribution_state(env);
        if status.is_none() {
            status = if self.local_inventory(env) {
                Some("This computer")
            } else if self.link.connected()
                && self
                    .link
                    .computers
                    .get(f.host_of(&env.id))
                    .is_some_and(|c| c.online)
            {
                Some("Online")
            } else {
                Some("Offline")
            };
        }
        let warning = (env.id == self.environment)
            .then_some(self.clis.warning.as_ref())
            .flatten();
        let error = self.catalog(env).and_then(|v| v.error.as_ref());
        col()
            .gap(zoom_px(6.))
            .w_full()
            .child(
                row()
                    .w_full()
                    .gap(zoom_px(8.))
                    .child(icon(
                        if env.platform == "wsl" {
                            "terminal"
                        } else {
                            "laptop"
                        },
                        16.,
                        p.sub,
                    ))
                    .child(
                        title(
                            domain::accounts::display_name(f, env).to_owned(),
                            16.,
                            p.txt,
                        )
                        .min_w_0()
                        .truncate(),
                    )
                    .when_some(status, |d, s| d.child(label(s, 11.5, p.muted).flex_none())),
            )
            .when_some(warning, |d, v| d.child(label(v.clone(), 12., p.alert)))
            .when_some(error, |d, v| d.child(label(v.clone(), 12., p.alert)))
    }

    pub(in crate::workspace) fn inventory_label<'a>(
        &'a self,
        env: &Environment,
        provider: Provider,
        ids: &[&String],
    ) -> Option<(&'static str, Option<&'a str>)> {
        if !self.local_inventory(env) && ids.is_empty() {
            return None;
        }
        if env.platform == "wsl"
            && provider == Provider::Gemini
            && !env.string("discoveredOn").is_empty()
        {
            return Some(("Not supported in WSL.", None));
        }
        if let Some(catalog) = self.catalog(env) {
            return Some((
                catalog.label(provider),
                catalog.entry(provider).and_then(|c| c.path.as_deref()),
            ));
        }
        let installed = if ids.iter().any(|id| self.status(id)["installed"] == true) {
            "Installed"
        } else if ids.iter().any(|id| self.confirmed_missing(id)) {
            "Not installed"
        } else if self.local_inventory(env) {
            "Checking installation…"
        } else {
            "Installation unknown"
        };
        Some((installed, None))
    }

    pub(in crate::workspace) fn confirmed_missing(&self, id: &str) -> bool {
        // The relay's 1.x presence schema has no checkFailed. An offline host or
        // a failed remote check therefore cannot prove an executable is missing.
        let status = self.status(id);
        self.local(id) && status["installed"] == false && status["checkFailed"] != true
    }
}

#[cfg(not(target_family = "wasm"))]
impl Studio {
    pub(in crate::workspace) fn install_row(
        &self,
        env: &Environment,
        provider: Provider,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let ws = self.ws();
        let label = match provider {
            Provider::Claude => "Install Claude Code",
            Provider::Codex => "Install Codex",
            Provider::Gemini => return None,
        };
        let record = ws
            .clis
            .installs
            .get(&(env.id.clone(), provider))
            .filter(|entry| entry.place == *env);
        let busy = record.is_some_and(|entry| entry.error.is_none());
        let enabled = ws.can_install(env, provider);
        let error = record.and_then(|entry| entry.error.as_ref());
        if !(enabled || busy || error.is_some()) {
            return None;
        }
        let target = env.clone();
        Some(
            col()
                .gap(zoom_px(6.))
                .items_start()
                .when_some(error, |d, e| {
                    d.child(crate::label(e.clone(), 12., palette().alert))
                })
                .when(busy, |d| {
                    d.child(
                        row()
                            .gap(zoom_px(7.))
                            .h(control_px(32.))
                            .child(spinning(self.motion, palette().muted).size(control_px(13.)))
                            .child(crate::label("Installing…", 12., palette().muted)),
                    )
                })
                .when(enabled, |d| {
                    d.child(self.pill(
                        format!("install-{}-{}", provider.id(), env.id),
                        label,
                        false,
                        cx,
                        move |s, w, cx| {
                            s.install_provider(target.clone(), provider, w, cx);
                        },
                    ))
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Catalog, Cli, Provider};
    #[test]
    fn pending_and_failed_inspections_do_not_misreport_a_missing_cli() {
        let mut item = Catalog {
            place: serde_json::from_value(
                serde_json::json!({"id":"linux","name":"WSL","computerId":"test","platform":"wsl"}),
            )
            .unwrap(),
            entries: Vec::new(),
            error: None,
            checking: true,
        };
        assert_eq!(item.label(Provider::Codex), "Checking installation…");
        item.entries.push(Cli {
            id: Provider::Codex,
            path: Some("/bin/codex".into()),
        });
        assert_eq!(item.label(Provider::Codex), "Updating…");
        item.checking = false;
        assert_eq!(item.label(Provider::Codex), "Installed");
        item.error = Some("Unavailable".into());
        assert_eq!(item.label(Provider::Codex), "Last check");
        assert_eq!(item.label(Provider::Claude), "Installation unknown");
        item.error = None;
        item.entries[0].path = None;
        assert_eq!(item.label(Provider::Codex), "Not installed");
    }
}
