//! What a chat's agent reads of it, as the chat is saved: the history a run request carries
//! (`historyFor` in src/lib/domain.ts), the reply it follows (`lastReplyOf`), whether an earlier
//! reply ran on another account, and how large the request is (`estimatePromptTokens` in
//! src/lib/usage.ts). The window built these before the app took it over
//! (docs/decisions/one-core.md), and the Viewer and a desktop sending to another computer's account
//! still do, so both must write a chat's history alike: a native session tells by it whether the
//! chat is the one it answered (sessions.rs). `differential_tests.rs` compares them on real chats.
//!
//! A message is read a field at a time from its saved text, and the work its reply recorded, which
//! is most of a chat, is passed over without being read into memory.
use crate::{
    light,
    mentions::Mention,
    providers::{
        artifact_tool::ArtifactRecord, sessions::LastReply, visualize::Visualization, ChatImage,
        ChatMessage, SkillReference,
    },
    relay_sync::undone,
};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
};

/// What a file Undo adds to a reply's text (`filesUndoneMark`), which a binding's history knows.
const FILES_UNDONE: &str = crate::providers::sessions::FILES_UNDONE_MARK;
const ANSWERED: &str = "\n\nUser question responses (earlier context):\n";
const PLAN_NOTE: &str = "Historical decision for that reply only; not permission for this reply.";
const STEERED: &str = "\n\nUser steering accepted during this reply (earlier context):\n";
const PLANS: &str = "\n\nPreviously proposed plans (context only, not approval to execute):\n";
const PUBLISHED: &str = "\n\n[Artifact on claude.ai: ";
/// What a history adds to a reply's own text, by how each begins.
pub(crate) const ADDED: [&str; 4] = [ANSWERED, STEERED, PLANS, PUBLISHED];
/// Why a chat whose text cannot be taken apart takes no message.
pub const UNREADABLE: &str = "This chat could not be read.";

/// What JavaScript's `trim` leaves nothing of: a text of spaces and line ends alone.
pub fn blank(text: &str) -> bool {
    text.chars()
        .all(|c| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
}

/// The fields of a message its chat's history is written from.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Message<'a> {
    #[serde(borrow)]
    id: Cow<'a, str>,
    #[serde(borrow)]
    role: Cow<'a, str>,
    #[serde(borrow, default)]
    status: Cow<'a, str>,
    #[serde(borrow, default)]
    blocks: Vec<&'a RawValue>,
    #[serde(default)]
    run_id: Option<String>,
    #[serde(default)]
    settings: Option<Account>,
    #[serde(default)]
    images: Option<Vec<ChatImage>>,
    #[serde(default)]
    skills: Option<Vec<SkillReference>>,
    #[serde(default)]
    mentions: Option<Vec<Mention>>,
    #[serde(default)]
    visualizations: Option<Vec<Visualization>>,
    #[serde(default)]
    artifacts: Option<Vec<ArtifactRecord>>,
    #[serde(default)]
    files_undone: Option<bool>,
    #[serde(default)]
    undone_edits: Option<undone::Edits>,
    #[serde(default)]
    from_work: Option<serde::de::IgnoredAny>,
    #[serde(default)]
    from_chat: Option<Sender>,
    #[serde(default)]
    questions: Option<Vec<Question>>,
    #[serde(default)]
    steering: Option<Vec<Steer>>,
    #[serde(default)]
    proposed_plans: Option<Vec<ProposedPlan>>,
    #[serde(default)]
    published_artifacts: Option<Vec<Published>>,
    #[serde(default)]
    interim: Option<Vec<Named>>,
}

/// The account a reply ran on.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Account {
    #[serde(default)]
    connection_id: Option<String>,
}
#[derive(Deserialize)]
struct Named {
    id: String,
}
#[derive(Deserialize)]
struct Sender {
    #[serde(default)]
    name: String,
}
#[derive(Deserialize)]
struct Steer {
    id: String,
    text: String,
}
#[derive(Deserialize)]
struct ProposedPlan {
    text: String,
    complete: bool,
    truncated: bool,
}
#[derive(Deserialize)]
struct Published {
    title: String,
    url: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Question {
    status: String,
    questions: Vec<Asked>,
    #[serde(default)]
    response: Option<Response>,
    #[serde(default)]
    plan_approval: Option<PlanApproval>,
}
/// A question as the history names it, its fields in the order the window writes them.
#[derive(Deserialize, Serialize)]
struct Asked {
    id: String,
    question: String,
}
#[derive(Deserialize)]
struct Response {
    answers: Vec<Answer>,
    #[serde(default)]
    skipped: bool,
}
#[derive(Deserialize, Serialize)]
struct Answer {
    id: String,
    values: Vec<String>,
}
#[derive(Deserialize, Serialize)]
struct PlanApproval {
    action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
}

/// A block of a message: its Markdown, or a comment of its work by its id.
#[derive(Deserialize)]
struct Block<'a> {
    #[serde(rename = "type", borrow)]
    kind: Cow<'a, str>,
    #[serde(borrow, default)]
    text: Option<Cow<'a, str>>,
    #[serde(default)]
    progress: Option<Named>,
}

