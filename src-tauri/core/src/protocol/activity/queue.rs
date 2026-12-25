//! The order in which Claude Code runs the calls of one message. It runs a call it treats as
//! read-only beside the others, and any other call alone: once every call before it has ended,
//! holding back those after it until it ends. A read of the picture a command draws, written in
//! the same message, so waits for that command, and its row said Viewing for 4m 35s, when the
//! read itself took a tenth of a second (2026-12-20). Claude Code does not say when a call it
//! held begins, so the decoder tells it by those rules: a call waits while a call before it in
//! its message has not ended, when either of the two runs alone. Its time waiting is apart from
//! its own (`ToolActivity::wait_ms`), and it says it waits until then.
use super::*;

/// The calls of the message an agent writes now: the reply's own agent, or a sub-agent, by the
/// call that started it.
pub(super) struct Batch {
    message: String,
    /// Each call by Claude's id, and whether it runs alone.
    calls: Vec<(String, bool)>,
}

/// Whether Claude Code runs a call alone. Every call does but those it treats as read-only (on
/// 2026-12-20, Claude Code 2.1.353: none of these ever had the start of a call that changes
/// something recorded, and its Agent calls run side by side), including Agent Studio's own tools
/// that say they only read. A command line counts as running alone, though Claude Code runs one
/// it finds read-only beside the others: which ones it finds so, it does not say. A call after
/// one may then say it waits while it runs, until its result shows it ended.
fn runs_alone(name: &str) -> bool {
    let studio = name.strip_prefix("mcp__agent_studio__");
    !(matches!(
        name,
        "Read"
            | "Glob"
            | "Grep"
            | "LS"
            | "NotebookRead"
            | "WebSearch"
            | "WebFetch"
            | "ToolSearch"
            | "Agent"
            | "Task"
            | "ListAgents"
            | "TaskList"
    ) || studio.is_some_and(|tool| {
        tool == crate::providers::background::TOOL
            || tool == crate::time_report::tool::NAME
            || crate::providers::chat_calls::reads_only(tool)
    }))
}

impl ToolDecoder {
    /// The agent of `parent` writes the message `id`, whose calls form a batch of their own.
    pub(super) fn begin_message(&mut self, parent: Option<String>, id: Option<String>) {
        let Some(id) = id else {
            return;
        };
        if self
            .batches
            .get(&parent)
            .is_none_or(|batch| batch.message != id)
        {
            self.batches.insert(
                parent,
                Batch {
                    message: id,
                    calls: vec![],
                },
            );
        }
    }

    /// The call `id` of the agent of `parent` joins the message it writes, after the calls
    /// before it, and waits while one of those holds it back. A sub-agent's launch stays out of
    /// waiting: its record is the sub-agents' group, whose sub-agent begins as it reports.
    pub(super) fn enqueue(&mut self, parent: &Option<String>, id: &str, name: &str) {
        let Some(batch) = self.batches.get_mut(parent) else {
            return;
        };
        if batch.calls.iter().any(|(call, _)| call == id) {
            return;
        }
        batch.calls.push((id.into(), runs_alone(name)));
        if !matches!(name, "Agent" | "Task") && self.held_back(parent, id) {
            self.waiting.insert(format!("claude:{id}"));
        }
    }

    /// Whether a call before `id` in its message has not ended, where either runs alone.
    fn held_back(&self, parent: &Option<String>, id: &str) -> bool {
        let Some(batch) = self.batches.get(parent) else {
            return false;
        };
        let Some(place) = batch.calls.iter().position(|(call, _)| call == id) else {
            return false;
        };
        let alone = batch.calls[place].1;
        batch.calls[..place]
            .iter()
            .any(|(call, before)| (alone || *before) && self.call_runs(call))
    }

    /// Whether Claude's call `id` still runs in the reply's foreground: a launch that returned
    /// while its work went on in the background holds nothing back.
    fn call_runs(&self, id: &str) -> bool {
        let key = format!("claude:{id}");
        if let Some(tool) = self.tools.iter().find(|t| t.id == key) {
            return tool.status == "running" && !tool.background;
        }
        self.tools
            .iter()
            .find(|t| t.id == "claude:agents")
            .is_some_and(|group| {
                group
                    .agents
                    .iter()
                    .any(|a| a.id == id && a.status == "running" && !a.background)
            })
    }

