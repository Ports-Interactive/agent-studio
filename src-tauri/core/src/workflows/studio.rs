//! What a run does to chats, accounts, screens and computers in the app, and what it reads of them:
//! the `Host` of the app's workflows, which the window's page was before the app took it over
//! (docs/decisions/one-core.md) (`workflowHost` in src/routes/+page.svelte). Its rules of accounts
//! and computers are the page's (`workflowReadiness`, `workflowLeastUsed`, `environmentOnline`,
//! `connectionStatus`), ported one by one; change both together.
use super::{
    calls,
    chat::{self, Chat},
    host::{
        Account, Command, CommandOutcome, Computer, Here, Host, Listed, NewChat, Progress,
        Readiness, ScreenOutcome, Unmade,
    },
    js,
    model::{Definition, Run},
    saved::{self, Chats},
    supervisor::Workflows,
    usage::{least_used, Candidate},
};
use crate::{
    relay_sync::{
        chats::INTERRUPTED,
        json::{list, text},
    },
    sends::{
        limits::Reading,
        places::{self, Place},
    },
    workspace_file::Edited,
    App,
};
use serde_json::{json, Map, Value};
use std::{
    collections::{HashMap, HashSet},
    future::Future,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

/// How long a reading of another computer's account stands before it is read again.
const READ_AGAIN: Duration = Duration::from_secs(60);
/// How long the computer that runs an account, or its CLI, is waited for to say something of it.
const ANSWERED_WITHIN: Duration = Duration::from_secs(15);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An account as it was last found: installed, signed in, and how.
#[derive(Clone, Debug, Default)]
struct Status {
    installed: bool,
    auth: String,
    detail: String,
}

pub struct Studio {
    app: App,
    root: PathBuf,
    installation: crate::profiles::Installation,
    chats: Chats,
    /// The readings of other computers' accounts, by connection, with when each was asked for.
    readings: Mutex<HashMap<String, (Instant, Option<Reading>)>>,
    /// Chats whose process goes once their running reply ends, with whether their run ended, which
    /// closes them then.
    releases: Mutex<HashMap<String, bool>>,
    /// The models each account's CLI listed lately, by agent and account.
    catalogs: Mutex<HashMap<String, (Instant, Value)>>,
    /// The accounts of this computer whose CLI is being asked how they are.
    checking: Mutex<std::collections::HashSet<String>>,
}

impl Studio {
    pub fn new(app: &App) -> Self {
        let root = app.path().app_local_data_dir().unwrap_or_default();
        let installation =
            crate::profiles::installation(app).unwrap_or_else(|_| crate::profiles::Installation {
                id: String::new(),
                computer_id: String::new(),
                name: String::new(),
                platform: String::new(),
                distribution: None,
                server: false,
            });
        Self {
            app: app.clone(),
            root,
            installation,
            chats: Chats::default(),
            readings: Mutex::default(),
            releases: Mutex::default(),
            catalogs: Mutex::default(),
            checking: Mutex::default(),
        }
    }

    /// Asks the CLI of an account of this computer how it is, when nothing found that yet: a window
    /// checked its accounts as it started, and with none a run that needs one checks it. Tests ask
    /// no CLI.
    fn check_unknown(&self, connection: &str, provider: &str) {
        if cfg!(test) || !lock(&self.checking).insert(connection.to_owned()) {
            return;
        }
        let (app, provider, connection) =
            (self.app.clone(), provider.to_owned(), connection.to_owned());
        crate::runtime::spawn(async move {
            let check = crate::sends::accounts::check(&app, &provider, Some(&connection));
            let _ = crate::panics::caught(check).await;
            let studio = crate::workflows::supervisor::host(&app);
            lock(&studio.checking).remove(&connection);
            if let Some(flows) = app.try_state::<Workflows>() {
                flows.wake();
            }
        });
    }

    /// Whether this app runs as a server.
    pub fn server(&self) -> bool {
        self.installation.server || crate::server::active()
    }

    /// Everything the workspace holds but its chats.
    fn rest(&self) -> Arc<Map<String, Value>> {
        self.chats.rest(&self.root)
    }

    fn block<T>(&self, work: impl std::future::Future<Output = T>) -> T {
        crate::runtime::handle().block_on(work)
    }

    /// The computer that runs an environment's CLIs, where that is another than this one.
    fn remote(&self, environment: &str) -> Option<String> {
        let fleet = self.fleet();
        let host = places::execution_host(&fleet, environment);
        (host != self.installation.id).then(|| host.to_owned())
    }
    /// The computer that runs an account, where that is another than this one.
    fn remote_account(&self, connection: Option<&str>) -> Option<String> {
        let fleet = self.fleet();
        let found = places::connection(&fleet, connection?)?;
        self.remote(text(found, "environmentId")?)
    }

    /// How the relay knows the other computers, while it is recent.
    fn peers(&self) -> Vec<Value> {
        crate::devices::routed::peers(&self.app)
    }

    /// How an account was last found (`connectionStatus`): here, or as its computer says.
    fn status(&self, connection: &str) -> Option<Status> {
        let fleet = self.fleet();
        let found = places::connection(&fleet, connection)?;
        let environment = text(found, "environmentId")?;
        match self.remote(environment) {
            None => {
                let sends = self.app.try_state::<crate::sends::Sends>()?;
                let status = sends.accounts.status(connection)?;
                Some(Status {
                    installed: status.installed,
                    auth: status.auth,
                    detail: status.detail,
                })
            }
            Some(host) => {
                let peers = self.peers();
                let peer = peers.iter().find(|peer| {
                    text(peer, "environmentId") == Some(&host) && peer["online"] == true
                })?;
                let mut connections = list(peer, "connections").iter();
                let status =
                    connections.find(|status| text(status, "connectionId") == Some(connection))?;
                Some(Status {
                    installed: status["installed"] == true,
                    auth: text(status, "auth").unwrap_or_default().into(),
                    detail: text(status, "detail").unwrap_or_default().into(),
                })
            }
        }
    }
    /// The CLI reports this account signed out (`needsSignIn`).
    fn needs_sign_in(&self, connection: &str) -> bool {
        self.status(connection)
            .is_some_and(|status| status.installed && status.auth == "login")
    }
    /// Whether an account can be chosen (`canChooseConnection`).
    fn can_choose(&self, connection: &str) -> bool {
        if let Some(status) = self.status(connection) {
            return status.installed;
        }
        let fleet = self.fleet();
        let found = places::connection(&fleet, connection);
        found
            .and_then(|found| text(found, "environmentId"))
            .is_some_and(|environment| self.remote(environment).is_none())
    }

    /// An account's name.
    fn account_name(&self, connection: &str) -> String {
        let fleet = self.fleet();
        let account =
            places::connection(&fleet, connection).and_then(|found| text(found, "accountId"));
        let mut accounts = list(&fleet, "accounts").iter();
        let found = accounts.find(|found| account.is_some() && text(found, "id") == account);
        found
            .and_then(|found| text(found, "name"))
            .unwrap_or_default()
            .to_owned()
    }

    /// What a computer is called (`computerNameOf`).
    pub fn computer_name(&self, environment: &str) -> Option<String> {
        let fleet = self.fleet();
        let views = views(&fleet);
        let view = views.iter().find(|view| {
            view.environments
                .iter()
                .any(|known| text(known, "id") == Some(environment))
        });
        view.map(|view| view.name.clone())
            .or_else(|| {
                let mut environments = list(&fleet, "environments").iter();
                let found = environments.find(|found| text(found, "id") == Some(environment));
                found
                    .and_then(|found| text(found, "name"))
                    .map(str::to_owned)
            })
            .filter(|name| !name.is_empty())
    }
    fn computer_name_or(&self, environment: Option<&str>) -> String {
        environment
            .and_then(|environment| self.computer_name(environment))
            .unwrap_or_else(|| "A computer".into())
    }

    /// The accounts of an agent that a chat in this place may run on (`locationConnections`).
    fn place_connections(&self, place: &Place, provider: &str) -> Vec<String> {
        let fleet = self.fleet();
        let environments = list(&fleet, "environments");
        let find = |id: &str| {
            environments.iter().find(|found| {
                text(found, "id") == Some(id)
                    && text(found, "computerId") == Some(&place.computer_id)
            })
        };
        let execution = place
            .execution_environment_id
            .as_deref()
            .unwrap_or(&place.environment_id);
        let (Some(folder), Some(running)) = (find(&place.environment_id), find(execution)) else {
            return Vec::new();
        };
        let reaches = text(folder, "id") == text(running, "id")
            || text(running, "platform") == Some("windows")
                && text(folder, "platform") == Some("wsl")
                && text(folder, "discoveredOn") == text(running, "id");
        if !reaches {
            return Vec::new();
        }
        let of_agent: HashSet<&str> = list(&fleet, "accounts")
            .iter()
            .filter(|account| text(account, "provider") == Some(provider))
            .filter_map(|account| text(account, "id"))
            .collect();
        list(&fleet, "connections")
            .iter()
            .filter(|connection| text(connection, "environmentId") == text(running, "id"))
            .filter(|connection| {
                text(connection, "accountId").is_some_and(|account| of_agent.contains(account))
            })
            .filter_map(|connection| text(connection, "id").map(str::to_owned))
            .collect()
    }

    /// Where a step or agent runs that names no place: this computer.
    fn place_or_here(&self, place: Option<&Place>) -> Place {
        place.cloned().unwrap_or_else(|| Place {
            computer_id: self.installation.computer_id.clone(),
            environment_id: self.installation.id.clone(),
            ..Place::default()
        })
    }

    /// The accounts balancing leaves out where Settings keeps others (`balancingLeftOut`).
    fn left_out(&self) -> HashSet<String> {
        let rest = self.rest();
        let preferences = &rest.get("preferences").cloned().unwrap_or_default();
        if preferences["balanceAccounts"] != true {
            return HashSet::new();
        }
        if let Some(Value::Array(connections)) = preferences.get("balanceExcludedConnections") {
            return connections
                .iter()
                .filter_map(|id| id.as_str().map(str::to_owned))
                .collect();
        }
        let accounts: HashSet<&str> = list(preferences, "balanceExcluded")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let fleet = self.fleet();
        list(&fleet, "connections")
            .iter()
            .filter(|found| text(found, "accountId").is_some_and(|id| accounts.contains(id)))
            .filter_map(|found| text(found, "id").map(str::to_owned))
            .collect()
    }

    /// Of the accounts here, those a workflow may take: those Settings keeps in balancing, all where
    /// it keeps none (`workflowCandidates`).
    fn candidates(&self, here: Vec<String>, usable: impl Fn(&str) -> bool) -> Vec<String> {
        let left = self.left_out();
        let kept: Vec<String> = here
            .iter()
            .filter(|id| !left.contains(*id))
            .cloned()
            .collect();
        let pool = if kept.is_empty() { here } else { kept };
        pool.into_iter().filter(|id| usable(id)).collect()
    }

    /// A chat's running reply that this computer should run but holds no run for, left so by the
    /// app's last stop with no window to end it: it ends here as interrupted, and its workflow goes
    /// on with it.
    fn ended_if_dead(&self, chat: &Chat) -> bool {
        let Some(reply) = chat.running() else {
            return false;
        };
        let Some(flows) = self.app.try_state::<Workflows>() else {
            return false;
        };
        let connection = text(&reply["settings"], "connectionId").filter(|id| !id.is_empty());
        let run = text(reply, "runId").unwrap_or_default().to_owned();
        let ours = self
            .remote_account(connection.or(chat.connection()))
            .is_none();
        if !flows.going() || !ours || run.is_empty() {
            return false;
        }
        let runs = self.app.state::<crate::runner::Runs>();
        let live = runs.0.lock().is_ok_and(|active| active.contains_key(&run))
            || runs.2.get(&run).is_some()
            || self
                .app
                .try_state::<crate::devices::Devices>()
                .is_some_and(|devices| devices.holds(&run));
        if live {
            return false;
        }
        let chat = chat.id().to_owned();
        let ended = crate::chats::change_own(
            &self.app,
            Some(&chat),
            crate::chats::By::App,
            move |saved, _| {
                let mut whole: Value =
                    serde_json::from_str(saved).map_err(|_| "Unreadable chat")?;
                let Some(last) = whole["messages"]
                    .as_array_mut()
                    .and_then(|messages| messages.last_mut())
                    .filter(|last| {
                        text(last, "runId") == Some(&run) && last["status"] == "running"
                    })
                else {
                    return Ok((Edited::default(), false));
                };
                if let Some(last) = last.as_object_mut() {
                    crate::reply_record::apply::end(last, &Err(INTERRUPTED.into()), 0);
                }
                let text = serde_json::to_string(&whole).map_err(|_| "Unreadable chat")?;
                Ok((
                    Edited {
                        text: Some(text),
                        index: None,
                    },
                    true,
                ))
            },
        );
        self.block(ended).ok().flatten().unwrap_or(false)
    }

    /// What a chat's running reply asks now, while this computer runs it and the saved chat follows.
    fn live_requests(&self, chat: &Chat) -> Option<Vec<chat::Request>> {
        let reply = chat.running()?;
        let run = text(reply, "runId")?;
        let records = self.app.try_state::<crate::reply_record::Records>()?;
        records.asks(run)
    }

    /// A saved chat without the work of its replies: what it says, who wrote it and how it stands.
    pub fn light(&self, id: &str) -> Option<Arc<Value>> {
        self.chats.light(&self.root, id)
    }
    /// Whether a chat of this id is saved, or none before their list could be read.
    pub fn saves(&self, id: &str) -> Option<bool> {
        self.chats.saves(&self.root, id)
    }
    /// The saved chats missing among these, which cannot be read just now, with their titles (`Chats::unread`).
    pub fn unread(&self, heads: &[Arc<Listed>]) -> Vec<(String, String)> {
        self.chats.unread(&self.root, heads)
    }
    /// Everything the workspace holds but its chats.
    pub fn rest_of(&self) -> Arc<Map<String, Value>> {
        self.rest()
    }
    /// The accounts of an agent that a chat in this place may run on.
    pub fn connections_at(&self, place: &Place, provider: &str) -> Vec<String> {
        self.place_connections(place, provider)
    }
    /// Whether messages the user queued for a chat wait to be sent, none of them held.
    pub fn queued(&self, chat: &str) -> bool {
        let rest = self.rest();
        let queues = crate::sends::queue::by_chat(&rest);
        queues.get(chat).is_some_and(|queued| {
            queued
                .iter()
                .any(|message| !crate::sends::queue::is_held(message))
        })
    }
    /// The computer that runs a chat: its account's, else its folder's (`chatHost`).
    pub fn chat_host(&self, head: &Listed) -> Option<String> {
        let fleet = self.fleet();
        let connection = text(&head.settings, "connectionId")
            .and_then(|id| places::connection(&fleet, id))
            .and_then(|found| text(found, "environmentId"));
        let place = head
            .location
            .as_ref()
            .map(|place| place.environment_id.as_str());
        let environment = connection.or(place)?;
        Some(places::execution_host(&fleet, environment).to_owned())
    }
    /// The models an account's CLI offers, asked again at most every five minutes, or none known.
    pub fn models(&self, app: &App, provider: &str, connection: Option<&str>) -> Option<Value> {
        let key = format!("{provider}:{}", connection.unwrap_or_default());
        if let Some((at, models)) = lock(&self.catalogs).get(&key) {
            if at.elapsed() < Duration::from_secs(5 * 60) {
                return Some(models.clone());
            }
        }
        let asked = match self.remote_account(connection) {
            None => self
                .block(crate::requests::models(app, provider, connection))
                .ok()
                .and_then(|models| serde_json::to_value(models).ok()),
            Some(host) => {
                let args = json!({"provider": provider, "connectionId": connection});
                let id = uuid::Uuid::new_v4().to_string();
                let asked = crate::devices::routed::routed(app, &host, "models", args, &id);
                self.block(async {
                    tokio::time::timeout(ANSWERED_WITHIN, asked)
                        .await
                        .ok()?
                        .ok()
                })
            }
        }?;
        lock(&self.catalogs).insert(key, (Instant::now(), asked.clone()));
        Some(asked)
    }
    /// The account a new chat there starts on, as Settings has new chats choose it, else another that
    /// can answer; `starter` is the account of the chat that starts it (`newAccount`).
    pub fn new_account(
        &self,
        provider: &str,
        place: &Place,
        model: &str,
        starter: Option<&str>,
    ) -> Option<String> {
        let here = self.place_connections(place, provider);
        let rest = self.rest();
        let preferences = rest.get("preferences").cloned().unwrap_or_default();
        let chosen = if preferences["balanceAccounts"] == true {
            None
        } else {
            let own = here.iter().find(|id| Some(id.as_str()) == starter).cloned();
            own.or_else(|| {
                let remembered = text(&preferences["connectionByProvider"], provider);
                let fleet = self.fleet();
                let existing = |id: &&String| {
                    let found = places::connection(&fleet, id);
                    found.is_some_and(|found| text(found, "profile") == Some("existing"))
                        && self.status(id).is_some_and(|status| status.installed)
                };
                here.iter()
                    .find(|id| Some(id.as_str()) == remembered)
                    .or_else(|| here.iter().find(existing))
                    .or(here.first())
                    .cloned()
            })
        };
        let answers = chosen.as_deref().is_some_and(|chosen| {
            let reading = self.usage(Some(chosen), provider);
            let free = reading
                .and_then(|reading| reading.exhausted_until(provider, model, self.now()))
                .is_none();
            let settings = json!({"provider": provider, "model": model, "reasoning": "", "instructions": "", "connectionId": chosen});
            free && self.readiness(&settings, Some(place)).ready()
        });
        if answers {
            return chosen;
        }
        self.least_used(provider, Some(place), model, None)
            .or(chosen)
            .or_else(|| here.first().cloned())
    }
    /// Whether an account's usage was read within this time.
    pub fn knows_usage(&self, connection: &str, provider: &str, within: Duration) -> bool {
        let reading = self.usage(Some(connection), provider);
        reading.is_some_and(|reading| age_of(&reading) < within.as_secs())
    }
    /// Reads an account's usage again, until that is answered. Where it does not come in time, or fails, what was
    /// read before stays.
    pub fn reads_usage(&self, connection: &str, provider: &str) {
        let read = crate::panics::caught(self.usage_read(Some(connection), provider));
        self.block(async {
            let _ = tokio::time::timeout(ANSWERED_WITHIN, read).await;
        });
    }
    /// Reads again the usage of these accounts where it is not recent, waiting a little for the
    /// answers.
    pub fn fresh_usage(&self, connections: &[String]) {
        let fleet = self.fleet();
        let due: Vec<(String, String)> = connections
            .iter()
            .filter_map(|connection| {
                let found = places::connection(&fleet, connection)?;
                let account = text(found, "accountId")?;
                let mut accounts = list(&fleet, "accounts").iter();
                let provider = accounts
                    .find(|known| text(known, "id") == Some(account))
                    .and_then(|known| text(known, "provider"))?;
                let reading = self.usage(Some(connection), provider);
                let recent = reading.is_some_and(|reading| is_recent(&reading));
                (!recent).then(|| (connection.clone(), provider.to_owned()))
            })
            .collect();
        for (connection, provider) in &due {
            self.read_usage(Some(connection), provider);
        }
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(20)
            && due.iter().any(|(connection, provider)| {
                self.usage(Some(connection), provider)
                    .is_none_or(|reading| !is_recent(&reading))
            })
        {
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    /// Starts a chat for an agent of another, whose first message has these `marks`, and its first reply
    /// (`startForAgent`). Answers as `send_marked` does.
    #[allow(clippy::too_many_arguments)]
    pub fn start_for_agent(
        &self,
        id: &str,
        title: &str,
        place: Place,
        worktree: Option<Value>,
        settings: Value,
        message: &str,
        started_by: Value,
        marks: Value,
    ) -> Result<(String, String), String> {
        let now = js::iso(self.now());
        let fleet = self.fleet();
        let settings = self.starting_size(settings, true);
        let place = json!(inside_distribution(&fleet, place));
        let chat =
            crate::started_chats::new_chat(id, title, place, worktree, settings, started_by, &now);
        let text = serde_json::to_string(&chat).map_err(|_| "Cannot write the chat")?;
        self.block(crate::chats::add_own(&self.app, id, text))?;
        self.send_marked(id, message, marks, None, Box::new(|_, _| true))
    }
    /// Sends a chat a message that another chat's agent wrote, with the fields that say whose it is and who
    /// hears the answer (started_chats/requests.rs), where the chat is `still` as it was read. `settings` are
    /// those the chat has from then on, where it is given any. Answers the ids of the message and of the run of
    /// the reply that begins.
    pub fn send_marked(
        &self,
        chat: &str,
        message: &str,
        marks: Value,
        settings: Option<Value>,
        still: crate::sends::Still,
    ) -> Result<(String, String), String> {
        let mut written = crate::sends::letter::user_message(message, &js::iso(self.now()));
        if let Value::Object(marks) = marks {
            written.extend(marks);
        }
        let message = Value::Object(written);
        let id = text(&message, "id").unwrap_or_default().to_owned();
        let sent = crate::sends::by_app_while(&self.app, chat, message, (None, settings), still);
        let reply = self.block(sent)?;
        Ok((id, text(&reply, "runId").unwrap_or_default().to_owned()))
    }
    /// Settings with the auto-compaction size new chats of their agent start with: in place of any
    /// they had where `replace`, else only where they name none (`withStartingSize`).
    fn starting_size(&self, mut settings: Value, replace: bool) -> Value {
        if !replace && settings.get("autoCompactTokens").is_some() {
            return settings;
        }
        let provider = text(&settings, "provider").unwrap_or_default().to_owned();
        let rest = self.rest();
        let size = rest
            .get("autoCompactDefaults")
            .and_then(|defaults| defaults[&provider].as_u64())
            .filter(|_| provider == "claude" || provider == "codex");
        if let Some(fields) = settings.as_object_mut() {
            fields.remove("autoCompactTokens");
            if let Some(size) = size {
                fields.insert("autoCompactTokens".into(), size.into());
            }
        }
        settings
    }

    /// Lets go of the chats whose release waited for their reply to end, once it has.
    pub fn release_waiting(&self) {
        let waiting: Vec<(String, bool)> = lock(&self.releases)
            .iter()
            .map(|(chat, closed)| (chat.clone(), *closed))
            .collect();
        for (chat, closed) in waiting {
            self.release(&chat, closed);
        }
    }

    /// A screen's request, answered by the computer that keeps it: this one directly, another
    /// through its relay job (`screenRequest`).
    fn screens(&self, environment: &str, request: Value) -> Result<Value, String> {
        match self.remote(environment) {
            None => {
                let request = serde_json::from_value(request).map_err(|error| error.to_string())?;
                self.block(crate::screens::manage_screen(self.app.clone(), request))
            }
            Some(host) => {
                let args = json!({"environmentId": environment, "request": request});
                let id = uuid::Uuid::new_v4().to_string();
                let asked = crate::devices::routed::routed(&self.app, &host, "screens", args, &id);
                self.block(asked)
            }
        }
    }

    /// Reads an account's usage now: here, or on the computer that runs it.
    fn read_usage(&self, connection: Option<&str>, provider: &str) {
        let read = self.usage_read(connection, provider);
        crate::runtime::spawn(async move {
            let _ = crate::panics::caught(read).await;
        });
    }
    fn usage_read(
        &self,
        connection: Option<&str>,
        provider: &str,
    ) -> impl Future<Output = Result<(), String>> + Send + 'static {
        let app = self.app.clone();
        let (connection, provider) = (connection.map(str::to_owned), provider.to_owned());
        let host = self.remote_account(connection.as_deref());
        if let (Some(_), Some(connection)) = (&host, &connection) {
            lock(&self.readings)
                .entry(connection.clone())
                .or_insert((Instant::now(), None))
                .0 = Instant::now();
        }
        async move {
            let Some((host, connection)) = host.zip(connection.clone()) else {
                let read = crate::requests::usage(app, &provider, "", true, connection.as_deref());
                return read.await.map(|_| ());
            };
            let args = json!({"provider": provider, "model": "", "connectionId": connection, "force": true});
            let id = uuid::Uuid::new_v4().to_string();
            let asked = crate::devices::routed::routed(&app, &host, "usage", args, &id).await?;
            let reading = reading_of(&asked);
            let studio = super::supervisor::host(&app);
            lock(&studio.readings).insert(connection, (Instant::now(), reading));
            Ok(())
        }
    }
}

/// Whether a reading of an account's usage is recent enough to go by.
fn is_recent(reading: &Reading) -> bool {
    age_of(reading) < 180
}
/// How long ago an account's usage was read, in seconds.
fn age_of(reading: &Reading) -> u64 {
    crate::usage::now().saturating_sub(reading.checked_at)
}

/// A reading as another computer answers it.
fn reading_of(snapshot: &Value) -> Option<Reading> {
    let snapshot = Some(snapshot).filter(|snapshot| snapshot.is_object())?;
    let windows = list(snapshot, "windows")
        .iter()
        .map(|window| crate::usage::LimitWindow {
            checked_at: window["checkedAt"].as_u64(),
            id: text(window, "id").unwrap_or_default().into(),
            label: text(window, "label").unwrap_or_default().into(),
            used_percent: window["usedPercent"].as_f64(),
            resets_at: window["resetsAt"].clone(),
            window_minutes: window["windowMinutes"].as_u64(),
            model: text(window, "model").map(Into::into),
            bucket: text(window, "bucket").unwrap_or_default().into(),
        })
        .collect();
    Some(Reading {
        checked_at: snapshot["checkedAt"].as_u64().unwrap_or(0),
        windows,
        default_model: snapshot["context"]["model"].as_str().map(Into::into),
        refused: None,
    })
}

/// A computer as the lists show it: a machine, or a WSL distribution apart (`computerViews`).
struct View<'a> {
    name: String,
    environments: Vec<&'a Value>,
}
fn views(fleet: &Value) -> Vec<View<'_>> {
    let environments = list(fleet, "environments");
    let view_of = |environment: &Value| -> Option<String> {
        let wsl = text(environment, "platform") == Some("wsl")
            && text(environment, "discoveredOn").is_some_and(|found| !found.is_empty());
        if wsl {
            text(environment, "id").map(str::to_owned)
        } else {
            text(environment, "computerId").map(str::to_owned)
        }
    };
    let mut views = Vec::new();
    for computer in list(fleet, "computers") {
        let id = text(computer, "id").unwrap_or_default();
        let own: Vec<&Value> = environments
            .iter()
            .filter(|environment| text(environment, "computerId") == Some(id))
            .collect();
        let native: Vec<&Value> = own
            .iter()
            .copied()
            .filter(|environment| view_of(environment).as_deref() == Some(id))
            .collect();
        if !native.is_empty() || own.is_empty() {
            views.push(View {
                name: text(computer, "name").unwrap_or_default().into(),
                environments: native,
            });
        }
        for environment in own {
            if view_of(environment).as_deref() != Some(id) {
                views.push(View {
                    name: text(environment, "name").unwrap_or_default().into(),
                    environments: vec![environment],
                });
            }
        }
    }
    views
}

