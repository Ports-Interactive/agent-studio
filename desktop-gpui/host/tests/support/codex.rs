//! A deterministic app-server used by process journeys. Only this test executable
//! recognizes the bracketed scenario names. Production commands pass unchanged.
use super::{record, send};
use crate::id;
use serde_json::{json, Value};
use std::io::{self, BufRead};

#[path = "artifact_revisions.rs"]
mod artifact_revisions;
#[path = "credits.rs"]
mod credits;

#[path = "limit_read.rs"]
mod limit_read;

#[path = "history.rs"]
mod history;

fn models(page: &Value) -> Value {
    if page.is_null() {
        json!({"data":[{
            "model":"fixture","displayName":"Fixture","isDefault":true,
            "defaultReasoningEffort":"medium",
            "serviceTiers":[{"id":"priority","description":"Fixture fast tier"}],
            "supportedReasoningEfforts":[
                {"reasoningEffort":"low"},{"reasoningEffort":"medium"},
                {"reasoningEffort":"high"},{"reasoningEffort":"persistent","description":"Stay active"}
            ]
        }],"nextCursor":"next"})
    } else {
        assert_eq!(page, "next");
        json!({"data":[{"model":"fixture-2","displayName":"Next page"}]})
    }
}

#[path = "../../../src/workspace/balancing/qa/peer.rs"]
mod balance_peer;

fn limits() -> Value {
    if let Some(value) = credits::limits() {
        return value;
    }
    if let Some(value) = balance_peer::limits() {
        return value;
    }
    json!({"rateLimits":{
        "primary":{"windowDurationMins":300,"usedPercent":42,"resetsAt":2100000000_u64},
        "secondary":{"windowDurationMins":10080,"usedPercent":24,"resetsAt":2100100000_u64},
        "credits":{"balance":"31.75","hasCredits":true,"unlimited":false}
    }})
}

struct Server {
    thread: String,
    turn: String,
    catalog: bool,
    goal: Value,
    sleeping: Option<String>,
    rejected: bool,
}

impl Server {
    fn update(&self, method: &str, mut params: Value) {
        params["threadId"] = json!(self.thread);
        params["turnId"] = json!(self.turn);
        send(json!({"method":method,"params":params}));
    }

    fn message(&self, text: &str, phase: &str) {
        let item = id();
        self.update(
            "item/started",
            json!({
                "item":{"id":item,"type":"agentMessage","phase":phase,"text":""}
            }),
        );
        self.update(
            "item/agentMessage/delta",
            json!({"itemId":item,"delta":text}),
        );
        self.update(
            "item/completed",
            json!({
                "item":{"type":"agentMessage","id":item,"phase":phase,"text":text}
            }),
        );
    }

    fn end(&self, status: &str) {
        self.update(
            "turn/completed",
            json!({"turn":{"id":self.turn,"status":status}}),
        );
    }

    fn finish(&self) {
        self.message("Codex answer", "final_answer");
        self.end("completed");
    }

    fn ask(&self, key: &str, method: &str, mut params: Value) {
        params["threadId"] = json!(self.thread);
        params["turnId"] = json!(self.turn);
        send(json!({"id":key,"method":method,"params":params}));
    }

    fn dynamic(&self, key: &str, tool: &str, arguments: Value) {
        let namespace = (!matches!(tool, "visualize" | "send_files")).then_some("agent_studio");
        self.ask(
            key,
            "item/tool/call",
            json!({
                "namespace":namespace,"tool":tool,"arguments":arguments,"callId":id(),
            }),
        );
    }

    fn proposed_plan(&self, complete: bool) {
        let item = id();
        self.update(
            "item/started",
            json!({"item":{"type":"plan","id":item,"text":""}}),
        );
        for delta in ["# Review changes\n\n", "1. Inspect the draft."] {
            self.update("item/plan/delta", json!({"itemId":item,"delta":delta}));
        }
        if complete {
            // Exercise replacement by the full proposal, including changed
            // text in the middle of what was already streamed.
            self.update(
                "item/completed",
                json!({"item":{"type":"plan","id":item,
                "text":"# Review changes\n\n1. Inspect the saved draft.\n2. Verify the result."}}),
            );
        }
        self.end("completed");
    }

    fn sleep(&mut self) {
        let rest = id();
        self.update(
            "item/started",
            json!({"item":{"id":rest,"type":"sleep","durationMs":43200000}}),
        );
        self.sleeping = Some(rest);
    }

