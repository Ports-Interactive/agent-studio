//! The service owns only its local connections. A slow inspection never
//! publishes a status after a connection has been removed or reassigned.
use super::*;
use application::{Controller, Notice};
use studio_domain::{
    Connection, Fleet, Provider,
    providers::{Additions, Cli, offers},
};

pub(crate) struct Inventory {
    pub next: Option<Instant>,
    busy: bool,
    again: bool,
    pub statuses: HashMap<String, Value>,
    updates: HashMap<String, Value>,
    retired: HashMap<(String, String), u64>,
    stale: bool,
    awaiting_login: HashSet<String>,
}

impl Default for Inventory {
    fn default() -> Self {
        Self {
            next: Some(Instant::now()),
            busy: false,
            again: false,
            statuses: HashMap::new(),
            updates: HashMap::new(),
            retired: HashMap::new(),
            stale: false,
            awaiting_login: HashSet::new(),
        }
    }
}

impl Inventory {
    /// A remote edit can move a connection to a new profile before the next
    /// CLI check. Never advertise the previous account's login or usage.
    pub fn recheck_owners(&mut self, before: &Fleet, after: &Fleet, host: &str) -> Vec<String> {
        // A source edit can require a different on-disk profile even if
        // the account's limits are still valid. Recheck only after its save.
        self.stale |= self.busy;
        let retired = before.retired_logins(after);
        self.awaiting_login
            .retain(|id| after.connection(id).is_some());
        for id in before.changed_profiles(after, &retired, host) {
            self.statuses.remove(&id);
            if !before.same_login(after, &id) {
                self.awaiting_login.insert(id);
            }
        }
        let now = millis();
        self.retired
            .retain(|_, at| now.saturating_sub(*at) <= 180_000);
        for id in &retired {
            self.statuses.remove(id);
            // A live record already queued by a retired child can arrive
            // after a new profile gets the same connection id.
            if let Some(value) = self.updates.remove(id)
                && let (Some(epoch), Some(at)) = (
                    value["epoch"].as_str(),
                    value["snapshot"]["checkedAt"].as_u64(),
                )
            {
                self.retired
                    .insert((id.clone(), epoch.into()), at.saturating_mul(1000));
            }
        }
        retired
    }

    fn changed_login(&mut self, id: &str) {
        self.statuses.remove(id);
        // The sign-in probe in flight started against the previous login.
        self.stale |= self.busy;
    }

    fn accepts(&self, id: &str, value: &Value) -> bool {
        !self.awaiting_login.contains(id)
            && value["epoch"]
                .as_str()
                .is_some_and(|epoch| !self.retired.contains_key(&(id.into(), epoch.into())))
    }
}

pub(crate) struct Detection {
    fleet: Fleet,
    local: Vec<Provider>,
    terminals: HashMap<Provider, Value>,
    statuses: HashMap<String, Value>,
}

fn local(fleet: &Fleet, env: &str, c: &Connection) -> bool {
    fleet.host_of(&c.environment_id) == env
}

fn inspect(client: Client, fleet: Fleet, env: String) -> Detection {
    let mut statuses = HashMap::new();
    for c in fleet.connections.iter().filter(|c| local(&fleet, &env, c)) {
        let Some(account) = fleet.account(&c.account_id) else {
            continue;
        };
        let value = storage::call(&client,"detect_connection",json!({"connectionId":c.id,"provider":account.provider}))
            .unwrap_or_else(|_|json!({"auth":"unknown","installed":false,"detail":"Unable to check the connection."}));
        statuses.insert(c.id.clone(), value);
    }
    let entries = storage::call(
        &client,
        "inspect_environment_clis",
        json!({"environmentId":env}),
    )
    .and_then(decode::<Vec<Cli>>)
    .unwrap_or_default();
    let local = entries
        .into_iter()
        .filter(|item| item.path.is_some())
        .map(|item| item.id)
        .collect::<Vec<_>>();
    let mut terminals = HashMap::new();
    for &provider in &local {
        if !offers(&fleet, &env, provider)
            && let Ok(status) = storage::call(
                &client,
                "detect_environment_login",
                json!({"environmentId":env,"provider":provider}),
            )
            && status["installed"] == true
            && status["id"] == provider.id()
        {
            terminals.insert(provider, status);
        }
    }
    Detection {
        fleet,
        statuses,
        local,
        terminals,
    }
}

impl Controller {
    pub fn local(&self, connection: &str) -> bool {
        let fleet = &self.store.meta.fleet;
        fleet
            .connection(connection)
            .is_some_and(|c| local(fleet, &self.environment, c))
    }