    /// Begins the calls that waited, once nothing holds them back any more, with the part of
    /// their time they waited, past the time the model took to write them.
    pub(super) fn start_released(&mut self, out: &mut Vec<ToolActivity>) {
        if self.waiting.is_empty() {
            return;
        }
        let released: Vec<String> = self
            .waiting
            .iter()
            .filter(|key| {
                let id = key.strip_prefix("claude:").unwrap_or(key);
                let parent = self
                    .tools
                    .iter()
                    .find(|t| t.id == **key)
                    .and_then(|t| t.parent_id.clone());
                !self.held_back(&parent, id)
            })
            .cloned()
            .collect();
        for key in released {
            self.waiting.remove(&key);
            self.begin_waited(&key, out);
        }
    }

    /// The call of the record `key`, which waited until now, begins.
    fn begin_waited(&mut self, key: &str, out: &mut Vec<ToolActivity>) {
        let Some(mut tool) = self.existing(key) else {
            return;
        };
        if tool.status != "running" {
            return;
        }
        // A call the model still writes has not waited: it begins once written.
        let written = !self
            .partial
            .values()
            .any(|p| key == format!("claude:{}", p.id));
        tool.wait_ms = self
            .clocks
            .get(key)
            .filter(|_| written)
            .map(|clock| clock.observed().saturating_sub(tool.write_ms.unwrap_or(0)));
        self.publish(tool, out);
    }

    /// Agent Studio's gate holds the call the hook `request` asks about until there is room for
    /// its work (`reservations::tools`): as one Claude Code holds back, it waits to begin.
    pub(in crate::protocol) fn gate_holds(&mut self, request: &Value) -> Vec<ToolActivity> {
        let mut out = vec![];
        let asked = &request["request"];
        let id = asked["input"]["tool_use_id"]
            .as_str()
            .or_else(|| asked["tool_use_id"].as_str());
        let Some(key) = id.map(|id| format!("claude:{id}")) else {
            return out;
        };
        let hook = request["request_id"].to_string();
        self.gated.insert(hook, key.clone());
        // One not reported yet waits as it is.
        if let Some(tool) = self.existing(&key) {
            self.publish(tool, &mut out);
        }
        out
    }

    /// The gate answers a hook: a call it held begins, or its result says why it did not.
    pub(in crate::protocol) fn gate_answers(&mut self, answer: &Value) -> Vec<ToolActivity> {
        let mut out = vec![];
        let hook = answer["response"]["request_id"].to_string();
        if let Some(key) = self.gated.remove(&hook) {
            self.begin_waited(&key, &mut out);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::Duration;

    fn start(id: &str) -> Value {
        json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_start","message":{"id":id}}})
    }
    fn call(message: &str, id: &str, name: &str, input: Value) -> Value {
        json!({"type":"assistant","parent_tool_use_id":null,"message":{"id":message,"content":[
            {"type":"tool_use","id":id,"name":name,"input":input}
        ]}})
    }
    fn result(id: &str) -> Value {
        json!({"type":"user","parent_tool_use_id":null,"message":{"content":[
            {"type":"tool_result","tool_use_id":id,"content":"done","is_error":false}
        ]},"tool_use_result":{"stdout":"done"}})
    }
    fn image(id: &str) -> Value {
        json!({"type":"user","parent_tool_use_id":null,"message":{"content":[
            {"type":"tool_result","tool_use_id":id,"content":[{"type":"image","source":{"type":"base64","media_type":"image/png","data":"iVBORw0KGgo="}}]}
        ]},"tool_use_result":{"type":"image"}})
    }
    fn record<'a>(d: &'a ToolDecoder, id: &str) -> &'a ToolActivity {
        let key = format!("claude:{id}");
        d.tools
            .iter()
            .find(|t| t.id == key)
            .expect("the call's record")
    }

