//! What the computer's alerts tell of the chats (src/lib/desktop-notifications.ts): that a reply
//! ended, that one asks its user something, and what one tells them while it goes on. This decides
//! what is news and what it says; the core shows it and plays the chime (notifications.rs there),
//! and watch.rs leaves out what the user sees anyway.
use super::{
    alert_text::{BODY, TITLE, line, markdown_text},
    finished::{Standing, State, began_since, follow},
};
use crate::{
    format::{self, Millis},
    model::{Message, Row, Said, Status},
};
use gpui_kit::SharedString;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// How long a question tool may run before its question is recorded: Claude reports
/// AskUserQuestion as it begins, seconds before the question, so its alert waits this long to carry
/// it.
pub const GRACE: Millis = 5_000;
/// How long a message an agent sent while its reply goes on stays news.
const NEWS: Millis = 10 * 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Complete,
    Attention,
    Error,
    Cancelled,
}

/// An alert as the core takes one.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub kind: Kind,
    pub conversation_id: SharedString,
    /// The reply it tells of.
    #[serde(skip)]
    pub run: SharedString,
    /// Tells it from the others of its reply, so that none shows twice.
    pub tag: String,
    pub title: String,
    pub body: String,
}

struct Seen {
    run: SharedString,
    standing: Standing,
    /// What it asked and told that an alert was raised for, or that came before this app.
    raised: HashSet<String>,
    /// Since when a question of its runs that is not recorded yet.
    asked: Option<Millis>,
}

/// Follows every chat's latest reply. The first look is a baseline, so opening saved history rings
/// no bell.
#[derive(Default)]
pub struct Tracker {
    ready: bool,
    started: Millis,
    runs: HashMap<SharedString, Vec<Seen>>,
}

/// What a running reply waits for, each with the key its alert goes by (`attentionKeys`). `asks` says
/// that it called a question tool whose question is not recorded yet.
fn waits_for(reply: &Message, asks: bool) -> Vec<String> {
    let pending = reply
        .elicitations
        .iter()
        .filter(|one| one.status == "pending");
    let mut keys: Vec<String> = pending
        .map(|one| format!("elicitation:{}", one.id))
        .collect();
    let questions = reply.questions.iter().enumerate();
    let questions = questions.filter(|(_, asked)| asked.status == "pending");
    keys.extend(questions.map(|(at, asked)| match at {
        0 => "attention".to_owned(),
        _ => format!("attention:{}", asked.id),
    }));
    if asks {
        keys.push("attention".into());
    }
    keys
}

/// An alert's tag holds few characters, and the end of an id tells it apart.
fn message_key(id: &str) -> String {
    let from = id.char_indices().rev().nth(39).map_or(0, |(at, _)| at);
    format!("message:{}", &id[from..])
}

/// What the agent told its user lately while its reply goes on, the latest last.
fn told(reply: &Message, now: Millis) -> Vec<String> {
    let recent = reply.interim.iter().filter(|told| {
        let sent = told.at.as_ref().and_then(|at| format::parse(at));
        sent.is_some_and(|sent| sent > now - NEWS && sent < now + 60_000)
    });
    recent.map(|told| message_key(&told.id)).collect()
}

impl Tracker {
    pub fn new(started: Millis) -> Self {
        Self {
            started,
            ..Self::default()
        }
    }

