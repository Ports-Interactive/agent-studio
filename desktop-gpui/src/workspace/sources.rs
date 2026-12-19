//! The inventory belongs to the verified workspace, not to a chat renderer.
//! Only the metadata needed by the composer leaves the context controller.
use super::*;
use crate::contexts::{Badge, Contexts, Event, Kind, Selection, SharedContext, Snapshot};

const DISMISSALS: &str = "instruction-warnings";

fn checked_context(reply: Reply) -> Result<(), String> {
    const OLD: &str =
        "Open Agent Studio 2.0 on the selected computer to check these profile links.";
    match reply {
        Ok(value) if value == json!({"checked":true}) => Ok(()),
        Ok(_) => Err(OLD.into()),
        Err(message)
            if message.contains("model")
                && (message.contains("missing")
                    || message.contains("required")
                    || message.contains("invalid")) =>
        {
            Err(OLD.into())
        }
        Err(message) => Err(message),
    }
}

pub(super) struct Sources {
    pub(super) view: Entity<Contexts>,
    callbacks: Vec<Callback>,
    edited: bool,
    changes: u64,
    used: bool,
    opened: bool,
    attempts: u64,
}

impl Sources {
    fn new(w: &mut Window, cx: &mut Context<Studio>, probe: Option<probe::Probe>) -> Self {
        let view = cx.new(|cx| {
            let view = Contexts::new(w, cx);
            if let Some(probe) = probe {
                view.inspect(move |id| probe.bounds(id.into()).into_any_element())
            } else {
                view
            }
        });
        let instance = view.entity_id();
        cx.subscribe_in(&view, w, move |s, view, event: &Event, w, cx| {
            if s.ws()
                .sources
                .as_ref()
                .is_some_and(|v| v.view.entity_id() == instance)
            {
                s.context_event(view.clone(), event, w, cx);
            }
        })
        .detach();
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        let read = device_prefs::Store::device().read(DISMISSALS);
        cx.spawn(async move |weak, app| {
            if let Ok(Some(value)) = read.await {
                let _ = weak.update(app, |s, cx| {
                    if let Some(src) = s
                        .ws()
                        .sources
                        .as_ref()
                        .filter(|v| !v.edited && v.view.entity_id() == instance)
                    {
                        src.view.update(cx, |v, cx| v.dismissals(value, cx));
                    }
                });
            }
        })
        .detach();
        Self {
            view,
            callbacks: vec![],
            edited: false,
            changes: 0,
            used: false,
            opened: false,
            attempts: 0,
        }
    }

    pub(super) fn report(&self, cx: &App) -> Value {
        let mut value = self.view.read(cx).report();
        value["used"] = json!(self.used);
        value["opened"] = json!(self.opened);
        value["changedCount"] = json!(self.changes);
        value["attempts"] = json!(self.attempts);
        value
    }
}

fn commands(snapshot: &Snapshot) -> Value {
    let commands = snapshot
        .commands
        .iter()
        .map(|c| json!({"name":c.name,"description":c.description,"argumentHint":c.argument_hint}))
        .collect::<Vec<_>>();
    let skills=snapshot.entries.iter().filter(|e|
        e.kind==Kind::Skills && e.status==crate::contexts::Status::Reported
    ).map(|e|json!({"kind":"skills","status":"reported","name":e.name,"scope":e.scope,"path":e.path})).collect::<Vec<_>>();
    json!({"provider":snapshot.provider, "commands":commands,"entries":skills})
}

impl Workspace {
    pub(super) fn inspecting_context(&self, cx: &App) -> bool {
        self.sources
            .as_ref()
            .is_some_and(|s| s.view.read(cx).open())
    }
    fn source_selection(&self, prior: Option<&Selection>) -> Option<Selection> {
        if !self.ready || self.active.is_empty() {
            return None;
        }
        let fleet = &self.store.meta.fleet;
        let chat = self.selected();
        let settings = self.settings();
        let connection = fleet.connection(self.connection());
        let env = connection.and_then(|c| fleet.environment(&c.environment_id));
        let computer_name = env.map_or("", |e| {
            fleet
                .computers
                .iter()
                .find(|c| c.id == e.computer_id)
                .map_or(e.name.as_str(), |c| c.name.as_str())
        });
        let account_name = fleet
            .owner(self.connection())
            .map_or("", |a| a.name.as_str());
        let model_name = self.model_label();
        let local = !cfg!(target_family = "wasm")
            && env.is_some_and(|e| e.id == self.environment && e.platform != "wsl")
            && self
                .location()
                .is_none_or(|l| l.target() == self.environment)
            && self.authenticated(self.connection());
        let conversation_id = chat.map(|c| c.id.as_str());
        let running = self.active_run().is_some();
        let forked = chat.is_some_and(|c| c.flag("forked"));
        let context_window = self.selected_context_window();
        if let Some(old) = prior
            && old.conversation_id.as_deref() == conversation_id
            && old.account_name == account_name
            && old.computer_name == computer_name
            && old.model_name == model_name
            && old.running == running
            && old.forked == forked
            && old.local == local
            && old.context_window == context_window
            && old.location.as_ref() == self.location()
            && &old.settings == settings
        {
            return None;
        }
        Some(Selection {
            settings: settings.clone(),
            location: self.location().cloned(),
            conversation_id: conversation_id.map(str::to_owned),
            forked,
            running,
            local,
            computer_name: computer_name.into(),
            account_name: account_name.into(),
            model_name,
            context_window,
        })
    }

