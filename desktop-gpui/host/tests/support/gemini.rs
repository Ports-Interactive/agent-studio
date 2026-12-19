//! Command-line diagnostics and Antigravity Agent Client Protocol fixture.
use super::{home, record_at, send};
use crate::id;
use serde_json::{json, Value};
use std::{
    env, fs,
    io::{self, BufRead},
    path::PathBuf,
    process,
};

mod resume;

pub fn run(args: &[String]) {
    if super::installed() || super::terminal_login() {
        assert!(env::var_os("AGY_CLI_FORCE_FILE_TOKEN_STORAGE").is_none());
    } else {
        assert_eq!(env::var("AGY_CLI_FORCE_FILE_TOKEN_STORAGE").unwrap(), "1");
    }
    assert_eq!(env::var("AGY_CLI_DISABLE_AUTO_UPDATE").unwrap(), "true");
    let relative = args
        .iter()
        .find_map(|a| a.strip_prefix("--app_data_dir=agent-studio/"));
    if relative == Some(".separation-check") {
        assert!(args.iter().any(|a| a == "--status"));
        eprintln!("Error: not signed in");
        process::exit(1);
    }
    let root = if let Some(profile) = relative {
        uuid::Uuid::parse_str(profile).unwrap();
        home().join(".gemini/agent-studio").join(profile)
    } else {
        home().join(".gemini")
    };
    fs::create_dir_all(&root).unwrap();
    if args.iter().any(|a| a == "login") && args.iter().any(|a| a == "--status") {
        println!("Signed in as gemini@example.invalid (Google OAuth).");
    } else if args.iter().any(|a| a == "usage") && args.iter().any(|a| a == "--json") {
        send(
            json!({"status":"SUCCESS","num_turns":0,"command":{"name":"usage","data":{"groups":[
                {"name":"Gemini Models","buckets":[
                    {"name":"Five hour","remaining_fraction":0.75,"reset_time":"2030-01-01T00:00:00Z"},
                    {"name":"Weekly","remaining_fraction":0.5,"reset_time":"2030-01-05T00:00:00Z"}
                ]}
            ]}}}),
        );
    } else if args.iter().any(|a| a == "models") {
        for (model, name) in [("neon", "Neon"), ("carbon", "Carbon")] {
            for effort in ["High", "Medium", "Low"] {
                println!(
                    "gemini-4-{model}-{}\tGemini 4 {name} ({effort})",
                    effort.to_lowercase()
                );
            }
        }
    } else if args.iter().any(|a| a == "acp") {
        let mut agent = Agent {
            root,
            session: id(),
            prompt: None,
        };
        for line in io::stdin().lock().lines() {
            agent.accept(serde_json::from_str(&line.unwrap()).unwrap());
        }
    } else {
        process::exit(2);
    }
}

fn answer(id: &Value, result: Value) {
    send(json!({"jsonrpc":"2.0","id":id,"result":result}));
}

struct Agent {
    root: PathBuf,
    session: String,
    prompt: Option<Value>,
}

impl Agent {
    fn finish(&mut self, reason: &str) {
        let Some(prompt) = self.prompt.take() else {
            return;
        };
        answer(
            &prompt,
            json!({"stopReason":reason,"usage":{"inputTokens":100,"outputTokens":20,
            "cachedReadTokens":50,"cachedWriteTokens":0,"thoughtTokens":5,"totalTokens":170}}),
        )
    }

    fn update(&self, update: Value) {
        send(
            json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":self.session,"update":update}}),
        );
    }

    fn text(&self, text: &str) {
        self.update(
            json!({"sessionUpdate":"agent_message_chunk","messageId":id(),
            "content":{"type":"text","text":text}}),
        );
    }

    // Antigravity writes a reviewable plan to a tool artifact. No file is
    // created by this fixture. An ordinary edit must never become a proposal.
    fn plan(&mut self) {
        let thought = id();
        for text in ["Review ", "the approach."] {
            self.update(
                json!({"sessionUpdate":"agent_thought_chunk","messageId":thought,
                "content":{"type":"text","text":text}}),
            );
        }
        self.text("Checking the outline.");
        for (phase, status, progress) in [
            ("tool_call", "in_progress", "in_progress"),
            ("tool_call_update", "completed", "completed"),
        ] {
            self.update(json!({"sessionUpdate":"plan","entries":[
                {"content":"Inspect the input","priority":"high","status":"completed"},
                {"content":"Write the outline","priority":"low","status":progress}
            ]}));
            self.update(json!({"sessionUpdate":phase,"toolCallId":"plan1",
            "name":"write_file","kind":"edit","status":status,"rawInput":{
                "ArtifactMetadata":{"RequestFeedback":true,"Summary":"Plan","UserFacing":true},
                "Content":"# Garden layout\n\n1. Measure the beds.\n2. Review the drawing.",
                "Path":r"C:\brain\implementation_plan.md"
            }}));
        }
        self.text("Review the plan.");
        self.finish("end_turn");
    }