fn json(value: &impl Serialize) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

/// A message's answer: the text of its Markdown blocks (`messageText`).
fn message_text(message: &Message) -> String {
    let mut text = String::new();
    let mut first = true;
    for block in &message.blocks {
        let Ok(block) = serde_json::from_str::<Block>(block.get()) else {
            continue;
        };
        if block.kind != "markdown" {
            continue;
        }
        if !first {
            text.push_str("\n\n");
        }
        first = false;
        text.push_str(block.text.as_deref().unwrap_or_default());
    }
    text
}

/// What a reply told the user while it went on, in the order it was written (`interimTexts`).
fn interim_texts(message: &Message) -> Vec<String> {
    let sent: HashSet<&str> = message
        .interim
        .iter()
        .flatten()
        .map(|item| item.id.as_str())
        .collect();
    if sent.is_empty() {
        return Vec::new();
    }
    message
        .blocks
        .iter()
        .filter_map(|block| serde_json::from_str::<Block>(block.get()).ok())
        .filter(|block| block.kind == "activity")
        .filter(|block| {
            block
                .progress
                .as_ref()
                .is_some_and(|progress| sent.contains(progress.id.as_str()))
        })
        .filter_map(|block| block.text.map(Cow::into_owned))
        .filter(|text| !blank(text))
        .collect()
}

/// The user's answers to a reply's questions, as data (`questionHistory`).
fn question_history(questions: &[Question]) -> String {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Answered<'a> {
        #[serde(skip_serializing_if = "Option::is_none")]
        plan_approval: Option<&'a PlanApproval>,
        #[serde(skip_serializing_if = "Option::is_none")]
        note: Option<&'static str>,
        questions: &'a [Asked],
        answers: &'a [Answer],
        skipped: bool,
    }
    let answered: Vec<Answered> = questions
        .iter()
        .filter(|question| question.status == "answered")
        .filter_map(|question| {
            let response = question.response.as_ref()?;
            Some(Answered {
                plan_approval: question.plan_approval.as_ref(),
                note: question.plan_approval.as_ref().map(|_| PLAN_NOTE),
                questions: &question.questions,
                answers: &response.answers,
                skipped: response.skipped,
            })
        })
        .collect();
    if answered.is_empty() {
        return String::new();
    }
    format!("{ANSWERED}{}", json(&answered))
}

/// What the user sent a reply while it ran (`steeringHistory`).
fn steering_history(steering: &[Steer]) -> String {
    #[derive(Serialize)]
    struct Text<'a> {
        text: &'a str,
    }
    if steering.is_empty() {
        return String::new();
    }
    let texts: Vec<Text> = steering
        .iter()
        .map(|steer| Text { text: &steer.text })
        .collect();
    format!("{STEERED}{}", json(&texts))
}

/// The plans a reply proposed, and never carried out (`proposedPlanHistory`).
fn plan_history(plans: &[ProposedPlan]) -> String {
    let whole: Vec<&str> = plans
        .iter()
        .filter(|plan| plan.complete && !plan.truncated && !blank(&plan.text))
        .map(|plan| plan.text.as_str())
        .collect();
    if whole.is_empty() {
        return String::new();
    }
    format!("{PLANS}{}", json(&whole))
}

/// The claude.ai artifacts a reply published (`publishedHistory`).
fn published_history(published: &[Published]) -> String {
    published
        .iter()
        .map(|item| format!("{PUBLISHED}{} — {}]", item.title, item.url))
        .collect()
}

/// A message another chat's agent sent, as the history holds it (`peerHistory`).
fn peer_history(from: &Sender, text: &str) -> String {
    #[derive(Serialize)]
    struct Peer<'a> {
        #[serde(skip_serializing_if = "Option::is_none")]
        from: Option<&'a str>,
        text: &'a str,
    }
    let from = Some(from.name.as_str()).filter(|name| !name.is_empty());
    format!(
        "{}{}",
        crate::providers::sessions::PEER_MESSAGE,
        json(&Peer { from, text })
    )
}