    #[test]
    fn a_read_written_after_a_command_waits_for_it_and_counts_only_its_own_time() {
        let mut d = ToolDecoder::default();
        d.decode("claude", &start("msg"));
        d.decode(
            "claude",
            &call(
                "msg",
                "draw",
                "Bash",
                json!({"command":"node draw.mjs s2.jpg"}),
            ),
        );
        let out = d.decode(
            "claude",
            &call(
                "msg",
                "look",
                "Read",
                json!({"file_path":"E:\\review\\s2.jpg"}),
            ),
        );
        let held = out.iter().find(|t| t.id == "claude:look").unwrap();
        assert!(held.waiting);
        assert_eq!(
            held.wait(),
            None,
            "the command it waits for is what the reply waits on"
        );
        assert!(serde_json::to_value(held).unwrap()["waiting"] == true);
        // It does not tick while it waits.
        std::thread::sleep(Duration::from_millis(40));
        assert!(d.tick().iter().all(|t| t.id != "claude:look"));

        let out = d.decode("claude", &result("draw"));
        let begun = out
            .iter()
            .find(|t| t.id == "claude:look")
            .expect("it begins");
        assert!(!begun.waiting);
        assert_eq!(begun.status, "running");
        let waited = begun.wait_ms.expect("how long it waited");
        assert!(waited >= 40, "{waited}");
        assert_eq!(begun.wait(), Some(Wait::Tool));
        assert!(serde_json::to_value(begun)
            .unwrap()
            .get("waiting")
            .is_none());

        d.decode("claude", &image("look"));
        let done = record(&d, "look");
        assert_eq!(done.status, "complete");
        assert_eq!(done.wait_ms, Some(waited));
        assert!(done.elapsed_ms.unwrap() >= waited);
        assert_eq!(serde_json::to_value(done).unwrap()["waitMs"], waited);
    }

    #[test]
    fn a_call_agent_studio_s_gate_holds_waits_and_counts_only_its_own_time() {
        let mut d = ToolDecoder::default();
        d.decode("claude", &start("msg"));
        d.decode(
            "claude",
            &call("msg", "build", "Bash", json!({"command":"cargo build"})),
        );
        let asks = json!({"type":"control_request","request_id":"h1","request":{"subtype":"hook_callback","callback_id":"gate","tool_use_id":"build","input":{"tool_use_id":"build"}}});
        let held = d.gate_holds(&asks);
        assert!(held[0].id == "claude:build" && held[0].waiting && held[0].wait().is_none());
        // What else the CLI prints meanwhile leaves it waiting, and it does not tick.
        std::thread::sleep(Duration::from_millis(40));
        assert!(d
            .decode(
                "claude",
                &call("msg", "look", "Read", json!({"file_path":"a"}))
            )
            .iter()
            .all(|t| t.id != "claude:build"));
        assert!(record(&d, "build").waiting && d.tick().is_empty());
        // An answer to another hook is none to it.
        let answer = |id: &str| json!({"type":"control_response","response":{"request_id":id,"response":{}}});
        assert!(d.gate_answers(&answer("h2")).is_empty());
        let begun = d.gate_answers(&answer("h1"));
        assert!(!begun[0].waiting && begun[0].status == "running");
        assert_eq!(begun[0].wait(), Some(Wait::Command));
        assert!(begun[0].wait_ms.expect("how long it waited") >= 40);
        assert!(d.gate_answers(&answer("h1")).is_empty());
        // One held as its turn is stopped ends with its result, and waits no more.
        d.decode("claude", &start("msg2"));
        d.decode(
            "claude",
            &call("msg2", "next", "Bash", json!({"command":"make"})),
        );
        let mut asks = asks;
        asks["request_id"] = json!("h3");
        asks["request"]["input"]["tool_use_id"] = json!("next");
        assert!(d.gate_holds(&asks)[0].waiting);
        d.decode("claude", &result("next"));
        assert!(!record(&d, "next").waiting && d.gate_answers(&answer("h3")).is_empty());
        // One whose hook comes before its record, as a sub-agent's may, waits once it is reported.
        asks["request_id"] = json!("h4");
        asks["request"]["input"]["tool_use_id"] = json!("late");
        assert!(d.gate_holds(&asks).is_empty());
        d.decode("claude", &start("msg3"));
        let late = json!({"command":"cargo build"});
        d.decode("claude", &call("msg3", "late", "Bash", late));
        assert!(record(&d, "late").waiting);
        assert!(!d.gate_answers(&answer("h4"))[0].waiting);
    }

