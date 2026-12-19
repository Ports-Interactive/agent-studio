use crate::{ImportResult, Result, imported_chat, timestamp};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use studio_domain::{Fleet, Location, Meta, Provider, new_id, uuid};

pub(crate) fn digest(text: &str, n: usize) -> bool {
    text.len() == n
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

fn account<'a>(fleet: &'a Fleet, id: &str) -> Option<&'a str> {
    fleet.owner(id).map(|a| a.name.as_str())
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: String,
    pub provider: Provider,
    pub environment_id: String,
    pub connection_id: Option<String>,
}
impl Source {
    pub fn parse(value: Value) -> Result<Vec<Self>> {
        let sources: Vec<Self> =
            serde_json::from_value(value).map_err(|_| "Invalid chat sources.")?;
        let mut seen = HashSet::new();
        for s in &sources {
            if s.id.is_empty() || s.provider == Provider::Gemini || !seen.insert(&s.id) {
                return Err("Invalid chat sources.".into());
            }
            uuid(&s.environment_id)?;
            if let Some(connection) = &s.connection_id {
                uuid(connection)?;
            }
        }
        Ok(sources)
    }
    pub fn label(&self, fleet: &Fleet) -> String {
        let name = self.provider.name();
        let profile = self
            .connection_id
            .as_deref()
            .map(|id| account(fleet, id).unwrap_or("a removed account"))
            .unwrap_or("this computer's CLI");
        let place = fleet
            .environment(&self.environment_id)
            .filter(|e| e.platform == "wsl")
            .map(|e| format!(" in {}", e.name))
            .unwrap_or_default();
        format!("{name} chats of {profile}{place}")
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    Desktop,
    Cli,
    Sdk,
    Ide,
    Exec,
    Studio,
    Other,
}
impl Origin {
    pub fn label(self, provider: Provider) -> &'static str {
        match self {
            Self::Desktop if provider == Provider::Claude => "Claude app",
            Self::Desktop => "Codex app",
            Self::Cli => "Terminal",
            Self::Sdk => "Another app",
            Self::Ide => "Editor",
            Self::Exec if provider == Provider::Codex => "codex exec",
            Self::Exec => "Script",
            Self::Studio => "Agent Studio",
            Self::Other if provider == Provider::Claude => "Claude Code",
            Self::Other => "Codex",
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub key: String,
    pub session: String,
    pub title: String,
    #[serde(default)]
    pub preview: String,
    pub path: String,
    pub origin: Origin,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub model: Option<String>,
    #[serde(default)]
    pub archived: bool,
    pub bytes: Option<u64>,
    pub location: Option<Location>,
    pub connection_id: Option<String>,
    pub unavailable: Option<String>,
    pub conversation_id: Option<String>,
    #[serde(default)]
    pub imported: bool,
}
impl Candidate {
    fn check(&self) -> Result<()> {
        if !digest(&self.key, 32) || !digest(&self.session, 32) {
            return Err("Invalid chat key.".into());
        }
        for id in [&self.connection_id, &self.conversation_id]
            .into_iter()
            .flatten()
        {
            uuid(id)?;
        }
        if let Some(location) = &self.location {
            uuid(&location.computer_id)?;
            uuid(&location.environment_id)?;
            if let Some(target) = &location.execution_environment_id {
                uuid(target)?
            }
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
struct Batch {
    source: String,
    chats: Vec<Candidate>,
    #[serde(default)]
    truncated: bool,
}

#[derive(Debug)]
pub struct Listing {
    source: Source,
    truncated: bool,
    rows: Vec<Listed>,
}

impl Listing {
    pub fn parse(source: Source, value: Value) -> Result<Self> {
        let batch: Batch = serde_json::from_value(value).map_err(|_| "Invalid chat listing.")?;
        if batch.source != source.id {
            return Err("The chat source changed.".into());
        }
        let mut rows = Vec::with_capacity(batch.chats.len());
        for chat in batch.chats {
            chat.check()?;
            let provider = source.provider;
            let updated = chat
                .updated_at
                .as_deref()
                .and_then(timestamp)
                .unwrap_or_default();
            let time = chat
                .updated_at
                .as_deref()
                .or(chat.created_at.as_deref())
                .and_then(timestamp);
            let words = format!("{}\n{}\n{}", chat.title, chat.preview, chat.path).to_lowercase();
            let account = chat.connection_id.clone().unwrap_or_else(|| {
                format!(
                    "none:{}:{}",
                    provider.id(),
                    chat.location.as_ref().map_or("", |l| &l.environment_id)
                )
            });
            rows.push(Listed {
                provider,
                chat,
                account,
                time,
                words,
                updated,
            });
        }
        Ok(Self {
            source,
            truncated: batch.truncated,
            rows,
        })
    }
}

#[derive(Debug)]
pub struct Listed {
    pub provider: Provider,
    pub chat: Candidate,
    pub account: String,
    pub time: Option<u64>,
    words: String,
    updated: u64,
}
impl Listed {
    pub fn account_label(&self, fleet: &Fleet) -> String {
        if let Some(connection) = &self.chat.connection_id {
            account(fleet, connection)
                .unwrap_or("Removed account")
                .to_owned()
        } else {
            format!("No {} account", self.provider.name())
        }
    }

    fn environment<'a>(&'a self, fleet: &'a Fleet) -> Option<&'a str> {
        if let Some(connection) = &self.chat.connection_id {
            Some(&fleet.connection(connection)?.environment_id)
        } else {
            Some(&self.chat.location.as_ref()?.environment_id)
        }
    }
    fn newer(&self, previous: &Self) -> bool {
        self.updated > previous.updated
            || self.updated == previous.updated
                && self.chat.bytes.unwrap_or_default() > previous.chat.bytes.unwrap_or_default()
    }
}

#[derive(Debug, PartialEq)]
pub struct Filter {
    pub id: String,
    pub label: String,
    pub detail: String,
    pub provider: Option<Provider>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub saved: usize,
    pub notes: usize,
    pub stopping: bool,
}
impl Progress {
    pub fn summary(&self) -> String {
        if self.saved == 0 {
            return String::new();
        }
        let mut s = format!("Imported {} into History.", count(self.saved));
        if self.notes > 0 {
            s.push_str(" Some images or records could not be read.");
        }
        s
    }
}
fn count(n: usize) -> String {
    format!("{n} {}", if n == 1 { "chat" } else { "chats" })
}

#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub key: String,
    pub session: String,
    pub id: String,
    pub connection: Option<String>,
    pub provider: Provider,
}
impl Job {
    pub fn args(&self) -> Value {
        json!({"key":self.key,"conversationId":self.id,"connectionId":self.connection})
    }
    pub fn convert(&self, value: Value, meta: &Meta, now: u64) -> Result<ImportResult> {
        let imported = imported_chat(value, self.id.clone(), meta, now)?;
        if imported.chat.settings.provider != self.provider
            || self.connection.is_some() && imported.chat.settings.connection_id != self.connection
        {
            return Err("The account changed. Read chats again.".into());
        }
        Ok(imported)
    }
}

#[derive(Debug, Default)]
pub struct Catalog {
    rows: Vec<Listed>,
    /// A session is shared by copies in different profiles or WSL. Keep the
    /// selection stable when the slower reader provides a more recent copy.
    slots: HashMap<String, usize>,
    imported: HashMap<String, String>,
    selected: HashSet<String>,
    reading: HashMap<String, Source>,
    loading: bool,
    ordered: Vec<usize>,
    visible: Vec<usize>,
    visible_slots: Vec<bool>,
    selection: (usize, usize),
    query: String,
    account: Option<String>,
    studio: bool,
    truncated: bool,
    failures: Vec<String>,
    errors: Vec<String>,
    progress: Progress,
    jobs: VecDeque<usize>,
    pending: Option<Job>,
}
impl Catalog {
    pub fn begin_read(&mut self) -> bool {
        if self.busy() || self.loading {
            return false;
        }
        self.rows.clear();
        self.slots.clear();
        self.ordered.clear();
        self.visible.clear();
        self.visible_slots.clear();
        self.selection = (0, 0);
        self.reading.clear();
        self.failures.clear();
        self.selected.clear();
        self.errors.clear();
        self.loading = true;
        self.truncated = false;
        self.progress = Progress::default();
        true
    }
    pub fn sources(&mut self, sources: Result<Vec<Source>>) -> Vec<Source> {
        if !self.loading || !self.reading.is_empty() {
            return vec![];
        }
        let list = match sources {
            Err(error) => {
                self.failures.push(error);
                vec![]
            }
            Ok(list) => list,
        };
        self.reading
            .extend(list.iter().map(|s| (s.id.clone(), s.clone())));
        self.loading = !self.reading.is_empty();
        list
    }

    pub fn listed(&mut self, source: &Source, answer: Result<Listing>, fleet: &Fleet) -> bool {
        if self.reading.get(&source.id) != Some(source) {
            return false;
        }
        self.reading.remove(&source.id);
        self.loading = !self.reading.is_empty();
        match answer {
            Err(error) => self
                .failures
                .push(format!("{} · {error}", source.label(fleet))),
            Ok(list) if list.source != *source => {
                self.failures.push("The chat source changed.".to_string())
            }
            Ok(list) => {
                self.truncated |= list.truncated;
                for row in list.rows {
                    let session = &row.chat.session;
                    if let Some(index) = self.slots.get(session).copied() {
                        if !row.newer(&self.rows[index]) {
                            continue;
                        }
                        if row.chat.location.is_none() || row.chat.conversation_id.is_some() {
                            self.selected.remove(session);
                        }
                        self.rows[index] = row;
                    } else {
                        self.slots.insert(session.clone(), self.rows.len());
                        self.rows.push(row);
                    }
                }
                self.ordered = (0..self.rows.len()).collect();
                self.ordered
                    .sort_by_key(|i| std::cmp::Reverse(self.rows[*i].updated));
            }
        }
        if !self.loading
            && let Some(id) = &self.account
            && !self.rows.iter().any(|r| r.account == *id && self.shown(r))
        {
            self.account = None;
        }
        self.refresh();
        true
    }
    pub fn loading(&self) -> bool {
        self.loading
    }
    pub fn reading(&self) -> usize {
        self.reading.len()
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn truncated(&self) -> bool {
        self.truncated
    }
    pub fn failures(&self) -> impl Iterator<Item = &str> {
        self.failures.iter().chain(&self.errors).map(String::as_str)
    }
    pub fn visible(&self) -> &[usize] {
        &self.visible
    }
    pub fn row(&self, index: usize) -> Option<&Listed> {
        self.rows.get(index)
    }
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
    pub fn progress(&self) -> Progress {
        self.progress
    }
    pub fn active_filter(&self) -> &str {
        self.account.as_deref().unwrap_or("all")
    }
    pub fn studio(&self) -> bool {
        self.studio
    }

    fn shown(&self, row: &Listed) -> bool {
        self.studio
            || row.chat.origin != Origin::Studio
            || row.chat.imported
            || self.imported.contains_key(&row.chat.session)
    }
    pub fn conversation<'a>(&'a self, row: &'a Listed) -> Option<&'a str> {
        self.imported
            .get(&row.chat.session)
            .or(row.chat.conversation_id.as_ref())
            .map(String::as_str)
    }
    pub fn imported(&self, row: &Listed) -> bool {
        row.chat.imported || self.imported.contains_key(&row.chat.session)
    }
    pub fn filters(&self, fleet: &Fleet) -> Vec<Filter> {
        let mut counts = HashMap::<&str, (&Listed, usize)>::new();
        let mut locations = HashSet::new();
        let mut total = 0usize;
        for row in self.rows.iter().filter(|r| self.shown(r)) {
            let (_, n) = counts.entry(&row.account).or_insert_with(|| {
                locations.insert(row.environment(fleet));
                (row, 0)
            });
            *n += 1;
            total += 1;
        }
        let mut options = Vec::new();
        for (id, (row, n)) in counts {
            let name = row.provider.name();
            let place = if locations.len() > 1 {
                row.environment(fleet)
                    .and_then(|env| fleet.environment(env))
                    .map(|env| format!(" · {}", env.name))
                    .unwrap_or_default()
            } else {
                String::new()
            };
            options.push(Filter {
                id: id.to_owned(),
                provider: Some(row.provider),
                label: row.account_label(fleet),
                detail: format!("{name}{place} · {}", count(n)),
            });
        }
        options.sort_by(|a, b| {
            a.provider
                .map(Provider::id)
                .cmp(&b.provider.map(Provider::id))
                .then_with(|| a.label.cmp(&b.label))
                .then_with(|| a.id.cmp(&b.id))
        });
        options.insert(
            0,
            Filter {
                id: "all".into(),
                provider: None,
                label: "All accounts".into(),
                detail: count(total),
            },
        );
        options
    }
    pub fn search(&mut self, text: String) {
        if self.query != text {
            self.query = text;
            self.refresh();
        }
    }
    pub fn filter(&mut self, id: &str) {
        self.account = (id != "all" && self.rows.iter().any(|r| r.account == id && self.shown(r)))
            .then(|| id.to_owned());
        self.refresh();
    }
    pub fn toggle_studio(&mut self) {
        self.studio = !self.studio;
        if self
            .account
            .as_ref()
            .is_some_and(|id| !self.rows.iter().any(|r| r.account == *id && self.shown(r)))
        {
            self.account = None
        }
        self.refresh();
    }
    fn refresh(&mut self) {
        let lower = self.query.to_lowercase();
        let words = lower.split_whitespace().collect::<Vec<_>>();
        self.visible_slots = vec![false; self.rows.len()];
        self.visible = self
            .ordered
            .iter()
            .copied()
            .filter(|i| {
                let row = &self.rows[*i];
                self.shown(row)
                    && self.account.as_ref().is_none_or(|id| *id == row.account)
                    && words.iter().all(|word| row.words.contains(word))
            })
            .collect();
        let mut selected = 0;
        let mut available = 0;
        for i in &self.visible {
            self.visible_slots[*i] = true;
            let row = &self.rows[*i];
            if self.selectable(row) {
                available += 1;
                selected += usize::from(self.chosen(row));
            }
        }
        self.selection = (selected, available);
    }
    pub fn selected(&self) -> usize {
        self.selected.len()
    }
    pub fn chosen(&self, row: &Listed) -> bool {
        self.selected.contains(&row.chat.session)
    }
    pub fn selectable(&self, row: &Listed) -> bool {
        self.conversation(row).is_none() && row.chat.location.is_some()
    }
    pub fn selection(&self) -> (usize, usize) {
        self.selection
    }
    pub fn toggle(&mut self, index: usize) {
        let Some(row) = self.rows.get(index) else {
            return;
        };
        if self.busy() || !self.visible_slots[index] || !self.selectable(row) {
            return;
        }
        if !self.selected.remove(&row.chat.session) {
            self.selected.insert(row.chat.session.clone());
            self.selection.0 += 1;
        } else {
            self.selection.0 -= 1;
        }
    }
    pub fn choose_visible(&mut self) {
        if self.busy() {
            return;
        }
        let (selected, total) = self.selection();
        for i in &self.visible {
            let row = &self.rows[*i];
            if !self.selectable(row) {
                continue;
            }
            if selected == total {
                self.selected.remove(&row.chat.session);
            } else {
                self.selected.insert(row.chat.session.clone());
            }
        }
        self.selection.0 = if selected == total { 0 } else { total };
    }
    pub fn start(&mut self) -> Option<Job> {
        if self.busy() || self.loading || self.selected.is_empty() {
            return None;
        }
        self.errors.clear();
        let jobs = self
            .ordered
            .iter()
            .copied()
            .filter(|i| self.chosen(&self.rows[*i]) && self.selectable(&self.rows[*i]))
            .collect::<VecDeque<_>>();
        self.progress = Progress {
            total: jobs.len(),
            ..Progress::default()
        };
        self.jobs = jobs;
        self.next_job()
    }
    fn next_job(&mut self) -> Option<Job> {
        self.pending = self.jobs.pop_front().map(|index| {
            let row = &self.rows[index];
            Job {
                key: row.chat.key.clone(),
                session: row.chat.session.clone(),
                id: new_id(),
                connection: row.chat.connection_id.clone(),
                provider: row.provider,
            }
        });
        self.pending.clone()
    }
    pub fn stop_after_current(&mut self) {
        if self.busy() {
            self.progress.stopping = true;
            self.jobs.clear();
        }
    }
    /// Only acknowledge a successful import after the caller's save completes.
    pub fn finished(&mut self, job: &Job, answer: Result<usize>) -> Option<Job> {
        if self.pending.as_ref() != Some(job) {
            return None;
        }
        self.progress.done += 1;
        match answer {
            Err(error) => {
                let title = &self.rows[self.slots[&job.session]].chat.title;
                self.errors.push(format!("{title} · {error}"));
            }
            Ok(notes) => {
                self.progress.saved += 1;
                self.progress.notes += notes;
                self.imported.insert(job.session.clone(), job.id.clone());
                self.selected.remove(&job.session);
                let slot = self.slots[&job.session];
                if self.visible_slots[slot] {
                    self.selection.0 -= 1;
                    self.selection.1 -= 1;
                } else if self.rows[slot].chat.origin == Origin::Studio {
                    // An import stays visible with "Show Agent Studio" off.
                    self.refresh();
                }
            }
        }
        self.next_job()
    }
}
