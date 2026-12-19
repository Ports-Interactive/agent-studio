//! A workspace has one authoritative order. A save freezes changed chats by
//! reference. Its acknowledgement cannot clear edits made while it was in flight.
use crate::*;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

/// A fully validated conversation. Preparing a long import or fork may scan
/// all of its message ids. Keep that scan on a worker, while the store retains
/// authority over whether the id is still free when the result arrives.
#[derive(Debug)]
pub struct PreparedChat(Chat);
impl std::ops::Deref for PreparedChat {
    type Target = Chat;
    fn deref(&self) -> &Chat {
        &self.0
    }
}

#[derive(Default, Debug)]
pub struct Store {
    pub meta: Arc<Meta>,
    /// Discovered choices live only for this session, scoped to a connection.
    /// Persist the selection's display name in each reply before dispatch.
    pub models: HashMap<String, Vec<Value>>,
    // A poll can finish while a local save is in flight. Tag subsequent edits
    // with the exact shared state the editor had already applied.
    observed: Option<Arc<Meta>>,
    meta_revision: u64,
    published: u64,
    order: Vec<String>,
    chats: HashMap<String, Arc<Chat>>,
    dirty: HashMap<String, u64>,
    // Only explicit local deletions can cross the UI-to-replica boundary.
    // A patch's order might predate a completed network poll.
    removed: BTreeMap<String, u64>,
    // A desktop persists incoming changes too. Only local changes travel out again.
    incoming: HashMap<String, u64>,
    local: u64,
    revision: u64,
    // Invalidates grouping and order. Individual stream deltas only change
    // revision, so the sidebar can reuse its index as text arrives.
    navigation: u64,
    saved: u64,
    live: HashMap<String, Active>,
    kept: HashMap<String, Arc<Vec<String>>>,
}
#[derive(Debug)]
struct Active {
    chat_id: String,
    index: usize,
    activity: Activity,
    context_revision: u64,
}

#[derive(Clone, Debug)]
pub struct Patch {
    pub revision: u64,
    pub index: Arc<Meta>,
    /// Last replica metadata applied by this editor. In-memory only.
    pub observed: Option<Arc<Meta>>,
    pub order: Vec<String>,
    /// Local deletion intents. The v1 disk writer still takes the authoritative
    /// order. These IDs are consumed by the bridge, never serialized to disk.
    pub removed: Vec<String>,
    pub upsert: Vec<Arc<Chat>>,
    pub restore: HashMap<String, Arc<Vec<String>>>,
}
impl Patch {
    pub fn args(&self) -> Value {
        let mut args = json!({"index":self.index,"order":self.order,"upsert":self.upsert});
        if !self.restore.is_empty() {
            args["restore"] = json!(self.restore);
        }
        args
    }
}
#[derive(Clone, Debug, Default)]
pub struct Input {
    pub text: String,
    pub images: Vec<Value>,
    pub skills: Vec<Value>,
    pub mentions: Vec<Value>,
    pub mention_connection_id: Option<String>,
}
impl From<&str> for Input {
    fn from(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            ..Self::default()
        }
    }
}
impl From<&Queued> for Input {
    fn from(q: &Queued) -> Self {
        Self {
            text: q.text.clone(),
            images: q.list("images").to_vec(),
            skills: q.list("skills").to_vec(),
            mentions: q.list("mentions").to_vec(),
            mention_connection_id: q.get("mentionConnectionId").as_str().map(str::to_string),
        }
    }
}
impl Input {
    pub fn empty(&self) -> bool {
        self.text.trim().is_empty() && self.images.is_empty()
    }
    pub fn validate(&self, settings: &Settings) -> Result<(), String> {
        if self.empty() {
            return Err("Write a message.".into());
        }
        if !self.mentions.is_empty()
            && self.mention_connection_id.is_some()
            && self.mention_connection_id != settings.connection_id
        {
            return Err("Check mentions for the selected account.".into());
        }
        Ok(())
    }
    fn details(self) -> Fields {
        let mut extra = Fields::new();
        for (key, items) in [
            ("images", self.images),
            ("skills", self.skills),
            ("mentions", self.mentions),
        ] {
            if !items.is_empty() {
                extra.insert(key.into(), Value::Array(items));
            }
        }
        extra
    }
    pub fn message(mut self, at: u64) -> Message {
        let mut m = Message::user(std::mem::take(&mut self.text), at);
        m.extra = self.details();
        m
    }
}

