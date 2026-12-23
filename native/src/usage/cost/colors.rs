//! The color each account and model has in the report, whatever the period or the filters show
//! (`costAccountColors` and `costModelColors` in src/lib/cost-report.ts): an account's own, and a
//! model's line's. A second holder of a color wears a paler shade of it.
use super::facts::{Facts, Holder};
use crate::{
    format::by_name,
    look::{Tokens, colors::Rgb},
    model::{
        Provider,
        settings::{AccountColor, Fleet},
    },
    usage::estimate::key_of,
};
use gpui_kit::{Hsla, SharedString};
use std::collections::{BTreeMap, HashMap};

/// How much of its color a chart gives the first, second, … holder of the same one.
const SHADES: [f64; 4] = [1., 0.62, 0.4, 0.26];

/// `share` of `color` over the cards' surface, as the charts pale one.
pub fn paled(color: Hsla, share: f64, look: &Tokens) -> Hsla {
    if share >= 1. {
        return color;
    }
    Rgb::from(look.surface_1).blend(color.into(), share).into()
}

/// A color by its token's name, and the place of its holder among those that share it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tint {
    pub name: &'static str,
    shade: usize,
}

impl Tint {
    /// What everything folded into Other wears.
    pub const REST: Self = Self {
        name: "rest",
        shade: 0,
    };

    /// What a chart of one series wears.
    pub const ONE: Self = Self {
        name: "one",
        shade: 0,
    };

    pub fn color(self, look: &Tokens) -> Hsla {
        let color = token(self.name, look);
        paled(color, SHADES[self.shade.min(SHADES.len() - 1)], look)
    }
}

/// The colors an account can have (src/lib/account-colors.ts), then those of model lines.
fn token(name: &str, look: &Tokens) -> Hsla {
    match name {
        "red" => look.account_red,
        "orange" => look.account_orange,
        "yellow" => look.account_yellow,
        "green" => look.account_green,
        "teal" => look.account_teal,
        "blue" => look.account_blue,
        "violet" => look.account_violet,
        "pink" => look.account_pink,
        "brown" => look.account_brown,
        "gray" => look.account_gray,
        "opus" => look.chart_opus,
        "fable" => look.chart_fable,
        "sonnet" => look.chart_sonnet,
        "haiku" => look.chart_haiku,
        "mythos" => look.chart_mythos,
        "astra" => look.chart_astra,
        "sol" => look.chart_sol,
        "luna" => look.chart_luna,
        "terra" => look.chart_terra,
        "gpt" => look.chart_gpt,
        "gemini" => look.chart_gemini,
        "one" => look.chart_one,
        _ => look.chart_rest,
    }
}

const ACCOUNT_COLORS: [&str; 10] = [
    "red", "orange", "yellow", "green", "teal", "blue", "violet", "pink", "brown", "gray",
];

/// The palette color a stored name is drawn in: one a later release adds shows as gray.
fn shown(name: Option<&str>) -> &'static str {
    let known = ACCOUNT_COLORS
        .into_iter()
        .find(|color| Some(*color) == name);
    known.unwrap_or("gray")
}