    pub fn refresh_accounts(&mut self) {
        if self.inventory.busy {
            self.inventory.again = true;
        } else {
            self.inventory.next = Some(Instant::now());
        }
    }

    pub fn detect_if_due(&mut self, now: Instant) -> ResultOf<()> {
        if self.inventory.next.is_none_or(|time| time > now) {
            return Ok(());
        }
        if self.persistence.busy() || self.store.unsaved() {
            self.inventory.next = Some(now + Duration::from_secs(1));
            return Ok(());
        }
        if self.turns.working() {
            self.inventory.next = Some(now + CHECK_ACCOUNTS);
            return Ok(());
        }
        self.inventory.next = None;
        self.inventory.busy = true;
        let env = self.environment.clone();
        let fleet = self.store.meta.fleet.clone();
        let client = self.client.clone();
        let tx = self.events.clone();
        worker("inventory", move || {
            let report = inspect(client, fleet, env);
            let _ = tx.try_send(Notice::Detected(Box::new(report)));
        })
    }

    pub fn detected(&mut self, result: Detection) -> ResultOf<()> {
        self.inventory.busy = false;
        self.inventory.next = Some(Instant::now() + CHECK_ACCOUNTS);
        if std::mem::take(&mut self.inventory.stale) || self.store.meta.fleet != result.fleet {
            self.inventory.again = false;
            self.refresh_accounts();
            return Ok(());
        }
        self.inventory.awaiting_login.clear();
        self.inventory.statuses = result.statuses;
        if let Some(add) = Additions::plan(
            &self.store.meta,
            &self.environment,
            &self.environment,
            &result.local,
            &result.terminals,
            &self.inventory.statuses,
        ) {
            add.apply(self.store.meta_mut());
            self.schedule(true);
            self.refresh_accounts();
        }
        if std::mem::take(&mut self.inventory.again) {
            self.refresh_accounts();
        }
        self.advertise()?;
        self.reconcile()
    }

    pub fn account_update(&mut self, value: Value) -> ResultOf<()> {
        let Some(id) = value["connectionId"]
            .as_str()
            .filter(|c| self.local(c))
            .map(str::to_owned)
        else {
            return Ok(());
        };
        let Some(checked) = value["snapshot"]["checkedAt"].as_u64() else {
            return Ok(());
        };
        if self
            .inventory
            .updates
            .get(&id)
            .and_then(|v| v["snapshot"]["checkedAt"].as_u64())
            .is_some_and(|at| at > checked)
        {
            return Ok(());
        }
        if !self.inventory.accepts(&id, &value) {
            return Ok(());
        }
        let Some(changed) = self.maintenance.live(&value, &self.store.meta.fleet) else {
            return Ok(());
        };
        if changed {
            self.inventory.changed_login(&id);
            self.flows.retire_login(&id)?;
            self.refresh_accounts();
        }
        self.flows.service.send(WorkflowAction::Usage {
            connection_id: id.clone(),
            snapshot: value["snapshot"].clone(),
        })?;
        self.inventory.updates.insert(id, value);
        self.advertise()
    }