fn migrated_settings(agent: &Value) -> Result<Settings, String> {
    let mut model = agent["model"].as_str().ok_or("Missing model.")?.to_string();
    let provider = decode(agent["provider"].clone())?;
    let mut reasoning = String::new();
    if provider == Provider::Gemini {
        if let Some((base, effort)) = model.rsplit_once('-')
            && base.starts_with("gemini-")
            && matches!(effort, "low" | "medium" | "high")
        {
            reasoning = effort.to_string();
            model = base.to_string();
        } else {
            if model.is_empty() {
                model = "gemini-3.8-flash".into();
            }
            reasoning = if model.contains("-pro") {
                "high"
            } else {
                "medium"
            }
            .into();
        }
    }
    Ok(Settings {
        provider,
        model,
        reasoning,
        instructions: agent["instructions"]
            .as_str()
            .ok_or("Missing instructions.")?
            .to_owned(),
        ..Settings::default()
    })
}

impl Store {
    pub fn open(mut value: Value) -> Result<Self, String> {
        let version = value["version"]
            .as_u64()
            .ok_or("Missing workspace version.")?;
        let mut queue = value
            .as_object_mut()
            .and_then(|obj| obj.remove("conversations"))
            .ok_or("Missing conversations.")?;
        let conversations = queue.as_array_mut().ok_or("Invalid conversations.")?;
        let mut meta = match version {
            3 => decode(value)?,
            2 => {
                value["version"] = json!(3);
                value["fleet"] = json!(Fleet::default());
                decode(value)?
            }
            1 => {
                let mut meta = Meta::default();
                let agents = value["agents"]
                    .as_array()
                    .filter(|items| !items.is_empty())
                    .ok_or("Missing agents.")?;
                for agent in agents {
                    migrated_settings(agent)?.remember(&mut meta.preferences, true);
                }
                meta.extra
                    .insert("legacyAgents".into(), Value::Array(agents.clone()));
                for chat in conversations.iter_mut() {
                    let agent = chat
                        .as_object_mut()
                        .and_then(|obj| obj.remove("agent"))
                        .ok_or("Missing agent.")?;
                    let settings = migrated_settings(&agent)?;
                    chat["settings"] = json!(settings);
                    for m in chat["messages"].as_array_mut().ok_or("Missing messages.")? {
                        if m["role"] == "assistant" {
                            m["settings"] = json!(settings);
                            m["authorName"] = agent["name"].clone();
                        }
                    }
                }
                meta
            }
            _ => return Err(format!("Unsupported workspace version {version}.")),
        };
        if version == 1 {
            let mut ordered = conversations.iter().collect::<Vec<_>>();
            ordered.sort_by_key(|v| v["updatedAt"].as_str());
            for chat in ordered {
                decode::<Settings>(chat["settings"].clone())?.remember(&mut meta.preferences, true);
            }
        }
        let mut store = Self::from_meta(meta)?;
        for chat in conversations.drain(..) {
            store.load(decode(chat)?, Vec::new())?;
        }
        if version != 3 {
            store.mark_all();
        }
        Ok(store)
    }
    pub fn from_meta(meta: Meta) -> Result<Self, String> {
        meta.validate()?;
        Ok(Self {
            meta: Arc::new(meta),
            ..Self::default()
        })
    }
    pub fn load(&mut self, chat: Chat, kept: Vec<String>) -> Result<(), String> {
        self.load_prepared(Self::prepare_insert(chat)?, kept)
    }
    pub fn prepare_insert(chat: Chat) -> Result<PreparedChat, String> {
        chat.validate()?;
        Ok(PreparedChat(chat))
    }
    fn load_prepared(
        &mut self,
        PreparedChat(chat): PreparedChat,
        kept: Vec<String>,
    ) -> Result<(), String> {
        if self.chats.contains_key(&chat.id) {
            return Err("Duplicate conversation.".into());
        }
        self.removed.remove(&chat.id);
        if !kept.is_empty() {
            self.kept.insert(chat.id.clone(), Arc::new(kept));
        }
        self.navigation += 1;
        self.order.push(chat.id.clone());
        self.chats.insert(chat.id.clone(), Arc::new(chat));
        Ok(())
    }
    pub fn mark_all(&mut self) {
        self.revision += 1;
        self.local = self.revision;
        self.dirty
            .extend(self.order.iter().cloned().map(|id| (id, self.revision)));
    }
    pub fn seed(&self) -> Patch {
        Patch {
            revision: self.revision,
            index: self.meta.clone(),
            observed: self.observed.clone(),
            order: self.order.clone(),
            removed: Vec::new(),
            upsert: self.order.iter().map(|id| self.chats[id].clone()).collect(),
            restore: self.kept.clone(),
        }
    }
    /// Return only the changes which originated in this client. Incoming
    /// removals affect local storage, never a subsequent outgoing deletion.
    pub fn outgoing(&self) -> Option<Patch> {
        if self.local <= self.saved {
            return None;
        }
        let mut patch = self.patch()?;
        let local = |id: &str| self.incoming.get(id) != self.dirty.get(id);
        patch.upsert.retain(|chat| local(&chat.id));
        patch.restore.retain(|id, _| local(id));
        Some(patch)
    }
    /// Receive a validated replica delta. Check the whole transaction first, so
    /// invalid metadata or a malformed row cannot leave a partial replacement.
    pub fn receive(
        &mut self,
        meta: Option<&Value>,
        rows: Vec<Arc<Chat>>,
        remove: &[String],
        mut kept: HashMap<String, Vec<String>>,
        persist: bool,
    ) -> Result<(), String> {
        let mut ids = HashSet::new();
        for c in &rows {
            c.validate()?;
            if !ids.insert(c.id.as_str()) {
                return Err("Duplicate incoming conversation.".into());
            }
        }
        for id in remove {
            uuid(id)?;
            if !ids.insert(id.as_str()) {
                return Err("Conflicting conversation changes.".into());
            }
        }
        let next = if let Some(shared) = meta {
            let mut next = self.meta.as_ref().clone();
            next.apply_shared(shared)?;
            Some(next)
        } else {
            None
        };
        if next.is_some() || !rows.is_empty() || !remove.is_empty() {
            self.navigation += 1;
            if persist {
                self.revision += 1;
            }
        }
        if let Some(next) = next {
            self.meta = Arc::new(next);
            self.observed = Some(self.meta.clone());
        }
        let busy = self
            .live
            .values()
            .map(|live| live.chat_id.clone())
            .collect::<HashSet<_>>();
        let local = |s: &Self, id: &str| {
            s.removed.contains_key(id)
                || (s.unsaved_chat(id) && s.incoming.get(id) != s.dirty.get(id))
        };
        for id in remove {
            if local(self, id) || busy.contains(id) {
                continue;
            }
            self.chats.remove(id);
            self.kept.remove(id);
            self.dirty.remove(id);
            self.incoming.remove(id);
        }
        if !remove.is_empty() {
            self.order.retain(|id| self.chats.contains_key(id));
        }
        for row in rows {
            let id = &row.id;
            // When the actor is still saving a local revision, its later publication
            // performs conflict resolution. A remote snapshot cannot replace an active
            // reducer's indexes or roll back its stream.
            if local(self, id) || busy.contains(id) {
                continue;
            }
            if !self.chats.contains_key(id) {
                self.order.push(id.clone());
            }
            if let Some(work) = kept.remove(id).filter(|items| !items.is_empty()) {
                self.kept.insert(id.clone(), Arc::new(work));
            } else {
                self.kept.remove(id);
            }
            if persist {
                self.dirty.insert(id.clone(), self.revision);
                self.incoming.insert(id.clone(), self.revision);
            }
            self.chats.insert(id.clone(), row);
        }
        Ok(())
    }
    pub fn desktop_session(&mut self, env: &str, session: &Value) -> Result<(), String> {
        let id = session["id"].as_str().ok_or("No app session.")?;
        uuid(env)?;
        uuid(id)?;
        let at = session["startedAt"].as_u64().ok_or("Unknown app start.")?;
        let mut sessions = self.meta.list("appSessions").to_vec();
        if session["reloaded"] == true || sessions.iter().any(|s| s["id"] == id) {
            return Ok(());
        }
        let sort = |a: &Value, b: &Value| {
            a["startedAt"]
                .as_str()
                .cmp(&b["startedAt"].as_str())
                .then_with(|| a["id"].as_str().cmp(&b["id"].as_str()))
        };
        sessions.sort_by(sort);
        let mut used = HashSet::new();
        let mut archive = Vec::new();
        for chat in self.chats() {
            let start = chat.messages.last().map_or(&chat.created_at, |m| {
                std::cmp::max(&m.created_at, &chat.created_at)
            });
            let after = sessions
                .partition_point(|s| s["startedAt"].as_str().is_some_and(|t| t <= start.as_str()));
            if let Some(i) = after.checked_sub(1) {
                used.insert(sessions[i]["id"].clone());
            }
            let waiting = chat.messages.last().is_some_and(|m| {
                let plan = m.get("autoContinue");
                plan.is_object() && plan["off"] != true && plan["held"] != true
            });
            if !chat.archived() && !waiting && chat.running().is_none() {
                archive.push(chat.id.clone());
            }
        }
        for id in archive {
            if let Some(chat) = self.edit(&id) {
                chat.extra.insert("archived".into(), json!(true));
            }
        }
        sessions.retain(|s| s["environmentId"] != env || used.contains(&s["id"]));
        sessions.push(json!({"id":id,"environmentId":env,"startedAt":iso(at)}));
        sessions.sort_by(sort);
        self.meta_mut()
            .extra
            .insert("appSessions".into(), Value::Array(sessions));
        Ok(())
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn unsaved(&self) -> bool {
        self.revision > self.saved
    }
    pub fn unsaved_chat(&self, id: &str) -> bool {
        self.dirty.contains_key(id)
    }
    pub fn order(&self) -> &[String] {
        &self.order
    }
    pub fn chats(&self) -> impl Iterator<Item = &Chat> {
        self.order.iter().map(|id| self.chats[id].as_ref())
    }
    pub fn get(&self, id: &str) -> Option<&Chat> {
        self.chats.get(id).map(Arc::as_ref)
    }
    pub fn snapshot(&self, id: &str) -> Option<Arc<Chat>> {
        self.chats.get(id).cloned()
    }
    pub fn navigation_revision(&self) -> u64 {
        self.navigation
    }
    /// Pair with navigation_revision for reported context and its pace.
    /// Text, clocks and tool events change the save revision, but only usage
    /// and compaction update those measurements within a live reply. A
    /// remote turn without its own event feed takes the conservative path.
    pub fn context_revision(&self, id: &str) -> u64 {
        if let Some(chat) = self.get(id)
            && let Some(message) = chat.messages.last()
            && let Some(run) = message.run_id.as_deref().and_then(|key| self.live.get(key))
            && run.chat_id == id
            && run.index + 1 == chat.messages.len()
        {
            return run.context_revision;
        }
        self.revision
    }
    pub fn edit(&mut self, id: &str) -> Option<&mut Chat> {
        let entry = self.chats.get_mut(id)?;
        self.navigation += 1;
        self.revision += 1;
        self.local = self.revision;
        self.dirty.insert(id.into(), self.revision);
        Some(Arc::make_mut(entry))
    }
    /// Swap a validated history prepared on a worker. The snapshot pins the
    /// source, so an edit, incoming sync, hydration or a new reply in the
    /// meantime invalidates the operation. Keep the original Arc for rollback
    /// without cloning a large serialized rewind suffix on the window thread.
    pub fn replace_idle(
        &mut self,
        expected: &Arc<Chat>,
        replacement: Arc<Chat>,
    ) -> Result<(), String> {
        let id = &expected.id;
        if self.is_light(id) {
            return Err("Loading saved work.".into());
        }
        let entry = self.chats.get_mut(id).ok_or("Chat unavailable.")?;
        if !Arc::ptr_eq(entry, expected)
            || replacement.id != *id
            || replacement.settings != expected.settings
            || replacement.location != expected.location
        {
            return Err("The conversation changed. Try again.".into());
        }
        if self.live.values().any(|run| run.chat_id == *id)
            || expected.running().is_some()
            || replacement.running().is_some()
        {
            return Err("Wait for the reply to finish.".into());
        }
        *entry = replacement;
        self.navigation += 1;
        self.revision += 1;
        self.local = self.revision;
        self.dirty.insert(id.clone(), self.revision);
        Ok(())
    }
    pub fn meta_mut(&mut self) -> &mut Meta {
        self.navigation += 1;
        self.revision += 1;
        self.local = self.revision;
        self.meta_revision = self.revision;
        Arc::make_mut(&mut self.meta)
    }
    /// A local file write alone does not establish ordering with a relay poll.
    /// Use the bridge's published receipt, or a viewer's durable save receipt.
    pub fn mark_published(&mut self, revision: u64) {
        if revision <= self.revision {
            self.published = self.published.max(revision);
        }
    }
    /// The bridge merges any poll which crossed a local edit and echoes the
    /// result after its receipt. Ignore only the earlier metadata projection.
    pub fn accepts_shared_meta(&self) -> bool {
        self.meta_revision <= self.published
    }
    pub fn patch(&self) -> Option<Patch> {
        self.unsaved().then(|| Patch {
            revision: self.revision,
            index: self.meta.clone(),
            observed: self.observed.clone(),
            order: self.order.clone(),
            removed: self.removed.keys().cloned().collect(),
            upsert: self
                .order
                .iter()
                .filter(|id| self.dirty.contains_key(*id))
                .map(|id| self.chats[id].clone())
                .collect(),
            restore: self
                .dirty
                .keys()
                .filter_map(|id| self.kept.get(id).map(|work| (id.clone(), work.clone())))
                .collect(),
        })
    }
    pub fn saved(&mut self, revision: u64) {
        if revision > self.revision {
            return;
        }
        self.saved = self.saved.max(revision);
        self.dirty.retain(|_, rev| *rev > self.saved);
        self.removed.retain(|_, rev| *rev > self.saved);
        self.incoming.retain(|_, rev| *rev > self.saved);
    }
    pub fn export(&self) -> Result<Value, String> {
        if !self.kept.is_empty() {
            return Err("Read saved work before export.".into());
        }
        let mut all = json!(self.meta);
        all["conversations"] = Value::Array(self.chats().map(|chat| json!(chat)).collect());
        Ok(all)
    }
    pub fn is_light(&self, id: &str) -> bool {
        self.kept.contains_key(id)
    }
    /// File reads may complete after a rename or append. Merge only the exact work left out.
    pub fn hydrate(&mut self, whole: Chat) -> Result<(), String> {
        let Some(kept) = self.kept.get(&whole.id) else {
            return Ok(());
        };
        let id = whole.id.clone();
        let live = self.chats.get_mut(&id).ok_or("Chat unavailable.")?;
        recorded::hydrate(live, whole, kept)?;
        self.kept.remove(&id);
        Ok(())
    }

    pub fn insert(&mut self, chat: Chat) -> Result<(), String> {
        self.insert_prepared(Self::prepare_insert(chat)?)
    }
    pub fn insert_prepared(&mut self, chat: PreparedChat) -> Result<(), String> {
        let id = chat.id.clone();
        self.load_prepared(chat, Vec::new())?;
        self.revision += 1;
        self.local = self.revision;
        self.dirty.insert(id, self.revision);
        Ok(())
    }
    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        let chat = self.get(id).ok_or("Chat unavailable.")?;
        if chat.running().is_some() {
            return Err("Stop the reply before deleting.".into());
        }
        self.order.retain(|k| k != id);
        self.chats.remove(id);
        self.dirty.remove(id);
        self.incoming.remove(id);
        self.kept.remove(id);
        let meta = self.meta_mut();
        if let Some(queue) = &mut meta.queued_messages {
            queue.retain(|q| q.conversation_id != id);
        }
        meta.remove_rank(OrderSpace::Chats, id);
        meta.remove_rank(OrderSpace::Pinned, id);
        for key in ["pins", "snoozes"] {
            if let Some(entries) = meta.extra.get_mut(key).and_then(Value::as_array_mut) {
                entries.retain(|r| r["conversationId"] != id && r["chatId"] != id && r != id);
            }
        }
        self.removed.insert(id.to_owned(), self.revision);
        Ok(())
    }
    pub fn queue(&self, id: &str) -> impl Iterator<Item = &Queued> {
        self.meta
            .queued_messages
            .iter()
            .flatten()
            .filter(move |q| q.conversation_id == id)
    }
    pub fn enqueue(
        &mut self,
        id: &str,
        mut input: Input,
        from: &str,
        at: u64,
    ) -> Result<String, String> {
        let chat = self.get(id).ok_or("Chat unavailable.")?;
        input.validate(&chat.settings)?;
        uuid(from)?;
        let message_id = new_id();
        let text = std::mem::take(&mut input.text);
        let connection = input.mention_connection_id.take();
        let mut extra = input.details();
        if let Some(connection) = connection {
            extra.insert("mentionConnectionId".into(), json!(connection));
        }
        let queue = self.meta_mut().queued_messages.get_or_insert_with(Vec::new);
        queue.push(Queued {
            id: message_id.clone(),
            conversation_id: id.to_owned(),
            text,
            from: from.to_owned(),
            at: iso(at),
            extra,
        });
        queue.sort_by(|a, b| (&a.at, &a.id).cmp(&(&b.at, &b.id)));
        Ok(message_id)
    }
    pub fn unqueue(&mut self, id: &str) -> Option<Queued> {
        let i = self
            .meta
            .queued_messages
            .as_ref()?
            .iter()
            .position(|q| q.id == id)?;
        Some(self.meta_mut().queued_messages.as_mut()?.remove(i))
    }
    pub fn hold(&mut self, chat_id: &str) {
        if self.queue(chat_id).any(|q| !q.flag("held")) {
            for q in self
                .meta_mut()
                .queued_messages
                .iter_mut()
                .flatten()
                .filter(|q| q.conversation_id == chat_id)
            {
                q.extra.insert("held".into(), Value::Bool(true));
            }
        }
    }
    /// Apply after the platform has verified sign-in and connectivity for this
    /// exact account. A blocked send leaves history, archive state and draft alone.
    pub fn start(
        &mut self,
        id: &str,
        input: Option<Input>,
        options: RunOptions,
        at: u64,
    ) -> Result<Run, String> {
        self.start_message(id, input, options, false, at)
    }