    /// The lines Claude Code 2.1.353 printed for a command that writes a file and a read of a
    /// picture in one message (2026-12-20): the read's result came 14 ms after the command's.
    #[test]
    fn a_streamed_read_waits_from_its_first_line_and_its_writing_is_not_waiting() {
        let block = |kind: &str, index: u64, extra: Value| {
            let mut event = json!({"type":kind,"index":index});
            event
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            json!({"type":"stream_event","parent_tool_use_id":null,"event":event})
        };
        let delta = |index: u64, json: &str| {
            block(
                "content_block_delta",
                index,
                json!({"delta":{"type":"input_json_delta","partial_json":json}}),
            )
        };
        let mut d = ToolDecoder::default();
        d.time_from(std::time::Instant::now());
        d.decode("claude", &start("msg"));
        let command = r#"{"command":"sleep 8; echo slept > out.txt"}"#;
        d.decode(
            "claude",
            &block(
                "content_block_start",
                0,
                json!({"content_block":{"type":"tool_use","id":"cmd","name":"Bash","input":{}}}),
            ),
        );
        d.decode("claude", &delta(0, command));
        d.decode("claude", &block("content_block_stop", 0, json!({})));
        d.decode(
            "claude",
            &call("msg", "cmd", "Bash", serde_json::from_str(command).unwrap()),
        );
        let out = d.decode(
            "claude",
            &block(
                "content_block_start",
                1,
                json!({"content_block":{"type":"tool_use","id":"look","name":"Read","input":{}}}),
            ),
        );
        assert!(out.iter().any(|t| t.id == "claude:look" && t.waiting));
        std::thread::sleep(Duration::from_millis(30));
        d.decode("claude", &delta(1, r#"{"file_path":"pic.png"}"#));
        d.decode("claude", &block("content_block_stop", 1, json!({})));
        d.decode(
            "claude",
            &call("msg", "look", "Read", json!({"file_path":"pic.png"})),
        );
        let wrote = record(&d, "look").write_ms.expect("its writing time");
        assert!(wrote >= 30, "{wrote}");
        assert!(record(&d, "look").waiting);
        std::thread::sleep(Duration::from_millis(50));
        for line in [
            json!({"type":"system","subtype":"task_started","task_id":"t","tool_use_id":"cmd","description":"Sleep","is_backgrounded":false,"task_type":"local_bash"}),
            json!({"type":"system","subtype":"task_notification","task_id":"t","tool_use_id":"cmd","status":"completed","summary":"Sleep","duration_ms":8095}),
        ] {
            d.decode("claude", &line);
        }
        d.decode("claude", &result("cmd"));
        let begun = record(&d, "look").clone();
        assert!(!begun.waiting);
        let waited = begun.wait_ms.expect("how long it waited");
        assert!(waited >= 50, "{waited}");
        d.decode("claude", &image("look"));
        let done = record(&d, "look");
        assert_eq!(done.status, "complete");
        assert!(wrote + waited <= done.elapsed_ms.unwrap());
    }

    #[test]
    fn read_only_calls_run_side_by_side_and_a_call_that_runs_alone_waits_for_all_before_it() {
        let mut d = ToolDecoder::default();
        d.decode("claude", &start("msg"));
        d.decode(
            "claude",
            &call("msg", "a", "Read", json!({"file_path":"a.txt"})),
        );
        d.decode("claude", &call("msg", "b", "Grep", json!({"pattern":"x"})));
        d.decode(
            "claude",
            &call("msg", "c", "Edit", json!({"file_path":"c.txt"})),
        );
        d.decode(
            "claude",
            &call("msg", "e", "Read", json!({"file_path":"e.txt"})),
        );
        assert!(!record(&d, "a").waiting);
        assert!(!record(&d, "b").waiting);
        assert!(
            record(&d, "c").waiting,
            "an edit waits for the reads before it"
        );
        assert!(
            record(&d, "e").waiting,
            "a read waits for the edit before it"
        );

        d.decode("claude", &result("a"));
        assert!(record(&d, "c").waiting, "one read still runs");
        d.decode("claude", &result("b"));
        assert!(!record(&d, "c").waiting);
        assert!(record(&d, "e").waiting, "the edit runs now");
        d.decode("claude", &result("c"));
        assert!(!record(&d, "e").waiting);
    }

    #[test]
    fn the_next_message_and_other_agents_do_not_wait_and_a_stop_ends_the_wait() {
        let mut d = ToolDecoder::default();
        d.decode("claude", &start("one"));
        d.decode(
            "claude",
            &call("one", "cmd", "Bash", json!({"command":"sleep 9"})),
        );
        // A sub-agent's calls are its own message's.
        let child = json!({"type":"assistant","parent_tool_use_id":"agent","message":{"id":"child","content":[
            {"type":"tool_use","id":"inner","name":"Read","input":{"file_path":"x.png"}}
        ]}});
        d.decode("claude", &child);
        assert!(!record(&d, "inner").waiting);
        // A call without a message to place it in never waits.
        let mut bare = ToolDecoder::default();
        bare.decode(
            "claude",
            &json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[
                {"type":"tool_use","id":"cmd","name":"Bash","input":{"command":"sleep 9"}},
                {"type":"tool_use","id":"look","name":"Read","input":{"file_path":"x.png"}}
            ]}}),
        );
        assert!(!record(&bare, "look").waiting);

