//! Native effects are returned to the owner of studio-host and studio-platform.
//! Default construction never emits an OS request. The host independently
//! rejects these actions for both test profile types.
use crate::{Kind, Notice};
use serde::Deserialize;
use serde_json::{Value, json};

pub struct HostRequest {
    pub command: &'static str,
    pub args: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopSettings {
    pub enabled: bool,
    pub sound: bool,
    pub last_error: Option<String>,
    pub last_sent: Option<u64>,
}

#[derive(Default)]
pub struct Desktop {
    active: bool,
    badge: Option<usize>,
}
impl Desktop {
    pub fn new(allow_system_integration: bool) -> Self {
        Self {
            active: allow_system_integration,
            badge: None,
        }
    }
    pub fn active(&self) -> bool {
        self.active
    }
    pub fn settings(&self) -> Option<HostRequest> {
        self.active.then(|| HostRequest {
            command: "desktop_notification_settings",
            args: json!({}),
        })
    }
    pub fn set(&self, enabled: bool, sound: bool) -> Option<HostRequest> {
        self.active.then(|| HostRequest {
            command: "set_desktop_notifications",
            args: json!({"enabled":enabled,"sound":sound}),
        })
    }
    pub fn send(&self, notice: &Notice) -> Option<HostRequest> {
        self.active.then(|| HostRequest {
            command: "desktop_notification",
            args: json!({"notice":notice}),
        })
    }
    pub fn test(&self) -> Option<HostRequest> {
        self.send(&Notice::test())
    }

    /// The desktop overlay worker applies only the newest count while Explorer
    /// is busy. Reading a conversation never resets this count.
    pub fn badge(&mut self, count: usize) -> Option<usize> {
        if !self.active || self.badge == Some(count) {
            return None;
        }
        self.badge = Some(count);
        Some(count)
    }

    pub fn workflow(
        &self,
        run: &str,
        alert: &Value,
        shown_and_focused: bool,
    ) -> Option<HostRequest> {
        if !self.active || shown_and_focused {
            return None;
        }
        let kind = match alert["kind"].as_str()? {
            "question" => Kind::Attention,
            "notify" | "completed" => Kind::Complete,
            "failed" => Kind::Error,
            _ => return None,
        };
        let text = alert["text"].as_str()?;
        let line;
        let body = if kind == Kind::Attention {
            line = format!("Question: {text}");
            line.as_str()
        } else {
            text
        };
        self.send(&Notice::workflow(
            run,
            alert["id"].as_str()?,
            kind,
            alert["title"].as_str()?,
            body,
        )?)
    }
}
