//! A standalone stream-json and sign-in fixture. Every action stays on stdin/stdout.
mod background;
mod delivery;
mod question;

use super::{record, send};
use crate::id;
use serde_json::{json, Value};
use std::{
    env,
    io::{self, BufRead, Write},
    process,
};

const CONFIG: &str = "CLAUDE_CONFIG_DIR";
const PLAN: &str = "# Review changes\n\n1. Inspect the saved draft.\n2. Verify the result.";

fn option<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|pair| pair[0] == name)
        .map(|pair| pair[1].as_str())
}

fn auth(action: &str) {
    match action {
        "status" => {
            let home = super::home();
            let profile = home.parent().unwrap();
            let org = env::var_os(CONFIG)
                .map(std::path::PathBuf::from)
                .filter(|config| {
                    profile.join(".studio-qa").is_file()
                        && config.starts_with(profile.join("profiles/claude"))
                })
                .and_then(|config| std::fs::read_to_string(config.join(".fixture-org")).ok())
                .unwrap_or_else(|| "df7d6408-5ea6-4299-92c1-5870eb8a2dc8".to_string());
            send(json!({"loggedIn":true,"email":"claude@example.invalid","orgId":org}));
        }
        "login" => {
            // Even local mode only writes the fake URL, and never opens a browser.
            let remote = env::var("BROWSER").ok().as_deref() == Some("true");
            record(CONFIG, json!({"method":"login","remote":remote}));
            println!(
                "Sign in at: https://login.example.invalid/authorize?code=true&state=test-state"
            );
            io::stdout().flush().unwrap();
            let mut line = String::new();
            io::stdin().read_line(&mut line).unwrap();
            if line.trim() == "test#test-state" {
                println!("Login successful.");
            } else {
                eprintln!("Login failed.");
                process::exit(1);
            }
        }
        _ => process::exit(2),
    }
}

#[derive(Clone)]
struct Session {
    session: String,
    mode: String,
    model: String,
    resumed: bool,
    orchard_fallback: bool,
    compact_tokens: Option<u64>,
    waiting: bool,
    workflow: Option<String>,
    approval: Option<String>,
    question: Option<String>,
}

impl Session {
    fn init(args: &[String]) -> Self {
        if super::terminal_login() {
            let settings: Value = serde_json::from_str(
                option(args, "--settings").expect("A delegated CLI must receive process settings"),
            )
            .unwrap();
            assert_eq!(settings["cleanupPeriodDays"], 3650);
        }
        let resume = option(args, "--resume");
        let session = option(args, "--session-id")
            .or(resume)
            .map(str::to_owned)
            .unwrap_or_else(id);
        let mode = option(args, "--permission-mode")
            .unwrap_or("bypassPermissions")
            .to_owned();
        let model = resolved(option(args, "--model").unwrap_or("opus"));
        Self {
            session,
            mode,
            model,
            resumed: resume.is_some(),
            orchard_fallback: option(args, "--fallback-model") == Some("sonnet,haiku"),
            compact_tokens: option(args, "--autocompact").and_then(|v| v.parse().ok()),
            waiting: false,
            workflow: None,
            approval: None,
            question: None,
        }
    }

    fn control(&mut self, value: &Value) {
        let request = &value["request"];
        let method = request["subtype"].as_str().unwrap_or("");
        let response = match method {
            "initialize" => json!({
                "models":[
                    {"value":"default","resolvedModel":"claude-opus-5","supportsFastMode":true},
                    {"value":"opus","resolvedModel":"claude-opus-5","supportsFastMode":true},
                    {"value":"sonnet","resolvedModel":"claude-sonnet-5","supportsFastMode":false},
                    {"value":"haiku","resolvedModel":"claude-haiku-5"},
                    {"value":"fable","resolvedModel":"claude-fable-5"}
                ],
                "commands":[{"name":"rewrite","description":"Test command","argumentHint":"notes"}],
                "fast_mode_state":"off"
            }),
            "get_context_usage" => {
                json!({"model":self.model,"rawMaxTokens":400000,"maxTokens":400000,
                "autoCompactThreshold":367000,"isAutoCompactEnabled":true,"autocompactSource":"experiment"})
            }
            "get_usage" => json!({"rate_limits":{
                "five_hour":{"utilization":14.5,"resets_at":"2030-01-01T00:00:00Z"},
                "seven_day":{"utilization":37,"resets_at":"2030-01-05T00:00:00Z"}
            }}),
            "set_max_thinking_tokens" => {
                record(
                    CONFIG,
                    json!({"method":"thinking","off":request["max_thinking_tokens"] == 0}),
                );
                json!({})
            }
            "set_model" => {
                self.model = resolved(request["model"].as_str().unwrap_or("opus"));
                json!({})
            }
            "mcp_status" => json!({"mcpServers":[]}),
            _ => json!({}),
        };
        send(
            json!({"type":"control_response","response":{"subtype":"success","request_id":value["request_id"],"response":response}}),
        );
        if method == "interrupt" && (self.waiting || self.approval.is_some()) {
            self.approval = None;
            self.waiting = false;
            send(
                json!({"type":"result","subtype":"error_during_execution","is_error":true,"num_turns":1,"result":""}),
            );
        }
    }