        d.decode(
            "claude",
            &call("one", "next", "Read", json!({"file_path":"y.png"})),
        );
        assert!(record(&d, "next").waiting);
        let stopped = d.stop_running();
        let next = stopped.iter().find(|t| t.id == "claude:next").unwrap();
        assert_eq!(next.status, "cancelled");
        assert!(!next.waiting);
        assert_eq!(next.wait_ms, None);
        assert!(d.waiting.is_empty());

        d.decode("claude", &start("two"));
        d.decode(
            "claude",
            &call("two", "later", "Read", json!({"file_path":"z.png"})),
        );
        assert!(!record(&d, "later").waiting);
    }

    #[test]
    fn a_call_that_ends_while_it_seemed_to_wait_keeps_its_whole_time() {
        // A command Claude Code found read-only ran beside the read, which ended first.
        let mut d = ToolDecoder::default();
        d.decode("claude", &start("msg"));
        d.decode(
            "claude",
            &call("msg", "list", "Bash", json!({"command":"ls"})),
        );
        d.decode(
            "claude",
            &call("msg", "look", "Read", json!({"file_path":"a.png"})),
        );
        assert!(record(&d, "look").waiting);
        d.decode("claude", &image("look"));
        let done = record(&d, "look");
        assert_eq!(done.status, "complete");
        assert!(!done.waiting);
        assert_eq!(done.wait_ms, None);
        assert!(d.waiting.is_empty());
    }

    #[test]
    fn a_background_launch_and_a_finished_sub_agent_hold_nothing_back() {
        let mut d = ToolDecoder::default();
        d.decode("claude", &start("msg"));
        d.decode(
            "claude",
            &call(
                "msg",
                "serve",
                "Bash",
                json!({"command":"npm run dev","run_in_background":true}),
            ),
        );
        d.decode(
            "claude",
            &call("msg", "look", "Read", json!({"file_path":"a.png"})),
        );
        assert!(record(&d, "look").waiting);
        d.decode(
            "claude",
            &json!({"type":"user","parent_tool_use_id":null,"message":{"content":[
                {"type":"tool_result","tool_use_id":"serve","content":"Command running in background","is_error":false}
            ]},"tool_use_result":{"backgroundTaskId":"task"}}),
        );
        assert!(record(&d, "serve").background);
        assert!(!record(&d, "look").waiting);

        // A command after a sub-agent waits for it, as Claude Code runs a command alone.
        d.decode("claude", &start("next"));
        d.decode(
            "claude",
            &call(
                "next",
                "helper",
                "Agent",
                json!({"description":"Look around","prompt":"p"}),
            ),
        );
        d.decode(
            "claude",
            &call("next", "build", "Bash", json!({"command":"cargo build"})),
        );
        assert!(record(&d, "build").waiting);
        d.decode(
            "claude",
            &json!({"type":"user","parent_tool_use_id":null,"message":{"content":[
                {"type":"tool_result","tool_use_id":"helper","content":"found it","is_error":false}
            ]},"tool_use_result":{"content":[{"type":"text","text":"found it"}]}}),
        );
        assert!(!record(&d, "build").waiting);
    }

    #[test]
    fn what_claude_code_runs_alone() {
        for name in [
            "Read",
            "Grep",
            "Glob",
            "WebSearch",
            "WebFetch",
            "Agent",
            "ToolSearch",
        ] {
            assert!(!runs_alone(name), "{name}");
        }
        for name in [
            "mcp__agent_studio__await_background_tasks",
            "mcp__agent_studio__chat_wait",
            "mcp__agent_studio__chat_read",
            "mcp__agent_studio__chat_accounts",
            "mcp__agent_studio__time_report",
        ] {
            assert!(!runs_alone(name), "{name}");
        }
        for name in [
            "Bash",
            "PowerShell",
            "Edit",
            "Write",
            "TaskCreate",
            "Skill",
            "mcp__agent_studio__chat_start",
            "mcp__agent_studio__send_files",
            "mcp__linear__save_issue",
        ] {
            assert!(runs_alone(name), "{name}");
        }
    }
}