    /// Only an explicit click on the newest complete Codex proposal changes
    /// the following reply to Build. The composer is independent of this turn.
    pub fn implement_plan(&mut self, id: &str, reply: &str, at: u64) -> Result<Run, String> {
        if self
            .get(id)
            .is_none_or(|chat| !chat.implementable_plan(reply))
        {
            return Err("This plan is no longer the latest reply.".into());
        }
        self.start_message(
            id,
            Some(Input::from("Please implement the plan.")),
            RunOptions::default(),
            true,
            at,
        )
    }

    pub fn model_list(&self, settings: &Settings) -> &[Value] {
        settings
            .connection_id
            .as_ref()
            .and_then(|id| self.models.get(id))
            .map_or_else(|| catalog::fallback(settings.provider), Vec::as_slice)
    }

    fn prepare_reply(
        &self,
        chat: &Chat,
        options: &RunOptions,
        implementation: bool,
        at: u64,
    ) -> Result<PreparedReply, String> {
        let conn = self
            .meta
            .fleet
            .validate_selection(&chat.settings, chat.location.as_ref())?;
        let connection_id = conn.id.clone();
        let environment_id = self.meta.fleet.host_of(&conn.environment_id).to_owned();
        let mut settings = chat.settings.clone();
        if implementation {
            settings.extra.remove("planMode");
        }
        if options.mission.is_some() {
            settings.extra.remove("persistent");
        }
        let instructions = self.meta.provider_instructions(settings.provider);
        let model_name = replies::selected_model_name(&settings.model, self.model_list(&settings));
        let mut response = Message::reply(settings, at);
        response
            .extra
            .insert("modelName".into(), Value::String(model_name));
        let run_id = response.run_id.clone().expect("new reply");
        if options.compact {
            response.extra.insert("compact".into(), json!(true));
        }
        if options.idle {
            response.extra.insert("idleCompact".into(), json!(true));
        }
        if let (Some(account), Some(env)) = (
            self.meta.fleet.account(&conn.account_id),
            self.meta.fleet.environment(&conn.environment_id),
        ) {
            let computer = self
                .meta
                .fleet
                .computers
                .iter()
                .find(|c| c.id == env.computer_id)
                .map_or("Computer", |c| c.name.as_str());
            response.extra.insert(
                "executionLabel".into(),
                json!(format!("{} · {} / {}", account.name, computer, env.name)),
            );
        }
        Ok(PreparedReply {
            response,
            run_id,
            connection_id,
            environment_id,
            instructions,
        })
    }
    fn start_message(
        &mut self,
        id: &str,
        input: Option<Input>,
        options: RunOptions,
        implementation: bool,
        at: u64,
    ) -> Result<Run, String> {
        let chat = self.get(id).ok_or("Chat unavailable.")?;
        if chat.running().is_some() {
            return Err("Reply already running.".into());
        }
        if self.is_light(id) {
            return Err("Loading saved work.".into());
        }
        if let Some(input) = &input {
            input.validate(&chat.settings)?;
        } else if !options.compact
            && options.goal.is_none()
            && options.review.is_none()
            && chat.messages.is_empty()
        {
            return Err("No messages.".into());
        }
        let PreparedReply {
            response,
            run_id,
            connection_id,
            environment_id,
            instructions,
        } = self.prepare_reply(chat, &options, implementation, at)?;
        let chat = self.edit(id).expect("selected");
        if implementation {
            chat.settings.extra.remove("planMode");
        }
        if let Some(input) = input {
            if chat.title.is_empty() {
                chat.title = crate::naming::subject(&input.text);
                chat.extra.insert("titleStatus".into(), json!("pending"));
            }
            if chat.archived() {
                chat.extra.insert("archived".into(), Value::Bool(false));
            }
            chat.extra.remove("rewind");
            let mut message = input.message(at);
            if options.idle {
                message.extra.insert("idleCompact".into(), json!(true));
            }
            if let Some(source) = options.sent_by.label() {
                message.extra.insert("sentBy".into(), json!(source));
            }
            chat.messages.push(Arc::new(message));
        }
        if !options.idle {
            chat.updated_at = iso(at);
        }
        let index = chat.messages.len();
        let activity = Activity::from_message(&response);
        chat.messages.push(Arc::new(response));
        self.live.insert(
            run_id.clone(),
            Active {
                chat_id: id.into(),
                index,
                activity,
                context_revision: self.revision,
            },
        );
        Ok(Run {
            chat: self.chats[id].clone(),
            run_id,
            connection_id,
            environment_id,
            options,
            instructions,
        })
    }
    pub fn start_queued(&mut self, item_id: &str, at: u64) -> Result<Run, String> {
        self.start_queued_with(item_id, RunOptions::default(), at)
    }
    pub fn start_queued_with(
        &mut self,
        item_id: &str,
        options: RunOptions,
        at: u64,
    ) -> Result<Run, String> {
        let item = self
            .meta
            .queued_messages
            .iter()
            .flatten()
            .find(|q| q.id == item_id)
            .ok_or("Message no longer queued.")?;
        let run = self.start(
            &item.conversation_id.clone(),
            Some(Input::from(item)),
            options,
            at,
        )?;
        self.unqueue(item_id);
        Ok(run)
    }
    pub fn follow(&mut self, id: &str, run_id: &str) -> Result<(), String> {
        if self.is_light(id) {
            return Err("Loading saved work.".into());
        }
        let (index, message) = self
            .get(id)
            .and_then(|c| {
                c.messages
                    .iter()
                    .enumerate()
                    .find(|(_, m)| m.running() && m.run_id.as_deref() == Some(run_id))
            })
            .ok_or("Reply no longer running.")?;
        if let Some(old) = self.live.get(run_id)
            && old.chat_id != id
        {
            return Err("Run belongs to another chat.".into());
        }
        self.live.insert(
            run_id.to_string(),
            Active {
                chat_id: id.into(),
                index,
                activity: Activity::from_message(message),
                context_revision: self.revision,
            },
        );
        Ok(())
    }
    pub fn owner(&self, run_id: &str) -> Option<&str> {
        self.live.get(run_id).map(|v| v.chat_id.as_str())
    }
    pub fn apply(&mut self, run_id: &str, event: Event) -> Update {
        let Some(live) = self.live.get_mut(run_id) else {
            return Update::Ignored;
        };
        let Some(chat) = self.chats.get_mut(&live.chat_id) else {
            return Update::Ignored;
        };
        if !chat
            .messages
            .get(live.index)
            .is_some_and(|m| live.activity.owns(m))
        {
            return Update::Ignored;
        }
        let measurement = matches!(event, Event::Usage { .. } | Event::Compaction { .. });
        let result = live.activity.apply_current(event, || {
            Arc::make_mut(&mut Arc::make_mut(chat).messages[live.index])
        });
        if result.persisted() {
            self.revision += 1;
            self.local = self.revision;
            self.dirty.insert(live.chat_id.clone(), self.revision);
            if measurement {
                live.context_revision = self.revision;
            }
        }
        result
    }
    pub fn finish(
        &mut self,
        run_id: &str,
        status: Status,
        error: Option<&str>,
        duration: Option<u64>,
        at: u64,
    ) -> Option<String> {
        let id = self.finish_message(run_id, status, error, duration, at)?;
        if status != Status::Complete {
            self.hold(&id);
        }
        Some(id)
    }

