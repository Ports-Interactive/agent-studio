//! A heartbeat identifies an account by connection id. Retire cached results
//! if an incoming roster removes that connection or changes who owns it.
use studio_domain::{Connection, Fleet, Properties};

fn same_login(old: &Fleet, new: &Fleet, before: &Connection) -> bool {
    let Some(after) = new.connection(&before.id) else {
        return false;
    };
    if before.account_id != after.account_id
        || before.environment_id != after.environment_id
        || before.profile != after.profile
        || old.account(&before.account_id).map(|a| a.provider)
            != new.account(&after.account_id).map(|a| a.provider)
        || old.login_owner(before).id != new.login_owner(after).id
    {
        return false;
    }
    old.environment(&before.environment_id)
        .zip(new.environment(&after.environment_id))
        .is_some_and(|(a, b)| {
            a.computer_id == b.computer_id
                && a.platform == b.platform
                && a.string("discoveredOn") == b.string("discoveredOn")
                && a.string("distribution") == b.string("distribution")
        })
}

pub(super) fn invalidated(old: &Fleet, new: &Fleet) -> Vec<String> {
    if old == new {
        return Vec::new();
    }
    old.connections
        .iter()
        .filter(|c| !same_login(old, new, c))
        .map(|c| c.id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::invalidated;
    use serde_json::json;
    use studio_domain::Fleet;

    #[test]
    fn a_moved_distribution_or_login_cannot_keep_the_previous_ready_status() {
        let original: Fleet = serde_json::from_value(json!({
            "computers":[{"id":"pc","name":"Windows"}],
            "environments":[
                {"id":"host","computerId":"pc","platform":"windows","name":"Windows"},
                {"id":"linux","computerId":"pc","platform":"wsl","name":"Distribution",
                "discoveredOn":"host","distribution":"First"}
            ],
            "accounts":[{"id":"owner","name":"Work","provider":"codex","purpose":"work"}],
            "connections":[
                {"id":"a","environmentId":"host","accountId":"owner","profile":"isolated"},
                {"id":"b","environmentId":"linux","accountId":"owner","profile":"isolated"}
            ]
        }))
        .unwrap();
        let mut current = original.clone();
        current.accounts[0].name = "Renamed".into();
        current.environments[1].name = "Work distribution".into();
        assert!(invalidated(&original, &current).is_empty());
        current.environments[1]
            .extra
            .insert("distribution".into(), json!("Second"));
        assert_eq!(invalidated(&original, &current), ["b"]);
        let mut moved = original.clone();
        moved.environments[1]
            .extra
            .insert("discoveredOn".into(), json!("other"));
        assert_eq!(invalidated(&original, &moved), ["b"]);
        let mut revoked = original.clone();
        revoked.connections.pop();
        assert_eq!(invalidated(&original, &revoked), ["b"]);
        let mut replaced = original.clone();
        replaced.connections.remove(0);
        assert_eq!(invalidated(&original, &replaced), ["a", "b"]);
    }
}