    fn shared_candidate(&self, id: &str) -> Result<SharedContext, String> {
        let fleet = &self.store.meta.fleet;
        let selected = fleet.connection(id).ok_or("Account unavailable.")?;
        SharedContext::new(
            fleet,
            fleet
                .connections
                .iter()
                .filter(|other| {
                    other.account_id == selected.account_id && fleet.same_place(other, selected)
                })
                .map(|c| &c.id),
        )
    }
}

impl Studio {
    pub(super) fn sync_context(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.ws().ready || self.ws().active.is_empty() {
            return;
        }
        if self.ws().sources.is_none() {
            let src = Sources::new(w, cx, self.ws().inspect.clone());
            self.ws_mut().sources = Some(src);
        }
        let view = self.ws().sources.as_ref().unwrap().view.clone();
        if let Some(selection) = self.ws().source_selection(Some(view.read(cx).selection())) {
            if selection.key() != view.read(cx).selection().key() {
                self.ws_mut().sources.as_mut().unwrap().callbacks.clear();
            }
            view.update(cx, |v, cx| v.select(selection, w, cx));
        }
    }
    pub(super) fn context_button(&self, cx: &Context<Self>) -> Stateful<Div> {
        let p = palette();
        let badge = self
            .ws()
            .sources
            .as_ref()
            .and_then(|s| s.view.read(cx).badge());
        self.action("model-context", "Model context", cx, Self::open_context)
            .size(control_px(32.))
            .justify_center()
            .child(crate::controls::press_icon("book-open", 16., p.muted))
            .tooltip(move |w, cx| {
                Tooltip::new(match badge {
                    Some(b) => format!("Model context · {}", b.description()),
                    None => "Model context".into(),
                })
                .build(w, cx)
            })
            .relative()
            .when_some(badge, |d, b| {
                d.aria_description(b.description()).child(
                    div()
                        .absolute()
                        .top(zoom_px(3.))
                        .right(zoom_px(3.))
                        .size(zoom_px(7.))
                        .rounded_full()
                        .bg(rgb(if b == Badge::Cut { p.alert } else { p.orange })),
                )
            })
    }
    pub(super) fn open_context(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.ws().ready || self.ws().page != Page::Chats {
            return;
        }
        if let Some(error) = self.ws().reason(self.ws().connection()) {
            self.warn(error, cx);
            return;
        }
        self.sync_context(w, cx);
        let Some(src) = &self.ws().sources else {
            return;
        };
        let key = src.view.read(cx).selection().key();
        let original = src.view.downgrade();
        self.after_save(
            w,
            cx,
            Box::new(move |s, r, w, cx| {
                if let Err(e) = r {
                    return s.warn(e, cx);
                }
                if s.ws().page != Page::Chats || s.ws().sync.closing {
                    return;
                }
                if let Some(current) = s.ws().source_selection(None)
                    && current.key() == key
                {
                    let _ = original.update(cx, |v, cx| v.show(current, w, cx));
                }
            }),
        );
    }
    pub(super) fn open_sharing(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        match self.ws().shared_candidate(id) {
            Ok(candidate) => {
                self.sync_context(w, cx);
                if let Some(src) = &self.ws().sources {
                    src.view.update(cx, |v, cx| v.show_shared(candidate, w, cx));
                }
            }
            Err(e) => self.warn(e, cx),
        }
    }
    pub(super) fn catalog_context(
        &mut self,
        request: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Reply, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.sync_context(w, cx);
        let Some(src) = self.ws_mut().sources.as_mut() else {
            return done(self, Err("No workspace.".into()), w, cx);
        };
        let expected = src.view.read(cx).selection().key().context_args();
        if [
            "connectionId",
            "provider",
            "model",
            "conversationId",
            "forked",
        ]
        .iter()
        .any(|k| request[*k] != expected[*k])
        {
            return done(self, Err("The selected account changed.".into()), w, cx);
        }
        src.callbacks.push(Box::new(done));
        src.view.update(cx, |v, cx| v.refresh(cx));
    }