    fn accept(&mut self, message: Value) {
        let rpc = &message["id"];
        let params = &message["params"];
        let method = message["method"].as_str().unwrap_or("");
        match method {
            "initialize" => answer(rpc, json!({"protocolVersion":1})),
            "session/new" | "session/resume" => {
                if super::installed() {
                    assert_eq!(params["mcpServers"], json!([]));
                }
                if method == "session/resume"
                    && super::terminal_login()
                    && resume::simulated(&self.root, rpc, params, &mut self.session)
                {
                    return;
                }
                if method == "session/resume" {
                    self.session = params["sessionId"].as_str().unwrap().to_owned();
                }
                record_at(
                    &self.root,
                    json!({"method":method,"session":self.session,"servers":params["mcpServers"].as_array().map(Vec::len)}),
                );
                answer(
                    rpc,
                    json!({"sessionId":self.session,"models":{"currentModelId":"gemini-4-neon-high"}}),
                );
                self.update(json!({"sessionUpdate":"usage_update","used":0,"size":1048576}));
            }
            "session/set_mode" | "session/set_model" => {
                if super::installed() && method == "session/set_mode" {
                    assert_eq!(params["modeId"], "plan");
                }
                assert_eq!(params["sessionId"], self.session);
                record_at(
                    &self.root,
                    json!({"method":method,"session":self.session,"mode":params["modeId"],"model":params["modelId"]}),
                );
                answer(rpc, json!({}));
            }
            "session/prompt" => {
                assert_eq!(params["sessionId"], self.session);
                let last = params["prompt"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .rev()
                    .find_map(|block| block["text"].as_str())
                    .unwrap_or("");
                let prior = params["prompt"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .rev()
                    .skip(1)
                    .any(|block| {
                        block["text"]
                            .as_str()
                            .is_some_and(|text| text.contains("CLI TEST MESSAGE 1"))
                    });
                let steer = self.prompt.is_some();
                record_at(
                    &self.root,
                    json!({"method":method,"session":self.session,"steer":steer,
                    "receivedPrior":prior,"receivedInitial":last.contains("CLI TEST MESSAGE 1")}),
                );
                if steer {
                    self.finish("end_turn");
                }
                self.prompt = Some(rpc.clone());
                if last.contains("[gemini-plan]") {
                    self.plan();
                } else if last.contains("[gemini-limit]") {
                    self.prompt = None;
                    send(json!({"jsonrpc":"2.0","id":rpc,"error":{"code":-32603,
                        "message":"You have exhausted your quota on this model."}}));
                } else if last.contains("[hold]") {
                    self.text("Waiting for input");
                } else if last.contains("[form]") {
                    send(
                        json!({"jsonrpc":"2.0","id":80,"method":"elicitation/create","params":{
                        "sessionId":self.session,"toolCallId":"q","mode":"form","message":"Choose a color",
                        "requestedSchema":{"type":"object","properties":{"color":{"type":"string","title":"Color",
                            "oneOf":[{"const":"1","title":"Red"},{"const":"2","title":"Blue"}]}},"required":["color"]}}}),
                    );
                } else {
                    self.text("Gemini answer");
                    self.finish("end_turn");
                }
            }
            "session/cancel" => {
                assert_eq!(params["sessionId"], self.session);
                record_at(
                    &self.root,
                    json!({"method": method, "session": self.session}),
                );
                self.finish("cancelled")
            }
            "" if rpc == 80 => {
                assert_eq!(message["result"]["action"], "accept");
                assert_eq!(message["result"]["content"]["color"], "2");
                record_at(
                    &self.root,
                    json!({"method":"accepted","session":self.session}),
                );
                self.text("Gemini answer");
                self.finish("end_turn");
            }
            _ => panic!("Unexpected ACP method {method}"),
        }
    }
}
