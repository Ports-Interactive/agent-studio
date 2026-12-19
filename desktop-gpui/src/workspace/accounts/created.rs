//! A newly inserted connection is absent from the owner's last heartbeat.
//! A transient offline placeholder for that ID is not evidence of a
//! missing executable. A reported status (including negative) is final.
use serde_json::Value;
use studio_bridge::Presence;
use studio_domain::{Connection, Properties};

pub(super) fn unreported(connection: &Connection, status: &Value, peer: Option<&Presence>) -> bool {
    connection.profile == "isolated"
        && !connection.flag("terminalLogin")
        && status["offline"] == true
        && status["installed"] == false
        && status["auth"] == "unknown"
        && peer.is_some_and(|host| {
            host.environment_id == connection.environment_id
                && host.accepts_sign_in()
                && !host
                    .connections
                    .iter()
                    .any(|s| s.connection_id == connection.id)
        })
}

#[cfg(test)]
mod tests {
    use super::unreported;
    use serde_json::json;
    use studio_bridge::Presence;
    use studio_domain::Connection;

    #[test]
    fn only_a_missing_status_from_the_chosen_online_host_can_be_discarded() {
        let mut row: Connection = serde_json::from_value(json!({
            "id":"added","environmentId":"host","profile":"isolated","accountId":"account"
        }))
        .unwrap();
        let peer: Presence = serde_json::from_value(json!({
            "environmentId":"host","online":true,"features":["signIn"],"seenAt":1,"running":[],
            "connections":[{"connectionId":"prior","installed":true,"auth":"ready","detail":""}]
        }))
        .unwrap();
        let pending = json!({"auth":"unknown","offline":true,"installed":false});
        assert!(unreported(&row, &pending, Some(&peer)));
        for state in [
            json!({"auth":"unknown","installed":false}),
            json!({"auth":"login","installed":true}),
            json!({"auth":"ready","installed":true}),
        ] {
            assert!(!unreported(&row, &state, Some(&peer)));
        }
        assert!(!unreported(&row, &pending, None));
        let mut different = peer.clone();
        different.environment_id = "other".into();
        assert!(!unreported(&row, &pending, Some(&different)));
        let mut old = peer.clone();
        old.features.clear();
        assert!(!unreported(&row, &pending, Some(&old)));
        let mut offline = peer.clone();
        offline.online = false;
        assert!(!unreported(&row, &pending, Some(&offline)));
        let mut reported = peer.clone();
        reported.connections[0].connection_id = row.id.clone();
        reported.connections[0].installed = false;
        assert!(!unreported(&row, &pending, Some(&reported)));
        row.extra.insert("terminalLogin".into(), json!(true));
        assert!(!unreported(&row, &pending, Some(&peer)));
        row.extra.clear();
        row.profile = "existing".into();
        assert!(!unreported(&row, &pending, Some(&peer)));
    }
}
