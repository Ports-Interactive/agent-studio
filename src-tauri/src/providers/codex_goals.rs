//! Codex's goals and reviews, started from a chat as its own app starts them (`/goal`, `/review`;
//! requested 2026-12-16, among the gaps between Codex's support and Claude's).
//!
//! A goal is an objective Codex pursues by itself: once a thread whose goal is active is idle,
//! Codex begins a turn of its own toward it (`turn_trigger` `goal`, Codex 0.178's goal extension,
//! `codex-rs/ext/goal/src/runtime.rs`), and again after each, until the agent marks it achieved,
//! it is paused, blocked, or out of budget or usage. A reply that set or resumed a goal, and any
//! reply of a thread whose goal is active, follows those turns as its own and ends once the goal is
//! no longer active. Interrupting such a turn stops the goal (Codex's own `on_turn_abort` and
//! `on_thread_idle`), so Stop pauses it too.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// How long a reply waits, after a turn of a thread whose goal is active, for Codex to begin the
/// next: Codex begins it as soon as the thread is idle.
pub const NEXT_TURN: std::time::Duration = std::time::Duration::from_secs(30);

/// What a message asks of its chat's goal, in place of a turn of its own.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "lowercase")]
pub enum GoalAction {
    /// A new objective for Codex to pursue, replacing any goal the chat had (`/goal <objective>`).
    Set { objective: String },
    /// The chat's goal, paused, blocked or limited, goes on (`/goal resume`).
    Resume,
    /// The chat no longer has a goal (`/goal clear`).
    Clear,
}

impl GoalAction {
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Set { objective } if objective.trim().is_empty() => {
                Err("Describe the goal after /goal.".into())
            }
            Self::Set { objective } if objective.contains('\0') => {
                Err("A goal cannot contain a null character.".into())
            }
            _ => Ok(()),
        }
    }
    /// The request that does it, as the user's: Codex takes a goal change without that
    /// provenance as no authorization of the user's.
    pub fn request(&self, thread: &str) -> (&'static str, Value) {
        match self {
            Self::Set { objective } => (
                "thread/goal/set",
                json!({"threadId":thread,"origin":"user","objective":objective,"status":"active"}),
            ),
            Self::Resume => (
                "thread/goal/set",
                json!({"threadId":thread,"origin":"user","status":"active"}),
            ),
            Self::Clear => (
                "thread/goal/clear",
                json!({"threadId":thread,"origin":"user"}),
            ),
        }
    }
    /// Whether Codex goes on with the goal after it: it then begins a turn by itself.
    pub fn continues(&self) -> bool {
        !matches!(self, Self::Clear)
    }
}

/// A review Codex runs of the chat's folder, in its thread (`review/start`, `delivery` inline):
/// of the changes not yet committed, or by the user's own instructions, as its app's Custom review
/// instructions (`/review [instructions]`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Review {
    #[serde(default)]
    pub instructions: Option<String>,
}

impl Review {
    pub fn validate(&self) -> Result<(), String> {
        if self
            .instructions
            .as_deref()
            .is_some_and(|t| t.contains('\0'))
        {
            return Err("Review instructions cannot contain a null character.".into());
        }
        Ok(())
    }
    pub fn params(&self, thread: &str) -> Value {
        let target = match self
            .instructions
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
        {
            Some(text) => json!({"type":"custom","instructions":text}),
            None => json!({"type":"uncommittedChanges"}),
        };
        json!({"threadId":thread,"target":target,"delivery":"inline"})
    }
}

/// The chat's goal as Codex last reported it, which the reply keeps (`goal`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalSnapshot {
    pub revision: u64,
    pub objective: String,
    /// Codex's own words: active, paused, blocked, usageLimited, budgetLimited or complete.
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token_budget: Option<u64>,
    pub tokens_used: u64,
    pub time_used_seconds: u64,
    /// The chat no longer has a goal.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cleared: bool,
}

