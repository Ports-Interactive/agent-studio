//! A message another Claude session writes to a chat whose reply ended reaches the chat's parked
//! CLI, which answers it in a turn of its own (requested 2026-12-07, after a chat's answer to
//! another chat's message went unseen: "neither saw on the receiving chat that they received a
//! message, only that they sent one back"). Such a turn becomes a reply of the chat: the window
//! adds the message to the chat as one another chat sent (`fromChat`) and follows the turn as it
//! follows a reply a reload left running (reply_feed.rs). The reply runs on the parked process
//! with the settings of the reply that parked it, and nothing is written to the CLI to begin it.
//! So does a turn the parked CLI begins for its background work, a Monitor's event or end or a
//! background command's end (requested 2026-12-16: "Show them as replies", after a chat's agent
//! fixed a review, pushed it and ended its watch in five turns nobody saw): the window adds a line
//! naming what began it (`fromWork`), in the CLI's words where its output has them
//! (`background_work::Watch::report`).
//! A dynamic workflow's orchestrator keeps its turns unseen, since its workflow drives its replies;
//! the chats of a workflow's agents never park, since their process ends with each reply.

use crate::{
    pool::{Adopter, OwnTurn},
    providers::{ChatMessage, RunRequest},
};
use serde::Serialize;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// What a published claude.ai artifact's line in a reply's history begins with
/// (`published_artifacts::PublishedArtifacts::after`).
const PUBLISHED: &str = "[Artifact on claude.ai: ";

/// The ids of the message a chat keeps for such a turn and of the reply that answers it, which the
/// app gives both as it adds them to the chat (reply_record.rs), so a window that adds them too
/// adds the same two. Empty in a turn of a test, which names none.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnIds {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub message_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub reply_id: String,
}

impl TurnIds {
    fn new() -> Self {
        Self {
            message_id: uuid::Uuid::new_v4().to_string(),
            reply_id: uuid::Uuid::new_v4().to_string(),
        }
    }
}

/// The message that began such a turn, as the window adds it to the chat.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerTurn {
    /// The chat whose session sent it, when that session is one of this computer's chats.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<String>,
    /// The sending session's name, as Claude Code lists it; empty when it named none.
    pub name: String,
    pub text: String,
    /// When the turn began, in milliseconds since the epoch.
    pub at: u64,
    #[serde(flatten)]
    pub ids: TurnIds,
}

/// What a turn the parked CLI began for its background work reported, as the window adds it to
/// the chat above the reply.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportTurn {
    /// `monitor`, `command`, or `work` when it names neither alone.
    pub kind: &'static str,
    /// What it reported, a line each.
    pub text: String,
    /// When the turn began, in milliseconds since the epoch.
    pub at: u64,
    #[serde(flatten)]
    pub ids: TurnIds,
}

/// What a reply took over a turn of its chat's parked CLI for.
#[derive(Clone, Debug, PartialEq)]
pub enum Begun {
    Peer(PeerTurn),
    Report(ReportTurn),
}

impl Begun {
    pub fn peer(&self) -> Option<&PeerTurn> {
        match self {
            Begun::Peer(peer) => Some(peer),
            Begun::Report(_) => None,
        }
    }
    pub fn report(&self) -> Option<&ReportTurn> {
        match self {
            Begun::Report(report) => Some(report),
            Begun::Peer(_) => None,
        }
    }
    /// The text of the message the chat keeps for it.
    pub fn text(&self) -> &str {
        match self {
            Begun::Peer(peer) => &peer.text,
            Begun::Report(report) => &report.text,
        }
    }
    /// When the turn began, in milliseconds since the epoch.
    pub fn at(&self) -> u64 {
        match self {
            Begun::Peer(peer) => peer.at,
            Begun::Report(report) => report.at,
        }
    }
    /// The ids the chat's message and reply for it take.
    pub fn ids(&self) -> &TurnIds {
        match self {
            Begun::Peer(peer) => &peer.ids,
            Begun::Report(report) => &report.ids,
        }
    }
}

