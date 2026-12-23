//! A reply's plan as its footer sums it up, and how its steps read (src/lib/plans.ts), with what
//! Claude Code's own workflows say of theirs (src/lib/workflows.ts).
use crate::model::{Message, Status, StepStatus};
use gpui_kit::SharedString;

/// How far a reply came with its plan.
#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    pub title: SharedString,
    /// The steps completed, and while the reply runs the one in progress too, so that the last of
    /// five reads 5/5 as it goes on.
    pub count: usize,
    pub complete: usize,
    pub total: usize,
    /// The step in progress.
    pub current: Option<SharedString>,
}

/// A step, of the reply's plan or of one that another release drove.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub title: SharedString,
    pub status: StepStatus,
    /// What it is called while it is in progress.
    pub active: Option<SharedString>,
}

/// The steps the reply works through, or none without a plan.
pub fn steps(message: &Message) -> Option<Vec<Step>> {
    if let Some(workflow) = &message.workflow {
        let steps = workflow.steps.iter().map(|step| Step {
            title: step.title.clone(),
            status: step.status,
            active: None,
        });
        return Some(steps.collect());
    }
    plan_steps(message)
}

/// The steps of the plan its own agent keeps.
pub fn plan_steps(message: &Message) -> Option<Vec<Step>> {
    let steps = message.plan.as_ref()?.steps.iter().map(|step| Step {
        title: step.title.clone(),
        status: step.status,
        active: step.active_form.clone().filter(|form| !form.is_empty()),
    });
    Some(steps.collect())
}

/// What the footer sums it up as (`planProgress`).
pub fn progress(message: &Message) -> Option<Progress> {
    let steps = steps(message)?;
    let in_progress = |step: &&Step| step.status == StepStatus::Running;
    let running = message.is_running();
    let current = steps.iter().find(in_progress).filter(|_| running);
    let complete = steps
        .iter()
        .filter(|step| step.status == StepStatus::Complete);
    let complete = complete.count();
    let begun = if running {
        steps.iter().filter(in_progress).count()
    } else {
        0
    };
    let name = message
        .workflow
        .as_ref()
        .map(|workflow| workflow.name.clone());
    Some(Progress {
        title: name
            .filter(|name| !name.is_empty())
            .unwrap_or("Plan".into()),
        count: complete + begun,
        complete,
        total: steps.len(),
        current: current.map(|step| step.active.clone().unwrap_or(step.title.clone())),
    })
}

impl Progress {
    /// What the count tells in words (`planCountText`): the step it reached while one is in
    /// progress (Step 2 of 3), else the steps completed (1 of 3 steps complete).
    pub fn told(&self, noun: &str) -> String {
        if self.count > self.complete {
            let (first, rest) = noun.split_at(1);
            let first = first.to_uppercase();
            return format!("{first}{rest} {} of {}", self.count, self.total);
        }
        format!("{} of {} {noun}s complete", self.complete, self.total)
    }
}

/// How a step reads in a reply that stands so (`planStepLabel`).
pub fn step_label(status: StepStatus, reply: Status) -> &'static str {
    match (status, reply) {
        (StepStatus::Complete, _) => "Complete",
        (_, Status::Cancelled) => "Stopped",
        (_, Status::Error) => "Unfinished",
        (_, Status::Complete) => "Not confirmed complete",
        (StepStatus::Running, _) => "In progress",
        _ => "Pending",
    }
}

