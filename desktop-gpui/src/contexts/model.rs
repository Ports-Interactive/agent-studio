use serde::Deserialize;
use serde_json::{Value, json};
use studio_domain::{Location, Provider, Settings};

/// One selection in a verified workspace. Set local only for an environment
/// that may perform the native instruction size check without starting WSL.
#[derive(Clone, Default, PartialEq)]
pub struct Selection {
    pub settings: Settings,
    pub location: Option<Location>,
    pub conversation_id: Option<String>,
    pub forked: bool,
    pub running: bool,
    pub local: bool,
    pub computer_name: String,
    pub account_name: String,
    pub model_name: String,
    pub context_window: Option<u64>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct Key {
    pub provider: Provider,
    pub model: String,
    pub connection_id: Option<String>,
    pub conversation_id: Option<String>,
    pub forked: bool,
    folder: Option<Folder>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Folder {
    computer: String,
    environment: String,
    execution: String,
    path: String,
}

impl Selection {
    pub(crate) fn key(&self) -> Key {
        Key {
            provider: self.settings.provider,
            model: self.settings.model.clone(),
            connection_id: self.settings.connection_id.clone(),
            conversation_id: self.conversation_id.clone(),
            forked: self.forked,
            folder: self
                .location
                .as_ref()
                .filter(|l| !l.path.is_empty())
                .map(|l| Folder {
                    computer: l.computer_id.clone(),
                    environment: l.environment_id.clone(),
                    execution: l.target().to_owned(),
                    path: l.path.clone(),
                }),
        }
    }
}

impl Key {
    pub fn place(&self) -> &str {
        self.folder
            .as_ref()
            .map(|l| l.execution.as_str())
            .or(self.connection_id.as_deref())
            .unwrap_or_default()
    }
    pub fn native_args(&self) -> Value {
        // Native session ids and paths are resolved on the owner from its
        // saved chat. No caller-supplied filesystem locations are accepted.
        json!({
            "provider":self.provider, "conversationId":self.conversation_id, "connectionId":self.connection_id,
        })
    }
    pub fn context_args(&self) -> Value {
        let mut args = self.native_args();
        args["model"] = json!(self.model);
        args["location"] = self.location();
        args["forked"] = json!(self.forked);
        args
    }
    pub fn management_args(&self, action: Value) -> Value {
        let mut args = self.native_args();
        args["location"] = self.location();
        args["action"] = action;
        args
    }
    fn location(&self) -> Value {
        let Some(folder) = &self.folder else {
            return Value::Null;
        };
        let mut location = json!({"computerId":folder.computer, "environmentId":folder.environment, "path":folder.path});
        if folder.environment != folder.execution {
            location["executionEnvironmentId"] = json!(folder.execution);
        }
        location
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Instructions,
    Skills,
    Memories,
    Mcps,
    Hooks,
    #[serde(other)]
    Unknown,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Discovered,
    Reported,
    Disabled,
    Shadowed,
    Reference,
    Configured,
    Connected,
    Failed,
    Pending,
    NeedsAuth,
    NeedsReview,
    #[default]
    #[serde(other)]
    Unknown,
}
impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Discovered => "Discovered",
            Self::Reported => "Reported",
            Self::Disabled => "Disabled",
            Self::Shadowed => "Overridden",
            Self::Reference => "Reference",
            Self::Configured => "Configured",
            Self::Connected => "Connected",
            Self::Failed => "Failed",
            Self::Pending => "Connecting",
            Self::NeedsAuth => "Sign-in required",
            Self::NeedsReview => "Review required",
            Self::Unknown => "Unknown",
        }
    }
    pub fn loaded(self) -> bool {
        matches!(self, Self::Discovered | Self::Reported)
    }
}

