//! The workflow driver and chat host can progress independently between frames.
//! Match a switch to the idle turn that requested it at *both* ends of the save.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use studio_domain::{Chat, Provider, Settings};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AccountSwitch {
    conversation_id: String,
    pub connection_id: String,
    from: Option<String>,
    provider: Provider,
    after: Option<String>,
}

const CHANGED: &str = "The chat or its account changed before the step could continue.";

impl AccountSwitch {
    #[cfg(not(target_family = "wasm"))]
    pub fn new(chat: &Chat, connection_id: String) -> Self {
        Self {
            conversation_id: chat.id.clone(),
            connection_id,
            from: chat.settings.connection_id.clone(),
            provider: chat.settings.provider,
            after: chat.messages.last().map(|m| m.id.clone()),
        }
    }

    fn matches(&self, chat: &Chat) -> bool {
        chat.id == self.conversation_id
            && chat.settings.provider == self.provider
            && chat.running().is_none()
            && chat.messages.last().map(|m| m.id.as_str()) == self.after.as_deref()
    }

    #[cfg(not(target_family = "wasm"))]
    pub fn committed<'a>(&self, chat: Option<&'a Chat>) -> Result<&'a Chat, String> {
        chat.filter(|c| {
            self.matches(c) && c.settings.connection_id.as_ref() == Some(&self.connection_id)
        })
        .ok_or_else(|| CHANGED.to_owned())
    }
}

/// Revalidate the initiating chat before changing its account. The host must
/// also verify the current account belongs to this environment and is ready.
pub fn switched_settings(chat: &Chat, args: &Value) -> Result<Settings, String> {
    let change: AccountSwitch = studio_domain::decode(args.clone())?;
    if !change.matches(chat)
        || chat.settings.connection_id != change.from
        || change.connection_id.is_empty()
    {
        return Err(CHANGED.into());
    }
    Ok(Settings {
        connection_id: Some(change.connection_id),
        ..chat.settings.clone()
    })
}
