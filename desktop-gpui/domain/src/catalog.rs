//! Account-local model catalogs and settings transitions shared by the app and PWA.
//! A saved model can outlive a CLI catalog. Never rewrite an existing chat on refresh.
use crate::{Fleet, Location, Meta, Provider, Settings};
use serde_json::{Value, json};
use std::sync::LazyLock;

fn automatic() -> Value {
    json!({"id":"","name":"CLI default","reasoningLevels":[],"defaultReasoning":""})
}

pub fn fallback(provider: Provider) -> &'static [Value] {
    static AUTO: LazyLock<Vec<Value>> = LazyLock::new(|| vec![automatic()]);
    static CLAUDE: LazyLock<Vec<Value>> = LazyLock::new(|| {
        let mut list = vec![automatic()];
        for name in ["Opus", "Sonnet", "Fable", "Haiku"] {
            let levels = if name == "Haiku" {
                vec![]
            } else {
                vec!["low", "medium", "high", "xhigh", "max"]
            };
            list.push(json!({"id":name.to_lowercase(),"name":name,"reasoningLevels":levels,"defaultReasoning":""}));
        }
        list
    });
    if provider == Provider::Claude {
        &CLAUDE
    } else {
        &AUTO
    }
}

/// Preserve the CLI's default label (which can name a specific model).
pub fn normalize(mut list: Vec<Value>) -> Vec<Value> {
    let mut seen = std::collections::HashSet::new();
    list.retain(|model| {
        model["id"]
            .as_str()
            .is_some_and(|id| seen.insert(id.to_owned()))
    });
    if !seen.contains("") {
        list.insert(0, automatic());
    }
    list
}

pub fn unlisted(settings: &Settings, list: &[Value]) -> bool {
    settings.provider == Provider::Gemini
        && !settings.model.is_empty()
        && list
            .iter()
            .any(|m| m["id"].as_str().is_some_and(|s| !s.is_empty()))
        && !list.iter().any(|m| m["id"] == settings.model)
}

pub fn highest<'a>(levels: impl IntoIterator<Item = &'a str>) -> &'static str {
    const LEVELS: [&str; 6] = ["ultra", "max", "xhigh", "high", "medium", "low"];
    levels
        .into_iter()
        .filter_map(|item| LEVELS.iter().position(|l| *l == item))
        .min()
        .map_or("", |i| LEVELS[i])
}