    /// In a replicated workspace queue ownership must be checked separately
    /// after the reply. Observers cannot hold messages for a remote computer.
    pub fn finish_message(
        &mut self,
        run_id: &str,
        status: Status,
        error: Option<&str>,
        duration: Option<u64>,
        at: u64,
    ) -> Option<String> {
        if status == Status::Running {
            return None;
        }
        let live = self.live.remove(run_id)?;
        let id = live.chat_id;
        let chat = self.edit(&id)?;
        let message = chat.messages.get_mut(live.index)?;
        if message.run_id.as_deref() != Some(run_id) || !message.running() {
            return None;
        }
        Arc::make_mut(message).finish(status, error, duration);
        if !message.flag("idleCompact") {
            chat.updated_at = iso(at);
        }
        Some(id)
    }
}

impl Fleet {
    pub fn host_of<'a>(&'a self, id: &'a str) -> &'a str {
        self.environment(id)
            .and_then(|env| env.get("discoveredOn").as_str())
            .unwrap_or(id)
    }
}

struct PreparedReply {
    response: Message,
    run_id: String,
    connection_id: String,
    environment_id: String,
    instructions: Option<String>,
}
mod takeover;
pub use takeover::Takeover;
mod projection;
mod recorded;
pub use projection::StoredProjection;

