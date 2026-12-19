//! Isolated Codex app-server protocol fixture. It requests workflow tools
//! through stdin/stdout, just as a registered parent provider thread does.
use serde_json::{Value, json};
use std::io::{self, Write};
use studio_domain::new_id;
pub fn stage(directory: &std::path::Path) {
    std::fs::create_dir_all(directory).unwrap();
    let path = directory.join(format!("codex{}", std::env::consts::EXE_SUFFIX));
    std::fs::hard_link(std::env::current_exe().unwrap(), path).unwrap();
}
fn send(value: Value) {
    let out = io::stdout();
    let mut out = out.lock();
    writeln!(out, "{value}").unwrap();
    out.flush().unwrap();
}
fn next() -> Option<Value> {
    let mut line = String::new();
    if io::stdin().read_line(&mut line).unwrap() == 0 {
        return None;
    }
    Some(serde_json::from_str(&line).unwrap())
}
fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}
fn request(thread: &str, name: &str, input: Value, ok: bool) -> String {
    let id = new_id();
    send(
        json!({"id":id,"method":"item/tool/call","params":{"threadId":thread,"tool":name,"arguments":input}}),
    );
    loop {
        let response = next().expect("response");
        if response["id"] == id {
            let result = &response["result"];
            let body = text(&result["contentItems"][0]["text"]);
            if result["success"] != ok {
                // This text is generated entirely by our own synthetic fixture.
                send(
                    json!({"method":"error","params":{"threadId":thread,"error":{"message":format!("Fixture {name} response: {body}")}}}),
                );
            }
            assert_eq!(result["success"], ok, "Fixture {name} response: {body}");
            return body.into();
        }
        if let Some(key) = response.get("id") {
            send(json!({"id":key,"result":{}}));
        }
    }
}
fn read(thread: &str, name: &str, input: Value) -> Value {
    serde_json::from_str(&request(thread, name, input, true)).unwrap()
}
fn scenario(thread: &str, input: &str) -> &'static str {
    let call = |tool: &str, body: Value| request(thread, tool, body, true);
    let data = |tool: &str, body: Value| read(thread, tool, body);
    if input.contains("Trial cross-host coordinator") {
        let state = data("dynamic_state", json!({}));
        if input.contains("This is session 2") {
            assert!(input.contains("Retain the departure station"));
            assert!(input.contains("Book the route"));
            assert!(input.contains("Florence"));
            assert_eq!(state["plan"][0]["id"], "book");
            assert_eq!(state["notes"][0]["text"], "Retain the departure station");
            assert_eq!(state["questions"][0]["answer"], "Florence");
            call(
                "dynamic_plan",
                json!({"tasks":[{"id":"book","title":"Book the route","status":"done"}]}),
            );
            call(
                "dynamic_complete",
                json!({"summary":"Florence booking checked"}),
            );
            return "Second coordinator received the answer";
        }
        assert_eq!(state["plan"], json!([]));
        call(
            "dynamic_plan",
            json!({"tasks":[{"id":"book","title":"Book the route"}]}),
        );
        call(
            "dynamic_note",
            json!({"title":"Booking","text":"Retain the departure station"}),
        );
        call(
            "dynamic_ask",
            json!({"questions":[{"id":"station","question":"Departure station?"}]}),
        );
        return "First coordinator awaiting departure";
    }
    if input.contains("Trial parent agent") {
        assert!(request("foreign-thread", "workflow_list", json!({}), false).contains("parent"));
        assert!(
            data("workflow_list", json!({}))["workflows"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        let mut graph = json!({"name":"From tools","nodes":[
            {"type":"start","key":"start","config":{"inputs":[{"name":"topic"}]}},
            {"type":"wait","key":"pause","config":{"mode":"for","amount":1,"unit":"seconds"}},
            {"type":"end","key":"finish","config":{"output":"Stored {{input.topic}}"}}
        ],"edges":[{"source":"start","target":"pause"},{"source":"pause","target":"finish"}]});
        let saved = data("workflow_save", graph.clone());
        assert!(saved["issues"].as_array().unwrap().is_empty());
        let def = data("workflow_read", json!({"id":saved["id"]}));
        assert_eq!(def["name"], "From tools");
        assert_eq!(def["revision"], 1);
        assert!(
            def["nodes"][1]["position"]["y"].as_f64().unwrap()
                > def["nodes"][0]["position"]["y"].as_f64().unwrap()
        );
        graph["id"] = saved["id"].clone();
        graph["revision"] = 0.into();
        assert!(request(thread, "workflow_save", graph, false).contains("changed"));
        let reply = call(
            "workflow_run",
            json!({"id":saved["id"],"inputs":{"topic":"ok"}}),
        );
        let id = reply.split_whitespace().nth(2).unwrap();
        let final_run = data("workflow_status", json!({"id":id,"wait":true}));
        assert_eq!(final_run["status"], "completed");
        assert_eq!(final_run["output"], "Stored ok");
        let mission = call(
            "dynamic_start",
            json!({"goal":"Trial dynamic coordinator","orchestrator":{"provider":"codex"}}),
        );
        let id = mission.split_whitespace().nth(4).unwrap();
        let result = data("workflow_status", json!({"id":id,"wait":true}));
        assert_eq!(result["status"], "completed");
        assert_eq!(result["output"], "Mission checked");
        "Parent received both results"
    } else if input.contains("Worker revision") && !input.contains("[Workflow update]\n") {
        "Worker revised"
    } else if input.contains("Worker assignment") && !input.contains("[Workflow update]\n") {
        "Worker delivered"
    } else if input.contains("[Workflow update]\n") {
        let state = data("dynamic_state", json!({}));
        assert_eq!(state["notes"][0]["title"], "Plan");
        if state["agents"][0]["status"] != "done" || state["questions"][0]["status"] != "answered" {
            return "Awaiting worker and answer";
        }
        assert_eq!(
            data("dynamic_chats", json!({"query":"Worker"}))[0]["id"],
            state["agents"][0]["id"]
        );
        let worker = &state["agents"][0]["id"];
        let last = call("dynamic_read", json!({"chat":worker}));
        if last == "Worker delivered" {
            assert!(
                call(
                    "dynamic_message",
                    json!({"chat":worker,"text":"Worker revision"})
                )
                .contains("Sent")
            );
            return "Rechecking the worker";
        }
        assert_eq!(last, "Worker revised");
        assert_eq!(call("dynamic_stop", json!({"chat":worker})), "Stopped.");
        assert!(
            call("dynamic_complete", json!({"summary":"Mission checked"})).contains("complete")
        );
        "Coordinator finished"
    } else {
        assert!(input.contains("Trial dynamic coordinator"));
        let state = data("dynamic_state", json!({}));
        assert_eq!(state["goal"]["status"], "running");
        let saved = call(
            "save_screen",
            json!({"title":"Test values","html":"<p>Values</p>","actions":[]}),
        );
        let screen = saved
            .split_once("(id ")
            .unwrap()
            .1
            .split_once(',')
            .unwrap()
            .0;
        assert_eq!(
            call(
                "dynamic_screen",
                json!({"op":"save","screen":screen,"key":"checked","value":{"ok":true}})
            ),
            "Saved."
        );
        assert_eq!(
            data("dynamic_screen", json!({"op":"load","screen":screen}))["values"]["checked"]["ok"],
            true
        );
        let definitions = data("workflow_list", json!({}));
        let child = call(
            "dynamic_run_workflow",
            json!({"id":definitions["workflows"][0]["id"],"inputs":{"topic":"from dynamic"},"wait":true}),
        );
        assert!(child.contains("started"));
        assert!(
            call(
                "dynamic_wait",
                json!({"seconds":1,"reason":"Run fixture timer"})
            )
            .contains("Timer")
        );
        call(
            "dynamic_note",
            json!({"title":"Plan","text":"Keep this context."}),
        );
        call(
            "dynamic_plan",
            json!({"tasks":[{"id":"worker","title":"Worker task"}]}),
        );
        let agent = data(
            "dynamic_spawn",
            json!({"task":"Worker assignment","title":"Worker","taskId":"worker","agent":{"provider":"codex"}}),
        );
        assert_eq!(agent["status"], "running");
        call(
            "dynamic_ask",
            json!({"questions":[{"id":"name","question":"Ready?"}]}),
        );
        "Waiting on the worker"
    }
}
pub fn fixture() -> bool {
    let exe = std::env::current_exe().unwrap();
    if exe.file_stem().and_then(|s| s.to_str()) != Some("codex") {
        return false;
    }
    if std::env::args().any(|s| s == "--version") {
        println!("codex 1.2.3");
        return true;
    }
    if std::env::args().any(|s| s == "login") {
        println!("Logged in using ChatGPT");
        return true;
    }
    if !std::env::args().any(|s| s == "app-server") {
        return true;
    }
    let log = exe.parent().unwrap().join("fixture-failure.txt");
    std::panic::set_hook(Box::new(move |error| {
        let _ = std::fs::write(&log, error.to_string());
    }));
    let mut thread = new_id();
    while let Some(message) = next() {
        let Some(id) = message.get("id") else {
            continue;
        };
        let reply = |value: Value| send(json!({"id":id,"result":value}));
        let params = &message["params"];
        match text(&message["method"]) {
            "initialize" => reply(json!({"userAgent":"codex-cli/1.2.3"})),
            "config/read" => {
                reply(json!({"config":{"model":"fixture","model_reasoning_effort":"medium"}}))
            }
            "model/list" => {
                reply(json!({"data":[{"id":"fixture","model":"fixture","isDefault":true}]}))
            }
            "thread/start" | "thread/resume" => {
                if let Some(existing) = params["threadId"].as_str() {
                    thread = existing.into();
                }
                reply(json!({"thread":{"id":thread},"model":"fixture","reasoningEffort":"medium"}));
            }
            "thread/goal/get" => reply(json!({"goal":null})),
            "turn/start" => {
                let turn = new_id();
                let item = new_id();
                reply(json!({"turn":{"id":turn}}));
                send(
                    json!({"method":"turn/started","params":{"threadId":thread,"turn":{"id":turn}}}),
                );
                // The host adds its own instructions (including a mention of the update
                // prefix). Simulate only a real update beginning with a line of its own.
                let input = params["input"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|i| i["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                let body = scenario(&thread, &input);
                send(
                    json!({"method":"item/started","params":{"threadId":thread,"turnId":turn,"item":{"id":item,"type":"agentMessage","phase":"final_answer","text":""}}}),
                );
                send(
                    json!({"method":"item/agentMessage/delta","params":{"threadId":thread,"turnId":turn,"itemId":item,"delta":body}}),
                );
                send(
                    json!({"method":"item/completed","params":{"threadId":thread,"turnId":turn,"item":{"id":item,"type":"agentMessage","phase":"final_answer","text":body}}}),
                );
                send(
                    json!({"method":"turn/completed","params":{"threadId":thread,"turn":{"id":turn,"status":"completed"}}}),
                );
            }
            _ => reply(json!({})),
        }
    }
    true
}