/// What windows hear as a reply takes over such a turn.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Taken<'a> {
    run_id: &'a str,
    conversation_id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    peer: Option<&'a PeerTurn>,
    #[serde(skip_serializing_if = "Option::is_none")]
    report: Option<&'a ReportTurn>,
}

/// Whether the process of the reply `request` asked for has the turns it begins by itself taken
/// over once parked: a saved Claude chat with tools that orchestrates no dynamic workflow.
fn adopts(request: &RunRequest) -> bool {
    request.uses_claude_visualizer()
        && request.conversation_id.is_some()
        && request.mission.is_none()
}

/// The lines naming the claude.ai artifacts a reply published, which end its history's text.
fn published_lines(text: &str) -> String {
    let mut lines: Vec<&str> = text
        .rsplit("\n\n")
        .take_while(|line| line.starts_with(PUBLISHED))
        .collect();
    lines.reverse();
    lines.join("\n\n")
}

/// The request a reply that takes over such a turn runs with: the one whose reply parked the
/// process, without what only that reply's message needed. Of the history it keeps the lines that
/// name the claude.ai artifacts earlier replies published, which tell a new card from theirs.
pub(crate) fn template(request: &RunRequest) -> RunRequest {
    let mut template = request.clone();
    template.native_session = None;
    template.compact = false;
    template.about = None;
    template.answers = None;
    template.stopped = None;
    template.author = None;
    template.take_over = None;
    template.last_reply = None;
    template.rewound = false;
    template.account_switch = false;
    template.forked = false;
    template.forked_from = Vec::new();
    template.messages = request
        .messages
        .iter()
        .filter(|message| message.role == "assistant")
        .map(|message| published_lines(&message.text))
        .filter(|lines| !lines.is_empty())
        .map(|text| ChatMessage {
            role: "assistant".into(),
            text,
            images: Vec::new(),
            skills: Vec::new(),
            mentions: Vec::new(),
            visualizations: Vec::new(),
            artifacts: Vec::new(),
            interim: Vec::new(),
        })
        .collect();
    template
}

/// What takes over the turns the process of the reply `request` asked for begins by itself once
/// parked, run under that reply's account; None for a chat that keeps them unseen.
pub fn adopter(
    app: &crate::App,
    request: &RunRequest,
    connection_id: Option<String>,
) -> Option<Adopter> {
    if !adopts(request) {
        return None;
    }
    let conversation = request.conversation_id.clone()?;
    let template = Arc::new(template(request));
    let profile = crate::profiles::current();
    let app = app.clone();
    Some(Arc::new(move |serial, turn| {
        begin(
            &app,
            &conversation,
            &template,
            &profile,
            connection_id.clone(),
            serial,
            turn,
        )
    }))
}

/// What began a turn the CLI took for its background work, as the watch of its process saw it.
fn report_turn(watch: Option<&crate::background_work::Watch>, at: u64, ids: TurnIds) -> ReportTurn {
    let reported = watch.map_or_else(
        || crate::background_work::Reported {
            kind: "work",
            text: "Background work reported".into(),
        },
        crate::background_work::Watch::report,
    );
    ReportTurn {
        kind: reported.kind,
        text: reported.text,
        at,
        ids,
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis().min(u64::MAX as u128) as u64)
        .unwrap_or_default()
}

