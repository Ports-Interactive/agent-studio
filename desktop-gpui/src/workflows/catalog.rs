//! Lightweight data for the workflow pickers. The workspace owns discovery,
//! storage and sign-in. In particular the graph never loads chat bodies.
use serde_json::{Value, json};
use std::collections::BTreeMap;
use studio_domain::{Block, Chat, Location, Meta, Provider, Settings};
use studio_workflow::{AgentChoice, RunDriverChoice, WorkflowDefinition};

#[derive(Default, Clone, PartialEq, Eq)]
pub struct Machine {
    pub id: String,
    pub name: String,
    pub computer_id: String,
    pub driver: bool,
    pub server: bool,
    pub online: bool,
    /// The installation managing a WSL guest, or this installation's own id.
    pub host: String,
}
#[derive(Default, Clone, PartialEq, Eq)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub environment: String,
    pub provider: String,
    pub color: Option<String>,
}
#[derive(Default, Clone, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub levels: Vec<String>,
    pub persistent: bool,
}
#[derive(Default, Clone, PartialEq, Eq)]
pub struct ChatInfo {
    pub title: String,
    pub activity: Option<String>,
    pub asking: bool,
    pub hidden: bool,
}
impl ChatInfo {
    pub fn of(chat: &Chat, hidden: bool) -> Self {
        let reply = chat.messages.last().filter(|m| m.running());
        let asking = reply.is_some_and(|reply| {
            ["questions", "elicitations"].iter().any(|key| {
                reply
                    .extra
                    .get(*key)
                    .and_then(Value::as_array)
                    .is_some_and(|qs| qs.iter().any(|q| q["status"] == "pending"))
            })
        });
        let activity = reply.map(|reply| {
            if asking {
                return "Waiting for your answer".to_owned();
            }
            for block in reply.blocks.iter().rev() {
                match block.as_ref() {
                    Block::Activity {
                        tool: Some(tool),
                        text,
                        ..
                    } if tool.get("parentId").is_none() => {
                        if tool["status"] != "running" {
                            break;
                        }
                        return tool["summary"]
                            .as_str()
                            .filter(|v| !v.is_empty())
                            .or_else(|| (!text.is_empty()).then_some(text.as_str()))
                            .or_else(|| tool["name"].as_str())
                            .unwrap_or("Working")
                            .into();
                    }
                    Block::Reasoning { .. } => return "Thinking".into(),
                    Block::Markdown { text, .. } if !text.trim().is_empty() => {
                        return "Writing".into();
                    }
                    _ => {}
                }
            }
            "Working".into()
        });
        Self {
            title: chat.title.clone(),
            activity,
            asking,
            hidden,
        }
    }
}
#[derive(Default, Clone, PartialEq, Eq)]
pub struct Catalog {
    pub computers: Vec<Machine>,
    pub accounts: Vec<Account>,
    /// Keys are (provider id, connection id). An empty connection is the
    /// provider's fallback catalog, never another connection's live choices.
    pub models: BTreeMap<(String, String), Vec<Model>>,
    pub chats: BTreeMap<String, ChatInfo>,
    pub folders: BTreeMap<String, Vec<String>>,
    pub screens: BTreeMap<String, Vec<(String, String)>>,
    pub balancing: bool,
    pub here: String,
    pub default_driver: String,
    pub timezone: String,
    /// Public relay root only. No account or session tokens.
    pub webhook_base: Option<String>,
}
impl Catalog {
    pub fn from_meta(
        meta: &Meta,
        here: &str,
        online: impl Fn(&str) -> bool,
        server: impl Fn(&str) -> bool,
    ) -> Self {
        let fleet = &meta.fleet;
        let computers: Vec<_> = fleet
            .environments
            .iter()
            .map(|e| {
                let owner = e
                    .extra
                    .get("discoveredOn")
                    .and_then(Value::as_str)
                    .filter(|id| !id.is_empty());
                let driver = owner.is_none() && e.platform != "wsl";
                let name = fleet
                    .computers
                    .iter()
                    .find(|c| c.id == e.computer_id)
                    .map_or(e.name.as_str(), |c| &c.name);
                Machine {
                    id: e.id.clone(),
                    computer_id: e.computer_id.clone(),
                    host: owner.unwrap_or(&e.id).into(),
                    name: if !driver && !e.name.is_empty() && name != e.name {
                        format!("{name} · {}", e.name)
                    } else {
                        name.into()
                    },
                    driver,
                    server: server(&e.id),
                    online: online(&e.id) || e.id == here,
                }
            })
            .collect();
        let default_driver = if !here.is_empty() {
            here.into()
        } else {
            computers
                .iter()
                .filter(|e| e.driver && e.online)
                .min_by_key(|e| !e.server)
                .map(|e| e.id.clone())
                .unwrap_or_default()
        };
        let colors = meta.extra.get("accountColors").and_then(Value::as_array);
        let accounts = fleet
            .connections
            .iter()
            .filter_map(|c| {
                let a = fleet.account(&c.account_id)?;
                let color = colors
                    .and_then(|all| all.iter().find(|v| v["accountId"] == a.id))
                    .and_then(|v| v["color"].as_str())
                    .map(str::to_owned);
                Some(Account {
                    id: c.id.clone(),
                    name: a.name.clone(),
                    environment: c.environment_id.clone(),
                    provider: a.provider.id().into(),
                    color,
                })
            })
            .collect();
        Self {
            computers,
            accounts,
            balancing: meta.preferences["balanceAccounts"] == true,
            here: here.into(),
            default_driver,
            timezone: "UTC".into(),
            ..Self::default()
        }
    }
    pub fn put_chat(&mut self, chat: &Chat, hidden: bool) {
        self.chats
            .insert(chat.id.clone(), ChatInfo::of(chat, hidden));
    }
    pub fn computer(&self, env: &str) -> Option<&Machine> {
        self.computers.iter().find(|c| c.id == env)
    }
    pub fn computer_name(&self, env: &str) -> &str {
        self.computer(env).map_or("", |c| &c.name)
    }
    pub fn account(&self, id: &str) -> Option<&Account> {
        self.accounts.iter().find(|c| c.id == id)
    }
    pub fn account_name(&self, id: Option<&str>) -> &str {
        id.and_then(|id| self.account(id)).map_or("", |c| &c.name)
    }
    pub fn local_connection(&self, settings: &Settings) -> bool {
        !self.here.is_empty()
            && settings
                .connection_id
                .as_deref()
                .and_then(|id| self.account(id))
                .and_then(|a| self.computer(&a.environment))
                .is_some_and(|m| m.host == self.here)
    }
    pub fn drivers(&self) -> impl Iterator<Item = &Machine> {
        self.computers.iter().filter(|m| m.driver)
    }
    pub fn driver_for(&self, def: Option<&WorkflowDefinition>) -> RunDriverChoice {
        RunDriverChoice {
            preferred: def
                .map(|d| d.runs_on.clone())
                .filter(|id| !id.is_empty())
                .unwrap_or_else(|| self.default_driver.clone()),
            elsewhere: def.is_none_or(|d| d.elsewhere),
            continue_on: def.and_then(|d| d.continue_on.clone()),
        }
    }
    pub fn location(&self, id: &str) -> Option<Location> {
        let e = self.computer(id)?;
        Some(Location {
            environment_id: id.into(),
            computer_id: e.computer_id.clone(),
            ..Location::default()
        })
    }
    pub fn models_for(&self, provider: &str, connection: &str) -> &[Model] {
        self.models
            .get(&(provider.to_owned(), connection.to_owned()))
            .or_else(|| self.models.get(&(provider.to_owned(), String::new())))
            .map_or(&[], Vec::as_slice)
    }
    pub fn timezone(&self) -> &str {
        if self.timezone.is_empty() {
            "UTC"
        } else {
            &self.timezone
        }
    }
}
pub(super) fn highest_reasoning(levels: &[String]) -> &'static str {
    ["ultra", "max", "xhigh", "high", "medium", "low"]
        .into_iter()
        .find(|level| levels.iter().any(|l| l == level))
        .unwrap_or("")
}
/// Schema of agent-studio.workflow-agent. Deliberately kept out of workspace
/// preferences. Unknown fields survive writes from earlier and later clients.
#[derive(Clone, Default, Debug)]
pub(super) struct Preferences(pub Value);
impl Preferences {
    pub fn mode(&self) -> &'static str {
        if self.0["mode"] == "mission" {
            "mission"
        } else {
            "workflow"
        }
    }
    pub fn set_mode(&mut self, mode: &str) {
        if !self.0.is_object() {
            self.0 = json!({})
        }
        self.0["mode"] = if mode == "mission" {
            "mission"
        } else {
            "workflow"
        }
        .into()
    }
    pub fn agent(&self, provider: Option<&str>) -> AgentChoice {
        let provider = provider
            .or_else(|| self.0["provider"].as_str())
            .filter(|id| Provider::ALL.iter().any(|p| p.id() == *id))
            .unwrap_or("claude");
        let saved = &self.0["byProvider"][provider];
        let reasoning = saved["reasoning"]
            .as_str()
            .filter(|r| {
                matches!(
                    *r,
                    "" | "none" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max" | "ultra"
                )
            })
            .unwrap_or(match provider {
                "claude" => "max",
                "codex" => "xhigh",
                _ => "",
            });
        AgentChoice {
            provider: provider.into(),
            connection_id: saved["connectionId"].as_str().unwrap_or_default().into(),
            model: saved["model"].as_str().unwrap_or_default().into(),
            reasoning: reasoning.into(),
            ..AgentChoice::default()
        }
    }
    pub fn settings(&self, catalog: &Catalog) -> Settings {
        let a = self.agent(None);
        let connection_id = catalog
            .account(&a.connection_id)
            .filter(|c| {
                c.provider == a.provider
                    && (catalog.here.is_empty() || c.environment == catalog.here)
            })
            .map(|c| c.id.clone());
        let provider = Provider::ALL
            .into_iter()
            .find(|p| p.id() == a.provider)
            .unwrap_or(Provider::Claude);
        Settings {
            provider,
            connection_id,
            model: a.model,
            reasoning: a.reasoning,
            ..Settings::default()
        }
    }
    pub fn remember(
        &mut self,
        provider: &str,
        connection: Option<&str>,
        model: &str,
        reasoning: &str,
    ) {
        if !self.0.is_object() {
            self.0 = json!({})
        }
        self.0["provider"] = provider.into();
        if !self.0["byProvider"].is_object() {
            self.0["byProvider"] = json!({})
        }
        let p = &mut self.0["byProvider"][provider];
        if !p.is_object() {
            *p = json!({})
        }
        if let Some(id) = connection {
            p["connectionId"] = id.into()
        }
        p["model"] = model.into();
        if reasoning != "persistent" {
            p["reasoning"] = reasoning.into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preferences_retain_levels_and_match_provider_and_environment() {
        let mut prefs = Preferences(json!({"byProvider":1,"provider":"unknown"}));
        assert_eq!(prefs.agent(None).reasoning, "max");
        prefs.set_mode("mission");
        prefs.remember("codex", Some("a"), "M", "medium");
        prefs.remember("codex", None, "N", "persistent");
        assert_eq!(prefs.agent(None).reasoning, "medium");
        assert_eq!(prefs.mode(), "mission");
        assert_eq!(prefs.agent(Some("gemini")).reasoning, "");
        let mut catalog = Catalog {
            here: "native".into(),
            ..Default::default()
        };
        catalog.accounts.push(Account {
            id: "a".into(),
            provider: "codex".into(),
            environment: "remote".into(),
            ..Default::default()
        });
        assert_eq!(prefs.settings(&catalog).connection_id, None);
        catalog.here = "remote".into();
        assert_eq!(prefs.settings(&catalog).connection_id.as_deref(), Some("a"));
        assert_eq!(
            highest_reasoning(&["low".into(), "max".into(), "high".into()]),
            "max"
        );
    }
    #[test]
    fn viewer_prefers_online_server_and_excludes_wsl() {
        let fleet=studio_domain::decode(json!({"computers":[],"connections":[],"accounts":[],"environments":[
            {"id":"guest","name":"Ubuntu","computerId":"e","platform":"wsl","discoveredOn":"local"},
            {"id":"local","name":"PC","computerId":"e","platform":"windows"},
            {"id":"box","name":"First","computerId":"s","platform":"linux"},
            {"id":"cloud","name":"Second","computerId":"s2","platform":"linux"}
        ]})).unwrap();
        let meta = Meta {
            fleet,
            ..Default::default()
        };
        let c = Catalog::from_meta(&meta, "", |id| id != "box", |id| id != "local");
        assert_eq!(c.default_driver, "cloud");
        assert_eq!(c.drivers().count(), 3);
        assert_eq!(c.computer("guest").unwrap().host, "local");
        assert_eq!(
            Catalog::from_meta(&meta, "local", |_| true, |_| true).default_driver,
            "local"
        );
    }
}
