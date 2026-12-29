//! Where Claude Code compacts a conversation by itself (requested 2026-12-05). Since Claude Code
//! 2.1.334 a session counts its context against a window of its own, lower than its model's (400K
//! of Opus 5.5's 1M), and compacts short of its end. Its stream says neither, and a result's
//! `modelUsage` keeps the model's window, so a running reply asks with `get_context_usage`, which
//! the CLI answers from its own state in a few milliseconds, without a request.
//!
//! A session takes the lower window at a request, once the CLI's feature flags have loaded, which
//! can be after a new process's first request, and may raise it after a compaction, when what a
//! request still carries after the summary fills more than half of the point it compacts at. So
//! the reply asks as its first request begins, at each of its first few while the answer is still
//! the model's own window, at the first request after a compaction and at one another model
//! answers. An answer runs to some 35 KB, too much to ask at every request of a long reply.
//!
//! The size a chat is told to compact at (`--autocompact`) is such a window too, some 33K above the
//! point where it does.
//!
//! A /compact reply makes no request of the conversation after its compaction, so it asks once
//! the compaction is confirmed, and the CLI's count of what the compacted context holds is the
//! reading it leaves (`measure`, requested 2026-12-20: "when it autocompacts it stops showing the
//! context size"). The size Claude reports with the compaction (`post_tokens`) counts its summary
//! alone: some 20K to 35K where the next request carried 65K to 110K, in the user's transcripts,
//! while this count came within 3% of it (20,646 against 21,130 in a probe with Claude Code
//! 2.1.353).

use serde_json::Value;

/// The ids of these questions. No other part of a reply reads their answers.
const PREFIX: &str = "studio-window-";

/// The requests of a reply asked at while the answer is still the model's own window.
const SETTLING: u64 = 3;

/// What the CLI said about the session's window.
#[derive(Clone, Debug, PartialEq)]
struct Answer {
    model: Option<String>,
    /// The window and the point it compacts at, or `None` when the session never compacts by
    /// itself, so its model's window is all it has.
    window: Option<(u64, Option<u64>)>,
    /// Still the model's own window, which a request may yet lower.
    settling: bool,
}

/// One question at a time, as the reply's requests begin.
#[derive(Default)]
pub struct Questions {
    pending: Option<String>,
    asked: u64,
    /// The CLI answered with an error, as one without this question does to each.
    refused: bool,
    /// A compaction completed since the last answer.
    compacted: bool,
    answer: Option<Answer>,
    /// The question a /compact reply asked once its compaction completed, until it is answered.
    measuring: Option<String>,
    /// What the CLI counted in the compacted context, and the model it named, until taken.
    measured: Option<(u64, Option<String>)>,
}

/// Model ids name the same model with or without a suffix such as `[1m]`.
fn same_model(a: Option<&str>, b: Option<&str>) -> bool {
    let base = |model: &str| {
        model
            .split('[')
            .next()
            .unwrap_or(model)
            .trim()
            .to_lowercase()
    };
    match (a, b) {
        (Some(a), Some(b)) => base(a) == base(b),
        (a, b) => a == b,
    }
}