    fn scenario(&self, input: &Value, planning: bool) {
        let latest = input
            .as_array()
            .unwrap()
            .iter()
            .rev()
            .find_map(|v| v["text"].as_str())
            .unwrap_or_default();
        if artifact_revisions::begin(self, latest) {
            return;
        }
        if latest.contains("[persistent-wake]") {
            self.message("The report has started.", "commentary");
            self.dynamic(
                "next",
                "update_up_next",
                json!({
                    "status":"I will check the next report.",
                    "history_summary":"Started the first report."
                }),
            );
        } else if latest.contains("[reroute-reply]") {
            self.update(
                "model/rerouted",
                json!({"fromModel":"fixture","toModel":"gpt-fixture-alternative","reason":"capacity"}),
            );
            self.message("Checking the earlier connection.", "commentary");
        } else if latest.contains("[quiet-turn]") {
            // Remain quiet until the first steer or interrupt.
        } else if latest.contains("[hold]") {
            self.message("Waiting for input", "commentary");
        } else if latest.contains("[schema-ok]") {
            self.message(
                r#"{"answer":"[a](https://example.invalid) <!-- files:test -->","count":3}"#,
                "final_answer",
            );
            self.end("completed");
        } else if latest.contains("[schema-fail]") {
            self.message(
                "~~~html example\n<!doctype html><title>Invalid</title>\n~~~",
                "final_answer",
            );
            self.end("completed");
        } else if latest.contains("[sidebar-progress]") {
            self.message("Checking the timetable", "commentary");
            self.update(
                "turn/plan/updated",
                json!({"explanation":"Confirm the departure.",
                "plan":[{"step":"Read the timetable","status":"completed"},
                    {"step":"Check transfers","status":"inProgress"},
                    {"step":"Post the route","status":"pending"}]}),
            );
            self.update(
                "item/started",
                json!({"item":{"id":id(),"type":"contextCompaction"}}),
            );
        } else if latest.contains("[route-patches]") {
            let lines = (0..8192)
                .map(|n| format!("export const route{n} = {n};\n"))
                .collect::<String>();
            let mut changes = vec![
                json!({"path":"src/00-routes.ts","kind":{"type":"add"},"diff":lines}),
                json!({"path":"demo/.codex/memories/rail/departure.md","kind":{"type":"update"},
                    "diff":"@@ -13 +13 @@\n-08:30 via the coast\n+08:45 via the mountains\n"}),
            ];
            for n in 1..=6 {
                changes.push(
                    json!({"path":format!("src/{n:02}-departure.ts"),"kind":{"type":"update"},
                    "diff":"@@ -40 +40 @@\n-const delay = 15;\n+const delay = 0;\n"}),
                );
            }
            self.update(
                "item/completed",
                json!({"item":{"id":id(),"type":"fileChange",
                "status":"completed","changes":changes}}),
            );
            self.message(
                "The timetable and saved notes are up to date.",
                "final_answer",
            );
            self.end("completed");
        } else if latest.contains("[history]") {
            let command = id();
            self.update(
                "item/started",
                json!({"item":{"id":command,
                "type":"commandExecution","command":"npm test","status":"inProgress"}}),
            );
            self.update(
                "item/commandExecution/outputDelta",
                json!({"itemId":command,
                "delta":"Checking rail connections\n"}),
            );
            self.update("item/completed",json!({"item":{"id":command,
                "type":"commandExecution","command":"npm test","status":"completed",
                "exitCode":0,"durationMs":634,
                "aggregatedOutput":"Checking rail connections\nDeparture 08:45 · São Paulo\nAll routes confirmed."}}));
            self.update("turn/plan/updated",json!({"explanation":"Confirm the departure.",
                "plan":[{"step":"Read the timetable","status":"completed"},{"step":"Check transfers","status":"completed"}]}));
            self.update("item/completed",json!({"item":{"id":id(),"type":"fileChange",
                "status":"completed","changes":[{"path":"src/timetable.ts","kind":{"type":"update"},
                "diff":"@@ -1 +1 @@\n-export const train = '08:30';\n+export const train = '08:45';\n"}]}}));
            self.message("Departure moved to **08:45**.", "final_answer");
            self.end("completed");
        } else if latest.contains("[delegation]") {
            let child = id();
            self.update("item/completed", json!({"item":{"id":id(),
                "type":"collabAgentToolCall","tool":"spawnAgent","senderThreadId":self.thread,
                "receiverThreadIds":[child],"status":"completed","model":"gpt-5.4",
                "prompt":"Check the new timetable.","agentsStates":{(child.clone()):{"status":"running"}}}}));
            self.update(
                "item/completed",
                json!({"item":{"id":id(),
                "type":"collabAgentToolCall","tool":"wait","receiverThreadIds":[child],
                "status":"completed","agentsStates":{(child.clone()):{"status":"completed",
                "message":"The new train leaves at 08:45. All transfers are available."}}}}),
            );
            self.message("The route is confirmed.", "final_answer");
            self.end("completed");
        } else if latest.contains("[prose]") {
            self.message(
                "### Check the profile\n\nA **local** test with [the guide](https://example.invalid/guide).\n\n| Name | State |\n| --- | --- |\n| Atlas | Ready |\n\n```powershell\n$city = 'São Paulo'\nWrite-Output $city\n```\n\nKeep `Atlas` selected.",
                "final_answer",
            );
            self.end("completed");
        } else if latest.contains("[credit-account]") && credits::change_login() {
            let counts = json!({"inputTokens":1500, "cachedInputTokens":250,
                "outputTokens":125,"reasoningOutputTokens":75,"totalTokens":1625});
            self.update(
                "thread/tokenUsage/updated",
                json!({"tokenUsage":{
                "total":counts,"last":counts,"modelContextWindow":32000}}),
            );
            credits::unrelated(&self.thread, &self.turn);
            self.finish();
        } else if latest.contains("[usage-live]") {
            let mut params = limits();
            params["rateLimits"]["limitId"] = json!("codex");
            params["rateLimits"]["primary"]["usedPercent"] = json!(43);
            self.update("account/rateLimits/updated", params);
            self.finish();
        } else if latest.contains("[limit]") {
            let error = json!({
                "message":"You've hit your usage limit. Try again at Dec 24, 2099 3:05 PM.",
                "codexErrorInfo":"usageLimitExceeded", "additionalDetails":null
            });
            self.update(
                "error",
                json!({"turnId":self.turn,"willRetry":false,"error":error}),
            );
            self.update(
                "turn/completed",
                json!({"turn":{"id":self.turn,"status":"failed","error":error}}),
            );
        } else if latest.contains("[failure]") {
            self.end("failed");
        } else if planning && latest.contains("[plan]") {
            self.proposed_plan(true);
        } else if planning && latest.contains("[partial-plan]") {
            self.proposed_plan(false);
        } else if latest.contains("[file-edits]") {
            self.update("item/completed", history::edit());
            self.finish();
        } else if latest.contains("[async-questions]") {
            let item = json!({"item":{"type":"agentMessage","id":"cities","text":"Which route?",
            "phase":"final_answer","delivery":"async","questions":[
                {"title":"Which region?","options":["Europe","Refuse"]},
                {"title":"Which city?"}
            ]}});
            self.update("item/started", item.clone());
            self.update("item/completed", item);
            self.message("Checking the weather while you choose.", "commentary");
        } else if latest.contains("[question]") {
            self.ask("question","item/tool/requestUserInput",json!({"questions":[{
                "id":"paint","header":"Color","question":"Choose one",
                "options":[{"label":"Blue","description":"First"},{"label":"Green","description":"Second"}],
                "multiSelect":false
            }]}));
        } else if latest.contains("[page-request]") {
            self.ask(
                "page-request",
                "mcpServer/elicitation/request",
                json!({
                    "mode":"url","serverName":"fixture","message":"Approve the route",
                    "url":"https://request.invalid/route?check=fixture-page",
                    "elicitationId":"private-route"
                }),
            );
        } else if latest.contains("[form]") {
            self.ask("form","mcpServer/elicitation/request",json!({
                "mode":"form","serverName":"fixture","message":"Enter a project",
                "requestedSchema":{"type":"object","properties":{"project":{"type":"string"}},"required":["project"]}
            }));
        } else if latest.contains("[visual]") {
            self.dynamic(
                "version-one",
                "visualize",
                json!({
                    "id":"sample","title":"Color","html":"<p>Preparing</p>"
                }),
            );
        } else if latest.contains("[artifact]") {
            let path = super::home().join(format!("{}.html", id()));
            std::fs::write(&path, super::pages::PAGE).unwrap();
            self.dynamic(
                "published",
                "show_artifact",
                json!({
                    "id":"atlas","title":"Atlas","path":path,
                }),
            );
        } else if latest.contains("[screen]") {
            self.dynamic("screen", "save_screen", super::pages::screen());
        } else if latest.contains("[gallery]") {
            self.dynamic("gallery", "send_files", super::pages::gallery());
        } else if latest.contains("[captions]") {
            self.dynamic("iris", "send_files", super::pages::tile("iris", 0));
        } else if latest.contains("[model-formats]") {
            let base = super::home().join("models");
            let files = ["Painted.glb", "Print.stl", "Spire.fbx"].map(|path| base.join(path));
            self.dynamic(
                "meshes",
                "send_files",
                json!({"id":"meshes","files":files,"caption":"The same pyramid in three formats"}),
            );
        } else if latest.contains("[media]") {
            let base = super::home().join("media");
            let files = ["Slide.gltf", "Harbour.webm", "Morning.wav", "Evening.wav"]
                .map(|path| base.join(path));
            self.dynamic(
                "tracks",
                "send_files",
                json!({"id":"tracks","files":files,"caption":"At the harbour"}),
            );
        } else if latest.contains("[workbook]") {
            self.dynamic("trail", "send_files", super::pages::batch());
        } else if latest.contains("[files]") {
            self.dynamic("files", "send_files", super::pages::files(false));
        } else if latest.contains("[compare]") {
            self.dynamic("pair", "compare_files", super::pages::files(true));
        } else if latest.contains("[models]") {
            self.dynamic("models", "compare_files", super::pages::models());
        } else if latest.contains("[Workflow update]\n") {
            self.dynamic("coord-update", "dynamic_state", json!({}));
        } else if latest.contains("Prepare an itinerary by train") {
            // The assignment repeats the parent's goal, including its tag.
            // Only the coordinator can call dynamic tools.
            self.finish();
        } else if latest.contains("[orchestrate]") {
            self.dynamic(
                "coord-plan",
                "dynamic_plan",
                json!({
                    "tasks":[{"id":"note","title":"Write a route summary"}]
                }),
            );
        } else if latest.contains("[workflow-assignment]") {
            let (key, tool, args) = super::workflow::first();
            self.dynamic(key, tool, args);
        } else if latest.contains("[workflow]") {
            self.ask(
                "workflow",
                "item/tool/call",
                json!({
                    "namespace":"agent_studio","tool":"workflow_list","arguments":{},"callId":id()
                }),
            );
        } else {
            self.finish();
        }
    }