/// How a workflow of Claude Code's or an agent of one reads (`nativeWorkflowStatus`): what was left
/// unfinished when its reply ended never reads as at work.
pub fn native_label(status: StepStatus, reply: Status) -> &'static str {
    use StepStatus::*;
    if matches!(status, Running | Pending | Paused) && reply != Status::Running {
        return if reply == Status::Cancelled {
            "Stopped"
        } else {
            "Unconfirmed"
        };
    }
    match status {
        Pending => "Pending",
        Running => "Running",
        Paused => "Paused",
        Complete => "Complete",
        Error => "Failed",
        Cancelled => "Stopped",
        Unknown => "Unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn reply(status: &str, more: Value) -> Message {
        let mut reply = json!({ "id": "r", "role": "assistant", "status": status,
            "createdAt": "" });
        let more = more.as_object().unwrap().clone();
        reply.as_object_mut().unwrap().extend(more);
        serde_json::from_value(reply).unwrap()
    }

    /// A reply with a plan of five steps, `done` of them complete and perhaps the next under way.
    fn five(status: &str, done: usize, begun: bool) -> Progress {
        let steps: Vec<Value> = (0..5)
            .map(|at| {
                let status = match at {
                    at if at < done => "complete",
                    at if at == done && begun => "running",
                    _ => "pending",
                };
                json!({ "id": at.to_string(), "title": format!("Step {}", at + 1),
                    "status": status })
            })
            .collect();
        let plan = json!({ "plan": { "revision": 1, "steps": steps } });
        progress(&reply(status, plan)).unwrap()
    }

    #[test]
    fn a_plan_names_the_step_in_progress_and_nothing_once_its_reply_ended() {
        let plan = json!({ "plan": { "revision": 1, "steps": [
            { "id": "a", "title": "Inspect", "status": "complete" },
            { "id": "b", "title": "Build the image", "status": "running",
                "activeForm": "Building the image" },
            { "id": "c", "title": "Verify", "status": "pending" },
        ] } });
        let runs = progress(&reply("running", plan.clone())).unwrap();
        assert_eq!(
            runs,
            Progress {
                title: "Plan".into(),
                count: 2,
                complete: 1,
                total: 3,
                current: Some("Building the image".into()),
            }
        );
        let ended = progress(&reply("complete", plan)).unwrap();
        assert_eq!((ended.count, ended.total, ended.current), (1, 3, None));
        // One that another release drove keeps its own name.
        let legacy = progress(&reply(
            "running",
            json!({ "workflow": { "revision": 1, "name": "Release",
                "steps": [{ "title": "Tag", "status": "running" }] } }),
        ));
        let legacy = legacy.unwrap();
        assert_eq!(legacy.title, "Release");
        assert_eq!(legacy.current.unwrap(), "Tag");
        assert_eq!(progress(&reply("running", json!({}))), None);
    }

    #[test]
    fn a_step_counts_from_its_start_while_its_reply_runs() {
        let last = five("running", 4, true);
        assert_eq!((last.count, last.complete, last.total), (5, 4, 5));
        assert_eq!(last.told("step"), "Step 5 of 5");
        assert_eq!(last.told("plan step"), "Plan step 5 of 5");
        assert_eq!(five("running", 0, true).count, 1);
        let unstarted = five("running", 0, false);
        assert_eq!(unstarted.told("plan step"), "0 of 5 plan steps complete");
        // Between steps the count is the steps completed.
        assert_eq!(
            five("running", 2, false).told("step"),
            "2 of 5 steps complete"
        );
        assert_eq!(five("running", 5, false).count, 5);
        for ended in ["complete", "cancelled", "error"] {
            let ended = five(ended, 4, true);
            assert_eq!(ended.count, 4);
            assert_eq!(ended.told("step"), "4 of 5 steps complete");
        }
    }

    #[test]
    fn nothing_is_said_to_go_on_or_be_done_that_is_not() {
        assert_eq!(
            step_label(StepStatus::Running, Status::Running),
            "In progress"
        );
        assert_eq!(step_label(StepStatus::Pending, Status::Running), "Pending");
        assert_eq!(
            step_label(StepStatus::Running, Status::Complete),
            "Not confirmed complete"
        );
        assert_eq!(
            step_label(StepStatus::Running, Status::Cancelled),
            "Stopped"
        );
        assert_eq!(
            native_label(StepStatus::Running, Status::Running),
            "Running"
        );
        assert_eq!(
            native_label(StepStatus::Running, Status::Cancelled),
            "Stopped"
        );
        assert_eq!(
            native_label(StepStatus::Paused, Status::Complete),
            "Unconfirmed"
        );
        assert_eq!(native_label(StepStatus::Error, Status::Complete), "Failed");
        assert_eq!(
            native_label(StepStatus::Unknown, Status::Running),
            "Unknown"
        );
    }
}
