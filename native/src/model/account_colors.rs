//! Each account's color, which marks it wherever it is named (src/lib/account-colors.ts). The
//! workspace keeps one per account, so every device shows the same; an account takes one by itself
//! when it is first seen.
use super::settings::{Index, list_of};
use serde_json::{Map, Value};

/// The colors an account can have, in the order the palette shows them.
pub const PALETTE: [&str; 10] = [
    "red", "orange", "yellow", "green", "teal", "blue", "violet", "pink", "brown", "gray",
];

fn assigned(raw: &Map<String, Value>) -> Vec<Value> {
    let list = |value: Option<&Value>| value.and_then(Value::as_array).cloned().unwrap_or_default();
    let fleet = raw.get("fleet");
    let part = |name: &str| list(fleet.and_then(|fleet| fleet.get(name)));
    let colors = list(raw.get("accountColors"));
    agent_studio_core::relay_sync::settings::assign_colors(
        colors,
        &part("accounts"),
        &part("connections"),
    )
}

/// Whether an account waits for a color, or one is kept for an account that is gone.
pub fn wanting(settings: &Index) -> bool {
    let known = |id: &str| settings.fleet.account(id).is_some();
    let colors = &settings.account_colors;
    let colored = |id: &str| colors.iter().any(|color| color.account_id == id);
    let mut accounts = settings.fleet.accounts.iter();
    accounts.any(|account| !colored(&account.id))
        || colors.iter().any(|color| !known(&color.account_id))
}

/// Gives every account without a color the one that suits it best, and forgets those of accounts
/// that are gone.
pub fn assign(raw: &mut Map<String, Value>) {
    let colors = assigned(raw);
    *list_of(raw, "accountColors") = colors;
}

impl Index {
    /// The color kept for the account `id`, by its name in the palette.
    pub fn account_color(&self, id: &str) -> Option<&str> {
        let mut colors = self.account_colors.iter();
        let color = colors.find(|color| color.account_id == id)?;
        Some(&color.color)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_account_takes_a_color_nobody_has() {
        let raw = json!({
            "fleet": { "accounts": [
                { "id": "a", "name": "One", "provider": "claude", "purpose": "work" },
                { "id": "b", "name": "Two", "provider": "claude", "purpose": "work" },
                { "id": "c", "name": "Three", "provider": "codex", "purpose": "work" },
            ] },
            "accountColors": [
                { "accountId": "b", "color": "blue", "chosenAt": "2026-10-12T10:00:00.000Z" },
                { "accountId": "gone", "color": "orange" },
            ],
        });
        let mut index = Index::new(raw.as_object().cloned().unwrap());
        assert!(wanting(&index));
        assert!(index.change(assign));
        assert!(!wanting(&index));
        let color = |id: &str| index.account_color(id).map(str::to_owned);
        assert_eq!(color("a").as_deref(), Some("orange"));
        assert_eq!(color("b").as_deref(), Some("blue"));
        assert_eq!(color("c").as_deref(), Some("green"));
        assert_eq!(color("gone"), None);
        assert_eq!(
            index.raw()["accountColors"][1]["chosenAt"],
            "2026-10-12T10:00:00.000Z"
        );
    }
}