impl GoalSnapshot {
    /// A `ThreadGoal`, or the absence of one (`null`), which clears the chat's goal.
    pub fn read(goal: &Value, revision: u64) -> Option<Self> {
        if goal.is_null() {
            return Some(Self::cleared(revision));
        }
        let status = goal["status"].as_str()?;
        Some(Self {
            revision,
            objective: goal["objective"].as_str().unwrap_or_default().into(),
            status: status.into(),
            token_budget: goal["tokenBudget"].as_u64(),
            tokens_used: goal["tokensUsed"].as_u64().unwrap_or(0),
            time_used_seconds: goal["timeUsedSeconds"].as_u64().unwrap_or(0),
            cleared: false,
        })
    }
    pub fn cleared(revision: u64) -> Self {
        Self {
            revision,
            objective: String::new(),
            status: String::new(),
            token_budget: None,
            tokens_used: 0,
            time_used_seconds: 0,
            cleared: true,
        }
    }
    /// Codex goes on with it by itself whenever its thread is idle.
    pub fn active(&self) -> bool {
        !self.cleared && self.status == "active"
    }
    /// What a reply that only worked on the goal says, when its turns wrote nothing for the user:
    /// the goal's own state, as Codex reported it.
    pub fn summary(&self) -> &'static str {
        if self.cleared {
            return "Goal cleared.";
        }
        match self.status.as_str() {
            "complete" => "Goal achieved.",
            "paused" => "Goal paused.",
            "blocked" => "Goal stalled.",
            "usageLimited" => "Goal stopped at the usage limit.",
            "budgetLimited" => "Goal reached its token budget.",
            _ => "Pursuing goal.",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goal_actions_are_the_users_requests_of_the_thread() {
        let set = GoalAction::Set {
            objective: "Ship the notes".into(),
        };
        assert_eq!(
            set.request("t"),
            (
                "thread/goal/set",
                json!({"threadId":"t","origin":"user","objective":"Ship the notes","status":"active"})
            )
        );
        assert_eq!(
            GoalAction::Resume.request("t").1,
            json!({"threadId":"t","origin":"user","status":"active"})
        );
        assert_eq!(
            GoalAction::Clear.request("t"),
            ("thread/goal/clear", json!({"threadId":"t","origin":"user"}))
        );
        assert!(set.continues() && GoalAction::Resume.continues());
        assert!(!GoalAction::Clear.continues());
        assert!(set.validate().is_ok());
        for objective in ["", "  ", "a\0b"] {
            assert!(GoalAction::Set {
                objective: objective.into()
            }
            .validate()
            .is_err());
        }
        let parsed: GoalAction =
            serde_json::from_value(json!({"action":"set","objective":"x"})).unwrap();
        assert_eq!(
            parsed,
            GoalAction::Set {
                objective: "x".into()
            }
        );
        assert!(serde_json::from_value::<GoalAction>(json!({"action":"pause"})).is_err());
    }

    #[test]
    fn a_review_covers_uncommitted_changes_or_the_users_instructions() {
        assert_eq!(
            Review::default().params("t"),
            json!({"threadId":"t","target":{"type":"uncommittedChanges"},"delivery":"inline"})
        );
        let custom = Review {
            instructions: Some("  Review the changes against main.  ".into()),
        };
        assert_eq!(
            custom.params("t")["target"],
            json!({"type":"custom","instructions":"Review the changes against main."})
        );
        assert!(Review {
            instructions: Some(" ".into())
        }
        .params("t")["target"]["type"]
            .eq("uncommittedChanges"));
        assert!(Review {
            instructions: Some("a\0".into())
        }
        .validate()
        .is_err());
    }

    #[test]
    fn a_goal_reads_as_codex_reports_it() {
        let goal = json!({"threadId":"t","objective":"Ship","status":"active","tokenBudget":50000,"tokensUsed":1200,"timeUsedSeconds":30,"createdAt":1,"updatedAt":2});
        let snapshot = GoalSnapshot::read(&goal, 3).unwrap();
        assert_eq!(
            serde_json::to_value(&snapshot).unwrap(),
            json!({"revision":3,"objective":"Ship","status":"active","tokenBudget":50000,"tokensUsed":1200,"timeUsedSeconds":30})
        );
        assert!(snapshot.active());
        let done = GoalSnapshot::read(&json!({"objective":"Ship","status":"complete"}), 4).unwrap();
        assert!(!done.active());
        assert_eq!(done.summary(), "Goal achieved.");
        let cleared = GoalSnapshot::read(&Value::Null, 5).unwrap();
        assert!(cleared.cleared && !cleared.active());
        assert_eq!(
            serde_json::to_value(&cleared).unwrap()["cleared"],
            json!(true)
        );
        assert!(GoalSnapshot::read(&json!({"objective":"x"}), 6).is_none());
    }
}
