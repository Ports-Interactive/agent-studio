//! What an account's reading says of its credits (`creditReading` in src/lib/usage.ts): a Codex
//! account's balance, what Claude's extra usage spent, and what neither reports.
use super::{
    limits::percentage,
    words::{Cut, coded_money, decimals, dollars},
};
use crate::model::{Provider, accounts::UsageSnapshot};
use serde::Deserialize;

/// What a credit costs in the packs the user's screenshots showed (2026-09-14): USD 100 for 2,500,
/// 200 for 5,000 and 1,000 for 25,000. An equivalent, never what a chat was charged.
pub const CREDIT_USD: f64 = 0.04;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Credits {
    Codex {
        balance: Option<f64>,
        has_credits: Option<bool>,
        unlimited: Option<bool>,
        reset_credits: Option<f64>,
    },
    Claude {
        enabled: Option<bool>,
        used: Option<f64>,
        limit: Option<f64>,
        currency: Option<String>,
        used_percent: Option<f64>,
    },
}

impl Credits {
    /// What `snapshot` says of the credits of its own agent.
    pub fn of(snapshot: &UsageSnapshot) -> Option<Self> {
        Self::deserialize(&snapshot.credits).ok()
    }
}

/// The credits of an account as they are written: in a word or an amount, and row by row.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub value: String,
    pub rows: Vec<(&'static str, String)>,
}

pub const NOT_REPORTED: &str = "Not reported";

impl Reading {
    /// The account says something of them.
    pub fn is_reported(&self) -> bool {
        self.value != NOT_REPORTED || !self.rows.is_empty()
    }
}

fn known(value: Option<f64>) -> Option<f64> {
    value.filter(|value| value.is_finite() && *value >= 0.)
}

fn enabled(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "Enabled",
        Some(false) => "Disabled",
        None => NOT_REPORTED,
    }
}

/// What is said of the credits of an account of `provider`; none for an agent that has none.
pub fn reading(provider: Provider, snapshot: Option<&UsageSnapshot>) -> Option<Reading> {
    if provider == Provider::Gemini {
        return None;
    }
    let own = snapshot.filter(|snapshot| snapshot.provider == provider.id());
    Some(match (provider, own.and_then(Credits::of)) {
        (
            Provider::Codex,
            Some(Credits::Codex {
                balance,
                has_credits,
                unlimited,
                reset_credits,
            }),
        ) => codex(balance, has_credits, unlimited == Some(true), reset_credits),
        (
            Provider::Claude,
            Some(Credits::Claude {
                enabled,
                used,
                limit,
                currency,
                used_percent,
            }),
        ) => claude(enabled, used, limit, currency.as_deref(), used_percent),
        _ => Reading {
            value: NOT_REPORTED.into(),
            rows: Vec::new(),
        },
    })
}

fn codex(
    balance: Option<f64>,
    has_credits: Option<bool>,
    unlimited: bool,
    reset_credits: Option<f64>,
) -> Reading {
    let balance = known(balance);
    let value = match (unlimited, balance, has_credits) {
        (true, ..) => "Unlimited".into(),
        // Further digits are left out rather than rounded up to credits that are not there.
        (_, Some(balance), _) => format!("{} credits", decimals(balance, 2, 2, Cut::Truncates)),
        (.., Some(true)) => "Available".into(),
        (.., Some(false)) => "No credits".into(),
        _ => NOT_REPORTED.into(),
    };
    let mut rows = Vec::new();
    if let Some(balance) = balance.filter(|_| !unlimited) {
        let usd = balance * CREDIT_USD;
        let value = match balance > 0. && usd < 0.01 {
            true => "<$0.01".into(),
            false => dollars(usd, 2),
        };
        rows.push(("Estimated value (US$0.04 per credit)", value));
    }
    if let Some(resets) = known(reset_credits) {
        rows.push(("Usage resets available", resets.to_string()));
    }
    Reading { value, rows }
}