    fn respond(&mut self, message: Value) {
        let rpc = &message["id"];
        let params = &message["params"];
        if rpc.is_null() {
            return;
        }
        let answer = |value: Value| send(json!({"id":rpc,"result":value}));
        let method = message["method"].as_str().unwrap_or_default();
        match method {
            "initialize" => answer(json!({"userAgent":"codex-cli/1.2.3"})),
            "thread/list" | "thread/read" | "thread/turns/list" => {
                answer(history::response(method, params));
            }
            "model/list" => answer(models(&params["cursor"])),
            "config/read" => answer(json!({
                "config":{"model":"fixture","model_reasoning_effort":"medium","project_doc_max_bytes":65536}
            })),
            "account/workspaceMessages/read" => answer(credits::notices()),
            "account/usage/read" => {
                answer(credits::thread_usage(&self.thread).unwrap_or_else(|| json!({})))
            }
            "account/rateLimitResetCredit/consume" => answer(credits::consume(params)),
            "account/rateLimits/read" if credits::unavailable() => {
                send(
                    json!({"id":rpc,"error":{"code":-32603,"message":"Synthetic quota unavailable."}}),
                );
            }
            "account/rateLimits/read" => {
                if super::metadata::enabled() {
                    record(
                        "CODEX_HOME",
                        json!({"method":method,
                            "guidance":super::metadata::private_guidance(&params.to_string()),
                            "schema":params.to_string().contains("additionalProperties")
                        }),
                    );
                }
                answer(limit_read::read().unwrap_or_else(limits));
            }
            "account/login/start" => {
                let login = id();
                match params["type"].as_str().unwrap() {
                    "chatgptDeviceCode" => {
                        answer(json!({"type":"chatgptDeviceCode","loginId":login,
                            "verificationUrl":"https://login.example.invalid/device","userCode":"TEST-12345"}));
                        // A stale browser completion must never sign in a different account.
                        send(
                            json!({"method":"account/login/completed","params":{"loginId":id(),"success":false}}),
                        );
                        send(
                            json!({"method":"account/login/completed","params":{"loginId":login,"success":true,"error":null}}),
                        );
                    }
                    "chatgpt" => answer(json!({"type":"chatgpt","loginId":login,
                        "authUrl":"https://login.example.invalid/authorize"})),
                    _ => panic!("unexpected sign-in type"),
                }
            }
            "account/read" => answer(
                json!({"account":{"type":"chatgpt","planType":"plus","email":"qa@example.invalid"}}),
            ),
            "skills/list" if self.catalog => {
                let path = super::home().join(".agents/skills/map-route/SKILL.md");
                answer(
                    json!({"data":[{"cwd":params["cwds"][0],"errors":[],"skills":[
                        {"name":"map-route","description":"Plot an itinerary","enabled":true,"path":path,"scope":"user"},
                        {"name":"disabled-route","description":"Unavailable","enabled":false,"path":path.with_file_name("off"),"scope":"user"}
                    ]}]}),
                )
            }
            "app/list" if self.catalog => answer(json!({"data":[
                {"name":"Travel Maps","id":"travel-maps","isEnabled":true,"isAccessible":true},
                {"name":"Travel Disabled","id":"off","isEnabled":false,"isAccessible":true}
            ], "nextCursor":null})),
            "fuzzyFileSearch" if self.catalog => {
                let root = &params["roots"][0];
                answer(json!({"files":[
                    {"root":root,"path":"routes/May trip.md","match_type":"file"},
                    {"root":root,"path":"../outside.md","match_type":"file"},
                    {"root":root,"path":"routes","match_type":"directory"}
                ]}))
            }
            "mcpServerStatus/list" if retirements() => answer(
                json!({"data":[{"name":"docs","authStatus":"notLoggedIn"}],"nextCursor":null}),
            ),
            "mcpServer/oauth/login" if retirements() => {
                assert_eq!(params["name"], "docs");
                record("CODEX_HOME", json!({"method":method}));
                answer(json!({"authorizationUrl":"https://example.invalid/authorize"}))
            }
            "config/mcpServer/reload" if super::terminal_login() => {
                record("CODEX_HOME", json!({"method":method}));
                answer(json!({}))
            }
            "hooks/list" | "plugin/list" | "skills/list" | "mcpServerStatus/list" | "app/list" => {
                answer(json!({"data":[],"plugins":[],"marketplaces":[],"nextCursor":null}))
            }
            "thread/start" | "thread/resume" | "thread/fork" => {
                if super::installed() {
                    assert_eq!(params["approvalPolicy"], "never");
                    assert_eq!(params["sandbox"], "read-only");
                    if method == "thread/start" {
                        assert_eq!(params["dynamicTools"], json!([]));
                    }
                }
                if method == "thread/resume" {
                    self.thread = params["threadId"].as_str().unwrap().into();
                }
                record(
                    "CODEX_HOME",
                    json!({
                        "method":method,"threadId":self.thread,"from":params["threadId"],"lastTurnId":params["lastTurnId"],
                        "compactTokens":std::env::args().find_map(|arg| arg.strip_prefix("model_auto_compact_token_limit=").and_then(|n|n.parse::<u64>().ok())),
                        "workspaceGuidance":params["developerInstructions"].as_str().is_some_and(|s|s.contains("Shared orchard guidance"))
                    }),
                );
                answer(
                    json!({"thread":{"id":self.thread},"model":"fixture","reasoningEffort":"medium"}),
                );
            }
            "thread/goal/get" => answer(json!({"goal":self.goal})),
            "thread/goal/set" if self.catalog => {
                assert_eq!(params["origin"], "user");
                assert_eq!(params["threadId"], self.thread);
                record(
                    "CODEX_HOME",
                    json!({"method":method,"threadId":self.thread,"status":params["status"],"objective":params["objective"]}),
                );
                let objective = params["objective"].as_str().unwrap_or_default();
                if objective.starts_with("[goal-denied]") {
                    send(
                        json!({"id":rpc,"error":{"code":-32600,"message":"Goals unavailable on this account"}}),
                    );
                    return;
                }
                if params["objective"].is_string() {
                    self.goal = json!({
                        "threadId":self.thread,"objective":params["objective"],"status":"active",
                        "tokenBudget":params["tokenBudget"],"tokensUsed":0,"timeUsedSeconds":0,"createdAt":1,"updatedAt":1
                    });
                } else {
                    self.goal["status"] = params["status"].clone();
                }
                answer(json!({"goal":self.goal}));
                if self.goal["status"] == "active" {
                    self.turn = id();
                    self.update("turn/started", json!({"turn":{"id":self.turn}}));
                    if objective.starts_with("[goal-stop]") || objective.starts_with("[goal-late]")
                    {
                        self.message("Checking the connection.", "commentary");
                        return;
                    }
                    if objective.starts_with("[goal-blocked]") {
                        self.message("The connection needs attention.", "final_answer");
                        self.goal["updatedAt"] = json!(2);
                        self.goal["status"] = json!("blocked");
                        self.goal["tokenBudget"] = json!(12500);
                        self.goal["tokensUsed"] = json!(2234);
                        self.update("thread/goal/updated", json!({"goal":self.goal}));
                        self.end("completed");
                        return;
                    }
                    self.message("Itinerary ready.", "final_answer");
                    self.goal["updatedAt"] = json!(2);
                    self.goal["status"] = json!("complete");
                    self.goal["tokensUsed"] = json!(1820);
                    self.update("thread/goal/updated", json!({"goal":self.goal}));
                    self.end("completed");
                }
            }
            "thread/goal/clear" if self.catalog => {
                assert_eq!(params["origin"], "user");
                assert_eq!(params["threadId"], self.thread);
                record(
                    "CODEX_HOME",
                    json!({"method":method,"threadId":self.thread}),
                );
                self.goal = Value::Null;
                answer(json!({"cleared":true}));
                self.update("thread/goal/cleared", json!({}));
            }
            "review/start" if self.catalog => {
                assert_eq!(params["delivery"], "inline");
                record(
                    "CODEX_HOME",
                    json!({"method":method,"threadId":self.thread,"target":params["target"],"delivery":params["delivery"]}),
                );
                if params["target"]["instructions"] == "[review-denied]" {
                    let reason = "Cannot open this review";
                    record(
                        "CODEX_HOME",
                        json!({"method":"review/refused","threadId":self.thread,"message":reason}),
                    );
                    send(json!({"id":rpc,"error":{"code":-32600,"message":reason}}));
                    return;
                }
                assert_eq!(params["threadId"], self.thread);
                self.turn = id();
                answer(json!({"turn":{"id":self.turn},"reviewThreadId":self.thread}));
                self.update("turn/started", json!({"turn":{"id":self.turn}}));
                self.update(
                    "item/started",
                    json!({"item":{"id":id(),"type":"enteredReviewMode","review":"Route changes"}}),
                );
                self.update("item/completed",json!({"item":{"id":id(),"type":"exitedReviewMode","review":"All routes checked."}}));
                self.end("completed");
            }
            "thread/compact/start" => {
                record(
                    "CODEX_HOME",
                    json!({"method":method,"threadId":self.thread}),
                );
                assert_eq!(params["threadId"], self.thread);
                self.turn = id();
                answer(json!({}));
                self.update("turn/started", json!({"turn":{"id":self.turn}}));
                let item = json!({"id":id(),"type":"contextCompaction"});
                self.update("item/started", json!({"item":item}));
                self.update("item/completed", json!({"item":item}));
                self.update("thread/compacted", json!({}));
                self.end("completed");
            }
            "turn/start" => {
                assert_eq!(params["threadId"], self.thread);
                self.turn = id();
                let input = &params["input"];
                record(
                    "CODEX_HOME",
                    json!({
                        "method":method,"threadId":self.thread,"turnId":self.turn,"effort":params["effort"],
                        "speed":params["serviceTierForTurn"],"mode":params["collaborationMode"]["mode"],
                        "model":params["collaborationMode"]["settings"]["model"],
                        "collaborationEffort":params["collaborationMode"]["settings"]["reasoning_effort"],
                        "inputCount":input.as_array().map(Vec::len),
                        "testSchema":params["outputSchema"]["type"]=="object" && params["outputSchema"]["properties"]["answer"]["type"]=="string",
                        "chatGuidance":input.to_string().contains("Orchard rules"),
                        "receivedInitial":input.to_string().contains("CLI TEST MESSAGE 1")
                    }),
                );
                answer(json!({"turn":{"id":self.turn}}));
                self.update("turn/started", json!({"turn":{"id":self.turn}}));
                self.scenario(input, params["collaborationMode"]["mode"] == "plan");
            }
            "turn/steer" => {
                assert_eq!(params["expectedTurnId"], self.turn);
                if let Some(body) = params["input"][0]["text"]
                    .as_str()
                    .and_then(|s| s.strip_prefix("<send_user_message_question_reply>\n"))
                    .and_then(|s| s.strip_suffix("\n</send_user_message_question_reply>"))
                {
                    assert_eq!(params["threadId"], self.thread);
                    let answers: Value = serde_json::from_str(body).unwrap();
                    let refused = answers[0]["answer"] == "Refuse";
                    record(
                        "CODEX_HOME",
                        json!({"method":"question/steer","threadId":self.thread,
                        "turnId":self.turn,"answers":answers,"refused":refused}),
                    );
                    if refused {
                        send(
                            json!({"id":rpc,"error":{"code":-32600,"message":"This question is still open"}}),
                        );
                    } else {
                        answer(json!({"turnId":self.turn}));
                        self.finish();
                    }
                    return;
                }
                if let Some(rest) = self.sleeping.as_ref() {
                    assert_eq!(params["threadId"], self.thread);
                    let images = params["input"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter(|v| {
                            v["type"] == "image"
                                && v["url"]
                                    .as_str()
                                    .is_some_and(|url| url.starts_with("data:image/png;base64,"))
                        })
                        .count();
                    record(
                        "CODEX_HOME",
                        json!({"method":method,"threadId":self.thread,
                        "turnId":self.turn,"images":images,"accepted":self.rejected}),
                    );
                    if !self.rejected {
                        self.rejected = true;
                        send(
                            json!({"id":rpc,"error":{"code":-32600,"message":"The turn takes no input now"}}),
                        );
                        return;
                    }
                    answer(json!({"turnId":self.turn}));
                    self.update(
                        "item/completed",
                        json!({"item":{"id":rest,"type":"sleep",
                        "durationMs":43200000,"startedAtMs":1000,"completedAtMs":4000}}),
                    );
                    self.sleeping = None;
                    // A steer becomes a userMessage in Codex. That event
                    // invalidates the preceding action for the next sleep.
                    self.update(
                        "item/completed",
                        json!({"item":{
                            "id":id(),"type":"userMessage","content":params["input"]
                        }}),
                    );
                    if images > 0 {
                        self.message("Received the image.", "commentary");
                        self.sleep();
                    } else {
                        self.finish();
                    }
                    return;
                }
                answer(json!({"turnId":self.turn}));
                if params["input"][0]["text"] != "Keep collecting reports" {
                    self.finish();
                }
            }
            "turn/interrupt" => {
                assert_eq!(params["turnId"], self.turn);
                answer(json!({}));
                if self.goal["status"] == "active"
                    && self.goal["objective"]
                        .as_str()
                        .is_some_and(|objective| objective.starts_with("[goal-stop]"))
                {
                    self.goal["status"] = "paused".into();
                    self.goal["tokensUsed"] = json!(320);
                    self.goal["updatedAt"] = json!(2);
                    self.update("thread/goal/updated", json!({"goal":self.goal}));
                }
                self.end("interrupted");
            }
            "" => {
                let result = &message["result"];
                match rpc.as_str().unwrap() {
                    step if step.starts_with("studio-artifacts-") => {
                        artifact_revisions::resume(self, step, result);
                        return;
                    }
                    "next" => {
                        assert_eq!(result["success"], true);
                        self.rejected = false;
                        self.update("item/completed",json!({"item":{"type":"dynamicToolCall",
                            "id":"next","tool":"update_up_next","status":"completed","success":true,
                            "arguments":{"status":"I will check the next report.","history_summary":"Started the first report."}
                        }}));
                        self.sleep();
                        return;
                    }
                    "question" => {
                        assert_eq!(result["answers"]["paint"]["answers"], json!(["Blue"]))
                    }
                    "page-request" => {
                        assert!(result["content"].is_null());
                        record(
                            "CODEX_HOME",
                            json!({"method":"page/decision","threadId":self.thread,
                            "turnId":self.turn,"action":result["action"]}),
                        );
                    }
                    "form" => {
                        assert_eq!(result["action"], "accept");
                        assert_eq!(result["content"]["project"], "Horizon");
                    }
                    "version-one" => {
                        assert_eq!(result["success"], true);
                        self.dynamic(
                            "version-two",
                            "visualize",
                            json!({
                                "id":"sample","title":"Color","html":super::pages::VISUAL
                            }),
                        );
                        return;
                    }
                    key @ ("iris" | "peach") if result["success"] == true => {
                        let (id, number) = if key == "iris" {
                            ("peach", 1)
                        } else {
                            ("jade", 2)
                        };
                        self.dynamic(id, "send_files", super::pages::tile(id, number));
                        return;
                    }
                    key @ ("version-two" | "published" | "screen" | "files" | "pair" | "models"
                    | "tracks" | "meshes" | "gallery" | "iris" | "peach" | "jade"
                    | "trail") => {
                        if result["success"] != true {
                            self.message(
                                result["contentItems"][0]["text"]
                                    .as_str()
                                    .unwrap_or("Tool failed"),
                                "commentary",
                            );
                            self.end("failed");
                            return;
                        }
                        let marker = match key {
                            "version-two" => "<!-- visualize:sample -->",
                            "published" => "<!-- artifact:atlas -->",
                            "files" => "<!-- files:sample -->",
                            "tracks" => "<!-- files:tracks -->",
                            "meshes" => "<!-- files:meshes -->",
                            "trail" => "<!-- files:trail -->",
                            "gallery" => "<!-- files:landscapes -->",
                            "jade" => {
                                "<!-- files:iris -->\n\n<!-- files:peach -->\n\n<!-- files:jade -->"
                            }
                            "pair" => "<!-- files:pair -->",
                            "models" => "<!-- files:models -->",
                            _ => "Screen saved.",
                        };
                        self.message(&format!("Ready.\n\n{marker}"), "final_answer");
                        self.end("completed");
                        return;
                    }
                    step if step.starts_with("library-") => {
                        let text = result["contentItems"][0]["text"].as_str().unwrap_or("");
                        if result["success"] != true {
                            self.message(text, "commentary");
                            self.end("failed");
                        } else if let Some((key, tool, args)) = super::workflow::next(step, text) {
                            self.dynamic(key, tool, args);
                        } else {
                            self.message("Museum: Today. Train route saved.", "final_answer");
                            self.end("completed");
                        }
                        return;
                    }
                    step if step.starts_with("coord-") => {
                        let text = result["contentItems"][0]["text"].as_str().unwrap_or("");
                        if result["success"] != true {
                            self.message(text, "commentary");
                            self.end("failed");
                            return;
                        }
                        match step {
                            "coord-plan" => self.dynamic(
                                "coord-note",
                                "dynamic_note",
                                json!({
                                    "title":"Itinerary","text":"Prefer public transport."
                                }),
                            ),
                            "coord-note" => self.dynamic(
                                "coord-ask",
                                "dynamic_ask",
                                json!({
                                    "questions":[{"id":"route","question":"Travel by train?",
                                        "options":[{"label":"Train"},{"label":"Bus"}]}]
                                }),
                            ),
                            "coord-update" => {
                                let state: Value = serde_json::from_str(text).unwrap();
                                assert_eq!(state["notes"][0]["title"], "Itinerary");
                                if state["questions"][0]["status"] == "answered" {
                                    if state["agents"].as_array().unwrap().is_empty() {
                                        self.dynamic(
                                            "coord-spawn",
                                            "dynamic_spawn",
                                            json!({
                                                "title":"Transit","taskId":"note",
                                                "task":"Prepare an itinerary by train",
                                                "agent":{"provider":"codex"}
                                            }),
                                        );
                                    } else if state["agents"][0]["status"] == "done" {
                                        self.dynamic(
                                            "coord-done",
                                            "dynamic_complete",
                                            json!({"summary":"Train route saved"}),
                                        );
                                    } else {
                                        self.finish();
                                    }
                                } else {
                                    self.finish();
                                }
                            }
                            "coord-ask" | "coord-spawn" | "coord-done" => self.finish(),
                            _ => panic!("Unexpected dynamic step {step}"),
                        }
                        return;
                    }
                    "workflow" => assert_eq!(result["success"], true),
                    unexpected => panic!("Unexpected response {unexpected}"),
                }
                self.finish();
            }
            _ => answer(json!({})),
        }
    }
}

fn retirements() -> bool {
    super::home()
        .parent()
        .unwrap()
        .join(".fixture-retirements")
        .is_file()
}

pub fn run() {
    let mut server = Server {
        thread: id(),
        turn: String::new(),
        catalog: super::home()
            .parent()
            .unwrap()
            .join(".fixture-catalog")
            .is_file(),
        goal: Value::Null,
        sleeping: None,
        rejected: false,
    };
    for line in io::stdin().lock().lines() {
        server.respond(serde_json::from_str(&line.unwrap()).unwrap());
    }
    if retirements() {
        record("CODEX_HOME", json!({"method":"test/eof"}));
    }
}