/// A report of background work, as the history holds it (`reportHistory`).
fn report_history(text: &str) -> String {
    #[derive(Serialize)]
    struct Report<'a> {
        text: &'a str,
    }
    format!(
        "{}{}",
        crate::providers::sessions::REPORT_MESSAGE,
        json(&Report { text })
    )
}

/// What a run request says of a chat's messages.
#[derive(Default)]
pub struct Earlier {
    /// Each message as the chat's agent reads it.
    pub messages: Vec<ChatMessage>,
    /// The chat's latest reply, whose end a rewound chat or a new fork continues from.
    pub last_reply: Option<LastReply>,
    /// Whether an earlier reply ran on another account than the one the next runs on.
    pub account_switch: bool,
}

/// Reads a chat's messages for a request that goes to the account `connection`. `ended` names a
/// running reply that counts as complete, with the text it has: the one a message takes over, which
/// ends as it hands its process on.
pub fn earlier(
    messages: &[&RawValue],
    connection: Option<&str>,
    ended: Option<&str>,
) -> Result<Earlier, String> {
    let mut earlier = Earlier::default();
    // What a reply told the user while it went on goes with the message it worked on: a stopped
    // reply has no entry of its own.
    let mut interim: HashMap<String, Vec<String>> = HashMap::new();
    let mut entries: Vec<(String, ChatMessage)> = Vec::with_capacity(messages.len());
    let mut asked: Option<String> = None;
    for message in messages {
        let message: Message =
            serde_json::from_str(message.get()).map_err(|_| UNREADABLE.to_owned())?;
        let assistant = message.role == "assistant";
        if message.role == "user" {
            asked = Some(message.id.to_string());
        } else if let Some(asked) = &asked {
            if message
                .interim
                .as_ref()
                .is_some_and(|sent| !sent.is_empty())
            {
                interim
                    .entry(asked.clone())
                    .or_default()
                    .extend(interim_texts(&message));
            }
        }
        if assistant {
            if let Some(run_id) = message.run_id.clone().filter(|run| !run.is_empty()) {
                earlier.last_reply = Some(LastReply {
                    run_id,
                    steering: message
                        .steering
                        .iter()
                        .flatten()
                        .map(|steer| steer.id.clone())
                        .collect(),
                });
            }
            let account = message
                .settings
                .as_ref()
                .and_then(|settings| settings.connection_id.as_deref())
                .filter(|account| !account.is_empty());
            if let (Some(connection), Some(account)) = (connection, account) {
                earlier.account_switch |= account != connection;
            }
        }
        if let Some(entry) = entry(&message, ended) {
            entries.push((message.id.into_owned(), entry));
        }
    }
    earlier.messages = entries
        .into_iter()
        .map(|(id, mut entry)| {
            entry.interim = interim.remove(&id).unwrap_or_default();
            entry
        })
        .filter(|entry| {
            !blank(&entry.text)
                || !entry.images.is_empty()
                || !entry.visualizations.is_empty()
                || !entry.artifacts.is_empty()
        })
        .collect();
    Ok(earlier)
}

/// A message as the chat's agent reads it, or `None` for a reply that stopped or failed, which
/// never becomes an answer, unless the user answered or steered it.
fn entry(message: &Message, ended: Option<&str>) -> Option<ChatMessage> {
    let assistant = message.role == "assistant";
    let complete = message.status == "complete" || ended == Some(&*message.id);
    let questions = question_history(message.questions.as_deref().unwrap_or_default());
    let steering = message.steering.as_deref().unwrap_or_default();
    if assistant && !complete && questions.is_empty() && steering.is_empty() {
        return None;
    }
    let text = if message.from_work.is_some() {
        report_history(&message_text(message))
    } else if let Some(from) = &message.from_chat {
        peer_history(from, &message_text(message))
    } else {
        let mut text = if assistant && !complete {
            String::new()
        } else {
            message_text(message)
        };
        if undone::is_undone(message.files_undone, message.undone_edits.as_ref()) {
            text.push_str(FILES_UNDONE);
        }
        if assistant {
            text.push_str(&questions);
            text.push_str(&steering_history(steering));
            if complete {
                text.push_str(&plan_history(
                    message.proposed_plans.as_deref().unwrap_or_default(),
                ));
                text.push_str(&published_history(
                    message.published_artifacts.as_deref().unwrap_or_default(),
                ));
            }
        }
        text
    };
    let user = message.role == "user";
    let answered = assistant && complete;
    Some(ChatMessage {
        role: if assistant && !complete {
            "user".into()
        } else {
            message.role.to_string()
        },
        text,
        images: message.images.clone().filter(|_| user).unwrap_or_default(),
        skills: message.skills.clone().filter(|_| user).unwrap_or_default(),
        mentions: message
            .mentions
            .clone()
            .filter(|_| user)
            .unwrap_or_default(),
        visualizations: message
            .visualizations
            .clone()
            .filter(|_| answered)
            .unwrap_or_default(),
        artifacts: message
            .artifacts
            .clone()
            .filter(|_| answered)
            .unwrap_or_default(),
        interim: Vec::new(),
    })
}

