//! What changed between a reply and the one before it, which a line above it says
//! (`replySwitches` in src/lib/replies.ts), and what the next message changes from the reply that
//! runs.
use crate::model::{
    ChatSettings, Message,
    names::{effort_name, reply_model_name, speed_name},
    settings::Fleet,
};
use gpui_kit::SharedString;

/// The line above a reply that ran otherwise than the one before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Switch {
    /// The account it went to, whose name is said first, behind its color.
    pub account: Option<SharedString>,
    pub words: String,
}

/// Older snapshots may lack an account: only two that were recorded can differ.
fn account_changed(before: &ChatSettings, after: &ChatSettings) -> bool {
    before.connection_id.is_some()
        && after.connection_id.is_some()
        && before.connection_id != after.connection_id
}

/// Whether two replies run otherwise (`replySettingsChanged`). In Persistent mode a chat's level only
/// waits for its return.
pub fn differ(before: &ChatSettings, after: &ChatSettings) -> bool {
    before.provider != after.provider
        || before.model != after.model
        || effort_name(before) != effort_name(after)
        || before.plans() != after.plans()
        || before.fast() != after.fast()
        || account_changed(before, after)
}

/// The name of the account a reply ran on: as it is called now, else as the reply recorded it.
fn account_name(message: &Message, fleet: &Fleet) -> SharedString {
    let connection = message
        .settings
        .as_ref()
        .and_then(|settings| settings.connection_id.as_ref());
    let current = connection.and_then(|id| fleet.account_of(id));
    if let Some(account) = current.filter(|account| !account.name.is_empty()) {
        return account.name.clone();
    }
    let label = message.execution_label.as_ref();
    let recorded = label.and_then(|label| label.split(" · ").next());
    let recorded = recorded.filter(|name| !name.is_empty());
    recorded.unwrap_or("another").to_owned().into()
}

/// The line above the message at `at`, a reply, or none where it ran as the one before did.
pub fn switch_at(messages: &[Message], at: usize, fleet: &Fleet) -> Option<Switch> {
    let message = messages.get(at).filter(|message| message.is_reply())?;
    let mut earlier = messages[..at].iter().rev();
    let before = earlier.find(|message| message.is_reply())?;
    let before = before.settings.as_deref()?;
    let after = message.settings.as_deref()?;
    if !differ(before, after) {
        return None;
    }
    let mut changes = Vec::new();
    let account = account_changed(before, after)
        .then(|| after.connection_id.clone())
        .flatten();
    if account.is_some() {
        changes.push(format!("{} account", account_name(message, fleet)));
    }
    if before.provider != after.provider || before.model != after.model {
        changes.push(reply_model_name(message).to_string());
    }
    if effort_name(before) != effort_name(after) {
        changes.push(effort_name(after));
    }
    if before.plans() != after.plans() {
        let mode = if after.plans() {
            "Plan mode"
        } else {
            "Build mode"
        };
        changes.push(mode.into());
    }
    if before.fast() != after.fast() {
        changes.push(speed_name(after).into());
    }
    Some(Switch {
        account,
        words: changes.join(" · "),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn reply(id: &str, settings: Value) -> Message {
        let mut all = json!({ "provider": "claude", "model": "opus", "reasoning": "low" });
        let given = settings.as_object().unwrap().clone();
        all.as_object_mut().unwrap().extend(given);
        serde_json::from_value(json!({
            "id": id, "role": "assistant", "createdAt": "", "settings": all,
            "executionLabel": "Work Claude · Desktop / Windows",
        }))
        .unwrap()
    }

    fn switches(replies: &[Value]) -> Vec<Option<String>> {
        let mut messages: Vec<Message> = Vec::new();
        for (at, settings) in replies.iter().enumerate() {
            messages.push(Message::default());
            messages.push(reply(&at.to_string(), settings.clone()));
        }
        let fleet: Fleet = serde_json::from_value(json!({
            "accounts": [{ "id": "a", "name": "Renamed", "provider": "claude", "purpose": "work" }],
            "connections": [
                { "id": "known", "environmentId": "e", "accountId": "a", "profile": "isolated" },
            ],
        }))
        .unwrap();
        let said = |at: usize| switch_at(&messages, at * 2 + 1, &fleet).map(|said| said.words);
        (0..replies.len()).map(said).collect()
    }

    #[test]
    fn a_change_is_said_above_the_reply_it_began_with() {
        let said = switches(&[
            json!({ "provider": "codex", "model": "gpt-6-astra" }),
            json!({ "provider": "codex", "model": "gpt-5.6-sol", "reasoning": "high" }),
            json!({ "provider": "codex", "model": "gpt-5.6-sol" }),
            json!({ "provider": "codex", "model": "gpt-5.6-sol", "instructions": "Be brief" }),
        ]);
        assert_eq!(said[0], None);
        assert_eq!(said[1].as_deref(), Some("GPT-5.6-Sol · High reasoning"));
        assert_eq!(said[2].as_deref(), Some("Low reasoning"));
        assert_eq!(said[3], None, "instructions are no switch");
    }

    #[test]
    fn an_account_is_named_as_it_is_called_now_or_as_the_reply_recorded_it() {
        let said = switches(&[
            json!({ "connectionId": "first" }),
            json!({ "connectionId": "known" }),
            json!({ "connectionId": "gone", "model": "sonnet" }),
            json!({ "model": "sonnet" }),
        ]);
        assert_eq!(said[1].as_deref(), Some("Renamed account"));
        assert_eq!(said[2].as_deref(), Some("Work Claude account · Sonnet"));
        assert_eq!(said[3], None, "one without an account tells nothing");
    }

    #[test]
    fn modes_are_named_as_they_turn_on_and_off() {
        let said = switches(&[
            json!({}),
            json!({ "fastMode": true }),
            json!({ "fastMode": false, "planMode": true }),
            json!({ "persistent": true }),
            // In the mode the level only waits for its return.
            json!({ "persistent": true, "reasoning": "high" }),
        ]);
        assert_eq!(said[1].as_deref(), Some("Fast mode"));
        assert_eq!(said[2].as_deref(), Some("Plan mode · Standard speed"));
        assert_eq!(
            said[3].as_deref(),
            Some("Persistent reasoning · Build mode")
        );
        assert_eq!(said[4], None);
    }
}
