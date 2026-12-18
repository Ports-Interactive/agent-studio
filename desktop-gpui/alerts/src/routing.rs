//! A click waits for the authenticated workspace to load. Keep this object with
//! the current window and clear it on disconnect or workspace replacement.
use serde::Serialize;
use serde_json::{Value, json};
use studio_domain::{Properties, Store, new_id};
#[cfg(feature = "relay")]
use studio_relay::{Relay, Result};
use uuid::Uuid;

pub const HEARTBEAT_MS: u64 = 5_000;

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum Target {
    Conversation(String),
    Workflow(String),
}

fn uuid(s: &str) -> Option<String> {
    (s.len() == 36 && Uuid::parse_str(s).is_ok()).then(|| s.to_owned())
}
impl Target {
    pub fn native(text: &str) -> Option<Self> {
        if let Some(id) = text.strip_prefix("workflow:") {
            Some(Self::Workflow(uuid(id)?))
        } else {
            Some(Self::Conversation(uuid(text)?))
        }
    }

    pub fn from_hash(hash: &str) -> Option<Self> {
        let (tag, id) = hash.split_once('=')?;
        if tag.eq_ignore_ascii_case("#conversation") {
            Some(Self::Conversation(uuid(id)?))
        } else if tag.eq_ignore_ascii_case("#workflow") {
            Some(Self::Workflow(uuid(id)?))
        } else {
            None
        }
    }

    pub fn hash(&self) -> String {
        match self {
            Self::Conversation(id) => format!("#conversation={id}"),
            Self::Workflow(id) => format!("#workflow={id}"),
        }
    }
}

#[derive(Default)]
pub struct Router {
    target: Option<Target>,
}
impl Router {
    pub fn queue(&mut self, target: Target) {
        self.target = Some(target);
    }
    pub fn clear(&mut self) {
        self.target = None;
    }
    pub fn pending(&self) -> Option<&Target> {
        self.target.as_ref()
    }

    /// An alert for a comparison opens the lead chat, with all runs visible.
    /// Wait for a pending image read before moving away from its owning draft.
    pub fn follow(
        &mut self,
        loaded: Option<&Store>,
        active: Option<&str>,
        images_loading: bool,
    ) -> Option<Target> {
        let store = loaded?;
        let Some(Target::Conversation(id)) = &self.target else {
            return self.target.take();
        };
        let lead = store
            .meta
            .list("comparisons")
            .iter()
            .find_map(|group| {
                let members = group["runs"].as_array()?;
                if !members.iter().any(|m| m["conversationId"] == *id) {
                    return None;
                }
                members.first()?["conversationId"].as_str()
            })
            .unwrap_or(id);
        if (images_loading && active != Some(lead)) || store.get(lead).is_none() {
            return None;
        }
        let resolved = Target::Conversation(lead.to_owned());
        self.target = None;
        Some(resolved)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Read(pub String, pub u64);
impl Read {
    pub fn stale(&self, conversation: &str, sent_at: Option<u64>) -> bool {
        self.0 == conversation && sent_at.unwrap_or_default() <= self.1
    }
    pub fn parse(result: &Value) -> Vec<Self> {
        result["close"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let id = uuid(entry[0].as_str()?)?;
                let at = entry[1].as_u64().filter(|n| *n <= 9_007_199_254_740_991)?;
                Some(Self(id, at))
            })
            .collect()
    }
}

#[derive(Clone, Debug)]
pub struct Lease {
    pub close_here: Option<String>,
    pub body: Value,
}
#[cfg(feature = "relay")]
impl Lease {
    /// Wire this before publishing an immediately visible completed reply.
    /// A failure is independent of saving and running the conversation.
    pub async fn publish(&self, relay: &Relay) -> Result<Vec<Read>> {
        let result = relay.notification_view(&self.body).await?;
        Ok(Read::parse(&result))
    }
}

pub struct View {
    id: String,
    revision: u64,
    shown: Option<String>,
    next: u64,
}
impl Default for View {
    fn default() -> Self {
        Self {
            id: new_id(),
            revision: 0,
            shown: None,
            next: 0,
        }
    }
}
impl View {
    pub fn next_wake(&self) -> u64 {
        self.next
    }

    /// Pass force on connection, visibility, blur, pagehide or a sync checkpoint.
    /// A server always reports no foreground conversation.
    pub fn observe(
        &mut self,
        chat: Option<&str>,
        focused_and_visible: bool,
        now: u64,
        force: bool,
    ) -> Option<Lease> {
        let current =
            chat.filter(|id| focused_and_visible && id.len() == 36 && Uuid::parse_str(id).is_ok());
        let changed = current != self.shown.as_deref();
        if !changed && !force && now < self.next && self.next.saturating_sub(now) <= HEARTBEAT_MS {
            return None;
        }
        self.next = now.saturating_add(HEARTBEAT_MS);
        self.revision += 1;
        if changed {
            self.shown = current.map(str::to_owned);
        }
        Some(Lease {
            close_here: if changed { self.shown.clone() } else { None },
            body: json!({"viewId":self.id,"revision":self.revision,"conversationId":self.shown}),
        })
    }
}