fn claude(
    is_enabled: Option<bool>,
    used: Option<f64>,
    limit: Option<f64>,
    currency: Option<&str>,
    used_percent: Option<f64>,
) -> Reading {
    let currency = currency.filter(|currency| {
        currency.len() == 3 && currency.bytes().all(|letter| letter.is_ascii_uppercase())
    });
    let money = |value: Option<f64>| match (known(value), currency) {
        (Some(value), Some(currency)) => coded_money(value, currency),
        _ => NOT_REPORTED.into(),
    };
    let spent = money(used);
    let value = match is_enabled {
        Some(false) => "Disabled".into(),
        _ if spent != NOT_REPORTED => format!("{spent} spent"),
        on => enabled(on).into(),
    };
    let mut rows = vec![
        ("Extra usage", enabled(is_enabled).into()),
        ("Spent this month", spent),
        ("Monthly spending cap", money(limit)),
    ];
    if let (Some(used), Some(limit)) = (known(used), known(limit)) {
        rows.push(("Remaining under cap", money(Some((limit - used).max(0.)))));
    }
    if let Some(share) = known(used_percent) {
        rows.push(("Spending cap used", percentage(share)));
    }
    Reading { value, rows }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::testing::reading as snapshot_of;
    use serde_json::{Value, json};

    fn of(provider: Provider, credits: Value) -> Reading {
        let mut snapshot = snapshot_of(provider, 1000., Vec::new());
        snapshot.credits = credits;
        reading(provider, Some(&snapshot)).unwrap()
    }

    fn codex(balance: Value, unlimited: bool) -> Reading {
        let credits = json!({ "kind": "codex", "balance": balance, "hasCredits": true,
            "unlimited": unlimited, "resetCredits": 2 });
        of(Provider::Codex, credits)
    }

    #[test]
    fn codex_credits_stay_apart_from_limits_and_money() {
        let nothing = codex(json!(0), false);
        assert_eq!(nothing.value, "0.00 credits");
        assert_eq!(
            nothing.rows,
            [
                ("Estimated value (US$0.04 per credit)", "$0.00".into()),
                ("Usage resets available", "2".into()),
            ]
        );
        assert_eq!(codex(json!(4322.4487), false).value, "4,322.44 credits");
        assert_eq!(codex(Value::Null, false).value, "Available");
        assert_eq!(codex(json!(5000), true).value, "Unlimited");
        // What an account of another agent has says nothing of this one's.
        let mut other = snapshot_of(Provider::Codex, 1000., Vec::new());
        other.credits = json!({ "kind": "codex", "balance": 1 });
        let claude = reading(Provider::Claude, Some(&other)).unwrap();
        assert_eq!(
            (claude.value.as_str(), claude.rows.len()),
            (NOT_REPORTED, 0)
        );
        assert_eq!(reading(Provider::Codex, None).unwrap().value, NOT_REPORTED);
        assert!(reading(Provider::Gemini, Some(&other)).is_none());
    }

    #[test]
    fn a_balance_is_worth_what_its_packs_cost() {
        let worth = [
            (2500., "$100.00"),
            (25_000., "$1,000.00"),
            (4322.4487, "$172.90"),
            (0.01, "<$0.01"),
        ];
        for (balance, dollars) in worth {
            let row = ("Estimated value (US$0.04 per credit)", dollars.to_owned());
            assert!(
                codex(json!(balance), false).rows.contains(&row),
                "{balance}"
            );
        }
        for (balance, unlimited) in [(Value::Null, false), (json!(-1), false), (json!(5), true)] {
            assert_eq!(codex(balance, unlimited).rows.len(), 1);
        }
    }

    #[test]
    fn claude_tells_what_extra_usage_spent_of_its_cap() {
        let of = |enabled: Value, limit: Value| {
            let credits = json!({ "kind": "claude", "enabled": enabled, "used": 12.5,
                "limit": limit, "currency": "USD", "usedPercent": 12.5 });
            of(Provider::Claude, credits)
        };
        let on = of(json!(true), json!(100));
        assert_eq!(on.value, "USD\u{a0}12.50 spent");
        assert!(
            on.rows
                .contains(&("Remaining under cap", "USD\u{a0}87.50".into()))
        );
        assert!(on.rows.contains(&("Spending cap used", "12.5%".into())));
        // What was spent stays, and no cap is no promise of more.
        let off = of(json!(false), Value::Null);
        assert_eq!(off.value, "Disabled");
        assert_eq!(off.rows[1].1, "USD\u{a0}12.50");
        assert_eq!(off.rows[2].1, NOT_REPORTED);
        assert_eq!(off.rows.len(), 4);
    }
}