/// How many holders each color has so far.
#[derive(Default)]
struct Taken(HashMap<&'static str, usize>);

impl Taken {
    fn tint(&mut self, name: &'static str) -> Tint {
        let count = self.0.entry(name).or_default();
        *count += 1;
        Tint {
            name,
            shade: *count - 1,
        }
    }
}

fn by_spend(holders: &[Holder]) -> Vec<&Holder> {
    let mut sorted: Vec<&Holder> = holders.iter().collect();
    sorted.sort_by(|one, other| {
        other
            .usd
            .total_cmp(&one.usd)
            .then_with(|| by_name(&one.key, &other.key))
    });
    sorted
}

pub type Tints = HashMap<SharedString, Tint>;

/// Each account's color by its key: its own, that of the record its replies used most when each
/// computer holds one of it, else another of its records' when an account that spent more has that
/// one, else a paler shade of it. Accounts without a reply come last.
pub fn of_accounts(facts: &Facts, fleet: &Fleet, colors: &[AccountColor]) -> Tints {
    let mut taken = Taken::default();
    let mut tints = Tints::new();
    let mut choose = |key: &SharedString, connections: &BTreeMap<SharedString, f64>| {
        let mut own: Vec<(f64, &'static str)> = fleet
            .accounts
            .iter()
            .filter(|account| key_of(account) == *key)
            .map(|account| {
                let through = connections.iter().filter(|(connection, _)| {
                    let connection = fleet.connection(connection);
                    connection.is_some_and(|connection| connection.account_id == account.id)
                });
                // One nothing was spent through comes after one that spent nothing.
                let spent = through.map(|(_, usd)| *usd).reduce(|sum, usd| sum + usd);
                let color = colors.iter().find(|color| color.account_id == account.id);
                let color = color.map(|color| color.color.as_ref());
                (spent.unwrap_or(-1.), shown(color))
            })
            .collect();
        own.sort_by(|one, other| other.0.total_cmp(&one.0));
        let free = own.iter().find(|(_, name)| !taken.0.contains_key(name));
        let name = free.or(own.first()).map_or("gray", |(_, name)| name);
        tints.insert(key.clone(), taken.tint(name));
    };
    for account in by_spend(&facts.accounts) {
        choose(&account.key, &account.connections);
    }
    let known: Vec<SharedString> = facts.accounts.iter().map(|a| a.key.clone()).collect();
    let mut added: Vec<SharedString> = Vec::new();
    for account in &fleet.accounts {
        let key = key_of(account);
        if !known.contains(&key) && !added.contains(&key) {
            choose(&key, &BTreeMap::new());
            added.push(key);
        }
    }
    tints
}

/// The line whose chart color a model wears. Gemini's models share one, as GPT's of no named line
/// do, since no color per Gemini line stays apart from the others.
fn line(provider: Provider, name: &str) -> &'static str {
    if provider == Provider::Gemini {
        return "gemini";
    }
    let words = name
        .split(|letter: char| !letter.is_ascii_alphabetic())
        .map(str::to_lowercase);
    let known: &[&'static str] = match provider {
        // Its catalog names a model Family or Family 5.5.
        Provider::Claude => {
            let mut parts = name.splitn(2, ' ');
            let family = parts.next().unwrap_or("").to_lowercase();
            let version = parts.next().unwrap_or("0");
            let is_version = version.bytes().all(|b| b.is_ascii_digit() || b == b'.');
            let lines = ["opus", "sonnet", "fable", "haiku", "mythos"];
            let known = lines.into_iter().find(|line| *line == family);
            return known.filter(|_| is_version).unwrap_or("rest");
        }
        _ => &["astra", "sol", "luna", "terra"],
    };
    for word in words {
        if let Some(line) = known.iter().find(|line| **line == word) {
            return line;
        }
    }
    match name.to_lowercase().contains("gpt") {
        true => "gpt",
        false => "rest",
    }
}

/// Each model's color by its name: its line's, paler for the line's less used versions.
pub fn of_models(facts: &Facts) -> Tints {
    let mut taken = Taken::default();
    let tint = |model: &Holder| {
        let tint = taken.tint(line(model.provider, &model.name));
        (model.key.clone(), tint)
    };
    by_spend(&facts.models).into_iter().map(tint).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn holder(key: &str, usd: f64, provider: Provider, connections: &[(&str, f64)]) -> Holder {
        Holder {
            key: key.to_owned().into(),
            name: key.to_owned().into(),
            provider,
            usd,
            connections: connections
                .iter()
                .map(|(id, usd)| ((*id).to_owned().into(), *usd))
                .collect(),
        }
    }

    #[test]
    fn an_account_keeps_its_color_and_a_second_holder_wears_a_paler_one() {
        let fleet: Fleet = serde_json::from_value(json!({
            "accounts": [
                { "id": "a1", "name": "Main", "provider": "claude", "purpose": "work" },
                { "id": "a2", "name": "main ", "provider": "claude", "purpose": "work" },
                { "id": "a3", "name": "Other", "provider": "claude", "purpose": "work" },
                { "id": "a4", "name": "Idle", "provider": "codex", "purpose": "work" },
            ],
            "connections": [
                { "id": "c1", "environmentId": "e", "accountId": "a1", "profile": "existing" },
                { "id": "c2", "environmentId": "f", "accountId": "a2", "profile": "existing" },
                { "id": "c3", "environmentId": "e", "accountId": "a3", "profile": "existing" },
            ],
        }))
        .unwrap();
        let color = |id: &str, color: &str| AccountColor {
            account_id: id.to_owned().into(),
            color: color.to_owned().into(),
            chosen_at: None,
        };
        let colors = [
            color("a1", "blue"),
            color("a2", "orange"),
            color("a3", "orange"),
            color("a4", "later-hue"),
        ];
        let facts = Facts {
            accounts: vec![
                // The record used most tells its color.
                holder(
                    "claude:main",
                    9.,
                    Provider::Claude,
                    &[("c1", 2.), ("c2", 7.)],
                ),
                holder("claude:other", 3., Provider::Claude, &[("c3", 3.)]),
            ],
            ..Facts::default()
        };
        let tints = of_accounts(&facts, &fleet, &colors);
        let of = |key: &str| (tints[key].name, tints[key].shade);
        assert_eq!(of("claude:main"), ("orange", 0));
        assert_eq!(of("claude:other"), ("orange", 1));
        assert_eq!(of("codex:idle"), ("gray", 0));
    }

    #[test]
    fn a_model_wears_its_lines_color() {
        assert_eq!(line(Provider::Claude, "Opus 5.5"), "opus");
        assert_eq!(line(Provider::Claude, "Opus"), "opus");
        assert_eq!(line(Provider::Claude, "Opus Next"), "rest");
        assert_eq!(line(Provider::Codex, "GPT-6.2-Astra"), "astra");
        assert_eq!(line(Provider::Codex, "GPT-6"), "gpt");
        assert_eq!(line(Provider::Codex, "CLI default"), "rest");
        assert_eq!(line(Provider::Gemini, "Gemini 4 Neon"), "gemini");
        let facts = Facts {
            models: vec![
                holder("Opus 5.4", 1., Provider::Claude, &[]),
                holder("Opus 5.5", 9., Provider::Claude, &[]),
            ],
            ..Facts::default()
        };
        let tints = of_models(&facts);
        assert_eq!((tints["Opus 5.5"].shade, tints["Opus 5.4"].shade), (0, 1));
    }
}
