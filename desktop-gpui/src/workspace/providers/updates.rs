//! Read only the local host's update feed. A newer event supersedes an
//! outstanding read and a completed check invalidates the matching catalogs.
use super::*;
use serde::Deserialize;

mod view;

impl Inventories {
    pub(in crate::workspace) fn updating(&self) -> bool {
        self.updates.busy
            || self.updates.current.as_ref().is_some_and(Reading::checking)
            || self
                .installs
                .values()
                .any(|install| install.error.is_none())
    }
}

#[derive(Default)]
pub(super) struct Updates {
    current: Option<Reading>,
    revision: u64,
    busy: bool,
    reading: bool,
    error: Option<String>,
    refreshed: u64,
}

#[derive(Deserialize)]
struct Reading {
    automatic: Automatic,
    notice: Option<String>,
    statuses: Vec<Installation>,
}

#[derive(Deserialize, serde::Serialize)]
struct Automatic {
    claude: bool,
    codex: bool,
    gemini: bool,
}

impl Automatic {
    fn enabled(&self, p: Provider) -> bool {
        match p {
            Provider::Claude => self.claude,
            Provider::Codex => self.codex,
            Provider::Gemini => self.gemini,
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Checking,
    Current,
    Updated,
    Waiting,
    Busy,
    Managed,
    Blocked,
    Failed,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Installation {
    provider: Provider,
    environment_id: String,
    phase: Phase,
    version: Option<String>,
    previous: Option<String>,
    checked_at: Option<u64>,
    message: Option<String>,
}

fn name(p: Provider) -> &'static str {
    match p {
        Provider::Claude => "Claude Code",
        Provider::Codex => "Codex",
        Provider::Gemini => "Antigravity CLI",
    }
}

impl Reading {
    fn decode(value: Value) -> Result<Self, String> {
        let next = decode::<Self>(value)?;
        let mut seen = HashSet::new();
        for item in &next.statuses {
            if item.checked_at.is_some_and(|n| n > 9_007_199_254_740_991)
                || !seen.insert((&item.environment_id, item.provider))
            {
                return Err("Invalid CLI update status.".into());
            }
        }
        Ok(next)
    }
    fn checking(&self) -> bool {
        self.statuses.iter().any(|s| s.phase == Phase::Checking)
    }
    fn find(&self, env: &str, provider: Provider) -> Option<&Installation> {
        self.statuses
            .iter()
            .find(|s| s.provider == provider && s.environment_id == env)
    }
}

impl Updates {
    // Only the desktop's own trusted status stream reaches this entry point.
    fn replace(&mut self, next: Reading) -> HashSet<(String, Provider)> {
        let mut changed = HashSet::new();
        for item in next.statuses.iter().filter(|s| s.phase == Phase::Updated) {
            let old = self
                .current
                .as_ref()
                .and_then(|r| r.find(&item.environment_id, item.provider));
            if !old
                .is_some_and(|old| old.phase == Phase::Updated && old.checked_at == item.checked_at)
            {
                changed.insert((item.environment_id.clone(), item.provider));
            }
        }
        self.current = Some(next);
        self.revision = self.revision.wrapping_add(1);
        self.error = None;
        changed
    }
    pub(super) fn report(&self) -> Value {
        let phases = self
            .current
            .iter()
            .flat_map(|v| &v.statuses)
            .map(|s| json!({"provider":s.provider,"phase":s.phase}))
            .collect::<Vec<_>>();
        json!({"revision":self.revision,"busy":self.busy,"reading":self.reading,"error":self.error.is_some(),
            "refreshed":self.refreshed, "automatic":self.current.as_ref().map(|v|&v.automatic),
            "notice":self.current.as_ref().is_some_and(|v|v.notice.is_some()),"statuses":phases})
    }
}

enum Action {
    Read,
    Automatic(Provider, bool),
    Check,
}
impl Studio {
    pub(in crate::workspace) fn read_cli_updates(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if native::installed_verification().is_some() {
            return;
        }
        self.cli_action(Action::Read, w, cx);
    }

    fn cli_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        if !ws.ready || ws.native.as_ref().is_none_or(|host| host.server) {
            return;
        }
        let updates = &mut ws.clis.updates;
        if updates.busy {
            return;
        }
        let (method, args) = match action {
            Action::Read if !updates.reading => {
                updates.reading = true;
                ("cli_update_status", json!({}))
            }
            Action::Automatic(provider, enabled)
                if updates
                    .current
                    .as_ref()
                    .is_some_and(|s| s.automatic.enabled(provider) != enabled) =>
            {
                updates.busy = true;
                (
                    "set_cli_auto_update",
                    json!({"provider":provider,"automatic":enabled}),
                )
            }
            Action::Check if updates.current.as_ref().is_some_and(|s| !s.checking()) => {
                updates.busy = true;
                ("check_cli_updates", json!({}))
            }
            _ => return,
        };
        let revision = updates.revision;
        updates.error = None;
        self.request(method, args, w, cx, move |s, result, w, cx| {
            let updates = &mut s.ws_mut().clis.updates;
            let read = matches!(action, Action::Read);
            if read {
                updates.reading = false;
            } else {
                updates.busy = false;
            }
            // The native stream publishes its result before the command reply.
            // A later event during that interval must take precedence.
            match result {
                Ok(data) if updates.revision == revision => s.cli_updates_event(data, w, cx),
                Err(e) if updates.revision == revision || !read => updates.error = Some(e),
                _ => {}
            }
            cx.notify();
        });
    }

    pub(in crate::workspace) fn cli_updates_event(
        &mut self,
        data: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        if !ws.ready || ws.native.as_ref().is_none_or(|host| host.server) {
            return;
        }
        let Ok(next) = Reading::decode(data) else {
            // Keep the last coherent reading until a successful status refresh.
            ws.clis.updates.error = Some("Invalid CLI update status.".into());
            cx.notify();
            return;
        };
        let changed = ws.clis.updates.replace(next);
        if !changed.is_empty() {
            let connections = ws
                .store
                .meta
                .fleet
                .connections
                .iter()
                .filter(|c| {
                    ws.local(&c.id)
                        && ws
                            .provider(&c.id)
                            .is_some_and(|p| changed.contains(&(c.environment_id.clone(), p)))
                })
                .map(|c| c.id.clone())
                .collect::<Vec<_>>();
            ws.clis.updates.refreshed = ws
                .clis
                .updates
                .refreshed
                .wrapping_add(connections.len() as u64);
            for id in &connections {
                ws.store.models.remove(id);
                ws.requests
                    .remove(&format!("list_models-{}-null", json!(id)));
            }
            for id in connections {
                self.check_account(id, w, cx);
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{HashSet, Provider, Reading, Updates, Value, json};

    fn item(env: &str, phase: &str, at: u64) -> Value {
        json!({"provider":"codex","environmentId":env,"phase":phase,"checkedAt":at})
    }
    fn feed(items: Vec<Value>) -> Result<Reading, String> {
        Reading::decode(
            json!({"automatic":{"codex":true,"claude":false,"gemini":true},"statuses":items}),
        )
    }
    #[test]
    fn catalog_invalidation_is_per_installation_and_check() {
        let mut updates = Updates::default();
        let next =
            |host, at| feed(vec![item("host", host, at), item("other", "updated", 4)]).unwrap();
        assert_eq!(
            updates.replace(next("checking", 0)),
            HashSet::from([("other".into(), Provider::Codex)])
        );
        assert!(updates.current.as_ref().unwrap().checking());
        assert_eq!(
            updates.replace(next("updated", 1)),
            HashSet::from([("host".into(), Provider::Codex)])
        );
        assert!(updates.replace(next("updated", 1)).is_empty());
        assert_eq!(
            updates.replace(next("updated", 2)),
            HashSet::from([("host".into(), Provider::Codex)])
        );
        for phase in ["busy", "waiting", "failed", "managed", "blocked", "current"] {
            assert!(updates.replace(next(phase, 3)).is_empty());
        }
    }
    #[test]
    fn reject_malformed_or_ambiguous_readings() {
        for row in [
            item("host", "unknown", 1),
            item("host", "updated", 9_007_199_254_740_992),
            json!({"provider":"other","phase":"current","environmentId":"host"}),
        ] {
            assert!(feed(vec![row]).is_err());
        }
        assert!(feed(vec![item("host", "updated", 1), item("host", "failed", 2)]).is_err());
        assert!(Reading::decode(json!({"automatic":{"claude":true},"statuses":[]})).is_err());
    }
}