#[cfg(test)]
mod replace_tests {
    use super::*;

    #[test]
    fn prepared_insert_rechecks_duplicate_ids_before_touching_order() {
        let mut store = Store::default();
        let mut chat = Chat::new(Settings::default(), None, 1);
        let id = chat.id.clone();
        let first = Store::prepare_insert(chat.clone()).unwrap();
        let second = Store::prepare_insert(chat.clone()).unwrap();
        assert_eq!(first.id, id);
        store.insert_prepared(first).unwrap();
        assert_eq!(store.revision(), 1);
        assert!(store.insert_prepared(second).is_err());
        assert_eq!(store.revision(), 1);
        let patch = store.outgoing().unwrap();
        assert_eq!(patch.order, vec![id]);
        assert_eq!(patch.upsert.len(), 1);
        chat.id.clear();
        assert!(Store::prepare_insert(chat).is_err());
    }

    #[test]
    fn compare_and_swap_keeps_history_snapshots_and_rollback_local() {
        let mut store = Store::default();
        let chat = Chat::new(Settings::default(), None, 1);
        let id = chat.id.clone();
        store.load(chat, vec![]).unwrap();
        let original = store.snapshot(&id).unwrap();
        let mut next = (*original).clone();
        next.extra.insert("historyRevision".into(), json!(1));
        let next = Arc::new(next);
        let nav = store.navigation_revision();
        store.replace_idle(&original, next.clone()).unwrap();
        assert!(store.navigation_revision() > nav);
        let saved = store.outgoing().unwrap();
        assert!(Arc::ptr_eq(&saved.upsert[0], &next));
        assert_eq!(saved.upsert.len(), 1);
        let revision = store.revision();
        assert!(store.replace_idle(&original, next.clone()).is_err());
        assert_eq!(store.revision(), revision);
        store.replace_idle(&next, original.clone()).unwrap();
        store.saved(saved.revision);
        assert!(Arc::ptr_eq(&store.outgoing().unwrap().upsert[0], &original));
        assert_eq!(saved.upsert[0].get("historyRevision"), 1);
        store.edit(&id).unwrap().title = "Changed while saving".into();
        assert!(store.replace_idle(&original, next).is_err());
        assert_eq!(store.get(&id).unwrap().title, "Changed while saving");
    }

