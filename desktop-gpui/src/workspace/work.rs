//! One record of work follows each signed-in workspace. Only a recorded
//! operation can load its original output, even when the next turn uses
//! another account. Every async reply rechecks that association.
use super::*;
use crate::history::{Event, History, Style};
use domain::{Adoption, LaterWork, PeerReply};

pub(super) struct Work {
    pub(super) history: Entity<History>,
    pub(super) monitored: HashSet<String>,
    pub(super) background: HashMap<String, Value>,
    pending: HashMap<String, Vec<Parked>>,
    readings: HashMap<String, HashSet<String>>,
    interests: HashSet<String>,
}
enum Parked {
    Reply(PeerReply),
    Progress(LaterWork),
}
impl Parked {
    fn id(&self) -> &str {
        match self {
            Self::Reply(v) => &v.conversation_id,
            Self::Progress(v) => &v.conversation_id,
        }
    }
}

impl Workspace {
    pub(super) fn clear_work(&mut self, id: &str, cx: &mut Context<Studio>) {
        self.work.history.update(cx, |v, cx| v.forget(id, cx));
        self.hydrated.forget(id);
        self.loading.remove(id);
        self.content.release_chat(id, true);
        self.work.readings.remove(id);
        self.clear_receipts(id);
        self.work.monitored.remove(id);
        self.work.background.remove(id);
        self.work.pending.remove(id);
        self.work.interests.remove(id);
    }
    pub(super) fn agent_open(&self, cx: &App) -> bool {
        self.page == Page::Chats
            && !self.screen_open()
            && self.work.history.read(cx).is_open(&self.active)
    }
    fn read_owner(&self, source: &Record) -> Option<(String, Option<u64>)> {
        if source.instance != self.instance {
            return None;
        }
        let chat = self.store.get(&source.chat)?;
        let message = chat.messages.iter().find(|m| {
            m.role == domain::Role::Assistant
                && m.id == source.message
                && m.run_id.as_deref() == Some(&source.run)
        })?;
        let settings = message.settings.as_ref().unwrap_or(&chat.settings);
        if settings.connection_id.as_ref() != Some(&source.connection) {
            return None;
        }
        let conn = self.store.meta.fleet.connection(&source.connection)?;
        if self.store.meta.fleet.owner(&source.connection)?.provider != settings.provider {
            return None;
        }
        let tool = message
            .blocks
            .iter()
            .filter_map(|b| b.tool())
            .find(|t| t["id"] == source.tool && t["output"].is_object())?;
        Some((conn.environment_id.clone(), tool["revision"].as_u64()))
    }
}

