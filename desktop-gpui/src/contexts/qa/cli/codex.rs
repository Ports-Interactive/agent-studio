use super::*;
use uuid::Uuid;

fn record(lab: &Lab, thread: &str) {
    let row = json!({"type":"session_meta","payload":{"id":thread,"cli_version":"1.2.3","timestamp":"2026-12-18T14:30:00Z",
    "base_instructions":{"text":"You are a release engineer. Check the changes, record failures, and propose one actionable next step.","provenance":{"model":"fixture"}}}});
    let message = json!({"type":"response_item","payload":{"type":"message","role":"developer","content":[{"type":"input_text","text":"Verify the change in the isolated profile before reporting."}]}});
    lab.seed(
        &format!("sessions/rollout-fixture-{thread}.jsonl"),
        &format!("{row}\n{message}\n"),
    );
}
fn turn(id: &Value, thread: &str) {
    let turn = Uuid::new_v4().to_string();
    let item = Uuid::new_v4().to_string();
    send(json!({"id":id,"result":{"turn":{"id":turn}}}));
    let notify = |method: &str, mut p: Value| {
        p["threadId"] = json!(thread);
        p["turnId"] = json!(turn);
        send(json!({"method":method,"params":p}));
    };
    notify("turn/started", json!({"turn":{"id":turn}}));
    notify(
        "item/started",
        json!({"item":{"id":item,"type":"agentMessage","phase":"final_answer","text":""}}),
    );
    let text = "The release notes are ready for review.";
    notify(
        "item/agentMessage/delta",
        json!({"itemId":item,"delta":text}),
    );
    notify(
        "item/completed",
        json!({"item":{"id":item,"type":"agentMessage","phase":"final_answer","text":text}}),
    );
    notify(
        "turn/completed",
        json!({"turn":{"id":turn,"status":"completed"}}),
    );
}
fn statuses(lab: &Lab) -> Value {
    let mut rows = vec![
        json!({"name":DOCS,"runtimeStatus":"ready","authStatus":if lab.has("connected"){"oAuth"}else{"notLoggedIn"}}),
        json!({"name":"local-files","runtimeStatus":"ready","authStatus":"unsupported"}),
    ];
    if lab.has("added") {
        rows.push(json!({"name":"qa","runtimeStatus":"ready","authStatus":"unsupported"}))
    }
    json!({"data":rows,"nextCursor":null})
}
fn plugins(lab: &Lab) -> Value {
    let mut rows = vec![
        json!({"id":PLUGIN,"name":"editor","localVersion":"2.4.1","installed":true,"enabled":!lab.has("disabled")}),
    ];
    rows.push(json!({"id":"extras@studio","name":"extras","version":"1.0.4","installed":lab.has("extras"),"enabled":true}));
    json!({"marketplaces":[{"name":"studio","plugins":rows}],"marketplaceLoadErrors":[]})
}
pub fn serve(lab: &Lab) {
    lab.seed(
        "AGENTS.md",
        "Review policy and release guidance for the example workspace.\n",
    );
    lab.seed(
        "memories/MEMORY.md",
        "- Design review [details](review.md)\n",
    );
    lab.seed(
        "memories/review.md",
        "Use the original source when reviewing design.\n",
    );
    let skill = lab.seed(
        "skills/review/SKILL.md",
        "---\nname: review\ndescription: Review the current project.\n---\n",
    );
    let second = lab.seed(
        "skills/translate/SKILL.md",
        "---\nname: translate\ndescription: Translate short text.\n---\n",
    );
    let thread = Uuid::new_v4().to_string();
    let mut waiting = false;
    for value in incoming() {
        let id = &value["id"];
        if id.is_null() {
            continue;
        }
        let args = &value["params"];
        let method = value["method"].as_str().unwrap();
        lab.note(method);
        let result = match method {
            "initialize" => json!({"userAgent":"codex-cli/1.2.3"}),
            "model/list" => {
                json!({"data":[{"model":"fixture","displayName":"Fixture","isDefault":true,"defaultReasoningEffort":"medium","supportedReasoningEfforts":[{"reasoningEffort":"medium"}]}],"nextCursor":null})
            }
            "config/read" => {
                json!({"config":{"model":"fixture","project_doc_max_bytes":65536,"model_reasoning_effort":"medium","mcp_servers":{"local-files":{"enabled":true}}}})
            }
            "account/read" => {
                json!({"account":{"type":"chatgpt","planType":"plus","email":"qa@example.invalid"}})
            }
            "account/rateLimits/read" => {
                json!({"rateLimits":{"primary":{"windowDurationMins":300,"usedPercent":42,"resetsAt":2100000000_u64}}})
            }
            "skills/list" => json!({"data":[{"cwd":args["cwds"][0],"errors":[],"skills":[
       {"name":SKILL,"enabled":!lab.has("review-off"),"scope":"user","path":skill},
       {"name":"translate","enabled":lab.has("translate-on"),"scope":"user","path":second}]}]}),
            "skills/config/write" => {
                let enabled = args["enabled"].as_bool().unwrap();
                if args["path"] == json!(skill) {
                    lab.set("review-off", !enabled)
                } else {
                    assert_eq!(args["path"], json!(second));
                    lab.set("translate-on", enabled)
                }
                json!({})
            }
            "hooks/list" => json!({"data":[{"cwd":args["cwds"][0],"hooks":[{
                "eventName":"PreToolUse","handlerType":"command","source":"user",
                "sourcePath":lab.config.join("hooks.json"),"enabled":true,"trustStatus":"untrusted"
            }]}],"nextCursor":null}),
            "app/list" => json!({"data":[],"nextCursor":null}),
            "plugin/installed" | "plugin/list" => plugins(lab),
            "plugin/read" => {
                json!({"plugin":{"description":"Review changes in an open project.","hooks":[{}],"skills":[{},{}],"mcpServers":[{}],"apps":[]}})
            }
            "config/value/write" => {
                assert_eq!(args["keyPath"], "plugins.\"editor@studio\".enabled");
                lab.set("disabled", !args["value"].as_bool().unwrap());
                json!({})
            }
            "plugin/install" => {
                assert_eq!(args["pluginName"], "extras");
                lab.set("extras", true);
                json!({})
            }
            "plugin/uninstall" => {
                assert_eq!(args["pluginId"], "extras@studio");
                lab.set("extras", false);
                json!({})
            }
            "mcpServerStatus/list" => statuses(lab),
            "mcpServer/oauth/login" => {
                assert_eq!(args["name"], DOCS);
                waiting = true;
                json!({"authorizationUrl":START})
            }
            "thread/start" => {
                record(lab, &thread);
                json!({"thread":{"id":thread},"model":"fixture","reasoningEffort":"medium"})
            }
            "turn/start" => {
                assert_eq!(args["threadId"], thread);
                turn(id, &thread);
                continue;
            }
            "skills/extraRoots/set" | "config/mcpServer/reload" | "thread/goal/get" => json!({}),
            _ => {
                send(json!({"id":id,"error":{"code":-32601,"message":"Unknown fixture request"}}));
                continue;
            }
        };
        send(json!({"id":id,"result":result}));
        if waiting && method == "mcpServer/oauth/login" {
            lab.set("connected", true);
            send(
                json!({"method":"mcpServer/oauthLogin/completed","params":{"name":DOCS,"threadId":args["threadId"],"success":true}}),
            );
            waiting = false;
        }
    }
}