    /// Looks at these chats: at first every one, and then those that changed and those that reply.
    /// `monitored` says whether Monitors keep one at work, or nothing while its computer has yet to
    /// say. Answers what is news, and how long until it wants to look again, when an alert waits for
    /// its question.
    pub fn look<'a>(
        &mut self,
        chats: impl Iterator<Item = &'a Row>,
        monitored: impl Fn(&str) -> Option<bool>,
        asks: impl Fn(&str) -> bool,
        now: Millis,
    ) -> (Vec<Notice>, Option<Millis>) {
        let mut notices = Vec::new();
        let mut again: Option<Millis> = None;
        // What a chat answers another chat's agent comes after the last reply its user hears of, which may have
        // ended since the last look.
        let replies = chats.flat_map(|chat| {
            let latest = chat.latest_reply();
            let is_other = |reply: &&Message| latest.is_none_or(|latest| latest.id != reply.id);
            let before = chat.told_reply().filter(is_other);
            let before = before.map(|reply| (chat, reply, None));
            before
                .into_iter()
                .chain(latest.map(|reply| (chat, reply, Some(chat.said()))))
        });
        for (chat, reply, said) in replies {
            let Some(held) = monitored(&chat.id) else {
                continue;
            };
            let Some(run) = &reply.run_id else { continue };
            let runs = self.runs.entry(chat.id.clone()).or_default();
            let last = runs.iter().position(|seen| seen.run == *run);
            let fresh = self.ready && began_since(reply, self.started, now);
            let before = last.map(|at| &runs[at].standing);
            let (standing, finishes) = follow(before, chat, reply, held, fresh);
            let runs_now = standing.state == State::Runs;
            let news = self.ready && (last.is_some() || fresh);
            let mut seen = match last {
                Some(at) => runs.swap_remove(at),
                None => Seen {
                    run: run.clone(),
                    standing: standing.clone(),
                    raised: HashSet::new(),
                    asked: None,
                },
            };
            seen.standing = standing;
            let raise = |kind: Kind, key: &str| Notice {
                kind,
                conversation_id: chat.id.clone(),
                run: run.clone(),
                tag: format!("{run}:{key}"),
                title: title(chat, kind),
                body: body(said, reply, kind, key),
            };
            if news && finishes {
                let kind = match reply.status {
                    Status::Error => Kind::Error,
                    Status::Cancelled => Kind::Cancelled,
                    _ => Kind::Complete,
                };
                notices.push(raise(kind, "terminal"));
            } else if runs_now {
                let provisional = said.is_some_and(|said| said.asks) || asks(run);
                let provisional =
                    provisional && reply.questions.is_empty() && reply.elicitations.is_empty();
                for key in waits_for(reply, provisional) {
                    if seen.raised.contains(&key) {
                        continue;
                    }
                    if news && provisional {
                        let left = *seen.asked.get_or_insert(now) + GRACE - now;
                        if left > 0 {
                            again = Some(again.map_or(left, |again| again.min(left)));
                            continue;
                        }
                    }
                    if news {
                        notices.push(raise(Kind::Attention, &key));
                    }
                    seen.raised.insert(key);
                }
                let new: Vec<String> = told(reply, now)
                    .into_iter()
                    .filter(|key| !seen.raised.contains(key))
                    .collect();
                if let Some(latest) = new.last().filter(|_| news) {
                    notices.push(raise(Kind::Complete, latest));
                }
                seen.raised.extend(new);
            }
            runs.push(seen);
        }
        self.ready = true;
        (notices, again)
    }

    /// Forgets the chats this device no longer holds.
    pub fn keep(&mut self, held: impl Fn(&str) -> bool) {
        self.runs.retain(|chat, _| held(chat));
    }
}

/// Shown where a chat has no words of its own to tell.
fn generic(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Complete => ("Reply ready", "Your agent finished its reply."),
        Kind::Attention => (
            "Your attention is needed",
            "Your agent asked for your input.",
        ),
        Kind::Error => ("Your agent needs attention", "The reply could not finish."),
        Kind::Cancelled => ("Your agent stopped", "The reply was stopped."),
    }
}

fn title(chat: &Row, kind: Kind) -> String {
    let title = line(&chat.title, TITLE);
    if title.is_empty() {
        return generic(kind).0.into();
    }
    title
}