    fn assistant(&self, text: &str) {
        send(
            json!({"type":"assistant","parent_tool_use_id":null,"session_id":self.session,
            "message":{"role":"assistant","id":id(),"model":self.model,"content":[{"type":"text","text":text}],
                "usage":{"input_tokens":30,"output_tokens":4}}}),
        );
    }

    fn request_approval(&mut self) {
        let tool = id();
        let call = id();
        let input = json!({"plan":PLAN});
        self.approval = Some(call.clone());
        send(
            json!({"type":"assistant","session_id":self.session,"parent_tool_use_id":null,
            "message":{"role":"assistant","id":id(),"model":self.model,"content":[
                {"type":"tool_use","id":tool,"name":"ExitPlanMode","input":input}
            ]}}),
        );
        send(
            json!({"type":"control_request","request_id":call,"request":{
                "subtype":"can_use_tool","tool_name":"ExitPlanMode","tool_use_id":tool,"input":input
            }}),
        );
    }

    fn decision(&mut self, value: &Value) {
        if self.answer(value) {
            return;
        }
        let reply = &value["response"];
        if self.approval.is_none() || self.approval.as_deref() != reply["request_id"].as_str() {
            return;
        }
        self.approval = None;
        assert_eq!(reply["subtype"], "success");
        let answer = &reply["response"];
        match answer["behavior"].as_str() {
            Some("allow") => {
                assert_eq!(answer["updatedInput"], json!({"plan":PLAN}));
                assert_eq!(
                    answer["updatedPermissions"],
                    json!([{"type":"setMode","mode":"bypassPermissions","destination":"session"}])
                );
                self.mode = "bypassPermissions".to_owned();
                self.finish("Plan approved.");
            }
            Some("deny") => {
                assert!(answer["message"].as_str().is_some_and(|m| !m.is_empty()));
                assert!(answer.get("updatedPermissions").is_none());
                self.finish("What should change in the plan?");
            }
            _ => panic!("Expected a plan approval decision"),
        }
    }

    fn user(&mut self, value: &Value) {
        if value["shouldQuery"] == false {
            super::refused::context(value, &self.session);
            send(
                json!({"type":"result","subtype":"success","is_error":false,"num_turns":0,"result":""}),
            );
            return;
        }
        let input = &value["message"]["content"];
        let text = input
            .as_str()
            .or_else(|| input[0]["text"].as_str())
            .unwrap_or("");
        record(
            CONFIG,
            json!({"method":"user","session":self.session,"resumed":self.resumed,
            "orchardFallback":self.orchard_fallback,
            "compact":text.starts_with("/compact"),"compactTokens":self.compact_tokens,
            "model":self.model,"mode":self.mode,"receivedInitial":text.contains("CLI TEST MESSAGE 1"),
            "human":value["origin"]["kind"]=="human","steer":self.waiting}),
        );
        if text.starts_with("/compact") {
            send(json!({"type":"system","subtype":"status","status":"compacting"}));
            send(
                json!({"type":"system","subtype":"compact_boundary","uuid":id(),
                "compact_metadata":{"trigger":"manual","pre_tokens":90000,"post_tokens":5000}}),
            );
            send(
                json!({"type":"result","subtype":"success","is_error":false,"num_turns":0,"result":""}),
            );
            return;
        }
        if !self.waiting {
            send(
                json!({"type":"system","subtype":"init","session_id":self.session,
                "permissionMode":self.mode,"model":self.model,"parent_tool_use_id":null}),
            );
        }
        if value["uuid"].is_string() {
            let mut replay = value.clone();
            replay["isReplay"] = json!(true);
            send(replay);
        }
        if let Some(task) = self.workflow.take() {
            assert!(text.contains("Read the pending report"));
            send(
                json!({"type":"system","subtype":"task_updated","task_id":task,"patch":{"status":"completed"}}),
            );
            record(
                CONFIG,
                json!({"method":"workflow-complete","task":task,"process":process::id()}),
            );
            self.finish("Received the pending report.");
            return;
        }
        for tag in ["one", "two"] {
            if text.contains(&format!("paired delivery {tag}")) {
                return self.deliver(tag);
            }
        }
        if text.contains("[watch-review]") {
            self.clone().watch_review();
            return;
        }
        if text.contains("[parked-mail]") {
            self.finish("Waiting for the other session.");
            self.clone().incoming();
            return;
        }
        if text.contains("[background-handoff]") {
            let task = id();
            record(
                CONFIG,
                json!({"method":"workflow-start","task":task,"process":process::id()}),
            );
            send(
                json!({"type":"system","subtype":"task_started","task_type":"local_workflow","task_id":task,
                "description":"Review the report","is_backgrounded":true}),
            );
            self.workflow = Some(task);
            self.finish("Waiting for the background report.");
            return;
        }
        if text.contains("[hold]") {
            self.assistant("Waiting for input");
            self.waiting = true;
            return;
        }
        self.waiting = false;
        if text.contains("[writing-question]") {
            return self.write_questions(text.contains("[withdraw]"));
        }
        if self.mode == "plan" && text.contains("[approval]") {
            return self.request_approval();
        }
        self.finish("Claude answer");
    }

