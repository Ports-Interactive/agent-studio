//! Only the owning desktop can grant file links. The web viewer and remote
//! computers must not offer a permission prompt for somebody else's profile.
use super::*;

impl Workspace {
    fn shared_directory(&self, id: &str) -> bool {
        self.local(id)
            && self.store.meta.fleet.connection(id).is_some_and(|c| {
                c.environment_id == self.environment
                    && !c.terminal_login()
                    && c.profile == "isolated"
                    && crate::contexts::shared_choice(c) == "computer"
            })
            && matches!(self.provider(id), Some(Provider::Codex | Provider::Claude))
    }
}

impl Studio {
    pub(in crate::workspace) fn sharing_notice(&self, id: &str, cx: &Context<Self>) -> Option<Div> {
        let ws = self.ws();
        let status = ws.status(id);
        let message = status["sharing"].as_str().filter(|s| !s.is_empty())?;
        if !ws.shared_directory(id) {
            return None;
        }
        let p = palette();
        let mut notice = col().w_full().gap(zoom_px(5.));
        #[cfg(windows)]
        if status["sharingPermission"] == true && ws.native.as_ref().is_some_and(|n| !n.server) {
            let text = if ws.provider(id) == Some(Provider::Claude) {
                "Windows needs permission to share settings.json and CLAUDE.md."
            } else {
                "Windows needs permission to share config.toml, AGENTS.md and AGENTS.override.md."
            };
            let target = id.to_owned();
            let mut info = row()
                .w_full()
                .gap(zoom_px(8.))
                .child(label(text, 12., p.orange).flex_1().min_w_0());
            if ws.accounts.asking_links.as_deref() == Some(id) {
                info = info.child(label("Asking Windows…", 12., p.muted));
            } else if ws.accounts.asking_links.is_none() {
                info = info.child(self.pill(
                    format!("allow-links-{id}"),
                    "Allow",
                    false,
                    cx,
                    move |s, w, cx| s.allow_shared_files(&target, w, cx),
                ));
            }
            notice = notice.child(info);
            if let Some((failed, reason)) = &ws.accounts.link_error
                && failed == id
            {
                notice = notice.child(
                    div()
                        .relative()
                        .w_full()
                        .child(label(reason.clone(), 12., p.orange))
                        .when_some(ws.inspect.as_ref(), |d, probe| {
                            d.child(probe.bounds(format!("sharing-error-{id}").into()))
                        }),
                );
            }
            return Some(notice);
        }
        #[cfg(not(windows))]
        let _ = cx;
        notice = notice.child(label(message.to_owned(), 12., p.orange));
        Some(notice)
    }

    #[cfg(windows)]
    fn allow_shared_files(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        if !ws.ready
            || ws.sync.closing
            || ws.accounts.asking_links.is_some()
            || !ws.shared_directory(id)
            || ws.status(id)["sharingPermission"] != true
        {
            return;
        }
        let Some(host) = ws.native.as_ref().filter(|v| !v.server) else {
            return;
        };
        let Some(connection) = ws.store.meta.fleet.connection(id).cloned() else {
            return;
        };
        let Some(provider) = ws.provider(id) else {
            return;
        };
        if ws.account_busy(id)
            || ws
                .signing
                .get(id)
                .is_some_and(|s| matches!(s["phase"].as_str(), Some("starting" | "waiting")))
        {
            self.ws_mut().accounts.link_error =
                Some((id.into(), "Wait for this account’s work to finish.".into()));
            cx.notify();
            return;
        }
        let client = host.client.clone();
        let id = id.to_owned();
        let account = connection.account_id.clone();
        let ws = self.ws_mut();
        ws.accounts.link_error = None;
        ws.accounts.asking_links = Some(id.clone());
        cx.spawn_in(w, async move |weak, app| {
            let requested = id.clone();
            let result = app
                .background_executor()
                .spawn(
                    async move { client.allow_shared_files(&requested, &account, provider.id()) },
                )
                .await;
            let _ = weak.update_in(app, |s, w, cx| {
                let ws = s.ws_mut();
                if ws.accounts.asking_links.as_deref() != Some(&id) {
                    return;
                }
                ws.accounts.asking_links = None;
                if ws.ready
                    && !ws.sync.closing
                    && ws.store.meta.fleet.connection(&id) == Some(&connection)
                    && ws.provider(&id) == Some(provider)
                    && ws.shared_directory(&id)
                {
                    match result {
                        Ok(()) => {
                            s.reset_catalog(cx);
                            s.check_account(id, w, cx);
                        }
                        Err(reason) => ws.accounts.link_error = Some((id, reason)),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