/// The place a chat started in a WSL folder runs in: inside that distribution (`insideDistribution`).
fn inside_distribution(fleet: &Value, place: Place) -> Place {
    let environments = list(fleet, "environments");
    let find = |id: &str| {
        environments
            .iter()
            .find(|found| text(found, "id") == Some(id))
    };
    let folder = find(&place.environment_id);
    let platform = folder.and_then(|folder| text(folder, "platform"));
    if platform == Some("windows") {
        static SHARE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
        let share = SHARE.get_or_init(|| {
            regex::Regex::new(
                r"(?i)^(?:\\\\|//)(?:wsl\.localhost|wsl\$)[\\/]+([^\\/]+)(?:[\\/]+(.*))?$",
            )
            .expect("the pattern is valid")
        });
        let Some(found) = share.captures(&place.path) else {
            return place;
        };
        let distribution = found[1].to_lowercase();
        let rest: Vec<&str> = found
            .get(2)
            .map_or("", |rest| rest.as_str())
            .split(['\\', '/'])
            .filter(|part| !part.is_empty())
            .collect();
        let inside = environments.iter().find(|found| {
            text(found, "platform") == Some("wsl")
                && text(found, "discoveredOn") == Some(&place.environment_id)
                && text(found, "distribution").map(str::to_lowercase) == Some(distribution.clone())
        });
        return match inside {
            Some(inside) => Place {
                computer_id: text(inside, "computerId").unwrap_or_default().into(),
                environment_id: text(inside, "id").unwrap_or_default().into(),
                execution_environment_id: None,
                path: format!("/{}", rest.join("/")),
            },
            None => place,
        };
    }
    let runs_elsewhere = place
        .execution_environment_id
        .as_ref()
        .is_some_and(|execution| *execution != place.environment_id);
    if !runs_elsewhere || platform != Some("wsl") {
        return place;
    }
    Place {
        execution_environment_id: None,
        ..place
    }
}