    fn finish_catalog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(src) = self.ws_mut().sources.as_mut() else {
            return;
        };
        if src.callbacks.is_empty() || src.view.read(cx).loading() {
            return;
        }
        let view = src.view.read(cx);
        let result = if !view.error().is_empty() {
            Err(view.error().to_owned())
        } else {
            view.peek()
                .cloned()
                .ok_or_else(|| "Commands unavailable.".to_owned())
        };
        for done in std::mem::take(&mut src.callbacks) {
            done(
                self,
                result.as_deref().map(commands).map_err(Clone::clone),
                w,
                cx,
            )
        }
    }

    fn context_event(
        &mut self,
        view: Entity<Contexts>,
        event: &Event,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            Event::Request {
                id,
                method,
                args,
                connection_id,
            } => {
                let ticket = *id;
                let identity = connection_id
                    .as_deref()
                    .and_then(|id| self.ws().store.meta.fleet.connection(id))
                    .cloned();
                if identity.is_none() || connection_id.as_deref() != args["connectionId"].as_str() {
                    view.update(cx, |v, cx| {
                        v.accept(ticket, Err("Account unavailable.".into()), w, cx)
                    });
                    self.finish_catalog(w, cx);
                    return;
                }
                let original = view.downgrade();
                let owner = connection_id.clone().unwrap();
                self.request(method, args.clone(), w, cx, move |s, reply, w, cx| {
                    let Some(target) = original.upgrade() else {
                        return;
                    };
                    if !s.ws().sources.as_ref().is_some_and(|v| v.view == target) {
                        return;
                    }
                    let result = if s.ws().store.meta.fleet.connection(&owner) == identity.as_ref()
                    {
                        reply
                    } else {
                        Err("The selected account changed.".into())
                    };
                    target.update(cx, |v, cx| v.accept(ticket, result, w, cx));
                    s.finish_catalog(w, cx);
                });
            }
            Event::UseSkill(prefix) => {
                if self.ws().page == Page::Chats
                    && self
                        .ws()
                        .source_selection(None)
                        .is_some_and(|selection| selection.key() == view.read(cx).selection().key())
                {
                    let text = format!("{prefix}{}", self.compose.read(cx).text());
                    self.ws_mut().resting = false;
                    self.set_composer(text, w, cx);
                    self.capture_draft(cx);
                    self.schedule_save(w, cx);
                    self.compose.update(cx, |e, cx| e.focus(w, cx));
                    self.ws_mut().sources.as_mut().unwrap().used = true;
                }
            }
            Event::Dismissed(value) => {
                self.ws_mut().sources.as_mut().unwrap().edited = true;
                let save = device_prefs::Store::device().write(DISMISSALS, value.clone());
                cx.spawn(async move |weak, app| {
                    if let Err(e) = save.await {
                        let _ = weak.update(app, |s, cx| s.warn(e, cx));
                    }
                })
                .detach();
            }
            Event::SourcesChanged => {
                self.ws_mut().sources.as_mut().unwrap().changes += 1;
                self.reset_catalog(cx);
            }
            Event::OpenUrl(url) => {
                let safe = reqwest::Url::parse(url).is_ok_and(|url| {
                    (url.scheme() == "https"
                        || (url.scheme() == "http"
                            && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))))
                        && url.host().is_some()
                        && url.username().is_empty()
                        && url.password().is_none()
                });
                if !safe {
                    view.update(cx, |v, cx| {
                        v.failure("Unsupported sign-in address.".into(), cx)
                    });
                } else if self.ws().inspect.is_some() {
                    // No fixture ever opens an outside browser or invokes a real sign-in.
                    self.ws_mut().sources.as_mut().unwrap().opened = true;
                } else {
                    cx.open_url(url)
                }
            }
            Event::Closed => (),
            Event::ApplyShared(candidate) => {
                self.ws_mut().sources.as_mut().unwrap().attempts += 1;
                self.commit_sharing(view, candidate, w, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn reset_catalog(&mut self, cx: &mut Context<Self>) {
        if let Some(src) = &mut self.ws_mut().sources {
            src.callbacks.clear();
        }
        self.ws_mut().writing.reset(cx);
        cx.notify();
    }
    pub(super) fn sources_changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(src) = &self.ws().sources {
            src.view.update(cx, |v, cx| v.invalidate(w, cx));
        }
        self.reset_catalog(cx);
    }

    fn commit_sharing(
        &mut self,
        view: Entity<Contexts>,
        candidate: &SharedContext,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.inspect_sharing(view, candidate, &[], w, cx);
    }

    fn inspect_sharing(
        &mut self,
        view: Entity<Contexts>,
        candidate: &SharedContext,
        checked: &[Value],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        let ids = candidate
            .rows()
            .iter()
            .map(|r| r.connection_id.as_str())
            .collect::<HashSet<_>>();
        let busy = ws
            .running
            .values()
            .any(|task| ids.contains(task.connection.as_str()))
            || ws.store.chats().any(|c| {
                c.running().is_some_and(|m| {
                    m.settings
                        .as_ref()
                        .unwrap_or(&c.settings)
                        .connection_id
                        .as_deref()
                        .is_some_and(|id| ids.contains(id))
                })
            });
        let mut fleet = ws.store.meta.fleet.clone();
        let applied = candidate.apply(
            &mut fleet,
            busy,
            |env| {
                !cfg!(target_family = "wasm") && ws.store.meta.fleet.host_of(env) == ws.environment
            },
            |env, provider| {
                ws.store.meta.fleet.connections.iter().any(|c| {
                    c.environment_id == env
                        && ws.provider(&c.id) == Some(provider)
                        && ws.status(&c.id)["installed"] == true
                })
            },
        );
        let committed = match applied {
            Ok(change) => change,
            Err(error) => return view.update(cx, |v, cx| v.shared_saved(Err(error), w, cx)),
        };
        let checks = committed.preflights(&fleet);
        if !checks.starts_with(checked) {
            return view.update(cx, |v, cx| {
                v.shared_saved(Err("Account changed. Reopen Manage account.".into()), w, cx)
            });
        }
        if let Some(args) = checks.get(checked.len()) {
            let mut done = checked.to_vec();
            done.push(args.clone());
            let copy = candidate.clone();
            return self.request(
                "check_context_change",
                args.clone(),
                w,
                cx,
                move |s, reply, w, cx| {
                    if !s.ws().sources.as_ref().is_some_and(|src| src.view == view)
                        || !view.read(cx).saving_shared(&copy)
                    {
                        return;
                    }
                    match checked_context(reply) {
                        Ok(()) => s.inspect_sharing(view, &copy, &done, w, cx),
                        Err(e) => view.update(cx, |v, cx| v.shared_saved(Err(e), w, cx)),
                    }
                },
            );
        }
        if committed.changed() {
            self.ws_mut().store.meta_mut().fleet = fleet;
        }
        let instance = view.entity_id();
        self.after_save(
            w,
            cx,
            Box::new(move |s, result, w, cx| {
                // Closing the dialog does not cancel a pending write. Always
                // settle the edits still owned by that transaction.
                let visible = s
                    .ws()
                    .sources
                    .as_ref()
                    .is_some_and(|v| v.view.entity_id() == instance);
                match result {
                    Ok(_) => {
                        let current = committed.current(&s.ws().store.meta.fleet);
                        s.reset_catalog(cx);
                        if visible {
                            view.update(cx, |v, cx| v.shared_saved(Ok(()), w, cx));
                        }
                        for id in current {
                            if !s.ws().local(&id) {
                                continue;
                            }
                            let ws = s.ws_mut();
                            ws.balance.changed();
                            if committed.converted.contains(&id) {
                                ws.statuses.remove(&id);
                                ws.store.models.remove(&id);
                            } else if let Some(status) =
                                ws.statuses.get_mut(&id).and_then(Value::as_object_mut)
                            {
                                status.remove("sharing");
                                status.remove("sharingPermission");
                            }
                            if committed.converted.contains(&id) && visible {
                                s.sign_in(&id, w, cx);
                            } else {
                                s.check_account(id, w, cx);
                            }
                        }
                    }
                    Err(error) => {
                        committed.rollback(&mut s.ws_mut().store.meta_mut().fleet);
                        if visible {
                            view.update(cx, |v, cx| v.shared_saved(Err(error), w, cx));
                        } else {
                            s.warn(error, cx);
                        }
                    }
                }
                cx.notify();
            }),
        );
    }
}

#[cfg(test)]
mod preflight_tests {
    use super::checked_context;
    use serde_json::{Value, json};

    #[test]
    fn ordinary_snapshots_legacy_missing_model_and_offline_replies_cannot_commit_links() {
        for reply in [
            Ok(Value::Null),
            Ok(json!({"checked":false})),
            Ok(json!({"checked":true,"inventory":[]})),
            Ok(json!({"provider":"codex","inventory":[]})),
            Err("invalid args for command read_context: missing required key model".to_string()),
        ] {
            assert!(checked_context(reply).unwrap_err().contains("2.0"));
        }
        for error in ["Computer offline.", "Existing transcript changed."] {
            assert_eq!(checked_context(Err(error.into())).unwrap_err(), error);
        }
        checked_context(Ok(json!({"checked":true}))).unwrap();
    }
}