    pub fn advertise(&self) -> ResultOf<()> {
        let connections = self.inventory.statuses.iter().filter(|(id,_)|self.local(id)).map(|(id,item)|
            json!({"connectionId":id,"installed":item["installed"]==true,"auth":item["auth"].as_str().unwrap_or("unknown"),
                "version":item["version"],"detail":item["detail"].as_str().unwrap_or_default()})).collect::<Vec<_>>();
        let now = millis();
        let updates = self
            .inventory
            .updates
            .iter()
            .filter_map(|(id, v)| {
                let checked = v["snapshot"]["checkedAt"].as_u64()?;
                (self.local(id) && now.saturating_sub(checked.saturating_mul(1000)) <= 180_000)
                    .then_some(v)
            })
            .collect::<Vec<_>>();
        self.bridge.send(Command::Presence(json!({
            "features":["signIn","server"],"queues":true,"repositories":true,
            "connections":connections,"running":self.turns.local_runs(),
            "monitoring":self.turns.monitoring, "accountUpdates":updates
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_login_change_needs_a_new_probe_for_only_that_connection() {
        let mut inventory = Inventory {
            busy: true,
            ..Default::default()
        };
        for id in ["later", "still ready"] {
            inventory
                .statuses
                .insert(id.into(), json!({"auth":"ready"}));
        }
        inventory.changed_login("later");
        assert!(inventory.stale);
        assert!(!inventory.statuses.contains_key("later"));
        assert_eq!(inventory.statuses["still ready"]["auth"], "ready");
    }

    #[test]
    fn reassignment_retires_saved_login_and_usage_before_the_next_probe() {
        let mut before: Fleet = serde_json::from_value(json!({
            "computers":[{"id":"pc","name":"Primary"}],
            "environments":[{"id":"computer","computerId":"pc","platform":"linux","name":"Here"}],
            "accounts":[{"id":"account","name":"Fixture","provider":"codex","purpose":"work"}],
            "connections":[]
        }))
        .unwrap();
        let mut current = Inventory::default();
        for id in ["kept", "removed", "retargeted", "switched"] {
            before.connections.push(Connection {
                id: id.to_string(),
                account_id: "account".into(),
                environment_id: "computer".into(),
                profile: "existing".into(),
                extra: Default::default(),
            });
            current.statuses.insert(id.into(), json!({"auth":"ready"}));
            current.updates.insert(id.into(), json!({"snapshot":{}}));
        }
        let mut after = before.clone();
        after.connections.retain(|c| c.id != "removed");
        after.connections[1].profile = "isolated".into();
        after.connections[2].account_id = "new".into();
        assert_eq!(
            current.recheck_owners(&before, &after, "computer"),
            ["removed", "retargeted", "switched"]
        );
        assert_eq!(current.statuses.len(), 1);
        assert_eq!(current.updates.len(), 1);
        assert!(current.statuses.contains_key("kept") && current.updates.contains_key("kept"));
    }

    #[test]
    fn context_edits_recheck_the_profile_but_only_replacing_a_login_retires_its_meter() {
        let original:Fleet=serde_json::from_value(json!({
            "computers":[{"id":"pc","name":"Primary"}],
            "environments":[{"id":"computer","computerId":"pc","platform":"linux","name":"Here"}],
            "accounts":[
                {"id":"account","name":"Fixture","provider":"codex","purpose":"work"},
                {"id":"source","name":"Context","provider":"codex","purpose":"work"}
            ],
            "connections":[
                {"id":"first","accountId":"account","profile":"isolated","environmentId":"computer"},
                {"id":"second","accountId":"source","profile":"isolated","environmentId":"computer"}
            ]
        })).unwrap();
        let mut inventory = Inventory {
            busy: true,
            ..Default::default()
        };
        let previous = json!({"epoch":"initial","snapshot":{"checkedAt":millis()/1000}});
        for id in ["first", "second"] {
            inventory
                .statuses
                .insert(id.into(), json!({"auth":"ready"}));
            inventory.updates.insert(id.into(), previous.clone());
        }
        let mut context = original.clone();
        context.accounts[0].name = "Renamed".into();
        context.connections[0]
            .extra
            .insert("sharedContextConnectionId".into(), json!("second"));
        assert!(
            inventory
                .recheck_owners(&original, &context, "computer")
                .is_empty()
        );
        assert!(inventory.stale);
        assert!(!inventory.statuses.contains_key("first"));
        assert!(inventory.statuses.contains_key("second"));
        assert_eq!(inventory.updates.len(), 2);
        assert!(inventory.accepts("first", &previous));
        inventory
            .statuses
            .insert("first".into(), json!({"auth":"ready"}));
        // An unchanged consumer also depends on its source's own context.
        let mut source = context.clone();
        source.connections[1]
            .extra
            .insert("sharedContext".into(), json!("none"));
        assert!(
            inventory
                .recheck_owners(&context, &source, "computer")
                .is_empty()
        );
        assert!(inventory.statuses.is_empty());
        assert_eq!(inventory.updates.len(), 2);
        for id in ["first", "second"] {
            inventory
                .statuses
                .insert(id.into(), json!({"auth":"ready"}));
        }
        let mut replacement = source.clone();
        replacement.connections[1]
            .extra
            .insert("terminalLogin".into(), json!(true));
        assert_eq!(
            inventory.recheck_owners(&source, &replacement, "computer"),
            ["second"]
        );
        assert!(
            inventory.statuses.is_empty(),
            "The dependent profile needs rechecking too"
        );
        assert!(inventory.updates.contains_key("first"));
        assert!(!inventory.updates.contains_key("second"));
        let fresh = json!({"epoch":"new","snapshot":{"checkedAt":millis()/1000}});
        assert!(
            !inventory.accepts("second", &fresh),
            "The new profile is not saved yet"
        );
        assert_eq!(
            inventory.recheck_owners(&replacement, &context, "computer"),
            ["second"]
        );
        assert!(
            inventory.stale,
            "A→B→A cannot authorize the original inspection"
        );
        inventory.awaiting_login.clear();
        assert!(!inventory.accepts("second", &previous));
        assert!(inventory.accepts("second", &fresh));
        assert!(inventory.accepts("first", &previous));
    }
}
