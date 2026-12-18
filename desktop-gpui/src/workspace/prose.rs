//! One request channel per verified session. Render callbacks only enqueue
//! typed requests. Hosts validate the execution context again before launch.
use super::*;
use crate::prose::{self, Console, Request};

impl Workspace {
    fn allow_rich_services(&self) -> bool {
        if !self.ready || self.inspect.is_some() || self.sync.closing {
            return false;
        }
        #[cfg(not(target_family = "wasm"))]
        {
            self.native.is_some()
                && native::installed_verification().is_none()
                && std::env::var_os("STUDIO_GPUI_TEST_CLI_DIR").is_none()
        }
        #[cfg(target_family = "wasm")]
        {
            self.link.connected()
        }
    }
    pub(super) fn console(&self, chat: &Conversation) -> Console {
        let local = (!cfg!(target_family = "wasm") && self.allow_rich_services())
            .then_some(self.environment.as_str());
        Console::for_chat(&self.store.meta.fleet, local, chat)
    }
}

impl Studio {
    pub(super) fn install_prose(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (tx, rx) = async_channel::unbounded();
        prose::install(cx, tx);
        if let Some(p) = self.ws().inspect.clone() {
            prose::inspect(cx, move |name| p.bounds(name.into()).into_any_element());
        }
        prose::site_icons(self.ws().allow_rich_services(), cx);
        let session = self.ws().instance.clone();
        cx.spawn_in(w, async move |weak, app| {
            while let Ok(request) = rx.recv().await {
                let keep = weak.update_in(app, |s, w, cx| {
                    if s.ws().instance != session || !s.ws().ready {
                        return false;
                    }
                    s.prose_request(request, w, cx);
                    true
                });
                if !matches!(keep, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
    }
    fn prose_request(&mut self, request: Request, w: &mut Window, cx: &mut Context<Self>) {
        match request {
            Request::SiteIcon { origin, reply } => {
                if !self.ws().allow_rich_services() {
                    let _ = reply.try_send(None);
                    return;
                }
                #[cfg(not(target_family = "wasm"))]
                self.request(
                    "site_icon",
                    json!({"origin":origin}),
                    w,
                    cx,
                    move |_, data, _, _| {
                        let _ =
                            reply.try_send(data.ok().and_then(|v| v.as_str().map(str::to_owned)));
                    },
                );
                #[cfg(target_family = "wasm")]
                {
                    let Some(relay) = self.ws().verified_relay() else {
                        let _ = reply.try_send(None);
                        return;
                    };
                    wasm_bindgen_futures::spawn_local(async move {
                        let icon = relay.site_icon(&origin).await.ok().flatten();
                        let _ = reply.try_send(icon.filter(|_| relay.is_connected()));
                    });
                }
            }
            Request::Run {
                chat_id,
                environment_id,
                connection_id,
                location,
                shell,
                code,
                reply,
            } => {
                let ws = self.ws();
                let Some(chat) = ws.store.get(&chat_id).filter(|chat| {
                    chat.settings.connection_id == connection_id
                        && chat.location.as_ref() == location.as_deref()
                        && ws.console(chat).supports(&environment_id, shell)
                }) else {
                    let _ = reply.try_send(Err(
                        "Open this chat on its current computer to run code.".into(),
                    ));
                    return;
                };
                let args = json!({"provider":chat.settings.provider,"connectionId":connection_id,
                    "conversationId":chat_id,"location":location,"shell":shell.as_str(),"code":code});
                self.request("run_in_console", args, w, cx, move |_, data, _, _| {
                    let _ = reply.try_send(data.map(|v| {
                        v["shell"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .unwrap_or("a console")
                            .to_owned()
                    }));
                });
            }
        }
    }
}