/// Takes over the turn the parked process numbered `serial` began by itself, when nothing else
/// runs for the conversation but a reply that is over: for another session's message, or for its
/// background work. Its reply's run is the id of the line that showed what began it, which the CLI's
/// transcript keeps too, so a rewind or a fork finds where it began: the message's, or for a report,
/// which comes with no line of its own, the turn's first message of the model's own.
fn begin(
    app: &crate::App,
    conversation: &str,
    template: &RunRequest,
    profile: &crate::profiles::Profile,
    connection_id: Option<String>,
    serial: u64,
    turn: OwnTurn<'_>,
) -> bool {
    let (run_id, message, at) = match turn {
        OwnTurn::Peer(line) => {
            let Some(message) = crate::reservations::peers::received(line) else {
                return false;
            };
            (message.uuid.clone(), Some(message), now_ms())
        }
        OwnTurn::Report { first, at } => {
            let Some(id) = first["uuid"].as_str() else {
                return false;
            };
            (id.to_owned(), None, at)
        }
    };
    // Saved chats name a reply's run in this form alone.
    if !uuid::Uuid::parse_str(&run_id)
        .is_ok_and(|id| id.hyphenated().to_string().eq_ignore_ascii_case(&run_id))
    {
        return false;
    }
    // The app that quits begins nothing it would have to stop.
    if crate::sends::paused(app) {
        return false;
    }
    let runs = app.state::<crate::runner::Runs>();
    let cancel = CancellationToken::new();
    let Some(before) = runs.adopt(&run_id, conversation, cancel.clone()) else {
        return false;
    };
    let Some(process) = app
        .state::<crate::pool::Pool>()
        .take_serving(conversation, serial)
    else {
        runs.forget(&run_id);
        return false;
    };
    let begun = match message {
        Some(message) => {
            let sender = app
                .try_state::<Arc<crate::reservations::Broker>>()
                .zip(message.from.as_deref())
                .and_then(|(broker, socket)| broker.chat_of_socket(socket));
            Begun::Peer(PeerTurn {
                chat_id: sender,
                text: message.text(),
                name: message.name.unwrap_or_default(),
                at,
                ids: TurnIds::new(),
            })
        }
        None => Begun::Report(report_turn(
            process.background.as_deref(),
            at,
            TurnIds::new(),
        )),
    };
    let feed = runs
        .2
        .open_unfollowed(&run_id, conversation.to_string(), begun.clone());
    let mut request = template.clone();
    request.run_id = run_id.clone();
    request.answers = Some(crate::started_chats::by_itself(&begun));
    let account = crate::sends::Account::of(&request, connection_id.clone());
    let (app, profile) = (app.clone(), profile.clone());
    let chat = conversation.to_string();
    crate::runtime::spawn(async move {
        // The reply reads its CLI's lines at once, however long its chat takes to take it in: a hook
        // waits for its answer, and the turn may be over within a second, after which the CLI begins
        // the next.
        let joins = joins(app.clone(), chat, begun, feed.clone(), before);
        let joining = crate::runtime::spawn(crate::panics::caught(joins));
        let result = crate::profiles::scope(
            profile,
            crate::runner::run_adopted(
                app.clone(),
                request,
                feed.clone(),
                cancel,
                connection_id,
                process,
            ),
        )
        .await;
        let _ = joining.await;
        crate::sends::finish(&app, &account, &feed, result);
    });
    true
}

