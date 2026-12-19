//! Only the user's choice of an agent changes that device's defaults.
//! Ordinary new chats, screen requests, resumed drafts and sidebar selections
//! must not promote their assigned connection.
use super::*;
use studio_domain::{Location, Meta};

fn slash_start(
    meta: &Meta,
    current: &Settings,
    computer: &str,
    location: Option<&Location>,
) -> Scratch {
    let mut settings = meta.defaults_for(current.provider);
    // Keep the exact login and execution target, even if now disconnected.
    // A different default is never permission to send a transferred draft there.
    settings.connection_id.clone_from(&current.connection_id);
    Scratch {
        settings: Some(settings),
        computer_id: computer.to_owned(),
        location: location.cloned(),
        created_at: millis(),
        ..Default::default()
    }
}

fn preference(meta: &Meta, fresh: &Scratch, automatic: bool) -> Option<Settings> {
    let assigned = fresh.settings.as_ref()?;
    meta.fleet
        .validate_selection(assigned, Some(fresh.location.as_ref()?))
        .ok()?;
    let mut selected = assigned.clone();
    // Settings::remember retains that provider's last named account when
    // this field is absent. An automatic choice remembers only the agent.
    if automatic {
        selected.connection_id = None;
    }
    Some(selected)
}

impl Workspace {
    pub(in crate::workspace) fn slash_start(&self) -> Scratch {
        slash_start(
            &self.store.meta,
            self.settings(),
            self.computer_id(),
            self.location(),
        )
    }

    pub(in crate::workspace) fn remember_started_agent(&mut self) {
        if self.selected().is_some() || self.active.is_empty() {
            return;
        }
        let Some(selected) = preference(&self.store.meta, &self.fresh, self.balance_follows())
        else {
            // A removed profile cannot become a default or be balanced away.
            self.pin_balance();
            return;
        };
        selected.remember(&mut self.store.meta_mut().preferences, true);
    }
}

impl Studio {
    pub(in crate::workspace) fn chat_from_connections(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous = self.ws().active.clone();
        self.new_chat(Some(id), w, cx);
        if self.ws().active != previous && self.ws().connection() == id {
            self.ws_mut().remember_started_agent();
            self.flush(w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{preference, slash_start};
    use serde_json::json;
    use studio_domain::{Location, Meta, Provider, Settings};

    fn setup() -> (Meta, Settings, Location) {
        let preferences = json!({
            "lastProvider":"claude",
            "connectionByProvider":{"claude":"other","codex":"first"},
            "modelByProvider":{"codex":"desired"},
            "reasoningByProvider":{"codex":{"desired":"high"}}
        });
        let fleet = serde_json::from_value(json!({
            "computers":[{"id":"pc","name":"Desktop"}],
            "environments":[
                {"id":"win","computerId":"pc","platform":"windows","name":"Local"},
                {"id":"guest","computerId":"pc","platform":"wsl","name":"Linux","discoveredOn":"win"}
            ],
            "accounts":[
                {"id":"a","name":"Local login","provider":"codex","purpose":"personal"},
                {"id":"b","name":"Second login","provider":"codex","purpose":"personal"}
            ],
            "connections":[
                {"id":"first","accountId":"a","environmentId":"win","profile":"isolated"},
                {"id":"chosen","accountId":"b","environmentId":"win","profile":"isolated"},
                {"id":"guest-user","accountId":"b","environmentId":"guest","profile":"isolated"}
            ]
        })).unwrap();
        let meta = Meta {
            preferences,
            fleet,
            ..Default::default()
        };
        let mut settings = Settings {
            provider: Provider::Codex,
            connection_id: Some("chosen".into()),
            model: "old".into(),
            instructions: "Only for the original chat".into(),
            ..Default::default()
        };
        settings
            .extra
            .insert("outputSchema".into(), json!({"type":"object"}));
        settings.toggle("planMode");
        let place = Location {
            computer_id: "pc".into(),
            environment_id: "guest".into(),
            execution_environment_id: Some("win".into()),
            path: "/projects/app".into(),
            ..Default::default()
        };
        (meta, settings, place)
    }

    #[test]
    fn slash_keeps_login_and_exact_execution_but_resets_chat_specific_settings() {
        let (meta, settings, place) = setup();
        let fresh = slash_start(&meta, &settings, "pc", Some(&place));
        assert_eq!(fresh.location.as_ref(), Some(&place));
        let next = preference(&meta, &fresh, false).unwrap();
        assert_eq!(next.connection_id, settings.connection_id);
        assert_eq!(
            (next.model.as_str(), next.reasoning.as_str()),
            ("desired", "high")
        );
        assert!(next.instructions.is_empty());
        assert!(!next.extra.contains_key("outputSchema") && !next.extra.contains_key("planMode"));
        assert!(!settings.instructions.is_empty());
    }

    #[test]
    fn only_the_named_choice_replaces_a_remembered_account() {
        let (mut meta, settings, place) = setup();
        let fresh = slash_start(&meta, &settings, "pc", Some(&place));
        for (automatic, expected) in [(true, "first"), (false, "chosen")] {
            let selected = preference(&meta, &fresh, automatic).unwrap();
            selected.remember(&mut meta.preferences, true);
            assert_eq!(meta.preferences["lastProvider"], "codex");
            assert_eq!(
                meta.preferences["connectionByProvider"],
                json!({"claude":"other","codex":expected})
            );
        }
    }

    #[test]
    fn disconnected_replaced_and_unplaced_logins_are_not_remembered() {
        let (mut meta, settings, mut place) = setup();
        let unplaced = slash_start(&meta, &settings, "pc", None);
        assert!(preference(&meta, &unplaced, false).is_none());
        place.execution_environment_id = None;
        let wrong = slash_start(&meta, &settings, "guest", Some(&place));
        assert!(preference(&meta, &wrong, false).is_none());
        place.execution_environment_id = Some("win".into());
        meta.fleet.accounts[1].provider = Provider::Claude;
        let changed = slash_start(&meta, &settings, "pc", Some(&place));
        assert!(preference(&meta, &changed, false).is_none());
        meta.fleet.accounts[1].provider = Provider::Codex;
        meta.fleet.connections.retain(|c| c.id != "chosen");
        let disconnected = slash_start(&meta, &settings, "pc", Some(&place));
        assert!(preference(&meta, &disconnected, false).is_none());
        assert_eq!(
            disconnected.settings.unwrap().connection_id,
            settings.connection_id
        );
    }
}