/// About how many tokens a request takes, as the usage panel reckons it (`estimatePromptTokens`):
/// an estimate by its bytes, never a count.
pub fn estimated_tokens(instructions: &str, messages: &[ChatMessage]) -> u64 {
    #[derive(Serialize)]
    struct Body<'a> {
        agent_instructions: &'a str,
        conversation: Vec<Entry<'a>>,
    }
    #[derive(Serialize)]
    struct Entry<'a> {
        role: &'a str,
        text: &'a str,
    }
    let body = Body {
        agent_instructions: instructions,
        conversation: messages
            .iter()
            .map(|message| Entry {
                role: &message.role,
                text: &message.text,
            })
            .collect(),
    };
    85 + (json(&body).len() as u64).div_ceil(4)
}

/// The messages of a saved chat's fields, each as its text.
pub(crate) fn messages<'a>(fields: &light::Fields<'a>) -> Result<Vec<&'a RawValue>, String> {
    light::field(fields, "messages")
        .and_then(|messages| light::list(messages.get()))
        .ok_or_else(|| UNREADABLE.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn read(chat: &Value, connection: Option<&str>, ended: Option<&str>) -> Earlier {
        let text = chat.to_string();
        let list: Vec<&RawValue> = serde_json::from_str(&text).unwrap();
        earlier(&list, connection, ended).unwrap()
    }
    fn texts(earlier: &Earlier) -> Vec<(&str, &str)> {
        earlier
            .messages
            .iter()
            .map(|message| (message.role.as_str(), message.text.as_str()))
            .collect()
    }
    fn said(id: &str, text: &str) -> Value {
        json!({"id": id, "role": "user", "status": "complete", "blocks": [{"type": "markdown", "text": text}]})
    }

    #[test]
    fn a_stopped_reply_leaves_only_what_the_user_said_in_it() {
        let chat = json!([
            said("u1", "Do it"),
            {"id": "r1", "role": "assistant", "status": "cancelled", "runId": "run-1",
             "settings": {"connectionId": "one"},
             "blocks": [{"type": "markdown", "text": "Half an"},
                        {"type": "activity", "text": "note", "progress": {"id": "p1", "revision": 1}}],
             "steering": [{"id": "s1", "text": "Faster", "runId": "run-1", "sequence": 1}]},
            {"id": "r2", "role": "assistant", "status": "error", "blocks": []},
            said("u2", "Go on"),
            {"id": "r3", "role": "assistant", "status": "running", "runId": "run-3", "blocks": []}
        ]);
        let earlier = read(&chat, Some("two"), None);
        assert_eq!(
            texts(&earlier),
            [
                ("user", "Do it"),
                ("user", "\n\nUser steering accepted during this reply (earlier context):\n[{\"text\":\"Faster\"}]"),
                ("user", "Go on"),
            ]
        );
        assert!(earlier.account_switch);
        assert_eq!(earlier.last_reply.unwrap().run_id, "run-3");
        assert!(!read(&chat, Some("one"), None).account_switch);
        assert!(!read(&chat, None, None).account_switch);
        // A message that takes the running reply over finds it complete, with the text it has.
        let mut waiting = chat.clone();
        waiting[4]["blocks"] = json!([{"type": "markdown", "text": "Waiting for the build."}]);
        let taken = read(&waiting, None, Some("r3"));
        assert_eq!(
            texts(&taken).last(),
            Some(&("assistant", "Waiting for the build."))
        );
    }

    #[test]
    fn answers_plans_and_artifacts_follow_a_reply_s_text() {
        let chat = json!([
            {"id": "r1", "role": "assistant", "status": "complete", "runId": "run-1", "filesUndone": true,
             "blocks": [{"type": "markdown", "text": "One"}, {"type": "activity", "text": "x"}, {"type": "markdown", "text": "Two"}],
             "questions": [{"id": "q", "revision": 2, "status": "answered",
                "questions": [{"id": "a", "header": "h", "question": "Which?", "options": [], "multiSelect": false}],
                "response": {"requestId": "q", "answers": [{"id": "a", "values": ["This"]}], "skipped": false},
                "planApproval": {"action": "exit", "text": "Plan"}}],
             "proposedPlans": [{"id": "p", "revision": 1, "text": "Do \"it\"", "complete": true, "truncated": false},
                               {"id": "p2", "revision": 1, "text": "Cut", "complete": true, "truncated": true}],
             "publishedArtifacts": [{"id": "i", "revision": 1, "title": "Sales", "url": "https://claude.ai/artifact/x"}],
             "visualizations": [{"id": "v", "revision": 1, "title": "V", "source": "<p>"}]}
        ]);
        let earlier = read(&chat, None, None);
        assert_eq!(
            earlier.messages[0].text,
            format!(
                "One\n\nTwo{FILES_UNDONE}\n\nUser question responses (earlier context):\n[{{\"planApproval\":{{\"action\":\"exit\",\"text\":\"Plan\"}},\"note\":\"{PLAN_NOTE}\",\"questions\":[{{\"id\":\"a\",\"question\":\"Which?\"}}],\"answers\":[{{\"id\":\"a\",\"values\":[\"This\"]}}],\"skipped\":false}}]\n\nPreviously proposed plans (context only, not approval to execute):\n[\"Do \\\"it\\\"\"]\n\n[Artifact on claude.ai: Sales — https://claude.ai/artifact/x]"
            )
        );
        assert_eq!(earlier.messages[0].visualizations.len(), 1);
    }

    #[test]
    fn what_other_chats_and_background_work_said_is_named_so() {
        let mut peer = said("u1", "Done");
        peer["fromChat"] = json!({"name": "Builder", "chatId": "c"});
        let mut nameless = said("u2", "Done");
        nameless["fromChat"] = json!({"name": ""});
        let mut report = said("u3", "Command ended");
        report["fromWork"] = json!({"kind": "command"});
        let earlier = read(&json!([peer, nameless, report]), None, None);
        assert_eq!(
            texts(&earlier),
            [
                ("user", "\n\nMessage from another chat (earlier context):\n{\"from\":\"Builder\",\"text\":\"Done\"}"),
                ("user", "\n\nMessage from another chat (earlier context):\n{\"text\":\"Done\"}"),
                ("user", "\n\nBackground work reported (earlier context):\n{\"text\":\"Command ended\"}"),
            ]
        );
    }

    #[test]
    fn what_a_reply_told_the_user_goes_with_the_message_it_worked_on() {
        let chat = json!([
            said("u1", "Watch it"),
            {"id": "r1", "role": "assistant", "status": "cancelled", "blocks": [
                {"type": "activity", "text": "Build is green", "progress": {"id": "p1", "revision": 1}},
                {"type": "activity", "text": "Only a note", "progress": {"id": "p2", "revision": 1}},
                {"type": "activity", "text": " \u{feff}", "progress": {"id": "p3", "revision": 1}}],
             "interim": [{"id": "p1"}, {"id": "p3"}]}
        ]);
        let earlier = read(&chat, None, None);
        assert_eq!(earlier.messages.len(), 1);
        assert_eq!(earlier.messages[0].interim, ["Build is green"]);
    }

    #[test]
    fn an_empty_message_is_left_out_unless_it_carries_something() {
        let image =
            json!({"id": "i", "name": "a.png", "mediaType": "image/png", "hash": "h", "bytes": 3});
        let mut pictured = said("u2", "");
        pictured["images"] = json!([image]);
        let earlier = read(&json!([said("u1", " \n"), pictured]), None, None);
        assert_eq!(earlier.messages.len(), 1);
        assert_eq!(earlier.messages[0].images[0].id, "i");
        assert!(blank("\u{feff}\u{a0}\n") && !blank("\u{85}"));
    }

    #[test]
    fn a_request_is_sized_by_the_bytes_of_its_json() {
        // {"agent_instructions":"","conversation":[{"role":"user","text":"é\n"}]} is 71 bytes.
        let messages = read(&json!([said("u", "é\n")]), None, None).messages;
        assert_eq!(estimated_tokens("", &messages), 85 + 71_u64.div_ceil(4));
    }
}