/// Adds the message of such a turn and the reply `feed` tells of to their chat once the replies
/// `before` it are let go (`Runs::adopt`), and then tells the windows. The app adds both itself, so the
/// reply is recorded with no window, which adds the same two as it hears of it (reply_record.rs).
async fn joins(
    app: crate::App,
    chat: String,
    begun: Begun,
    feed: Arc<crate::reply_feed::Feed>,
    before: Vec<CancellationToken>,
) -> Result<(), String> {
    for reply in before {
        reply.cancelled().await;
    }
    // A window that loads again from here on finds it, whether or not the chat it reads has it yet.
    app.state::<crate::runner::Runs>().2.list(&feed);
    let run_id = feed.run_id();
    crate::reply_record::add_turn(&app, &chat, run_id, &begun).await;
    // Its record has what the reply reported meanwhile.
    if let Some(record) = feed.recorded() {
        record.save().await;
    }
    // The chat's session received the message, however the chat's copies keep it, and a
    // report's turn begins a reply of the chat's in its transcript.
    if let Ok(root) = app.path().app_local_data_dir() {
        let (chat, text) = (chat.clone(), begun.text().to_owned());
        let report = begun.report().map(|_| run_id.to_owned());
        let _ = crate::panics::spawn_blocking(move || {
            crate::providers::sessions::note_own_turn(&root, &chat, &text, report.as_deref())
        })
        .await;
    }
    let _ = app.emit(
        "studio-peer-reply",
        Taken {
            run_id,
            conversation_id: &chat,
            peer: begun.peer(),
            report: begun.report(),
        },
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(value: serde_json::Value) -> RunRequest {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn only_a_saved_claude_chat_that_orchestrates_nothing_has_its_turns_taken_over() {
        let chat = serde_json::json!({"runId":uuid::Uuid::new_v4(),"conversationId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"opus","instructions":""},"messages":[{"role":"user","text":"hi"}]});
        assert!(adopts(&request(chat.clone())));
        let mut unsaved = chat.clone();
        unsaved.as_object_mut().unwrap().remove("conversationId");
        assert!(!adopts(&request(unsaved)));
        let mut codex = chat.clone();
        codex["agent"]["provider"] = "codex".into();
        assert!(!adopts(&request(codex)));
        let mut orchestrator = chat.clone();
        orchestrator["mission"] =
            serde_json::json!({"runId":uuid::Uuid::new_v4(),"role":"orchestrator"});
        assert!(!adopts(&request(orchestrator)));
    }

    #[test]
    fn the_template_keeps_the_reply_s_settings_and_only_the_artifacts_its_history_names() {
        let mut asked = request(serde_json::json!({
            "runId": uuid::Uuid::new_v4(),
            "conversationId": uuid::Uuid::new_v4(),
            "compact": true,
            "rewound": true,
            "lastReply": {"runId": "earlier"},
            "agent": {"provider":"claude","model":"opus","reasoning":"high","instructions":"Be brief"},
            "messages": [
                {"role":"user","text":"Make a dashboard"},
                {"role":"assistant","text":"Here it is.\n\n[Artifact on claude.ai: Sales — https://claude.ai/artifact/abc]"},
                {"role":"assistant","text":"No pages here."},
                {"role":"user","text":"Thanks"}
            ]
        }));
        asked.forked_from = vec!["source".into()];
        let template = template(&asked);
        assert_eq!(template.agent.model, "opus");
        assert_eq!(template.agent.reasoning, "high");
        assert_eq!(template.agent.instructions, "Be brief");
        assert_eq!(template.conversation_id, asked.conversation_id);
        assert!(!template.compact && !template.rewound);
        assert!(template.last_reply.is_none() && template.forked_from.is_empty());
        let texts: Vec<_> = template.messages.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(
            texts,
            ["[Artifact on claude.ai: Sales — https://claude.ai/artifact/abc]"]
        );
        assert!(template.messages.iter().all(|m| m.role == "assistant"));
    }

    #[test]
    fn a_turn_s_message_lists_its_sender_for_the_window() {
        let peer = PeerTurn {
            chat_id: None,
            name: "agent-studio-3f".into(),
            text: "Done".into(),
            at: 5,
            ids: TurnIds::default(),
        };
        let taken = serde_json::to_value(Taken {
            run_id: "run",
            conversation_id: "chat",
            peer: Some(&peer),
            report: None,
        })
        .unwrap();
        assert_eq!(
            taken,
            serde_json::json!({"runId":"run","conversationId":"chat","peer":{"name":"agent-studio-3f","text":"Done","at":5}})
        );
    }

    #[test]
    fn a_report_s_turn_names_what_began_it_for_the_window() {
        // Without a watch, as a process launched for no saved chat has none.
        let report = report_turn(None, 7, TurnIds::default());
        assert_eq!(
            (report.kind, report.text.as_str()),
            ("work", "Background work reported")
        );
        let watch = crate::background_work::Watch::new("chat", Box::new(|_| {}));
        watch.observe(r#"{"type":"system","subtype":"task_notification","task_id":"b1","tool_use_id":"c1","status":"completed","summary":"Background command \"CI\" completed (exit code 0)"}"#);
        watch.observe(r#"{"type":"system","subtype":"init","session_id":"s"}"#);
        let report = report_turn(Some(&watch), 9, TurnIds::default());
        let taken = serde_json::to_value(Taken {
            run_id: "run",
            conversation_id: "chat",
            peer: None,
            report: Some(&report),
        })
        .unwrap();
        assert_eq!(
            taken,
            serde_json::json!({"runId":"run","conversationId":"chat","report":{"kind":"command","text":"Background command \"CI\" completed (exit code 0)","at":9}})
        );
    }
}
