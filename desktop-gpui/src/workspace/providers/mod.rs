//! Connections shows a local executable inventory and the owning host's
//! availability for remote profiles. No Viewer can issue discovery or install.
use super::*;
use domain::{
    Connection, Environment,
    providers::{Cli, Discovery, managed_by},
};
#[cfg(not(target_family = "wasm"))]
mod refresh;
#[cfg(not(target_family = "wasm"))]
mod updates;
mod view;

#[derive(Default)]
pub(super) struct Inventories {
    catalogs: HashMap<String, Catalog>,
    discovery: Option<Discovery>,
    warning: Option<String>,
    #[cfg(not(target_family = "wasm"))]
    completed: u64,
    #[cfg(not(target_family = "wasm"))]
    updates: updates::Updates,
    #[cfg(not(target_family = "wasm"))]
    refresh: Option<refresh::Cycle>,
    #[cfg(not(target_family = "wasm"))]
    checking: HashSet<String>,
    #[cfg(not(target_family = "wasm"))]
    installs: HashMap<(String, Provider), Install>,
}

#[cfg(not(target_family = "wasm"))]
struct Install {
    place: Environment,
    error: Option<String>,
}

struct Catalog {
    place: Environment,
    checking: bool,
    entries: Vec<Cli>,
    error: Option<String>,
}
impl Catalog {
    fn entry(&self, p: Provider) -> Option<&Cli> {
        self.entries.iter().find(|c| c.id == p)
    }
    fn label(&self, p: Provider) -> &'static str {
        let entry = self.entry(p);
        if self.checking {
            return if entry.is_some() {
                "Updating…"
            } else {
                "Checking installation…"
            };
        }
        if self.error.is_some() {
            return if entry.is_some() {
                "Last check"
            } else {
                "Installation unknown"
            };
        }
        match entry {
            Some(c) if c.path.is_some() => "Installed",
            Some(_) => "Not installed",
            None => "Installation unknown",
        }
    }
}

impl Workspace {
    pub(super) fn local_inventory(&self, env: &Environment) -> bool {
        !cfg!(target_family = "wasm")
            && (env.id == self.environment
                || managed_by(&self.store.meta.fleet, &self.environment, &env.id).is_some())
    }
    fn catalog(&self, env: &Environment) -> Option<&Catalog> {
        self.clis
            .catalogs
            .get(&env.id)
            .filter(|v| v.place == *env && self.local_inventory(env))
    }
    pub(super) fn status_installed(&self, env: &str, p: Provider) -> bool {
        let fleet = &self.store.meta.fleet;
        let Some(place) = fleet.environment(env) else {
            return false;
        };
        if let Some(catalog) = self.catalog(place) {
            return catalog.error.is_none()
                && catalog.entry(p).is_some_and(|entry| entry.path.is_some());
        }
        fleet.connections.iter().any(|c| {
            c.environment_id == env
                && self.provider(&c.id) == Some(p)
                && self.status(&c.id)["installed"] == true
        })
    }
    pub(super) fn login_target<'a>(&'a self, id: &'a str) -> &'a str {
        let fleet = &self.store.meta.fleet;
        fleet
            .connection(id)
            .map_or(id, |c| &fleet.login_owner(c).id)
    }
    pub(super) fn borrowed_login(&self, c: &Connection) -> Option<&str> {
        let fleet = &self.store.meta.fleet;
        let lender = fleet.lender(c)?;
        let place = fleet.environment(&lender.environment_id)?;
        Some(domain::accounts::display_name(fleet, place))
    }
    pub(super) fn cli_report(&self) -> Value {
        let fleet = &self.store.meta.fleet;
        let mut managed = Vec::new();
        for env in &fleet.environments {
            if env.platform != "wsl" || env.string("discoveredOn").is_empty() {
                continue;
            }
            let catalog = self.catalog(env);
            let states=Provider::ALL.map(|p|json!({
                "id":p,
                "installed":self.status_installed(&env.id,p),
                "local":catalog.is_some(),
                "accounts":fleet.connections.iter().filter(|c|c.environment_id==env.id&&self.provider(&c.id)==Some(p)).count(),
                "borrowed":fleet.connections.iter().filter(|c|c.environment_id==env.id&&self.provider(&c.id)==Some(p)&&fleet.lender(c).is_some()).count()
            }));
            managed.push(json!({"id":env.id,"state":self.distribution_state(env),"error":catalog.is_some_and(|v|v.error.is_some()),"providers":states}));
        }
        #[cfg(not(target_family = "wasm"))]
        return json!({"managed":managed, "checking":self.clis.refresh.is_some(),"warning":self.clis.warning.is_some(),
            "completed":self.clis.completed, "updates":self.clis.updates.report(),
            "installing":self.clis.installs.values().filter(|v|v.error.is_none()).count(),
            "failed":self.clis.installs.values().filter(|v|v.error.is_some()).count()});
        #[cfg(target_family = "wasm")]
        return json!({"managed":managed, "checking":false,"warning":false,"installing":0,"failed":0});
    }
}
