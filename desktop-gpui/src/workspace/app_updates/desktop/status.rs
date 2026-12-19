use super::{Deserialize, Value, decode};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Channel {
    #[default]
    Stable,
    Beta,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Phase {
    Unavailable,
    Idle,
    Checking,
    Current,
    Downloading,
    Ready,
    Installing,
    Failed,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Reading {
    pub current_version: String,
    pub phase: Phase,
    #[serde(default)]
    pub channel: Channel,
    pub version: Option<String>,
    pub notes: Option<String>,
    pub downloaded: Option<u64>,
    pub total: Option<u64>,
    pub checked_at: Option<u64>,
    pub message: Option<String>,
    #[serde(default)]
    pub ahead: bool,
    pub replies_running: bool,
}

impl Reading {
    pub fn decode(value: Value) -> Result<Self, String> {
        let s = decode::<Self>(value)?;
        if s.checked_at.is_some_and(|n| n > 9_007_199_254_740_991) {
            return Err("Invalid update timestamp.".into());
        }
        Ok(s)
    }
    fn progress(&self) -> Option<u8> {
        let total = self.total.filter(|n| *n > 0)?;
        let current = self.downloaded?.min(total);
        Some(((current as u128 * 100) / (total as u128)) as u8)
    }
    pub fn summary(&self) -> String {
        let version = self
            .version
            .as_ref()
            .map_or_else(|| "the update".to_owned(), |v| format!("version {v}"));
        match self.phase {
            Phase::Unavailable => self
                .message
                .clone()
                .unwrap_or_else(|| "Updates unavailable.".into()),
            Phase::Idle => "Not checked yet.".into(),
            Phase::Checking => "Checking for updates…".into(),
            Phase::Current if self.ahead => {
                let release = if self.channel == Channel::Beta {
                    "release"
                } else {
                    "stable release"
                };
                format!("Stays on {} until a newer {release}.", self.current_version)
            }
            Phase::Current => "Up to date.".into(),
            Phase::Downloading => match self.progress() {
                Some(n) => format!("Downloading {version} ({n}%)"),
                None => format!("Downloading {version}…"),
            },
            Phase::Ready => self.version.as_ref().map_or_else(
                || "An update is ready.".into(),
                |v| format!("Version {v} is ready."),
            ),
            Phase::Installing => format!("Installing {version}…"),
            Phase::Failed => "Update failed.".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn reading(phase: &str) -> Result<Reading, String> {
        Reading::decode(json!({"currentVersion":"2.0.3","phase":phase,"repliesRunning":false}))
    }
    #[test]
    fn percentages_support_unknown_and_full_width_sizes() {
        let mut s = reading("downloading").unwrap();
        assert_eq!(s.summary(), "Downloading the update…");
        s.version = Some("2.0.4".to_owned());
        s.downloaded = Some(2);
        s.total = Some(3);
        assert_eq!(s.summary(), "Downloading version 2.0.4 (66%)");
        s.total = Some(0);
        assert_eq!(s.progress(), None);
        s.total = Some(u64::MAX);
        s.downloaded = Some(u64::MAX - 1);
        assert_eq!(s.progress(), Some(99));
        s.total = Some(1);
        assert_eq!(s.progress(), Some(100));
    }

    #[test]
    fn stable_default_and_ahead_notices_preserve_versions() {
        let mut s = reading("current").unwrap();
        assert_eq!(s.channel, Channel::Stable);
        s.ahead = true;
        assert_eq!(s.summary(), "Stays on 2.0.3 until a newer stable release.");
        s.channel = Channel::Beta;
        assert_eq!(s.summary(), "Stays on 2.0.3 until a newer release.");
        assert!(reading("invalid").is_err());
        assert!(Reading::decode(json!({"currentVersion":"1","phase":"ready"})).is_err());
    }
}
