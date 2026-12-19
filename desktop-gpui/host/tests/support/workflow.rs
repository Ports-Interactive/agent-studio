//! Only the fake Codex process in the isolated host test fixture can request
//! this scenario. The graph is manual and has no script or external action.
use serde_json::{json, Value};
type Request = (&'static str, &'static str, Value);

pub fn first() -> Request {
    (
        "library-save",
        "workflow_save",
        json!({
            "name":"Plan a visit",
            "automatic":false,
            "nodes":[
                {"type":"start","key":"start","config":{"trigger":"manual","inputs":[{"name":"item"}]}},
                {"type":"wait","key":"delay","config":{"mode":"for","amount":1,"unit":"seconds"}},
                {"type":"ask","key":"when","config":{"question":"Visit {{input.item}} today?","choices":["Today","Later"]}},
                {"type":"notify","key":"receipt","config":{"title":"Recorded","text":"{{when.output}}"}},
                {"type":"end","key":"finish","config":{"output":"{{input.item}}: {{when.output}}"}}
            ],
            "edges":[{"source":"start","target":"delay"},{"source":"delay","target":"when"},{"source":"when","target":"receipt"},{"source":"receipt","target":"finish"}]
        }),
    )
}

pub fn next(step: &str, text: &str) -> Option<Request> {
    let data = || serde_json::from_str::<Value>(text).unwrap();
    Some(match step {
        "library-save" => {
            let saved = data();
            assert_eq!(saved["revision"], 1);
            assert_eq!(saved["issues"], json!([]));
            ("library-read", "workflow_read", json!({"id":saved["id"]}))
        }
        "library-read" => {
            let def = data();
            assert_eq!(def["automatic"], false);
            assert_eq!(def["nodes"].as_array().unwrap().len(), 5);
            (
                "library-run",
                "workflow_run",
                json!({"id":def["id"],"inputs":{"item":"Museum"}}),
            )
        }
        "library-run" => {
            let id = text
                .strip_prefix("Started run ")
                .unwrap()
                .split_whitespace()
                .next()
                .unwrap();
            (
                "library-wait",
                "workflow_status",
                json!({"id":id,"wait":true}),
            )
        }
        "library-wait" => {
            let saved = data();
            assert_eq!(saved["status"], "completed");
            assert_eq!(saved["output"], "Museum: Today");
            (
                "library-start",
                "dynamic_start",
                json!({"goal":"[orchestrate] Choose a route","orchestrator":{"provider":"codex"}}),
            )
        }
        "library-start" => {
            let id = text
                .strip_prefix("Started the dynamic workflow ")
                .unwrap()
                .split_whitespace()
                .next()
                .unwrap();
            (
                "library-dynamic",
                "workflow_status",
                json!({"id":id,"wait":true}),
            )
        }
        "library-dynamic" => {
            let run = data();
            assert_eq!(run["status"], "completed");
            assert_eq!(run["output"], "Train route saved");
            ("library-check", "workflow_list", json!({}))
        }
        "library-check" => {
            let docs = data();
            assert_eq!(docs["workflows"].as_array().unwrap().len(), 1);
            let runs = docs["runs"].as_array().unwrap();
            assert_eq!(runs.len(), 2);
            assert!(runs.iter().all(|run| run["status"] == "completed"));
            return None;
        }
        _ => panic!("Unexpected library step"),
    })
}
