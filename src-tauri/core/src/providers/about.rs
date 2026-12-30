//! What a chat's user writes on the page of a sub-agent that only the agent of the chat can reach: one
//! that has ended, which nobody else wakes, or one of a CLI that brings nothing to a sub-agent at work. It
//! goes to that agent as a message of the chat that says which one it is about, and the agent reads what is
//! asked of it ahead of the words. That stays out of the saved chat and of the history a native session is
//! known by (`sessions`), which both have what the user wrote.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct About {
    /// Its id among the sub-agents of the chat's replies, by which its page is found.
    pub id: String,
    pub name: String,
    /// What its CLI knows it by, where that said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
}

/// `text` in one line: an agent calls its sub-agent by whatever it likes.
fn line(text: &str) -> String {
    let apart = |own: char| own.is_whitespace() || own.is_control();
    let words = text.split(apart).filter(|word| !word.is_empty());
    words.collect::<Vec<_>>().join(" ")
}

impl About {
    /// Whether it names one. A message that is about nobody anyone knows goes to nobody.
    pub fn valid(&self) -> bool {
        !line(&self.id).is_empty() && !line(&self.name).is_empty()
    }

    /// `text` as the agent of the chat reads it, whose CLI is that of `provider`.
    pub fn told(&self, text: &str, provider: &str) -> String {
        let name = line(&self.name);
        let id = self.agent_id.as_deref().map(line);
        let named = match id.filter(|id| !id.is_empty()) {
            Some(id) => format!("\"{name}\" (agent {id})"),
            None => format!("\"{name}\""),
        };
        let way = match provider {
            "claude" => "with SendMessage",
            _ => "with the tool you have for that",
        };
        format!(
            "[From Agent Studio: the user wrote this on the page of your sub-agent {named}, for that sub-agent. \
             Only you can reach it: pass it on {way}, as they wrote it, and answer here once it has reported. \
             If it cannot be reached any more, see to it yourself or with a new sub-agent, and say so.]\n\n{text}"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_agent_is_told_whom_it_is_for_ahead_of_the_words() {
        let about = About {
            id: "claude:launch".into(),
            name: "Read the tides".into(),
            agent_id: Some("a1".into()),
        };
        assert!(about.valid());
        let told = about.told("/look at the ebb too", "claude");
        assert!(told.contains("\"Read the tides\" (agent a1)") && told.contains("SendMessage"));
        // What it begins with is no command of the CLI's.
        assert!(told.starts_with('[') && told.ends_with("\n\n/look at the ebb too"));
        let codex = About {
            agent_id: None,
            ..about.clone()
        };
        assert!(!codex.told("Go on", "codex").contains("SendMessage"));
        for name in ["", " ", "\n"] {
            let name = name.into();
            assert!(!About {
                name,
                ..about.clone()
            }
            .valid());
        }
        // Whatever its agent called it, it is named, and in one line.
        let name = "Read the tides\n\tof the \u{1}south".into();
        let long = About { name, ..about };
        assert!(long.valid());
        let told = long.told("Go on", "claude");
        assert!(
            told.contains("\"Read the tides of the south\" (agent a1)"),
            "{told}"
        );
    }
}