impl Questions {
    /// The question to write as a request of the reply's own begins (its `message_start`), when
    /// one is due and none waits for its answer.
    pub fn ask(&mut self, value: &Value, turn: u64) -> Option<String> {
        let begins = value["type"] == "stream_event"
            && value["event"]["type"] == "message_start"
            && value["parent_tool_use_id"].is_null();
        if !begins || self.refused || self.pending.is_some() {
            return None;
        }
        let due = match &self.answer {
            None => true,
            Some(answer) => {
                self.compacted
                    || (answer.settling && self.asked < SETTLING)
                    || value["event"]["message"]["model"]
                        .as_str()
                        .is_some_and(|model| !same_model(answer.model.as_deref(), Some(model)))
            }
        };
        if !due {
            return None;
        }
        Some(self.question(turn))
    }
    /// The question to write once a /compact reply's compaction completed, unless the CLI refused
    /// one or one waits for its answer: what the compacted context holds (`measured`).
    pub fn measure(&mut self, turn: u64) -> Option<String> {
        if self.refused || self.pending.is_some() {
            return None;
        }
        let question = self.question(turn);
        self.measuring.clone_from(&self.pending);
        Some(question)
    }
    /// Whether the question `measure` wrote still waits for its answer.
    pub fn measuring(&self) -> bool {
        self.measuring.is_some()
    }
    /// What the CLI counted in the compacted context, with the model it named, once.
    pub fn measured(&mut self) -> Option<(u64, Option<String>)> {
        self.measured.take()
    }
    fn question(&mut self, turn: u64) -> String {
        self.asked += 1;
        self.compacted = false;
        let id = format!("{PREFIX}{turn}-{}", self.asked);
        let question = serde_json::json!({"type":"control_request","request_id":id,"request":{"subtype":"get_context_usage","detail":"summary"}});
        self.pending = Some(id);
        question.to_string()
    }
    /// A compaction completed: the CLI may have raised the window it counts against.
    pub fn compacted(&mut self) {
        self.compacted = true;
    }
    /// Takes the answer to one of these questions, an earlier reply's in this process included,
    /// and says whether it changed what `of` answers. `model` names the model the reply's
    /// requests run on, for an answer that names none.
    pub fn answer(&mut self, value: &Value, model: Option<&str>) -> bool {
        let Some(id) = value["response"]["request_id"]
            .as_str()
            .filter(|id| value["type"] == "control_response" && id.starts_with(PREFIX))
        else {
            return false;
        };
        if self.pending.as_deref() == Some(id) {
            self.pending = None;
        }
        let measure = self.measuring.as_deref() == Some(id);
        if measure {
            self.measuring = None;
        }
        if value["response"]["subtype"] != "success" {
            self.refused = true;
            return false;
        }
        let body = &value["response"]["response"];
        let window = body["rawMaxTokens"]
            .as_u64()
            .or_else(|| body["maxTokens"].as_u64())
            .filter(|window| *window > 0);
        let answer = Answer {
            model: body["model"].as_str().or(model).map(String::from),
            // A session that never compacts by itself is measured by its model's window.
            window: window
                .filter(|_| body["isAutoCompactEnabled"] != false)
                .map(|window| {
                    let at = body["autoCompactThreshold"]
                        .as_u64()
                        .filter(|at| *at > 0 && *at <= window);
                    (window, at)
                }),
            settling: body["autocompactSource"] == "model-default",
        };
        if measure {
            self.measured = body["totalTokens"]
                .as_u64()
                .filter(|total| *total > 0)
                .map(|total| (total, answer.model.clone()));
        }
        let reported = |answer: Option<&Answer>| {
            answer.and_then(|a| a.window.map(|window| (a.model.clone(), window)))
        };
        let before = reported(self.answer.as_ref());
        self.answer = Some(answer);
        before != reported(self.answer.as_ref())
    }
    /// The window a request of `model` counts against and where the CLI compacts it, when the
    /// CLI said so for that model.
    pub fn of(&self, model: Option<&str>) -> (Option<u64>, Option<u64>) {
        match &self.answer {
            Some(Answer {
                model: answered,
                window: Some((window, at)),
                ..
            }) if same_model(answered.as_deref(), model) => (Some(*window), *at),
            _ => (None, None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(model: &str) -> Value {
        serde_json::json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_start","message":{"id":"m","model":model,"usage":{"input_tokens":5}}}})
    }

    fn answer(id: &str, body: Value) -> Value {
        serde_json::json!({"type":"control_response","response":{"subtype":"success","request_id":id,"response":body}})
    }

    fn id(question: &str) -> String {
        serde_json::from_str::<Value>(question).unwrap()["request_id"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    #[test]
    fn asks_as_requests_begin_until_the_session_takes_its_window() {
        let mut q = Questions::default();
        // A sub-agent's request and other lines ask nothing.
        let mut child = start("claude-opus-5-5");
        child["parent_tool_use_id"] = serde_json::json!("call");
        assert!(q.ask(&child, 1).is_none());
        assert!(q.ask(&serde_json::json!({"type":"assistant"}), 1).is_none());
        let first = q
            .ask(&start("claude-opus-5-5"), 1)
            .expect("the first request asks");
        let question: Value = serde_json::from_str(&first).unwrap();
        assert_eq!(question["request"]["subtype"], "get_context_usage");
        assert_eq!(question["request"]["detail"], "summary");
        // One question at a time.
        assert!(q.ask(&start("claude-opus-5-5"), 1).is_none());
        // A new process answers its first request with the model's own window.
        assert!(q.answer(
            &answer(&id(&first), serde_json::json!({"model":"claude-opus-5-5","rawMaxTokens":1000000,"maxTokens":1000000,"autoCompactThreshold":967000,"isAutoCompactEnabled":true,"autocompactSource":"model-default"})),
            None,
        ));
        assert_eq!(q.of(Some("claude-opus-5-5")), (Some(1000000), Some(967000)));
        // It may take the lower window at the next request.
        let second = q
            .ask(&start("claude-opus-5-5"), 1)
            .expect("the next request asks");
        assert!(q.answer(
            &answer(&id(&second), serde_json::json!({"model":"claude-opus-5-5","rawMaxTokens":400000,"maxTokens":400000,"autoCompactThreshold":367000,"isAutoCompactEnabled":true,"autocompactSource":"experiment"})),
            None,
        ));
        assert_eq!(q.of(Some("claude-opus-5-5")), (Some(400000), Some(367000)));
        // Settled, later requests ask nothing.
        assert!(q.ask(&start("claude-opus-5-5"), 1).is_none());
        // Until a compaction, after which the CLI may raise the window, or another model answers.
        q.compacted();
        let third = q
            .ask(&start("claude-opus-5-5"), 1)
            .expect("asks after a compaction");
        assert!(!q.answer(
            &answer(&id(&third), serde_json::json!({"model":"claude-opus-5-5","rawMaxTokens":400000,"autoCompactThreshold":367000,"isAutoCompactEnabled":true,"autocompactSource":"experiment"})),
            None,
        ));
        assert!(q.ask(&start("claude-opus-5-5"), 1).is_none());
        let fourth = q
            .ask(&start("claude-sonnet-5-5"), 1)
            .expect("asks for another model");
        assert!(fourth.contains("studio-window-1-4"));
        // The window measures its own model alone, with or without a suffix.
        assert_eq!(
            q.of(Some("claude-opus-5-5[1m]")),
            (Some(400000), Some(367000))
        );
        assert_eq!(q.of(Some("claude-sonnet-5-5")), (None, None));
    }

    #[test]
    fn stops_where_the_window_is_the_models_and_never_reads_other_answers() {
        let mut q = Questions::default();
        let opus = Some("claude-opus-5-5");
        // A model the CLI has no lower window for stays at its own, asked at a few requests.
        let mut asked = 0;
        while let Some(question) = q.ask(&start("claude-opus-5-5"), 2) {
            asked += 1;
            q.answer(
                &answer(&id(&question), serde_json::json!({"rawMaxTokens":1000000,"autoCompactThreshold":967000,"isAutoCompactEnabled":true,"autocompactSource":"model-default"})),
                opus,
            );
            assert!(asked <= SETTLING);
        }
        assert_eq!(asked, SETTLING);
        // An answer that names no model is the running model's.
        assert_eq!(q.of(opus), (Some(1000000), Some(967000)));
        // Another request's answer is not one of these.
        assert!(!q.answer(
            &serde_json::json!({"type":"control_response","response":{"subtype":"success","request_id":"studio-init","response":{"rawMaxTokens":5}}}),
            opus,
        ));
        assert_eq!(q.of(opus), (Some(1000000), Some(967000)));
        // A session that never compacts by itself has no window of its own.
        let mut q = Questions::default();
        let question = q.ask(&start("claude-opus-5-5"), 3).unwrap();
        assert!(!q.answer(
            &answer(&id(&question), serde_json::json!({"model":"claude-opus-5-5","rawMaxTokens":400000,"autoCompactThreshold":367000,"isAutoCompactEnabled":false,"autocompactSource":"settings"})),
            None,
        ));
        assert_eq!(q.of(opus), (None, None));
        // A CLI without the question is asked once.
        let mut q = Questions::default();
        let question = q.ask(&start("claude-opus-5-5"), 4).unwrap();
        assert!(!q.answer(
            &serde_json::json!({"type":"control_response","response":{"subtype":"error","request_id":id(&question),"error":"Unsupported control request"}}),
            None,
        ));
        assert!(q.ask(&start("claude-opus-5-5"), 4).is_none());
        assert_eq!(q.of(opus), (None, None));
    }

    #[test]
    fn a_compact_reply_measures_what_its_compaction_left() {
        let mut q = Questions::default();
        let question = q.measure(5).expect("asks once the compaction completed");
        assert_eq!(
            serde_json::from_str::<Value>(&question).unwrap()["request"]["subtype"],
            "get_context_usage"
        );
        assert!(q.measuring());
        // One question at a time.
        assert!(q.measure(5).is_none());
        assert!(q.ask(&start("claude-opus-5-5"), 5).is_none());
        // The answer counts the whole context: system prompt, tools, memory and the summary.
        assert!(q.answer(
            &answer(&id(&question), serde_json::json!({"model":"claude-opus-5-5","totalTokens":70412,"rawMaxTokens":400000,"autoCompactThreshold":367000,"isAutoCompactEnabled":true,"autocompactSource":"experiment","apiUsage":null})),
            None,
        ));
        assert!(!q.measuring());
        assert_eq!(
            q.measured(),
            Some((70412, Some("claude-opus-5-5".to_string())))
        );
        assert_eq!(q.measured(), None);
        assert_eq!(q.of(Some("claude-opus-5-5")), (Some(400000), Some(367000)));
        // The answers to the questions requests ask are no count of the compacted context.
        q.compacted();
        let later = q.ask(&start("claude-opus-5-5"), 6).unwrap();
        q.answer(
            &answer(
                &id(&later),
                serde_json::json!({"totalTokens":71000,"rawMaxTokens":400000}),
            ),
            None,
        );
        assert_eq!(q.measured(), None);
        // A CLI that refuses the question ends the wait without a count, and is not asked again.
        let mut q = Questions::default();
        let question = q.measure(7).unwrap();
        q.answer(
            &serde_json::json!({"type":"control_response","response":{"subtype":"error","request_id":id(&question),"error":"Unsupported control request"}}),
            None,
        );
        assert!(!q.measuring());
        assert_eq!(q.measured(), None);
        assert!(q.measure(7).is_none());
    }
}