    #[test]
    fn replacement_cannot_change_owners_or_overwrite_live_or_partial_chats() {
        let mut store = Store::default();
        let mut chat = Chat::new(Settings::default(), None, 1);
        let id = chat.id.clone();
        store.load(chat.clone(), vec![]).unwrap();
        let before = store.snapshot(&id).unwrap();
        let other = Chat::new(Settings::default(), None, 2);
        assert!(store.replace_idle(&before, Arc::new(other)).is_err());
        let mut switched = chat.clone();
        switched.settings.connection_id = Some(new_id());
        assert!(store.replace_idle(&before, Arc::new(switched)).is_err());
        let reply = Message::reply(chat.settings.clone(), 3);
        let message = reply.id.clone();
        chat.messages.push(Arc::new(reply));
        let live = Arc::new(chat.clone());
        assert!(store.replace_idle(&before, live.clone()).is_err());
        store
            .receive(None, vec![live.clone()], &[], Default::default(), false)
            .unwrap();
        assert!(store.replace_idle(&live, before.clone()).is_err());
        Arc::make_mut(&mut chat.messages[0]).finish(Status::Complete, None, None);
        let light = Arc::new(chat);
        store
            .receive(
                None,
                vec![light.clone()],
                &[],
                [(id, vec![message])].into(),
                false,
            )
            .unwrap();
        assert!(store.replace_idle(&light, before).is_err());
        assert!(!store.unsaved());
    }
}