pub fn select(
    current: &Settings,
    list: &[Value],
    id: &str,
    prefs: &Value,
    workflow: bool,
) -> Option<Settings> {
    let model = list.iter().find(|m| m["id"] == id)?;
    let mut next = current.clone();
    next.model = id.to_owned();
    next.reasoning = if workflow {
        let levels = model["reasoningLevels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str);
        if levels.clone().any(|level| level == current.reasoning) {
            current.reasoning.clone()
        } else {
            highest(levels).to_owned()
        }
    } else {
        prefs["reasoningByProvider"][current.provider.id()][id]
            .as_str()
            .or_else(|| model["defaultReasoning"].as_str())
            .unwrap_or_default()
            .to_owned()
    };
    if model["persistent"] != true {
        next.extra.remove("persistent");
    }
    // Fast is a remembered request. The CLI adapter resolves support for each turn.
    Some(next)
}

impl Meta {
    /// A new provider has its own model, reasoning and compaction size. Keep
    /// the draft's instructions and schema where the new provider accepts it.
    pub fn for_agent(&self, current: &Settings, provider: Provider) -> Settings {
        let mut next = if current.provider == provider {
            current.clone()
        } else {
            let mut next = self.defaults_for(provider);
            next.instructions.clone_from(&current.instructions);
            if let Some(schema) = current.extra.get("outputSchema") {
                next.extra.insert("outputSchema".into(), schema.clone());
            }
            next
        };
        if provider == Provider::Gemini {
            next.extra.remove("outputSchema");
        }
        next
    }

    pub fn at_location(
        &self,
        current: &Settings,
        location: &Location,
        installed: impl Fn(&str) -> bool,
    ) -> Settings {
        let fleet = &self.fleet;
        let connected = |provider| connections(fleet, location, provider);
        let preferred = |installed_only: bool| {
            let available = |p| connected(p).any(|c| !installed_only || installed(&c.id));
            if available(current.provider) {
                Some(current.provider)
            } else {
                Provider::ALL.into_iter().find(|p| available(*p))
            }
        };
        let provider = preferred(true)
            .or_else(|| preferred(false))
            .unwrap_or(current.provider);
        let mut next = self.for_agent(current, provider);
        let retained = current
            .connection_id
            .as_deref()
            .and_then(|id| fleet.connection(id))
            .map(|c| &c.account_id);
        let remembered = self.preferences["connectionByProvider"][provider.id()].as_str();
        next.connection_id = connected(provider)
            .min_by_key(|c| {
                if Some(&c.account_id) == retained {
                    0
                } else if Some(c.id.as_str()) == remembered {
                    1
                } else if c.profile == "existing" && installed(&c.id) {
                    2
                } else {
                    3
                }
            })
            .map(|c| c.id.clone());
        next
    }
}

fn connections<'a>(
    fleet: &'a Fleet,
    location: &'a Location,
    provider: Provider,
) -> impl Iterator<Item = &'a crate::Connection> {
    fleet.connections.iter().filter(move |c| {
        c.environment_id == location.target()
            && fleet
                .environment(&c.environment_id)
                .is_some_and(|e| e.computer_id == location.computer_id)
            && fleet
                .account(&c.account_id)
                .is_some_and(|a| a.provider == provider)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_defaults_unavailable_models_and_aliases() {
        let claude = fallback(Provider::Claude);
        assert_eq!(claude.len(), 5);
        assert_eq!(claude[1]["id"], "opus");
        assert_eq!(claude[4]["reasoningLevels"], json!([]));
        let current = Settings {
            provider: Provider::Gemini,
            model: "paid".to_owned(),
            ..Default::default()
        };
        assert!(!unlisted(&current, fallback(current.provider)));
        let items = normalize(vec![
            json!({"id":"free"}),
            json!({"id":"free"}),
            Value::Null,
        ]);
        assert!(unlisted(&current, &items));
        assert_eq!(items.len(), 2);
        assert!(!unlisted(
            &Settings {
                provider: Provider::Codex,
                ..current
            },
            &items
        ));
        let named = json!({"id":"","name":"CLI default · Auto"});
        assert_eq!(normalize(vec![named.clone()]), vec![named]);
    }
    #[test]
    fn selecting_a_model_respects_individual_reasoning_and_workflow_scope() {
        let mut s = Settings {
            provider: Provider::Codex,
            reasoning: "low".into(),
            model: "a".into(),
            ..Default::default()
        };
        s.toggle("fastMode");
        s.toggle("persistent");
        let items = normalize(vec![
            json!({"id":"b","reasoningLevels":["medium","xhigh","high"],"defaultReasoning":"medium"}),
            json!({"id":"c","reasoningLevels":["low","high"],"defaultReasoning":"high","persistent":true}),
        ]);
        let prefs = json!({"reasoningByProvider":{"codex":{"b":"high"}}});
        let b = select(&s, &items, "b", &prefs, false).unwrap();
        assert_eq!(b.reasoning, "high");
        assert_eq!(b.extra["fastMode"], true);
        assert!(!b.extra.contains_key("persistent"));
        assert_eq!(
            select(&s, &items, "b", &Value::Null, false)
                .unwrap()
                .reasoning,
            "medium"
        );
        assert!(select(&s, &items, "moved", &prefs, false).is_none());
        assert_eq!(
            select(&s, &items, "b", &prefs, true).unwrap().reasoning,
            "xhigh"
        );
        let c = select(&s, &items, "c", &prefs, true).unwrap();
        assert_eq!(c.reasoning, "low");
        assert_eq!(c.extra["persistent"], true);
        assert_eq!(s.model, "a");
    }
    #[test]
    fn changing_computers_preserves_the_same_account_first_and_respects_installation() {
        let mut meta = Meta::default();
        meta.preferences["connectionByProvider"] = json!({"codex":"remembered"});
        meta.fleet=serde_json::from_value(json!({
       "computers":[{"id":"a","name":"Alpha"},{"id":"b","name":"Beta"}],
       "environments":[{"id":"one","computerId":"a","platform":"windows","name":"One"},
                       {"id":"two","computerId":"b","platform":"windows","name":"Two"}],
       "accounts":[{"id":"first","name":"First","provider":"codex","purpose":"personal"},
                   {"id":"second","name":"Second","provider":"codex","purpose":"personal"},
                   {"id":"third","name":"Third","provider":"gemini","purpose":"personal"}],
       "connections":[{"id":"previous","environmentId":"one","accountId":"first","profile":"isolated"},
                      {"id":"remembered","environmentId":"two","accountId":"second","profile":"existing"},
                      {"id":"kept","environmentId":"two","accountId":"first","profile":"isolated"},
                      {"id":"installed","environmentId":"two","accountId":"third","profile":"isolated"}]
    })).unwrap();
        let mut s = Settings {
            provider: Provider::Codex,
            model: "a".into(),
            connection_id: Some("previous".into()),
            instructions: "Preserve".into(),
            ..Default::default()
        };
        s.extra
            .insert("outputSchema".into(), json!({"type":"object"}));
        let mut location = Location {
            computer_id: "b".into(),
            environment_id: "two".into(),
            ..Default::default()
        };
        let kept = meta.at_location(&s, &location, |_| true);
        assert_eq!(kept.connection_id.as_deref(), Some("kept"));
        assert_eq!(kept.extra, s.extra);
        let changed = meta.at_location(&s, &location, |id| id == "installed");
        assert_eq!(changed.provider, Provider::Gemini);
        assert_eq!(changed.instructions, "Preserve");
        assert!(!changed.extra.contains_key("outputSchema"));
        assert_eq!(changed.connection_id.as_deref(), Some("installed"));
        s.connection_id = None;
        assert_eq!(
            meta.at_location(&s, &location, |_| false)
                .connection_id
                .as_deref(),
            Some("remembered")
        );
        location.computer_id = "a".to_owned();
        assert!(
            meta.at_location(&s, &location, |_| true)
                .connection_id
                .is_none()
        );
    }
}
