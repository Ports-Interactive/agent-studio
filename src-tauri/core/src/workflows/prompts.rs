//! What dynamic workflows tell their orchestrator and agents (docs/WORKFLOWS.md): the orchestrator's
//! conversation keeps the instructions, each session begins with the brief, and each later turn
//! with what happened since. The messages are src/lib/workflow-prompts.ts's, whose fixed texts
//! `workflow.texts.json` holds (src/lib/workflow-schema.test.ts).
use super::{
    js,
    model::{InboxItem, Mission, Run},
};
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Texts {
    orchestrator: String,
    resume: String,
    assistant: String,
    static_from_chat: String,
    dynamic_from_chat: String,
    reviews: Reviews,
}
/// What the steps of the ready-made Review requests workflow run and ask
/// (src/lib/workflow-presets.ts).
#[derive(Deserialize)]
pub struct Reviews {
    pub script: String,
    pub review: String,
    pub post: String,
}
fn texts() -> &'static Texts {
    static TEXTS: OnceLock<Texts> = OnceLock::new();
    TEXTS.get_or_init(|| {
        serde_json::from_str(include_str!("workflow.texts.json"))
            .expect("the workflow texts are JSON")
    })
}

/// The orchestrator's instructions, which each of its sessions keeps.
pub fn orchestrator_instructions() -> &'static str {
    &texts().orchestrator
}
/// What an orchestrator whose turn was cut off is told.
pub fn mission_resume() -> &'static str {
    &texts().resume
}

/// What the assistant chat of the workflow `id` knows: which one it changes, and how
/// (`assistantInstructions`).
pub fn assistant_instructions(id: &str) -> String {
    texts().assistant.replace("{id}", id)
}
/// What a chat of yours that becomes a static workflow's assistant is asked first.
pub fn static_from_chat() -> &'static str {
    &texts().static_from_chat
}
/// What a chat of yours that becomes a dynamic workflow's orchestrator is asked first.
pub fn dynamic_from_chat() -> &'static str {
    &texts().dynamic_from_chat
}
pub fn reviews() -> &'static Reviews {
    &texts().reviews
}

/// The first message of an orchestrator session (`missionBrief`).
pub fn mission_brief(run: &Run, goal: &Mission, session: usize, state: &str) -> String {
    let path = goal.location.as_ref().map(|place| place.path.as_str());
    let place = match path {
        Some(path) if !path.is_empty() => {
            format!("\nThe project's folder is {path} (see dynamic_state for its computer).")
        }
        _ => String::new(),
    };
    let handover = if session > 1 {
        format!("\nThis is session {session} of this dynamic workflow: earlier sessions worked on it, possibly on other computers. Continue from the state below and the notes; do not start over.")
    } else {
        String::new()
    };
    format!(
        "# Goal: {}\n\n{}{place}\n\nYou are the orchestrator of this dynamic workflow in Agent Studio.{handover}\n\n## Now\n{state}\n\nBegin with dynamic_state.",
        run.title, goal.text
    )
}

/// What an inbox item says to the orchestrator, with the reply it tells of.
pub struct Heard<'a> {
    pub item: &'a InboxItem,
    /// The reply an agent finished with, and that agent's name.
    pub reply: Option<String>,
    pub agent: Option<String>,
}

/// The text with each run of spaces and lines as one space.
fn one_line(text: &str) -> String {
    text.split(js::space)
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A turn's message: what happened since the orchestrator's last turn, one line an event (which the
/// chat's summary of the message reads), then the replies of the agents that finished
/// (`missionUpdate`).
pub fn mission_update(heard: &[Heard], status: &str) -> String {
    let time = |at: &str| js::parse_date(at).map_or("Invalid Date".into(), js::clock);
    let events: Vec<String> = heard
        .iter()
        .map(|heard| format!("- {} {}", time(&heard.item.at), one_line(&heard.item.text)))
        .collect();
    let replies: String = heard
        .iter()
        .filter_map(|heard| {
            let reply = js::trim(heard.reply.as_ref()?);
            let chat = heard.item.conversation_id.as_deref();
            Some(format!(
                "Reply of {} ({}):\n\n{}\n\n",
                match heard.agent.as_deref().filter(|name| !name.is_empty()) {
                    Some(name) => format!("\"{name}\""),
                    None => format!("chat {}", chat.unwrap_or("undefined")),
                },
                time(&heard.item.at),
                if reply.is_empty() { "(empty)" } else { reply }
            ))
        })
        .collect();
    format!(
        "[Workflow update]\n{}\n\n{replies}{status}\n\nContinue the workflow.",
        events.join("\n")
    )
}

pub fn mission_reminder(count: u64) -> String {
    let again = if count > 1 {
        format!(" (reminder {count})")
    } else {
        String::new()
    };
    format!("[Workflow update]\nNothing is running, waiting or scheduled, and the goal is not reached{again}. Check dynamic_state and continue: start the next work, ask the user what you need, or call dynamic_complete if everything is done and checked.")
}

pub fn mission_retry(error: &str) -> String {
    format!(
        "[Workflow update]\nYour previous turn ended with an error: {error}\n\nContinue the workflow."
    )
}

/// An agent's task, with the goal and its notes unless left out (`workerTask`).
pub fn worker_task(run: &Run, task: &str, context: bool) -> String {
    if !context {
        return task.to_owned();
    }
    let notes: Vec<String> = run
        .notes
        .iter()
        .filter(|note| note.kept())
        .map(|note| (js::trim(&note.title), js::trim(&note.text)))
        .filter(|(title, text)| !title.is_empty() || !text.is_empty())
        .map(|(title, text)| {
            if title.is_empty() {
                text.to_owned()
            } else {
                format!("### {title}\n{text}")
            }
        })
        .collect();
    let notes = if notes.is_empty() {
        String::new()
    } else {
        format!("\n## Shared notes\n{}\n", notes.join("\n\n"))
    };
    let goal = run.mission.as_ref().map_or(&run.title, |goal| &goal.text);
    format!(
        "You are an agent working on a task of the Agent Studio dynamic workflow \"{}\".\n\n## Goal\n{goal}\n{notes}\n## Your task\n{task}\n\nWork by yourself until the task is done and checked. When you finish, reply with what you did, where the results are, how you checked them, and anything the orchestrator should know.",
        run.title
    )
}

pub fn agent_resume(task: &str) -> String {
    format!("Your previous reply was interrupted before it finished. Continue the task from where you stopped, checking what is already done first.\n\n{task}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_orchestrator_is_told_what_happened_one_line_an_event() {
        assert!(orchestrator_instructions().contains("dynamic_spawn"));
        assert!(mission_resume().starts_with("[Workflow update]"));
        let item: InboxItem = serde_json::from_value(serde_json::json!({
            "id": "1", "at": "2026-12-20T10:00:00.000Z", "kind": "agent",
            "text": "\"Docs\"  finished\nits task", "conversationId": "c",
        }))
        .unwrap();
        let heard = Heard {
            item: &item,
            reply: Some(" All done. ".into()),
            agent: Some("Docs".into()),
        };
        let at = js::clock(js::parse_date("2026-12-20T10:00:00.000Z").unwrap());
        assert_eq!(
            mission_update(&[heard], "1 task planned."),
            format!("[Workflow update]\n- {at} \"Docs\" finished its task\n\nReply of \"Docs\" ({at}):\n\nAll done.\n\n1 task planned.\n\nContinue the workflow.")
        );
        assert!(!mission_reminder(1).contains("(reminder"));
        assert!(mission_reminder(2).contains("(reminder 2)"));
    }
}
