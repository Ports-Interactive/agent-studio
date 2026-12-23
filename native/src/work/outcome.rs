//! How a call, a sub-agent or a hook reads (src/lib/activity.ts): as its computer reported it, but
//! never as still at work once its reply ended, nor as done where nobody said so.
use crate::model::{ActivityStatus, Agent, Status, Tool};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Outcome {
    Running,
    Complete,
    Error,
    Blocked,
    Cancelled,
    Unknown,
    /// It returned to the model, and its work goes on beside the reply.
    Background,
    /// It goes on though its reply ended.
    Left,
}

impl Outcome {
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::Complete => "Completed",
            Self::Error => "Failed",
            Self::Blocked => "Blocked",
            Self::Cancelled => "Stopped",
            Self::Unknown => "Outcome unconfirmed",
            Self::Background => "In background",
            Self::Left => "Left running",
        }
    }

    /// Whether a group's label shows it in red on the words of the action it befell.
    pub fn failed(self) -> bool {
        matches!(self, Self::Error | Self::Blocked)
    }

    /// Whether it goes on beside the reply, whose own time and mark it then leaves alone.
    pub fn aside(self) -> bool {
        matches!(self, Self::Background | Self::Left)
    }
}

/// How something with this status reads in a reply that stands so (`activityDisplayStatus`). Work
/// moved to the background returned to the model, so it never reads as running: the footer lists
/// it. A completed reply leaves it running, and after a stop or a failure nobody knows.
pub fn outcome(status: ActivityStatus, background: bool, reply: Status) -> Outcome {
    match status {
        ActivityStatus::Complete => Outcome::Complete,
        ActivityStatus::Error => Outcome::Error,
        ActivityStatus::Blocked => Outcome::Blocked,
        ActivityStatus::Cancelled => Outcome::Cancelled,
        ActivityStatus::Unknown => Outcome::Unknown,
        ActivityStatus::Running => match (reply, background) {
            (Status::Running, false) => Outcome::Running,
            (Status::Running, true) => Outcome::Background,
            (Status::Complete, true) => Outcome::Left,
            (Status::Cancelled, false) => Outcome::Cancelled,
            _ => Outcome::Unknown,
        },
    }
}

pub fn is_background(agent: &Agent) -> bool {
    agent.background == Some(true)
}

/// How a call reads (`toolDisplayStatus`). One that holds sub-agents runs only while one of them
/// runs outside the background.
pub fn of_tool(tool: &Tool, reply: Status) -> Outcome {
    let runs = |agent: &Agent| agent.status == ActivityStatus::Running && !is_background(agent);
    let aside = !tool.agents.is_empty() && !tool.agents.iter().any(runs);
    outcome(tool.status, tool.background == Some(true) || aside, reply)
}

pub fn of_agent(agent: &Agent, reply: Status) -> Outcome {
    outcome(agent.status, is_background(agent), reply)
}

/// Whether a call of a running reply waits for the calls before it in its message to end
/// (`toolWaits`): Claude Code has not begun it.
pub fn waits(tool: &Tool, reply: Status) -> bool {
    tool.waiting == Some(true) && of_tool(tool, reply) == Outcome::Running
}

/// What a running call last gave a sign of (`toolProgressLabel`), never what it said.
pub fn progress(tool: &Tool) -> Option<&'static str> {
    match tool.progress.as_ref()?.kind.as_ref() {
        "heartbeat" => Some("Progress reported"),
        "output" => Some("Output received"),
        "terminal" => Some("Terminal interaction"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_never_runs_on_in_a_reply_that_ended() {
        use ActivityStatus as Is;
        let running = |background, reply| outcome(Is::Running, background, reply);
        assert_eq!(running(false, Status::Running), Outcome::Running);
        assert_eq!(running(false, Status::Complete), Outcome::Unknown);
        assert_eq!(running(false, Status::Error), Outcome::Unknown);
        assert_eq!(running(false, Status::Cancelled), Outcome::Cancelled);
        assert_eq!(running(true, Status::Running), Outcome::Background);
        assert_eq!(running(true, Status::Complete), Outcome::Left);
        assert_eq!(running(true, Status::Cancelled), Outcome::Unknown);
        assert_eq!(running(true, Status::Error), Outcome::Unknown);
        let done = outcome(Is::Complete, true, Status::Cancelled);
        assert_eq!(done, Outcome::Complete, "what was reported stands");
    }

    #[test]
    fn a_call_with_sub_agents_runs_while_one_of_them_does_beside_it() {
        let agent = |status, background| Agent {
            status,
            background: Some(background),
            ..Agent::default()
        };
        let of = |agents| {
            let tool = Tool {
                status: ActivityStatus::Running,
                agents,
                ..Tool::default()
            };
            of_tool(&tool, Status::Running)
        };
        let done = agent(ActivityStatus::Complete, false);
        let aside = agent(ActivityStatus::Running, true);
        let here = agent(ActivityStatus::Running, false);
        assert_eq!(of(vec![done.clone(), aside.clone()]), Outcome::Background);
        assert_eq!(of(vec![done, aside, here]), Outcome::Running);
        assert_eq!(of(Vec::new()), Outcome::Running);
    }
}
