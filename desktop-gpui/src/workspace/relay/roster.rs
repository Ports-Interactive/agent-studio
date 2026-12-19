//! A heartbeat identifies an account by connection id. Retire cached results
//! if an incoming roster removes that connection or changes who owns it.
use studio_domain::Fleet;

pub(super) fn invalidated(old: &Fleet, new: &Fleet) -> Vec<String> {
    old.retired_logins(new)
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
        current.connections[0]
            .extra
            .insert("sharedContext".into(), json!("none"));
        current.connections[1]
            .extra
            .insert("sharedContextConnectionId".into(), json!("a"));
        assert!(invalidated(&original, &current).is_empty());
        current.environments[1]
            .extra
            .insert("distribution".into(), json!("Second"));
        assert_eq!(invalidated(&original, &current), ["b"]);
        let mut changed_host = original.clone();
        changed_host.environments[0].platform = "linux".into();
        assert_eq!(invalidated(&original, &changed_host), ["a", "b"]);
        let mut moved = original.clone();
        moved.environments[1]
            .extra
            .insert("discoveredOn".into(), json!("other"));
        assert_eq!(invalidated(&original, &moved), ["b"]);
        // Studio-managed and terminal accounts both use an isolated profile.
        // Granting access to a terminal login does not delegate it to WSL.
        let mut terminal = original.clone();
        terminal.connections[0]
            .extra
            .insert("terminalLogin".into(), json!(true));
        assert_eq!(invalidated(&original, &terminal), ["a", "b"]);
        assert_eq!(invalidated(&terminal, &original), ["a", "b"]);

        // An old client can keep the same lender id while changing the
        // underlying profile. The borrower must recheck the new login too.
        let mut changed = original.clone();
        changed.connections[0].profile = "existing".into();
        assert_eq!(invalidated(&original, &changed), ["a", "b"]);
        assert_eq!(invalidated(&changed, &original), ["a", "b"]);

        // A distribution using its own terminal login cannot keep the
        // readiness of a previously borrowed account, or affect its host.
        let mut separate = original.clone();
        separate.connections[1]
            .extra
            .insert("terminalLogin".into(), json!(true));
        assert_eq!(invalidated(&original, &separate), ["b"]);
        assert_eq!(invalidated(&separate, &original), ["b"]);

        let mut revoked = original.clone();
        revoked.connections.pop();
        assert_eq!(invalidated(&original, &revoked), ["b"]);
        let mut replaced = original.clone();
        replaced.connections.remove(0);
        assert_eq!(invalidated(&original, &replaced), ["a", "b"]);
    }
}