/// What an alert says: the start of the answer, the text a stopped reply had reached, the error, the
/// question that waits, or what the agent told its user while the reply goes on. A reply that ended
/// without an answer had told it all (`chatNotification`). `said` is what the reply said beside its answer,
/// which a chat keeps of its latest one.
fn body(said: Option<&Said>, reply: &Message, kind: Kind, key: &str) -> String {
    let read = |text: &str| markdown_text(text, BODY * 2);
    let labelled = |label: &str, text: String| {
        if text.is_empty() {
            text
        } else {
            format!("{label}: {text}")
        }
    };
    let none = Said::default();
    let said = said.unwrap_or(&none);
    let answer = Some(reply.text()).filter(|answer| !answer.is_empty());
    let or = |other: &Option<SharedString>| other.as_ref().map(|text| text.to_string());
    let text = match kind {
        Kind::Attention => question(reply, key).unwrap_or_default(),
        Kind::Error => {
            let error = reply.error.as_deref().unwrap_or_default();
            // Thrown errors are recorded as text, and may be long.
            let end = error.char_indices().nth(BODY * 4);
            let error = line(&error[..end.map_or(error.len(), |(at, _)| at)], usize::MAX);
            let mut error = error.as_str();
            while let Some(rest) = error.strip_prefix("Error:") {
                error = rest.trim_start();
            }
            labelled("Failed", error.to_owned())
        }
        Kind::Cancelled => {
            let reached = answer.or_else(|| or(&said.comment)).unwrap_or_default();
            labelled("Stopped", read(&reached))
        }
        Kind::Complete if key.starts_with("message:") => read(&or(&said.told).unwrap_or_default()),
        Kind::Complete => {
            let told = answer.or_else(|| or(&said.plan)).or_else(|| or(&said.told));
            read(&told.unwrap_or_default())
        }
    };
    let text = line(&text, BODY);
    if text.is_empty() {
        return generic(kind).1.into();
    }
    text
}

