//! Route through the same checked submission path after a picker refresh or
//! image upload. A late completion may never target a different prompt.
use super::commands::{self, Outcome};
use super::*;

pub(super) struct Retry {
    session: usize,
    run: Option<String>,
    stamp: Option<u64>,
    settings: Settings,
    images: Vec<Value>,
    pub steer: bool,
}
impl Retry {
    pub(super) fn unchanged(&self, s: &Studio, cx: &App) -> bool {
        let ws = s.ws();
        let key = ws.key();
        s.session == self.session
            && ws.panel.is_none()
            && ws.page == Page::Chats
            && ws.active_run() == self.run.as_deref()
            && *ws.settings() == self.settings
            && ws.drafts.get(&key).map(|d| d.updated_at) == self.stamp
            && ws.drafts.text(&key) == s.compose.read(cx).value().as_ref()
            && ws
                .attachments
                .get(&key)
                .map(Vec::as_slice)
                .unwrap_or_default()
                == self.images
    }
}
#[derive(Default)]
pub(super) struct Delivery {
    attempts: HashMap<String, Attempt>,
    shown: Option<(String, Instant)>,
}
struct Attempt {
    id: String,
    payload: Value,
    chat: String,
    row: usize,
    stamp: Option<u64>,
    draft: String,
    pending: bool,
}
impl Attempt {
    fn unchanged(&self, stamp: Option<u64>, text: &str, images: &[Value]) -> bool {
        self.stamp == stamp
            && self.draft == text
            && self.payload["images"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                == images
    }
    fn received(&self, store: &Store, run: &str) -> bool {
        store
            .get(&self.chat)
            .and_then(|c| c.messages.get(self.row))
            .is_some_and(|m| {
                m.run_id.as_deref() == Some(run)
                    && m.list("steering")
                        .iter()
                        .any(|s| s["id"] == self.id && s["runId"] == run)
            })
    }
}
impl Delivery {
    pub(in crate::workspace) fn finish(&mut self, run: &str) {
        if self.attempts.get(run).is_some_and(|v| !v.pending) {
            self.attempts.remove(run);
        }
    }
    fn attempt(
        &mut self,
        run: &str,
        chat: &str,
        row: usize,
        stamp: Option<u64>,
        input: &Submission,
    ) -> (String, Value) {
        let mut payload = steer_payload(input);
        let id = self
            .attempts
            .get(run)
            .filter(|a| a.chat == chat && a.payload == payload)
            .map(|a| a.id.clone())
            .unwrap_or_else(new_id);
        self.attempts.insert(
            run.to_string(),
            Attempt {
                id: id.clone(),
                payload: payload.clone(),
                chat: chat.to_owned(),
                row,
                stamp,
                draft: input.text.clone(),
                pending: true,
            },
        );
        payload["id"] = json!(id);
        (id, payload)
    }
    // The turn, its final checkpoint and the steer job travel independently.
    // Keep the guard until a receipt even when the active run has changed.
    fn pending(&self, chat: &str) -> Option<&str> {
        self.attempts
            .values()
            .find(|a| a.pending && a.chat == chat)
            .map(|a| a.draft.trim())
    }
    fn take(&mut self, run: &str, id: &str) -> Option<Attempt> {
        if self.attempts.get(run)?.id != id {
            return None;
        }
        self.attempts.remove(run)
    }
}
fn steer_payload(input: &Submission) -> Value {
    let mut text = input.text.trim().to_owned();
    if text.is_empty() {
        text = input
            .images
            .iter()
            .filter_map(|i| i["name"].as_str())
            .collect::<Vec<_>>()
            .join(", ");
    } else if let Some(skill) = input.skills.first()
        && skill["name"]
            .as_str()
            .is_some_and(|name| commands::token(&text) == Some(name))
    {
        text.replace_range(..1, "$");
    }
    let mut payload = json!({"text":text});
    for (name, items) in [
        ("images", &input.images),
        ("mentions", &input.mentions),
        ("skills", &input.skills),
    ] {
        if !items.is_empty() {
            payload[name] = json!(items);
        }
    }
    payload
}

#[derive(Clone, Copy, Default)]
pub(super) struct SendState {
    pub show_steer: bool,
    pub steer: bool,
    pub steering: bool,
    pub direct: bool,
    pub busy: bool,
    pub stopping: bool,
    pub stop: bool,
    pub send: bool,
    prepare: bool,
}
impl Workspace {
    pub(in crate::workspace) fn steering_pending(&self, id: &str) -> bool {
        self.writing
            .delivery
            .attempts
            .get(id)
            .is_some_and(|a| a.pending)
    }
    fn responding(&self) -> Option<&Settings> {
        self.selected()?.running()?.settings.as_ref()
    }
    pub(super) fn send_state(&self) -> SendState {
        let key = self.key();
        let text = self.drafts.text(&key).trim();
        let images = self.attachments.get(&key).is_some_and(|a| !a.is_empty());
        let uploads = self.uploads.get(&key).is_some_and(|n| *n > 0);
        let waiting = self.writing.suggestions.resume.is_some();
        let run = self.active_run();
        let busy = run.is_some();
        let reply = self.responding();
        let stopping = run.is_some_and(|id| {
            self.running.get(id).is_some_and(|t| t.stopping) || self.link.stopping.contains_key(id)
        });
        let pending = self.writing.delivery.pending(&self.active);
        let stop = busy
            && (stopping || (!images && !uploads && (text.is_empty() || pending == Some(text))));
        let prepare = !self.handoffs.active(&self.active)
            && self.writing.header.pending.is_none()
            && !self.repos.locked(&self.active)
            && !self.revisions.locked(&self.active)
            && !uploads
            && !waiting
            && !stopping
            && pending.is_none()
            && !self.sync.closing
            && (!text.is_empty() || images);
        // Commands that edit local state can still run before choosing a
        // place. A queue or a steer has its own active reply and route.
        let send = prepare
            && (busy && (!cfg!(target_family = "wasm") || self.relay_ready())
                || !busy
                    && (self.selected().is_some() || self.location().is_some())
                    && self.available()
                    && self.send_route_ready(self.connection()));
        let rich = reply.is_some_and(|r| r.provider == Provider::Codex);
        let persistent = rich && reply.is_some_and(|r| r.flag("persistent"));
        let switched = reply.is_some_and(|r| r.connection_id != self.settings().connection_id);
        let mentions = self.drafts.get(&key).is_some_and(|d| {
            d.extra.contains_key("mentions") || d.extra.contains_key("staleMentions")
        });
        let may_steer = busy
            && reply.and_then(|r| r.connection_id.as_ref()).is_some()
            && self
                .selected()
                .and_then(Conversation::running)
                .is_some_and(|r| !r.flag("compact"));
        SendState {
            show_steer: busy && reply.is_some() && !persistent,
            steering: pending.is_some(),
            busy,
            stop,
            stopping,
            prepare,
            send,
            direct: persistent && may_steer && !(switched && mentions),
            steer: may_steer
                && send
                && !text.starts_with('/')
                && (!images || rich)
                && (!mentions || rich && !switched),
        }
    }
    pub(super) fn may_stop(&self) -> bool {
        self.writing
            .delivery
            .shown
            .as_ref()
            .is_some_and(|(id, at)| {
                self.active_run() == Some(id) && at.elapsed() >= Duration::from_millis(500)
            })
    }
    pub(super) fn track_stop(&mut self) {
        if !self.send_state().stop {
            self.writing.delivery.shown = None;
        } else if let Some(id) = self.active_run()
            && self
                .writing
                .delivery
                .shown
                .as_ref()
                .is_none_or(|(old, _)| old != id)
        {
            self.writing.delivery.shown = Some((id.to_string(), Instant::now()));
        }
    }
    pub(in crate::workspace) fn composer_hint(&self) -> String {
        if self.writing.comparing {
            return "Describe the task…".into();
        }
        let name = self.settings().provider.name();
        let flow = self
            .fresh
            .extra
            .get("workflow")
            .filter(|f| !f["id"].is_string());
        if self.active_run().is_some() && !self.can_take_over(&self.active) {
            if self
                .responding()
                .is_some_and(|r| r.provider == Provider::Codex && r.flag("persistent"))
            {
                if self
                    .selected()
                    .and_then(Conversation::running)
                    .is_some_and(|m| m.get("resting")["until"].is_number())
                {
                    return format!("Message {name} to wake it…");
                }
            } else {
                return format!("Message {name} after this reply…");
            }
        } else if self.selected().is_none()
            && let Some(flow) = flow
        {
            return if flow["mode"] == "mission" {
                "Describe the goal…"
            } else {
                "Describe the workflow…"
            }
            .into();
        }
        format!("Message {name}…")
    }
    pub(in crate::workspace) fn retry_commands(&self, id: &str, options: &mut RunOptions) {
        let Some(chat) = self.store.get(id) else {
            return;
        };
        options.rewound = chat.get("rewind").is_object();
        options.compact = chat.messages.last().is_some_and(|r| r.flag("compact"));
        if chat.settings.provider != Provider::Codex || options.compact {
            return;
        }
        let Some(text) = chat
            .messages
            .iter()
            .rev()
            .find(|m| m.role == domain::Role::User)
            .and_then(|m| {
                m.blocks.iter().find_map(|b| match b.as_ref() {
                    domain::Block::Markdown { text, .. } => Some(text.as_str()),
                    _ => None,
                })
            })
        else {
            return;
        };
        match commands::token(text) {
            Some("goal") => options.goal = commands::goal(&text[5..]).ok(),
            Some("review") => options.review = Some(commands::review(&text[7..])),
            _ => {}
        }
    }
    pub(in crate::workspace) fn return_items(
        &mut self,
        id: &str,
        items: &[domain::Queued],
    ) -> String {
        let key = format!("chat:{id}");
        let value = items
            .iter()
            .map(|item| item.text.trim())
            .chain([self.drafts.text(&key).trim()])
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        let mut details = domain::Fields::new();
        if let Some(chat) = self.store.get(id) {
            let scope = mentions::scope(&chat.settings, chat.location.as_ref(), &key);
            let mut refs = References::read(self.drafts.get(&key), &scope, &value);
            for item in items.iter().rev() {
                refs.merge(item.list("mentions"), item.mentions_fit(chat));
            }
            refs.retain(&value);
            details = refs.details(&scope);
        }
        if items.iter().any(|item| !item.list("images").is_empty()) {
            self.attachments
                .entry(key.clone())
                .or_default()
                .splice(0..0, items.iter().flat_map(|q| q.list("images")).cloned());
        }
        self.drafts
            .set_with_details(&key, value.clone(), None, details, millis());
        value
    }
}

impl Studio {
    pub(super) fn app_command(
        &mut self,
        name: &str,
        argument: &str,
        rest: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        let key = ws.key();
        let old_len = ws.drafts.text(&key).len();
        if name == "help" {
            self.splice_text(
                0..old_len - rest.len(),
                if rest.is_empty() { "/" } else { "/ " },
                1,
                None,
                w,
                cx,
            );
            self.check_completion(w, cx);
            return;
        }
        if name == "new" {
            if ws.uploads.get(&key).is_some_and(|n| *n > 0) {
                self.writing_error("Waiting for attachments.", cx);
                return;
            }
            let folder = ws.location().cloned();
            let mut refs = ws.refs(rest);
            // Binding includes the chat ID. A new scratch must never present
            // the old selection as confirmed.
            refs.stale.extend(refs.selected.drain(..).map(|r| r.token));
            let fresh = Scratch {
                settings: Some(ws.settings().clone()),
                computer_id: folder
                    .as_ref()
                    .map(|l| l.computer_id.clone())
                    .unwrap_or_else(|| ws.fresh.computer_id.clone()),
                location: folder,
                created_at: millis(),
                ..Default::default()
            };
            let images = self.ws_mut().attachments.remove(&key);
            self.set_composer(String::new(), w, cx);
            self.capture_draft(cx);
            self.leave_flows(cx);
            self.activate_selection(new_id(), Some(fresh), w, cx);
            self.history = false;
            let next = self.ws().key();
            if let Some(images) = images {
                self.ws_mut().attachments.insert(next, images);
            }
            self.splice_text(0..0, rest, rest.len(), Some(refs), w, cx);
            self.flush(w, cx);
            return;
        }
        let mut setting = None;
        let mut notice = None;
        match name {
            "fast" => {
                let mut next = ws.settings().clone();
                let enabled = match argument {
                    "default" => None,
                    "on" => Some(true),
                    "off" => Some(false),
                    _ => Some(!next.flag("fastMode")),
                };
                if enabled == Some(true) && !ws.offers_fast() {
                    self.writing_error("This model has no Fast mode.", cx);
                    return;
                }
                if let Some(on) = enabled {
                    next.extra.insert("fastMode".into(), json!(on));
                } else {
                    next.extra.remove("fastMode");
                }
                notice = Some(match enabled {
                    Some(true) => "Fast mode on for the next reply. It costs more usage.",
                    Some(false) => "Fast mode off for the next reply.",
                    None => "Fast mode follows the CLI default.",
                });
                setting = Some(next);
            }
            "persistent" => {
                if !ws.offers_persistence(cx) {
                    self.writing_error("This model has no Persistent reasoning.", cx);
                    return;
                }
                let mut next = ws.settings().clone();
                next.extra.insert("persistent".into(), Value::Bool(true));
                setting = Some(next);
                notice = Some("Persistent reasoning for the next reply.");
            }
            _ => {}
        }
        // Resolve unavailable routes before touching the draft. Some of these
        // routes change focus, so the silent edit must not steal it back.
        if setting.is_none()
            && let Err(e) = hooks::open(self, name, w, cx)
        {
            self.writing_error(e, cx);
            return;
        }
        if self.ws().key() != key {
            return;
        }
        let end = old_len - rest.len();
        self.ws_mut().writing.reset(cx);
        self.ws_mut().resting = false;
        self.compose.update(cx, |d, cx| {
            d.set_selected_range(0..end, cx);
            d.replace("", w, cx);
            d.set_selected_range(0..0, cx);
        });
        self.capture_draft(cx);
        if let Some(next) = setting {
            self.update_settings(next, false, w, cx);
            if let Some(info) = notice {
                self.ws_mut().writing.error = Some(info.into());
            }
        }
        self.flush(w, cx);
        cx.notify();
    }