impl Host for Studio {
    fn here(&self) -> Here {
        Here {
            environment: self.installation.id.clone(),
            computer: self.installation.computer_id.clone(),
            name: self.computer_name_or(Some(&self.installation.id)),
        }
    }
    fn now(&self) -> i64 {
        crate::diagnostics::now_ms() as i64
    }
    fn new_id(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }
    fn fleet(&self) -> Arc<Value> {
        let unread = "The saved accounts could not be read.";
        Arc::new(crate::saved::fleet(&self.root, unread, unread).unwrap_or_default())
    }
    fn online(&self, environment: &str) -> Option<bool> {
        let Some(host) = self.remote(environment) else {
            return Some(true);
        };
        let peers = self.peers();
        Some(
            peers
                .iter()
                .any(|peer| text(peer, "environmentId") == Some(&host) && peer["online"] == true),
        )
    }
    fn chat(&self, id: &str) -> Option<Chat> {
        let body = self.chats.chat(&self.root, id)?;
        let mut chat = saved::chat(body, None);
        if self.ended_if_dead(&chat) {
            chat = saved::chat(self.chats.chat(&self.root, id)?, None);
        }
        let live = self.live_requests(&chat);
        Some(chat.asking(live))
    }
    fn chats(&self) -> Vec<Arc<Listed>> {
        self.chats.heads(&self.root)
    }
    fn start_chat(&self, chat: NewChat) -> Result<String, String> {
        let now = js::iso(self.now());
        let fleet = self.fleet();
        // A step names no auto-compaction size, so its chat starts with its agent's.
        let settings = self.starting_size(chat.settings, false);
        let mut conversation = json!({
            "id": chat.id,
            "settings": settings,
            "title": chat.title,
            "titleStatus": "fallback",
            "createdAt": now,
            "updatedAt": now,
            "messages": [],
        });
        if let Some(place) = chat.location {
            conversation["location"] = json!(inside_distribution(&fleet, place));
        }
        let text = serde_json::to_string(&conversation).map_err(|_| "Cannot write the chat")?;
        // It stays out of the chat lists from the start, before its run is written.
        if let Some(flows) = self.app.try_state::<Workflows>() {
            flows.shared().own.insert(chat.id.clone());
            super::supervisor::roles(&self.app, &flows);
            super::supervisor::tell(&self.app, &flows);
        }
        // A chat a driver created before it stopped continues where it is.
        self.block(crate::chats::add_own(&self.app, &chat.id, text))?;
        let mission = chat
            .mission
            .map(|run| json!({"runId": run, "role": "orchestrator"}));
        let message = message(&chat.text, &now);
        self.block(crate::sends::by_app(&self.app, &chat.id, message, mission))
    }
    fn send(&self, chat: &str, text: &str, workflow: Option<&str>) -> Result<String, String> {
        let mut message = message(text, &js::iso(self.now()));
        if let Some(workflow) = workflow {
            message[crate::started_chats::ASKED_THROUGH] = json!([workflow]);
        }
        self.block(crate::sends::by_app(&self.app, chat, message, None))
    }
    fn steer(&self, chat: &str, message: &str) -> Result<(), String> {
        let read = self.chat(chat).ok_or("Its reply has ended.")?;
        let reply = read.running().ok_or("Its reply has ended.")?;
        let run = text(reply, "runId")
            .ok_or("Its reply has ended.")?
            .to_owned();
        let connection = text(&reply["settings"], "connectionId").map(str::to_owned);
        let input = json!({"id": uuid::Uuid::new_v4().to_string(), "text": message});
        match self.remote_account(connection.as_deref()) {
            None => {
                let input = serde_json::from_value(input).map_err(|error| error.to_string())?;
                let steered = crate::requests::steer(&self.app, &run, connection.as_deref(), input);
                self.block(steered)
            }
            Some(host) => {
                let args = json!({"runId": run, "input": input, "connectionId": connection});
                let id = uuid::Uuid::new_v4().to_string();
                let asked = crate::devices::routed::routed(&self.app, &host, "steer", args, &id);
                self.block(asked).map(|_| ())
            }
        }
    }
    fn stop_chat(&self, chat: &str) -> Result<(), String> {
        let Some(read) = self.chat(chat) else {
            return Ok(());
        };
        let reply = read
            .messages()
            .iter()
            .find(|message| chat::status(message) == "running");
        let Some(reply) = reply else {
            return Ok(());
        };
        let run = text(reply, "runId").unwrap_or_default().to_owned();
        let connection = text(&reply["settings"], "connectionId").or(read.connection());
        match self.remote_account(connection) {
            None => crate::requests::cancel_run(&self.app, &run),
            Some(_) => self.block(crate::devices::routed::cancel(&self.app, &run)),
        }
    }
    fn release(&self, id: &str, closed: bool) {
        let Some(chat) = self.chat(id) else {
            lock(&self.releases).remove(id);
            return;
        };
        let close = closed || lock(&self.releases).get(id) == Some(&true);
        if chat.running().is_some() || self.queued(id) {
            lock(&self.releases).insert(id.into(), close);
            return;
        }
        lock(&self.releases).remove(id);
        let connection = chat.connection().map(str::to_owned);
        let app = self.app.clone();
        let id = id.to_owned();
        match self.remote_account(connection.as_deref()) {
            None => {
                crate::runtime::spawn(async move {
                    let released = crate::requests::release(&app, &id, close);
                    let _ = crate::panics::caught(released).await;
                });
            }
            Some(host) => {
                crate::runtime::spawn(async move {
                    let args =
                        json!({"conversationId": id, "connectionId": connection, "closed": close});
                    let job = uuid::Uuid::new_v4().to_string();
                    let asked = crate::devices::routed::routed(&app, &host, "release", args, &job);
                    let _ = crate::panics::caught(asked).await;
                });
            }
        }
    }
    fn switch_account(&self, chat: &str, connection: &str) {
        let connection = connection.to_owned();
        let switched = crate::chats::change_own(
            &self.app,
            Some(chat),
            crate::chats::By::App,
            move |saved, index| {
                let mut whole: Value =
                    serde_json::from_str(saved).map_err(|_| "Unreadable chat")?;
                let mut settings = whole["settings"].take();
                if let Some(settings) = settings.as_object_mut() {
                    settings.insert("connectionId".into(), connection.into());
                }
                crate::sends::queue::choose(&mut whole, settings, index);
                let text = serde_json::to_string(&whole).map_err(|_| "Unreadable chat")?;
                Ok((
                    Edited {
                        text: Some(text),
                        index: None,
                    },
                    (),
                ))
            },
        );
        let _ = self.block(switched);
    }
    fn readiness(&self, settings: &Value, location: Option<&Place>) -> Readiness {
        let fleet = self.fleet();
        let provider = text(settings, "provider").unwrap_or("claude");
        let wanted = text(settings, "connectionId").filter(|id| !id.is_empty());
        let connection = wanted.and_then(|id| places::connection(&fleet, id));
        let environment = connection
            .and_then(|found| text(found, "environmentId"))
            .map(str::to_owned)
            .or_else(|| {
                location.map(|place| {
                    place
                        .execution_environment_id
                        .clone()
                        .unwrap_or_else(|| place.environment_id.clone())
                })
            })
            .unwrap_or_else(|| self.installation.id.clone());
        if self.online(&environment) != Some(true) {
            let name = self.computer_name_or(Some(&environment));
            return Readiness::waits(format!("Waiting for {name}"));
        }
        let Some(wanted) = wanted else {
            // None of the accounts that may take it can answer: name one it waits for.
            let here = self.place_connections(&self.place_or_here(location), provider);
            let may = self.candidates(here, |_| true);
            let waiting = may.iter().find(|id| self.needs_sign_in(id)).or(may.first());
            let agent = match provider {
                "codex" => "Codex",
                "gemini" => "Gemini",
                _ => "Claude",
            };
            let reason = match waiting {
                None => format!(
                    "No {agent} account on {}",
                    self.computer_name_or(Some(&environment))
                ),
                Some(id) if self.needs_sign_in(id) => {
                    format!("{} needs sign-in", self.account_name(id))
                }
                Some(id) => {
                    let name = self.account_name(id);
                    let name = if name.is_empty() {
                        "its account".into()
                    } else {
                        name
                    };
                    format!("Waiting for {name}")
                }
            };
            return Readiness::Waits {
                reason,
                account: true,
            };
        };
        // An account that cannot answer until someone acts on it, which another may take over.
        if connection.is_none() {
            return Readiness::Waits {
                reason: "Its account is no longer connected".into(),
                account: true,
            };
        }
        if self.needs_sign_in(wanted) {
            return Readiness::Waits {
                reason: format!("{} needs sign-in", self.account_name(wanted)),
                account: true,
            };
        }
        if self.status(wanted).is_none() && self.remote_account(Some(wanted)).is_none() {
            self.check_unknown(wanted, provider);
        }
        // Whether a chat of these settings can send now (`readyToSend`).
        let fits = location.is_none_or(|place| {
            place.path.is_empty()
                || self
                    .place_connections(place, provider)
                    .iter()
                    .any(|id| id == wanted)
        });
        let ready = self
            .status(wanted)
            .is_some_and(|status| status.installed && status.auth == "ready");
        if !fits || !ready {
            let name = self.account_name(wanted);
            let name = if name.is_empty() {
                "its account".into()
            } else {
                name
            };
            return Readiness::waits(format!("Waiting for {name}"));
        }
        Readiness::Ready
    }
    fn usage(&self, connection: Option<&str>, provider: &str) -> Option<Reading> {
        if self.remote_account(connection).is_some() {
            let readings = lock(&self.readings);
            return readings
                .get(connection?)
                .and_then(|(_, reading)| reading.clone());
        }
        let readings = self
            .app
            .state::<crate::usage::UsageState>()
            .readings(provider, connection.unwrap_or_default());
        let live = connection.and_then(|connection| {
            self.app
                .state::<crate::live_usage::LiveUsage>()
                .latest(connection, provider)
        });
        Reading::of(&readings, live.as_ref())
    }
    fn refresh_usage(&self, connection: Option<&str>, provider: &str) {
        self.read_usage(connection, provider);
    }
    fn least_used(
        &self,
        provider: &str,
        location: Option<&Place>,
        model: &str,
        exclude: Option<&str>,
    ) -> Option<String> {
        // With balancing on, only the accounts Settings keeps there take part, wherever it keeps
        // one.
        let here = self.place_connections(&self.place_or_here(location), provider);
        let candidates = self.candidates(here, |id| {
            Some(id) != exclude && self.can_choose(id) && !self.needs_sign_in(id)
        });
        let ready: Vec<String> = candidates
            .iter()
            .filter(|id| self.status(id).is_some_and(|status| status.auth == "ready"))
            .cloned()
            .collect();
        let pool = if ready.is_empty() { candidates } else { ready };
        if pool.is_empty() {
            return None;
        }
        let fleet = self.fleet();
        let account_of = |connection: &str| {
            places::connection(&fleet, connection)
                .and_then(|found| text(found, "accountId"))
                .map(str::to_owned)
        };
        // What the saved chats say about each account (`accountActivity`).
        let mut activity: HashMap<String, (u64, i64)> = HashMap::new();
        for chat in self.chats() {
            let Some(last) = &chat.last else {
                continue;
            };
            let Some(account) = last.connection.as_deref().and_then(account_of) else {
                continue;
            };
            let entry = activity.entry(account).or_default();
            if last.running {
                entry.0 += 1;
            }
            let started = js::parse_date(&last.created_at).unwrap_or(0);
            entry.1 = entry.1.max(started);
        }
        let candidates: Vec<Candidate> = pool
            .iter()
            .map(|connection| {
                let reading = self.usage(Some(connection), provider);
                let stale = lock(&self.readings)
                    .get(connection)
                    .is_none_or(|(asked, _)| asked.elapsed() >= READ_AGAIN);
                if reading.is_none() && stale {
                    self.read_usage(Some(connection), provider);
                }
                let (running, last_used) = account_of(connection)
                    .and_then(|account| activity.get(&account).copied())
                    .unwrap_or_default();
                Candidate {
                    connection: connection.clone(),
                    reading,
                    running,
                    last_used,
                }
            })
            .collect();
        least_used(&candidates, provider, model, self.now()).map(str::to_owned)
    }
    fn run_screen(
        &self,
        environment: &str,
        screen: &str,
        action: &str,
        params: Map<String, Value>,
    ) -> Result<ScreenOutcome, String> {
        let request = json!({"op": "run", "id": screen, "action": action, "params": params});
        let outcome = self.screens(environment, request)?;
        Ok(ScreenOutcome {
            exit_code: outcome["exitCode"].as_i64(),
            stdout: text(&outcome, "stdout").unwrap_or_default().into(),
            stderr: text(&outcome, "stderr").unwrap_or_default().into(),
        })
    }
    fn load_screen(&self, environment: &str, screen: &str) -> Result<Map<String, Value>, String> {
        let answer = self.screens(environment, json!({"op": "load", "id": screen}))?;
        Ok(answer["values"].as_object().cloned().unwrap_or_default())
    }
    fn save_screen(
        &self,
        environment: &str,
        screen: &str,
        key: &str,
        value: &Value,
    ) -> Result<(), String> {
        let request = json!({"op": "save", "id": screen, "key": key, "value": value});
        self.screens(environment, request).map(|_| ())
    }
    fn start_command(&self, command: Command) -> Result<String, String> {
        let mut request = json!({
            "op": "command",
            "id": command.owner,
            "environmentId": command.environment,
            "folder": command.folder,
            "shell": command.shell.word(),
            "script": command.script,
        });
        if !command.params.is_empty() {
            request["params"] = Value::Object(command.params);
        }
        if let Some(timeout) = command.timeout {
            request["timeout"] = timeout.into();
        }
        let job = self.screens(&command.environment, request)?;
        text(&job, "id")
            .map(str::to_owned)
            .ok_or_else(|| "Its command could not start.".into())
    }
    fn poll_command(&self, environment: &str, owner: &str, job: &str) -> Result<Progress, String> {
        let peek = json!({"op": "output", "id": owner, "job": job, "after": 9_007_199_254_740_991_u64, "wait": false, "peek": true});
        let state = self.screens(environment, peek)?;
        let record = &state["job"];
        if record["state"] == "running" {
            return Ok(match text(record, "waiting") {
                Some(waiting) => Progress::Waiting(waiting.into()),
                None => Progress::Running,
            });
        }
        let whole = json!({"op": "output", "id": owner, "job": job, "after": 0, "wait": false, "peek": false});
        let whole = self.screens(environment, whole)?;
        let (mut stdout, mut stderr) = (String::new(), String::new());
        for chunk in list(&whole, "chunks") {
            let said = text(chunk, "text").unwrap_or_default();
            if chunk["stream"] == "stderr" {
                stderr.push_str(said);
            } else {
                stdout.push_str(said);
            }
        }
        let record = &whole["job"];
        let failed = record["state"] == "failed";
        Ok(Progress::Ended(CommandOutcome {
            exit_code: if failed {
                None
            } else {
                record["exitCode"].as_i64()
            },
            stdout,
            // A command that never ran says why.
            stderr: if failed {
                text(record, "error")
                    .unwrap_or("Its command could not run.")
                    .into()
            } else {
                stderr
            },
            timed_out: record["timedOut"] == true,
            stopped: record["state"] == "stopped",
            interrupted: record["state"] == "interrupted",
        }))
    }
    fn stop_command(&self, environment: &str, owner: &str, job: &str) -> Result<(), String> {
        let request = json!({"op": "stop", "id": owner, "job": job});
        self.screens(environment, request).map(|_| ())
    }
    fn create_run(&self, id: &str, run: &Run) -> Result<(), Unmade> {
        calls::create_run(&self.app, id, run)
    }
    fn known_run(&self, id: &str) -> Option<Arc<Run>> {
        self.app.try_state::<Workflows>()?.known_run(id)
    }
    fn definition(&self, id: &str) -> Result<Option<(Definition, u64)>, String> {
        calls::definition(&self.app, id)
    }
    fn computers(&self) -> Vec<Computer> {
        let fleet = self.fleet();
        let rest = self.rest();
        let recent = rest
            .get("preferences")
            .map(|preferences| list(preferences, "recentLocations").to_vec())
            .unwrap_or_default();
        let peers = self.peers();
        let server = |environment: &str| {
            environment == self.installation.id && self.server()
                || peers.iter().any(|peer| {
                    text(peer, "environmentId") == Some(environment)
                        && list(peer, "features")
                            .iter()
                            .any(|feature| feature == "server")
                })
        };
        views(&fleet)
            .into_iter()
            .filter_map(|view| {
                let environment = view.environments.first()?;
                let id = text(environment, "id")?.to_owned();
                let computer = text(environment, "computerId")
                    .unwrap_or_default()
                    .to_owned();
                let at = Place {
                    computer_id: computer.clone(),
                    environment_id: id.clone(),
                    ..Place::default()
                };
                let providers = ["codex", "claude", "gemini"]
                    .into_iter()
                    .filter(|provider| {
                        let connections = self.place_connections(&at, provider);
                        connections.iter().any(|connection| {
                            self.status(connection)
                                .is_none_or(|status| status.installed)
                        })
                    })
                    .map(str::to_owned)
                    .collect();
                let mut folders: Vec<String> = Vec::new();
                for location in &recent {
                    let runs_on = text(location, "executionEnvironmentId")
                        .or(text(location, "environmentId"));
                    let path = text(location, "path").unwrap_or_default();
                    if runs_on == Some(&id)
                        && !path.is_empty()
                        && !folders.iter().any(|known| known == path)
                    {
                        folders.push(path.into());
                    }
                }
                let host = places::execution_host(&fleet, &id).to_owned();
                Some(Computer {
                    online: self.online(&id),
                    server: server(&host),
                    environment: id,
                    computer,
                    name: view.name,
                    platform: text(environment, "platform").unwrap_or_default().into(),
                    providers,
                    folders,
                })
            })
            .collect()
    }
    fn accounts(&self) -> Vec<Account> {
        let fleet = self.fleet();
        let accounts = list(&fleet, "accounts");
        list(&fleet, "connections")
            .iter()
            .filter_map(|connection| {
                let id = text(connection, "id")?;
                let account = accounts
                    .iter()
                    .find(|account| text(account, "id") == text(connection, "accountId"))?;
                let environment = text(connection, "environmentId").unwrap_or_default();
                let status = self.status(id);
                let ready = status
                    .as_ref()
                    .is_some_and(|status| status.auth == "ready" && status.installed)
                    && self.online(environment) == Some(true);
                Some(Account {
                    connection: id.into(),
                    name: text(account, "name").unwrap_or_default().into(),
                    provider: text(account, "provider").unwrap_or_default().into(),
                    environment: environment.into(),
                    ready,
                    detail: status.map_or("Not checked yet".into(), |status| status.detail),
                })
            })
            .collect()
    }
}

/// A message a workflow writes, as the chat keeps it (`sentBy: 'workflow'`).
fn message(text: &str, at: &str) -> Value {
    let mut message = crate::sends::letter::user_message(text, at);
    message.insert("sentBy".into(), "workflow".into());
    Value::Object(message)
}