/// Allowlisted inventory metadata only. Never place prompt, plugin runtime or
/// OAuth result fields in this type. There is no persistence representation.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub name: String,
    #[serde(default)]
    pub path: String,
    pub kind: Kind,
    pub scope: String,
    pub status: Status,
    #[serde(default)]
    pub detail: String,
    pub bytes: Option<u64>,
    pub chars: Option<u64>,
    pub lines: Option<u64>,
    #[serde(default)]
    pub scoped: bool,
}
impl Entry {
    pub fn matches(&self, search: &str) -> bool {
        search.is_empty()
            || format!(
                "{} {} {} {} {}",
                self.name,
                self.path,
                self.scope,
                self.status.label(),
                self.detail
            )
            .to_lowercase()
            .contains(search)
    }
    pub fn use_skill(&self, provider: Provider) -> Option<String> {
        (provider != Provider::Gemini
            && self.kind == Kind::Skills
            && self.status != Status::Disabled)
            .then(|| {
                format!(
                    "Use the skill {} at {} for this request.\n\n",
                    json!(self.name),
                    json!(self.path)
                )
            })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Command {
    pub name: String,
    pub description: String,
    pub argument_hint: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub provider: Provider,
    pub model: String,
    pub checked_at: u64,
    pub execution: String,
    pub folder: String,
    pub profile: String,
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub notes: Vec<String>,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub commands: Vec<Command>,
    pub instruction_limit: Option<u64>,
    pub context_window: Option<u64>,
}

// A recorded prompt may be a whole file. Hand the text straight to selectable
// GPUI spans on each paint without duplicating the bytes. The owning prompt
// is discarded on tab exit and is never in the source inventory.
fn shared_text<'de, D: serde::Deserializer<'de>>(d: D) -> Result<std::sync::Arc<str>, D::Error> {
    String::deserialize(d).map(Into::into)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NativePrompt {
    pub provider: Provider,
    pub checked_at: u64,
    pub blocks: Vec<PromptBlock>,
    pub notice: String,
    #[serde(deserialize_with = "shared_text")]
    pub studio_guidance: std::sync::Arc<str>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PromptBlock {
    pub label: String,
    #[serde(deserialize_with = "shared_text")]
    pub text: std::sync::Arc<str>,
    pub captured_at: Option<String>,
    pub version: Option<String>,
    pub model: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_selection_and_minimal_requested_fields() {
        let mut s = Selection {
            location: Some(Location {
                computer_id: "pc".into(),
                environment_id: "home".into(),
                path: "/work".into(),
                ..Default::default()
            }),
            conversation_id: Some("chat".into()),
            ..Default::default()
        };
        s.settings.connection_id = Some("account".into());
        let original = s.key();
        s.settings.instructions = "Private instructions".into();
        s.settings
            .extra
            .insert("sessionId".into(), json!("private session"));
        s.location
            .as_mut()
            .unwrap()
            .extra
            .insert("secret".into(), json!("unrelated metadata"));
        s.location.as_mut().unwrap().execution_environment_id = Some("home".into());
        assert!(s.key() == original);
        assert_eq!(
            s.key().native_args(),
            json!({"provider":"codex","conversationId":"chat","connectionId":"account"})
        );
        assert_eq!(
            s.key().management_args(json!({"kind":"list"})),
            json!({"provider":"codex","conversationId":"chat","connectionId":"account","location":{"computerId":"pc","environmentId":"home","path":"/work"},"action":{"kind":"list"}})
        );
        s.location.as_mut().unwrap().execution_environment_id = Some("host".into());
        assert!(s.key() != original);
        assert_eq!(s.key().place(), "host");
        assert_eq!(
            s.key().context_args()["location"]["executionEnvironmentId"],
            "host"
        );
        s.location.as_mut().unwrap().path.clear();
        assert_eq!(s.key().place(), "account");
        assert_eq!(s.key().context_args()["location"], Value::Null);
    }

    #[test]
    fn statuses_and_skill_descriptions_are_distinct_and_quote_paths() {
        let mut entry:Entry=serde_json::from_value(json!({"kind":"skills","name":"A \"B\"","scope":"Project","status":"reported","path":"C:\\synthetic\\é"})).unwrap();
        assert!(entry.matches("project reported"));
        assert_eq!(
            entry.use_skill(Provider::Codex).unwrap(),
            "Use the skill \"A \\\"B\\\"\" at \"C:\\\\synthetic\\\\é\" for this request.\n\n"
        );
        assert!(entry.use_skill(Provider::Gemini).is_none());
        entry.status = Status::Disabled;
        assert!(entry.use_skill(Provider::Claude).is_none());
        assert_eq!(Status::NeedsAuth.label(), "Sign-in required");
        assert_eq!(Status::Shadowed.label(), "Overridden");
        assert_eq!(Status::Pending.label(), "Connecting");
        assert_ne!(Status::Connected, Status::Configured);
    }
}