fn question(reply: &Message, key: &str) -> Option<String> {
    if key.starts_with("elicitation:") {
        // The server is named in the chat; its name comes from the CLI's configuration, which stays
        // off lock screens.
        return Some("An MCP server requests your input.".into());
    }
    let asked = match key.strip_prefix("attention:") {
        Some(id) => reply.questions.iter().find(|asked| asked.id == id),
        None => reply.questions.first(),
    };
    let text = markdown_text(&asked?.questions.first()?.question, BODY * 2);
    (!text.is_empty()).then(|| format!("Question: {text}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_studio_core::relay_sync::chats::INTERRUPTED;
    use serde_json::{Value, json};

    const TIME: Millis = 1_790_000_000_000;

    fn chat(id: &str, status: &str, created: Millis) -> Value {
        json!({ "id": id, "title": "Fix the login flow", "updatedAt": "first", "messages": [{
            "id": format!("reply-{id}"), "role": "assistant", "runId": format!("run-{id}"),
            "status": status, "createdAt": format::iso(created), "blocks": [],
        }] })
    }

    fn reply(chat: &mut Value) -> &mut Value {
        chat["messages"].as_array_mut().unwrap().last_mut().unwrap()
    }

    fn says(chat: &mut Value, block: Value) {
        reply(chat)["blocks"].as_array_mut().unwrap().push(block);
    }

    fn tool(parent: Option<&str>) -> Value {
        json!({ "type": "activity", "text": "Question", "tool": {
            "id": "ask", "name": "mcp.request_user_input_async", "status": "running",
            "category": "tool", "revision": 1, "parentId": parent } })
    }

    fn question_of(id: &str, text: &str) -> Value {
        json!({ "id": id, "revision": 1, "status": "pending", "questions": [
            { "id": "q", "header": "Branch", "question": text, "options": [] }] })
    }

    struct Alerts {
        tracker: Tracker,
        now: Millis,
        monitored: Option<bool>,
        again: Option<Millis>,
    }

    impl Alerts {
        fn new() -> Self {
            Self {
                tracker: Tracker::new(TIME),
                now: TIME,
                monitored: Some(false),
                again: None,
            }
        }

        fn look(&mut self, chats: &[&Value]) -> Vec<Notice> {
            let rows = chats.iter().map(|chat| (*chat).clone());
            let rows: Vec<Row> = rows
                .map(|chat| Row::read(serde_json::from_value(chat).unwrap()))
                .collect();
            let monitored = self.monitored;
            let (notices, again) =
                self.tracker
                    .look(rows.iter(), |_| monitored, |_| false, self.now);
            self.tracker
                .keep(|chat| rows.iter().any(|row| row.id == chat));
            self.again = again;
            notices
        }

        fn kinds(&mut self, chats: &[&Value]) -> Vec<Kind> {
            self.look(chats).iter().map(|notice| notice.kind).collect()
        }
    }

    #[test]
    fn saved_history_rings_no_bell() {
        let mut alerts = Alerts::new();
        let mut old = chat("old", "complete", TIME - 1000);
        assert!(alerts.look(&[&old]).is_empty());
        old["archived"] = true.into();
        let imported = chat("imported", "complete", TIME - 86_400_000);
        assert!(alerts.look(&[&old, &imported]).is_empty());
        // A question asked before the app started raises none later either.
        let mut alerts = Alerts::new();
        let mut asked = chat("asked", "running", TIME - 1000);
        says(&mut asked, tool(None));
        assert!(alerts.look(&[&asked]).is_empty());
        alerts.now += GRACE;
        assert!(alerts.look(&[&asked]).is_empty());
    }

    #[test]
    fn each_end_is_told_once() {
        let mut alerts = Alerts::new();
        alerts.look(&[]);
        let mut chats = ["a", "b", "c"].map(|id| chat(id, "running", TIME));
        let look = |alerts: &mut Alerts, chats: &[Value; 3]| {
            alerts.kinds(&[&chats[0], &chats[1], &chats[2]])
        };
        assert!(look(&mut alerts, &chats).is_empty());
        for (chat, status) in chats.iter_mut().zip(["complete", "error", "cancelled"]) {
            reply(chat)["status"] = status.into();
        }
        assert_eq!(
            look(&mut alerts, &chats),
            [Kind::Complete, Kind::Error, Kind::Cancelled]
        );
        assert!(look(&mut alerts, &chats).is_empty());
        // A stale copy that still runs asks nothing, and its end is no second one.
        reply(&mut chats[0])["status"] = "running".into();
        assert!(look(&mut alerts, &chats).is_empty());
        reply(&mut chats[0])["status"] = "complete".into();
        assert!(look(&mut alerts, &chats).is_empty());
        // One another computer ran between two looks is news, unless its clock is ahead.
        assert_eq!(
            alerts.kinds(&[&chat("quick", "complete", TIME)]),
            [Kind::Complete]
        );
        assert!(
            alerts
                .kinds(&[&chat("ahead", "complete", TIME + 5000)])
                .is_empty()
        );
    }

    #[test]
    fn an_end_is_told_though_another_chat_s_agent_asked_at_once() {
        let mut alerts = Alerts::new();
        let mut talk = chat("a", "running", TIME);
        assert!(alerts.look(&[&talk]).is_empty());
        says(
            &mut talk,
            json!({ "type": "markdown", "text": "It is moved." }),
        );
        reply(&mut talk)["status"] = "complete".into();
        let mut answer = reply(&mut talk).clone();
        for (field, value) in [
            ("id", "answer"),
            ("runId", "run-answer"),
            ("status", "running"),
        ] {
            answer[field] = value.into();
        }
        answer["blocks"] = json!([]);
        let asked = json!({ "id": "asked", "role": "user", "answerTo": "asker",
            "senders": [{ "chatId": "asker", "name": "Asker" }] });
        let messages = talk["messages"].as_array_mut().unwrap();
        messages.extend([asked, answer]);
        let told = alerts.look(&[&talk]);
        assert_eq!(told.len(), 1);
        assert_eq!(
            (told[0].kind, told[0].tag.as_str(), told[0].body.as_str()),
            (Kind::Complete, "run-a:terminal", "It is moved.")
        );
        let row = Row::read(serde_json::from_value(talk.clone()).unwrap());
        assert!(!crate::model::started::works_for_agent(&row, &told[0].run));
        // What it asks its user meanwhile is told as well, and its end is that agent's news.
        reply(&mut talk)["questions"] = json!([question_of("q1", "Which one?")]);
        assert_eq!(alerts.kinds(&[&talk]), [Kind::Attention]);
        reply(&mut talk)["status"] = "complete".into();
        let told = alerts.look(&[&talk]);
        assert_eq!(told[0].run, "run-answer");
        let row = Row::read(serde_json::from_value(talk).unwrap());
        assert!(crate::model::started::works_for_agent(&row, &told[0].run));
    }

    #[test]
    fn a_question_waits_a_moment_for_its_words() {
        let mut alerts = Alerts::new();
        alerts.look(&[]);
        let mut talk = chat("a", "running", TIME);
        says(
            &mut talk,
            json!({ "type": "markdown", "text": "A question?" }),
        );
        says(&mut talk, tool(Some("child")));
        assert!(alerts.look(&[&talk]).is_empty());
        says(&mut talk, tool(None));
        assert!(alerts.look(&[&talk]).is_empty());
        assert_eq!(alerts.again, Some(GRACE));
        let mut worded = talk.clone();
        alerts.now += GRACE;
        let notices = alerts.look(&[&talk]);
        assert_eq!(notices[0].kind, Kind::Attention);
        assert_eq!(notices[0].title, "Fix the login flow");
        assert_eq!(notices[0].body, "Your agent asked for your input.");
        assert_eq!(notices[0].tag, "run-a:attention");
        assert!(alerts.look(&[&talk]).is_empty());
        reply(&mut talk)["status"] = "complete".into();
        assert_eq!(alerts.kinds(&[&talk]), [Kind::Complete]);
        // One recorded a moment later is told with its words.
        let mut alerts = Alerts::new();
        alerts.look(&[]);
        assert!(alerts.look(&[&worded]).is_empty());
        alerts.now += 2_000;
        reply(&mut worded)["questions"] = json!([question_of("q1", "Merge into `main`?")]);
        assert_eq!(
            alerts.look(&[&worded])[0].body,
            "Question: Merge into main?"
        );
        alerts.now += GRACE;
        assert!(alerts.look(&[&worded]).is_empty());
        // A second question, and what an MCP server asks, are told on their own.
        reply(&mut worded)["questions"] = json!([
            question_of("q1", "Merge into `main`?"),
            question_of("q2", "Ship it?"),
        ]);
        reply(&mut worded)["elicitations"] = json!([{ "id": "e", "runId": "run-a", "revision": 1,
            "status": "pending", "mode": "form", "serverName": "github" }]);
        let bodies: Vec<String> = alerts
            .look(&[&worded])
            .into_iter()
            .map(|n| n.body)
            .collect();
        assert_eq!(
            bodies,
            ["An MCP server requests your input.", "Question: Ship it?"]
        );
    }

    #[test]
    fn what_an_agent_tells_meanwhile_is_told() {
        let mut alerts = Alerts::new();
        let mut talk = chat("a", "running", TIME);
        let tell = |alerts: &mut Alerts, talk: &mut Value, id: &str, text: &str| {
            alerts.now += 1000;
            says(
                talk,
                json!({ "type": "activity", "text": text, "progress": { "id": id, "revision": 1 } }),
            );
            let mut told = reply(talk)["interim"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            told.push(json!({ "id": id, "at": format::iso(alerts.now) }));
            reply(talk)["interim"] = told.into();
        };
        tell(&mut alerts, &mut talk, "before", "Starting.");
        assert!(alerts.look(&[&talk]).is_empty());
        tell(&mut alerts, &mut talk, "m1", "Deployed to **production**.");
        let notices = alerts.look(&[&talk]);
        assert_eq!(notices[0].tag, "run-a:message:m1");
        assert_eq!(notices[0].body, "Deployed to production.");
        assert!(alerts.look(&[&talk]).is_empty());
        // Two at once: the latest stands for both.
        tell(&mut alerts, &mut talk, "m2", "One check is slow.");
        tell(&mut alerts, &mut talk, "m3", "It recovered.");
        let bodies: Vec<String> = alerts.look(&[&talk]).into_iter().map(|n| n.body).collect();
        assert_eq!(bodies, ["It recovered."]);
        // One that arrives long after it was sent is history.
        tell(&mut alerts, &mut talk, "m4", "Hours ago.");
        alerts.now += 3_600_000;
        assert!(alerts.look(&[&talk]).is_empty());
        tell(&mut alerts, &mut talk, "m5", "All done.");
        reply(&mut talk)["status"] = "complete".into();
        let end = alerts.look(&[&talk]);
        assert_eq!(end.len(), 1);
        assert_eq!(
            (end[0].tag.as_str(), end[0].body.as_str()),
            ("run-a:terminal", "All done.")
        );
    }

    #[test]
    fn a_chat_its_monitors_keep_at_work_is_told_once_they_end() {
        let mut alerts = Alerts::new();
        let mut talk = chat("a", "running", TIME);
        alerts.look(&[&talk]);
        alerts.monitored = Some(true);
        says(
            &mut talk,
            json!({ "type": "markdown", "text": "The PR is up; I watch its **checks**." }),
        );
        reply(&mut talk)["status"] = "complete".into();
        assert!(alerts.look(&[&talk]).is_empty());
        alerts.monitored = Some(false);
        assert_eq!(
            alerts.look(&[&talk])[0].body,
            "The PR is up; I watch its checks."
        );
        alerts.monitored = Some(true);
        assert!(alerts.look(&[&talk]).is_empty());
        // What its computer has yet to say waits for the next look.
        let mut alerts = Alerts::new();
        let mut talk = chat("b", "running", TIME);
        alerts.look(&[&talk]);
        reply(&mut talk)["status"] = "complete".into();
        alerts.monitored = None;
        assert!(alerts.look(&[&talk]).is_empty());
        alerts.monitored = Some(false);
        assert_eq!(alerts.kinds(&[&talk]), [Kind::Complete]);
    }

    #[test]
    fn an_interrupted_reply_is_told_once_another_computer_finishes_it() {
        let mut alerts = Alerts::new();
        let mut talk = chat("a", "cancelled", TIME - 30_000);
        reply(&mut talk)["error"] = INTERRUPTED.into();
        assert!(alerts.look(&[&talk]).is_empty());
        reply(&mut talk)["status"] = "running".into();
        reply(&mut talk)["error"] = Value::Null;
        assert!(alerts.look(&[&talk]).is_empty());
        reply(&mut talk)["status"] = "complete".into();
        assert_eq!(alerts.kinds(&[&talk]), [Kind::Complete]);
    }

    #[test]
    fn an_alert_says_what_its_reply_came_to() {
        let told = |status: &str, more: Value, blocks: Value| {
            let mut talk = chat("a", status, TIME);
            reply(&mut talk)["blocks"] = blocks;
            let fields = more.as_object().cloned().unwrap();
            reply(&mut talk).as_object_mut().unwrap().extend(fields);
            let row = Row::read(serde_json::from_value(talk).unwrap());
            let kind = match status {
                "error" => Kind::Error,
                "cancelled" => Kind::Cancelled,
                _ => Kind::Complete,
            };
            body(
                Some(row.said()),
                row.latest_reply().unwrap(),
                kind,
                "terminal",
            )
        };
        let none = json!({});
        let plan = json!({ "proposedPlans": [{ "id": "p", "revision": 1, "complete": true,
            "truncated": false, "text": "# Plan\n1. Add titles" }] });
        assert_eq!(told("complete", plan, json!([])), "Plan: Add titles");
        assert_eq!(
            told("complete", none.clone(), json!([])),
            "Your agent finished its reply."
        );
        let comment = |id: &str, text: &str| json!({ "type": "activity", "text": text, "progress": { "id": id, "revision": 1 } });
        // Never the app's own notice about starting a session.
        let stopped = json!([
            comment("p1", "Reading the relay."),
            comment("p2", "Now editing **push.ts**."),
            comment("studio-session-bootstrap", "Continuing this older chat."),
        ]);
        assert_eq!(
            told("cancelled", none.clone(), stopped),
            "Stopped: Now editing push.ts."
        );
        assert_eq!(
            told("cancelled", none.clone(), json!([])),
            "The reply was stopped."
        );
        let error = json!({ "error": "Error: Claude exited:\nrate limit" });
        assert_eq!(
            told("error", error, json!([])),
            "Failed: Claude exited: rate limit"
        );
        assert_eq!(
            told("error", none, json!([])),
            "The reply could not finish."
        );
        let long = json!({ "error": "x ".repeat(300_000) });
        assert!(told("error", long, json!([])).chars().count() <= BODY);
    }
}
