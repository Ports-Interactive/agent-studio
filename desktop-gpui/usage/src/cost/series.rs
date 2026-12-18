use super::{CostFacts, CostSplit};
use crate::account_key;
use indexmap::IndexMap;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::LazyLock};
use studio_domain::{Fleet, Provider};

/// Semantic design tokens only. A tint below 100 mixes this percentage of the
/// token with surface-1 in Oklab. It never sets the foreground text color.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CostLegend {
    pub name: String,
    pub provider: Option<Provider>,
    pub token: String,
    pub tint: u8,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CostLegends {
    pub accounts: IndexMap<String, CostLegend>,
    pub models: IndexMap<String, CostLegend>,
}

impl CostLegends {
    pub fn get(&self, split: CostSplit, key: &str) -> Option<&CostLegend> {
        match split {
            CostSplit::Account => self.accounts.get(key),
            CostSplit::Model => self.models.get(key),
        }
    }
}

fn shade(used: &mut HashMap<String, usize>, key: &str) -> u8 {
    let n = used.entry(key.to_owned()).or_default();
    let shade = [100, 62, 40, 26][(*n).min(3)];
    *n += 1;
    shade
}
fn line(provider: Provider, name: &str) -> &'static str {
    static CLAUDE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^([A-Z][a-z]+)(?: [0-9]{1,2}(?:\.[0-9]{1,2})*)?$").unwrap());
    match provider {
        Provider::Gemini => "gemini",
        Provider::Claude => match CLAUDE
            .captures(name)
            .and_then(|c| c.get(1))
            .map(|c| c.as_str())
        {
            Some("Opus") => "opus",
            Some("Sonnet") => "sonnet",
            Some("Fable") => "fable",
            Some("Haiku") => "haiku",
            Some("Mythos") => "mythos",
            _ => "rest",
        },
        Provider::Codex => {
            let name = name.to_lowercase();
            for word in name.split(|c: char| !c.is_ascii_lowercase()) {
                match word {
                    "astra" => return "astra",
                    "sol" => return "sol",
                    "luna" => return "luna",
                    "terra" => return "terra",
                    _ => {}
                }
            }
            if name.contains("gpt") { "gpt" } else { "rest" }
        }
    }
}
fn shown(color: Option<&str>) -> &str {
    match color {
        Some(
            c @ ("red" | "orange" | "yellow" | "green" | "teal" | "blue" | "violet" | "pink"
            | "brown" | "gray"),
        ) => c,
        _ => "gray",
    }
}
impl CostFacts {
    pub fn legends(&self, fleet: &Fleet, colors: &HashMap<String, String>) -> CostLegends {
        let mut palette = CostLegends::default();
        let mut taken = HashMap::new();
        let mut models = self.models.values().collect::<Vec<_>>();
        models.sort_by(|a, b| {
            b.usd
                .total_cmp(&a.usd)
                .then_with(|| a.key.to_lowercase().cmp(&b.key.to_lowercase()))
        });
        for model in models {
            let token = format!("chart-{}", line(model.provider, &model.name));
            let tint = shade(&mut taken, &token);
            palette.models.insert(
                model.key.clone(),
                CostLegend {
                    name: model.name.clone(),
                    provider: Some(model.provider),
                    token,
                    tint,
                },
            );
        }
        let owner = fleet
            .connections
            .iter()
            .map(|c| (&c.id, &c.account_id))
            .collect::<HashMap<_, _>>();
        let by_key =
            |a: &studio_domain::Account| account_key(fleet, None, a.provider, Some(&a.name)).key;
        let mut accounts = self.accounts.values().collect::<Vec<_>>();
        accounts.sort_by(|a, b| {
            b.usd
                .total_cmp(&a.usd)
                .then_with(|| a.key.to_lowercase().cmp(&b.key.to_lowercase()))
        });
        let mut keys = accounts
            .into_iter()
            .map(|a| (a.key.clone(), (&a.name, a.provider)))
            .collect::<IndexMap<_, _>>();
        for a in &fleet.accounts {
            keys.entry(by_key(a)).or_insert((&a.name, a.provider));
        }
        let mut names = HashMap::<String, usize>::new();
        let connected = fleet
            .connections
            .iter()
            .filter_map(|c| fleet.account(&c.account_id))
            .map(by_key)
            .collect::<std::collections::HashSet<_>>();
        let label = |name: &str, provider: Provider| {
            if name.is_empty() {
                format!("{} CLI login", provider.name())
            } else {
                name.to_owned()
            }
        };
        for (key, (name, provider)) in &keys {
            if self.accounts.contains_key(key) || connected.contains(key) {
                *names
                    .entry(label(name, *provider).trim().to_lowercase())
                    .or_default() += 1;
            }
        }
        for (key, (name, provider)) in keys {
            let mut spent = HashMap::new();
            if let Some(account) = self.accounts.get(&key) {
                for (id, usd) in &account.connections {
                    if let Some(a) = owner.get(id) {
                        *spent.entry(*a).or_insert(0_f64) += usd;
                    }
                }
            }
            let mut matching = fleet
                .accounts
                .iter()
                .filter(|a| by_key(a) == key)
                .collect::<Vec<_>>();
            matching.sort_by(|a, b| {
                let amount = |id: &String| spent.get(id).copied().unwrap_or(-1.);
                amount(&b.id).total_cmp(&amount(&a.id))
            });
            let own = matching
                .iter()
                .map(|a| shown(colors.get(&a.id).map(String::as_str)))
                .collect::<Vec<_>>();
            let mark = own
                .iter()
                .find(|c| !taken.contains_key(**c))
                .or_else(|| own.first())
                .copied()
                .unwrap_or("gray");
            let tint = shade(&mut taken, mark);
            let mut name = label(name, provider);
            if names
                .get(&name.trim().to_lowercase())
                .copied()
                .unwrap_or_default()
                > 1
            {
                name.push_str(&format!(" ({})", provider.name()));
            }
            palette.accounts.insert(
                key,
                CostLegend {
                    name,
                    provider: Some(provider),
                    token: format!("account-{mark}"),
                    tint,
                },
            );
        }
        palette
    }
}
