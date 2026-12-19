//! A connection id can be reassigned while usage or session checks are
//! outstanding. Labels, colors, tools and shared instructions do not change
//! which login owns the account. Changing any part of a WSL loan does.
use crate::{Connection, Fleet, Properties};

fn same_profile(before: &Connection, after: &Connection) -> bool {
    before.id == after.id
        && before.account_id == after.account_id
        && before.environment_id == after.environment_id
        && before.profile == after.profile
        && before.terminal_login() == after.terminal_login()
}

fn same_environment(before: &Fleet, after: &Fleet, id: &str) -> bool {
    before
        .environment(id)
        .zip(after.environment(id))
        .is_some_and(|(a, b)| {
            a.computer_id == b.computer_id
                && a.platform == b.platform
                && a.string("discoveredOn") == b.string("discoveredOn")
                && a.string("distribution") == b.string("distribution")
        })
}

impl Fleet {
    /// Use the same account boundary in desktop, service and workflow checks.
    pub fn same_login(&self, next: &Self, id: &str) -> bool {
        let Some((before, after)) = self.connection(id).zip(next.connection(id)) else {
            return false;
        };
        let owner = self.login_owner(before);
        if !same_profile(before, after)
            || !self
                .account(&before.account_id)
                .zip(next.account(&after.account_id))
                .is_some_and(|(a, b)| a.provider == b.provider)
            || !same_profile(owner, next.login_owner(after))
        {
            return false;
        }
        same_environment(self, next, &before.environment_id)
            && (owner.id == before.id || same_environment(self, next, &owner.environment_id))
    }

    pub fn retired_logins(&self, next: &Self) -> Vec<String> {
        if self == next {
            return Vec::new();
        }
        self.connections
            .iter()
            .filter(|c| !self.same_login(next, &c.id))
            .map(|c| c.id.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::Fleet;
    use serde_json::json;

    #[test]
    fn login_scope_excludes_cosmetics_but_requires_an_account_and_a_place() {
        let initial:Fleet=serde_json::from_value(json!({
            "computers":[{"id":"pc","name":"PC"}],
            "environments":[{"id":"here","name":"Local","computerId":"pc","platform":"windows"}],
            "accounts":[{"id":"account","provider":"codex","purpose":"work","name":"Old"}],
            "connections":[{"id":"login","profile":"isolated","accountId":"account","environmentId":"here"}]
        })).unwrap();
        let mut next = initial.clone();
        next.accounts[0].name = "New".into();
        next.environments[0].name = "Renamed".into();
        next.connections[0]
            .extra
            .insert("sharedContext".into(), json!("none"));
        assert!(initial.same_login(&next, "login"));
        assert!(initial.retired_logins(&next).is_empty());
        let mut no_owner = next.clone();
        no_owner.accounts.clear();
        assert!(!initial.same_login(&no_owner, "login"));
        let mut no_place = next.clone();
        no_place.environments.clear();
        assert!(!initial.same_login(&no_place, "login"));
        next.connections[0]
            .extra
            .insert("terminalLogin".into(), json!(true));
        assert_eq!(initial.retired_logins(&next), ["login"]);
    }
}