    /// The only path into either an editor action or a turn. Preserve the
    /// untrimmed prompt until a potential image upload has been acknowledged.
    pub(in crate::workspace) fn prepare_submission(
        &mut self,
        mut input: Submission,
        steer: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(Submission, RunOptions)> {
        let state = self.ws().send_state();
        if self.compose.read(cx).is_composing()
            || !state.prepare
            || input.empty()
            || (!state.send && !input.text.starts_with('/'))
            || (steer && !state.steer)
        {
            return None;
        }
        self.ws_mut().writing.error = None;
        if input.text.starts_with('/') {
            self.ensure_catalog(w, cx);
        }
        let ws = self.ws();
        let settings = ws.settings();
        let cmd = ws.command_context(cx);
        let menu = &ws.writing.suggestions;
        match ws.refs(&input.text).inputs(settings.provider) {
            Ok(items) => input.mentions = items,
            Err(e) => {
                self.writing_error(e, cx);
                return None;
            }
        }
        let result = commands::resolve(&input.text, cmd, menu.selected.as_ref(), &menu.catalog);
        let extra = match result {
            Err(e) => {
                self.writing_error(e, cx);
                return None;
            }
            Ok(Outcome::Local(name, rest)) => {
                let (arg, remain) = if name == "fast" {
                    (rest, "")
                } else {
                    ("", rest)
                };
                self.app_command(name, arg, remain, w, cx);
                return None;
            }
            Ok(_) if !state.send => return None,
            Ok(Outcome::Waiting) => {
                let retry = Retry {
                    session: self.session,
                    run: ws.active_run().map(String::from),
                    stamp: ws.drafts.get(&ws.key()).map(|d| d.updated_at),
                    settings: settings.clone(),
                    images: input.images,
                    steer,
                };
                self.ws_mut().writing.suggestions.resume = Some(retry);
                return None;
            }
            Ok(Outcome::Send(extra)) => extra,
        };
        if !input.mentions.is_empty() {
            input.mention_connection_id = settings.connection_id.clone();
        }
        input.skills = extra.skills;
        let options = RunOptions {
            compact: extra.compact,
            goal: extra.goal,
            review: extra.review,
            rewound: ws.selected().is_some_and(|c| c.get("rewind").is_object()),
            ..ws.flow_options(&ws.active, cx)
        };
        Some((input, options))
    }
    pub(in crate::workspace) fn send_running(
        &mut self,
        mut input: Submission,
        steer: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        let Some(run) = ws.active_run().map(String::from) else {
            return;
        };
        let state = ws.send_state();
        let id = ws.active.clone();
        let key = ws.key();
        let account = ws.responding().and_then(|r| r.connection_id.clone());
        let elsewhere = account != ws.settings().connection_id
            && (!input.skills.is_empty() || !input.mentions.is_empty());
        if !steer && (!state.direct || elsewhere) {
            let from = ws.environment.clone();
            input.text = input.text.trim().into();
            match self.ws_mut().store.queue_input(&id, input, &from, millis()) {
                Ok(_) => {
                    self.consume(&key, w, cx);
                    self.reconcile_queues(w, cx);
                }
                Err(e) => self.writing_error(e, cx),
            }
            return;
        }
        if elsewhere
            || account.is_none()
            || state.steering
            || state.stopping
            || (steer && !state.steer)
        {
            return;
        }
        let stamp = ws.drafts.get(&key).map(|d| d.updated_at);
        let Some(row) = ws.selected().and_then(|c| {
            c.messages
                .iter()
                .rposition(|m| m.run_id.as_ref() == Some(&run))
        }) else {
            return;
        };
        let (token, payload) = self
            .ws_mut()
            .writing
            .delivery
            .attempt(&run, &id, row, stamp, &input);
        self.request(
            "steer_run",
            json!({"connectionId":account,"runId":run,"input":payload}),
            w,
            cx,
            move |s, result, w, cx| {
                // A matching stream receipt may already have consumed this
                // attempt, even if its transport reply was later lost.
                match result {
                    Ok(_) => s.accept_steering(&run, &token, w, cx),
                    Err(e) => {
                        let ws = s.ws_mut();
                        let Some(record) = ws
                            .writing
                            .delivery
                            .attempts
                            .get_mut(&run)
                            .filter(|a| a.id == token)
                        else {
                            return;
                        };
                        record.pending = false;
                        if ws.store.get(&id).and_then(Conversation::active_run)
                            != Some(run.as_str())
                        {
                            ws.writing.delivery.finish(&run);
                        }
                        if ws.active == id {
                            s.writing_error(e, cx)
                        } else {
                            s.warn(e, cx)
                        }
                    }
                }
                s.reconcile_queues(w, cx);
                cx.notify();
            },
        );
    }

    fn accept_steering(&mut self, run: &str, token: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        let Some(attempt) = ws.writing.delivery.take(run, token) else {
            return;
        };
        let key = format!("chat:{}", attempt.chat);
        let same = attempt.unchanged(
            ws.drafts.get(&key).map(|d| d.updated_at),
            ws.drafts.text(&key),
            ws.attachments
                .get(&key)
                .map(Vec::as_slice)
                .unwrap_or_default(),
        );
        self.allow_pages(&attempt.chat);
        if same {
            self.consume(&key, w, cx);
        }
    }

    // Check only outstanding attempts and their original message slots.
    // A synced snapshot can arrive instead of a streamed receipt on a viewer.
    pub(in crate::workspace) fn reconcile_steering(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        let accepted = ws
            .writing
            .delivery
            .attempts
            .iter()
            .filter(|(run, a)| a.received(&ws.store, run))
            .map(|(run, a)| (run.clone(), a.id.clone()))
            .collect::<Vec<_>>();
        for (run, token) in accepted {
            self.accept_steering(&run, &token, w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Delivery, Submission, json};

    #[test]
    fn acknowledgement_belongs_to_the_exact_run_attempt_and_original_draft() {
        let mut delivery = Delivery::default();
        let mut input = Submission::from("  two beds  ");
        let (old, initial) = delivery.attempt("r1", "garden", 1, Some(4), &input);
        delivery.finish("r1");
        assert_eq!(delivery.pending("garden"), Some("two beds"));
        assert_eq!(delivery.pending("other"), None);
        delivery.attempts.get_mut("r1").unwrap().pending = false;
        assert_eq!(delivery.pending("garden"), None);
        let (_, retry) = delivery.attempt("r1", "garden", 1, Some(5), &input);
        assert_eq!(retry["id"], initial["id"]);
        input.images = vec![json!({"id":"plan.png"})];
        let (id, newer) = delivery.attempt("r1", "garden", 1, Some(6), &input);
        assert_ne!(initial["id"], newer["id"]);
        assert!(delivery.take("r1", &old).is_none());
        assert!(delivery.take("r2", &id).is_none());
        let a = delivery.take("r1", &id).unwrap();
        assert!(a.unchanged(Some(6), &input.text, &input.images));
        assert!(!a.unchanged(Some(7), &input.text, &input.images));
        assert!(!a.unchanged(Some(6), "another", &input.images));
        assert!(!a.unchanged(Some(6), &input.text, &[]));
        assert!(delivery.take("r1", &id).is_none());
        assert!(delivery.pending("garden").is_none());
    }
}