struct Record {
    instance: String,
    chat: String,
    message: String,
    connection: String,
    run: String,
    tool: String,
}
impl Work {
    pub(super) fn holds_chat(&self, id: &str, cx: &App) -> bool {
        self.pending.contains_key(id)
            || self.readings.contains_key(id)
            || self.monitored.contains(id)
            || self.background.contains_key(id)
            || self.history.read(cx).is_open(id)
    }
    pub(super) fn new(
        w: &mut Window,
        cx: &mut Context<Studio>,
        probe: Option<probe::Probe>,
    ) -> Self {
        let history = cx.new(|cx| {
            let history = History::new(cx);
            if let Some(probe) = probe {
                history.with_probe(move |id| probe.bounds(id.into()).into_any_element())
            } else {
                history
            }
        });
        let owner = history.entity_id();
        cx.subscribe_in(&history, w, move |s, _, event: &Event, w, cx| {
            if s.ws().work.history.entity_id() == owner {
                s.history_event(event, w, cx)
            }
        })
        .detach();
        cx.observe(&history, |_, _, cx| cx.notify()).detach();
        Self {
            history,
            monitored: HashSet::new(),
            background: HashMap::new(),
            pending: HashMap::new(),
            readings: HashMap::new(),
            interests: HashSet::new(),
        }
    }
}
impl Studio {
    fn history_event(&mut self, event: &Event, w: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Read {
                chat_id,
                message_id,
                connection_id,
                method,
                args,
                reply,
            } => {
                let source = Record {
                    instance: self.ws().instance.clone(),
                    chat: chat_id.clone(),
                    message: message_id.clone(),
                    connection: connection_id.clone().unwrap_or_default(),
                    run: args["runId"].as_str().unwrap_or_default().to_owned(),
                    tool: args["toolId"].as_str().unwrap_or_default().to_owned(),
                };
                let Some(owner) = self
                    .ws()
                    .read_owner(&source)
                    .filter(|_| matches!(*method, "read_tool_output" | "read_tool_output_image"))
                else {
                    let _ = reply.try_send(Err("Original tool output unavailable.".into()));
                    return;
                };
                let mut args = args.clone();
                if !self.ws().local(&source.connection) {
                    args["connectionId"] = json!(source.connection);
                }
                let reply = reply.clone();
                let ticket = new_id();
                self.ws_mut()
                    .work
                    .readings
                    .entry(source.chat.clone())
                    .or_default()
                    .insert(ticket.clone());
                self.request_with_id(ticket.clone(), method, args, w, cx, move |s, r, _, cx| {
                    let result = if s.ws().read_owner(&source) == Some(owner) {
                        r
                    } else {
                        Err("Tool output changed.".into())
                    };
                    let _ = reply.try_send(result);
                    let ws = s.ws_mut();
                    if source.instance == ws.instance
                        && let Some(reads) = ws.work.readings.get_mut(&source.chat)
                        && reads.remove(&ticket)
                        && reads.is_empty()
                    {
                        ws.work.readings.remove(&source.chat);
                        ws.settle_work(cx);
                    }
                });
            }
            Event::Resize { chat_id } => {
                if self.ws().active == *chat_id {
                    self.hold_reading_position();
                }
            }
            Event::Changed { chat_id, .. } => {
                if self.ws().active == *chat_id {
                    self.refresh_rows(false)
                }
            }
            Event::Opened { chat_id } => {
                self.close_artifact_panel(chat_id, w, cx);
            }
            Event::Image { image, label } => {
                self.open_output_image(image.clone(), label, w, cx);
            }
        }
        cx.notify();
    }
    pub(super) fn agent_panel(
        &self,
        compact: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let ws = self.ws();
        let chat = ws.selected()?;
        let style = Style {
            compact,
            short_footer: Self::short_desktop(w),
            size: self.chat_size,
            motion: self.motion,
        };
        ws.work
            .history
            .update(cx, |v, cx| v.panel(chat, style, w, cx))
    }
    pub(super) fn close_agent(&self, chat: &str, cx: &mut Context<Self>) -> bool {
        let h = &self.ws().work.history;
        if h.read(cx).is_open(chat) {
            h.update(cx, |v, cx| v.close_panel(chat, cx));
            true
        } else {
            false
        }
    }
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn restore_work(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let instance = self.ws().instance.clone();
        self.request("background_work", json!({}), w, cx, move |s, r, w, cx| {
            if s.ws().instance != instance {
                return;
            }
            if let Ok(Value::Array(rows)) = r {
                for mut item in rows {
                    let Some(id) = item["conversationId"].as_str() else {
                        continue;
                    };
                    if s.ws().work.interests.contains(id) || !item.is_object() {
                        continue;
                    }
                    item["kind"] = json!("snapshot");
                    s.work_event(item, w, cx);
                }
            }
            s.ws_mut().work.interests.clear();
        });
    }
    pub(super) fn work_event(&mut self, data: Value, w: &mut Window, cx: &mut Context<Self>) {
        if data["kind"] == "snapshot" {
            let Some(id) = data["conversationId"].as_str().map(str::to_string) else {
                return;
            };
            let Some(runs) = data["runs"].as_array() else {
                return;
            };
            let ws = self.ws_mut();
            if ws.store.get(&id).is_none() {
                return;
            }
            ws.work.interests.insert(id.clone());
            ws.work.history.update(cx, |v, cx| v.background(&data, cx));
            let monitoring = ws.work.history.read(cx).is_monitored(&id);
            let changed = if monitoring {
                ws.work.monitored.insert(id.clone())
            } else {
                ws.work.monitored.remove(&id)
            };
            let active = monitoring || !runs.is_empty() || data["own"].is_object();
            if active {
                ws.work.background.insert(id, data);
            } else {
                ws.work.background.remove(&id);
            }
            if changed {
                #[cfg(not(target_family = "wasm"))]
                ws.advertise();
                self.observe_alerts(w, cx);
            }
            if !active {
                self.ws_mut().settle_work(cx);
            }
            cx.notify();
        } else {
            match decode(data) {
                Ok(record) => self.parked(Parked::Progress(record), w, cx),
                Err(e) => self.warn(e, cx),
            }
        }
    }
    pub(super) fn peer_event(&mut self, data: Value, w: &mut Window, cx: &mut Context<Self>) {
        match decode(data) {
            Ok(reply) => self.parked(Parked::Reply(reply), w, cx),
            Err(e) => self.warn(e, cx),
        }
    }
    pub(super) fn work_loaded(
        &mut self,
        id: &str,
        ok: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ok && let Some(items) = self.ws_mut().work.pending.remove(id) {
            for item in items {
                self.parked(item, w, cx)
            }
        }
    }
    fn parked(&mut self, event: Parked, w: &mut Window, cx: &mut Context<Self>) {
        let id = event.id().to_string();
        if self.ws().store.is_light(&id) {
            self.ws_mut()
                .work
                .pending
                .entry(id.clone())
                .or_default()
                .push(event);
            self.hydrate(id, cx);
            return;
        }
        let ws = self.ws_mut();
        match event {
            Parked::Reply(reply) => {
                let run = reply.run_id.clone();
                if ws.running.contains_key(&run) {
                    return;
                }
                match ws.store.adopt_peer(reply, &ws.environment) {
                    Ok(Adoption::AlreadyRecorded) => return,
                    Ok(Adoption::Follow) => {
                        if ws.active == id {
                            self.history = false;
                            self.refresh_rows(false)
                        }
                        self.flush(w, cx);
                        self.dispatch(run, None, w, cx);
                        self.observe_alerts(w, cx)
                    }
                    Err(e) => {
                        self.warn(e, cx);
                        return;
                    }
                }
            }
            Parked::Progress(record) => {
                let flush = record.terminal();
                match ws.store.later_work(record, &ws.environment) {
                    Ok(Update::Ignored) => return,
                    Ok(Update::Clock) => {}
                    Ok(_) if flush => self.flush(w, cx),
                    Ok(_) => self.schedule_save(w, cx),
                    Err(e) => {
                        self.warn(e, cx);
                        return;
                    }
                }
            }
        }
        cx.notify();
    }
}