    // Only the private journey process watches this directory. The driver
    // releases each event after an observed transition on the real window.
    fn incoming(self) {
        let mailbox = id();
        let root = super::home().parent().unwrap().join("tmp");
        record(
            CONFIG,
            json!({"method":"armed","mailbox":mailbox,"session":self.session}),
        );
        std::thread::spawn(move || {
            let wait = |step: &str| {
                let path = root.join(format!("{mailbox}-{step}"));
                while !path.is_file() {
                    std::thread::sleep(std::time::Duration::from_millis(60));
                }
            };
            let peer = id();
            let report = id();
            wait("peer");
            record(
                CONFIG,
                json!({"method":"peer","session":self.session,"id":peer}),
            );
            send(json!({
                "type":"user","uuid":peer,"parent_tool_use_id":null,"session_id":self.session,
                "isReplay":true,"isSynthetic":true,"message":{"role":"user","content":"The parcel arrived."},
                "origin":{"kind":"peer","msg_id":id(),"name":"Parcel desk","body":"The parcel arrived."}
            }));
            self.assistant("Reading the note from the desk.");
            wait("answer");
            self.finish("The parcel is here.");
            wait("report");
            record(
                CONFIG,
                json!({"method":"report","session":self.session,"id":report}),
            );
            send(json!({
                "type":"assistant","uuid":report,"parent_tool_use_id":null,"session_id":self.session,
                "message":{"role":"assistant","id":id(),"model":self.model,
                    "content":[{"type":"text","text":"The new timetable is ready."}],
                    "usage":{"input_tokens":15,"output_tokens":3}}
            }));
            wait("finish");
            self.finish("The next train leaves tonight.");
        });
    }

    fn finish(&self, text: &str) {
        self.assistant(text);
        send(
            json!({"type":"result","subtype":"success","session_id":self.session,
            "is_error":false,"num_turns":1,"result":text,
            "usage":{"input_tokens":30,"output_tokens":4},"modelUsage":{(self.model.clone()):{"contextWindow":400000}},
            "total_cost_usd":0.001}),
        );
    }
}

fn resolved(alias: &str) -> String {
    if alias.starts_with("claude-") {
        alias.into()
    } else {
        format!("claude-{alias}-5")
    }
}

pub fn run(args: &[String]) {
    if args.first().is_some_and(|arg| arg == "auth") {
        return auth(&args[1]);
    }
    if !args.iter().any(|arg| arg == "stream-json") {
        process::exit(2);
    }
    let mut session = Session::init(args);
    for line in io::stdin().lock().lines() {
        let value: Value = serde_json::from_str(&line.unwrap()).unwrap();
        match value["type"].as_str() {
            Some("control_request") => session.control(&value),
            Some("control_response") => session.decision(&value),
            Some("user") => session.user(&value),
            _ => {}
        }
    }
}
