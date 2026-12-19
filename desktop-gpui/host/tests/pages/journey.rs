use super::{call, complete, error, id, request, support::pages::*, Client};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use std::path::Path;

fn tool(host: &Client, connection: &str, prompt: &str, kind: &str, key: &str) -> Value {
    let input = request("codex", &id(), connection, prompt);
    let events = complete(host.request("run_agent", input.clone()));
    let outputs: Vec<_> = events
        .iter()
        .filter(|event| event["kind"] == kind)
        .collect();
    let latest = outputs
        .last()
        .unwrap_or_else(|| panic!("Expected {kind}: {events:?}"));
    if kind == "visualization" {
        assert_eq!(outputs.len(), 2);
        assert_eq!(outputs[0][key]["revision"], 1);
        assert_eq!(latest[key]["revision"], 2);
    }
    if kind == "sentfiles" {
        assert_eq!(latest[key]["runId"], input["request"]["runId"]);
        assert!(latest[key]["toolId"].is_string());
    }
    latest[key].clone()
}

// The internal carrier is JSON text. Screen files still contain ordinary
// 1.x JSON, including after a sibling edit, a refused save and a clear.
fn saved_values(host: &Client, root: &Path, id: &Value) {
    let path = root
        .join("screens")
        .join(format!("{}.data.json", id.as_str().unwrap()));
    let manage = |request: Value| call(host, "manage_screen", json!({"request":request}));
    let save = |text: &str| json!({"op":"save","id":id,"key":"data","encoded":true,"value":text});
    for depth in [124, 126, 127, 129, 8192] {
        let data = format!("{}42{}", "[".repeat(depth), "]".repeat(depth));
        manage(save(&data));
        manage(json!({"op":"save","id":id,"key":"sibling","value":"false"}));
        let original = std::fs::read_to_string(&path).unwrap();
        let expected = format!(r#"{{"data":{data},"sibling":"false"}}"#);
        assert_eq!(original, expected);
        assert_eq!(manage(json!({"op":"load","id":id}))["values"], expected);
        for invalid in [data.replace("42]", "42,]"), format!("{data}[]")] {
            let why = error(host, "manage_screen", json!({"request":save(&invalid)}));
            assert!(why.contains("unreadable"), "{why}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        }
        manage(save(" null "));
        assert_eq!(
            manage(json!({"op":"load","id":id}))["values"],
            json!({"sibling":"false"})
        );
    }
    manage(json!({"op":"save","id":id,"key":"sibling","value":null}));
    assert_eq!(std::fs::read_to_string(path).unwrap(), "{}");
}

pub(super) fn journey(host: &Client, connection: &str, root: &Path) {
    let visual = tool(
        host,
        connection,
        "[visual]",
        "visualization",
        "visualization",
    );
    assert_eq!(visual["source"], VISUAL);
    assert_eq!(visual["id"], "sample");
    let files = tool(host, connection, "[files]", "sentfiles", "sentFiles");
    let file_args =
        |index: usize| json!({"runId":files["runId"],"toolId":files["toolId"],"index":index});
    assert_eq!(files["files"].as_array().unwrap().len(), 4);
    assert_eq!(files["caption"], "Locations");
    for file in files["files"].as_array().unwrap() {
        assert!(file.get("path").is_none());
        assert!(!file["name"].as_str().unwrap().contains(['/', '\\']));
    }
    let index = |n: usize| files["files"][n]["index"].as_u64().unwrap() as usize;
    let image = call(host, "read_tool_output_image", file_args(index(0)));
    assert_eq!(image["mediaType"], "image/png");
    assert_eq!(image["data"], PNG);
    let doc = call(host, "read_tool_output_document", file_args(index(1)));
    assert_eq!(doc["text"], DOC);
    assert_eq!(doc["complete"], true);
    let mut table = file_args(index(2));
    table["sheet"] = json!(0);
    table["start"] = json!(1);
    table["count"] = json!(2);
    let rows = call(host, "read_tool_output_table", table);
    assert_eq!(
        rows["rows"],
        json!([["Recife", "Brasil"], ["Lisboa", "Portugal"]])
    );
    assert_eq!(rows["sheets"][0]["rows"], 3);
    let csv = call(host, "read_tool_output_file", file_args(index(2)));
    assert_eq!(csv["data"], STANDARD.encode(CSV));
    let model = call(host, "read_tool_output_model", file_args(index(3)));
    assert_eq!(model["format"], "obj");
    assert_eq!(model["data"], STANDARD.encode(OBJ));
    let bytes = call(host, "read_tool_output_model_file", file_args(index(3)));
    assert_eq!(bytes, model["data"]);
    let path = format!(
        "/{}/{}/{}",
        files["runId"].as_str().unwrap(),
        index(1),
        files["toolId"].as_str().unwrap()
    );
    let slice = call(
        host,
        "native_resource",
        json!({"scheme":"studio-file","path":path,"range":"bytes=2-7"}),
    );
    assert_eq!(slice["status"], 206, "{slice}");
    assert_eq!(
        slice["headers"]["content-range"],
        format!("bytes 2-7/{}", DOC.len())
    );
    assert_eq!(slice["body"], STANDARD.encode("Places"));
    let outside = call(
        host,
        "native_resource",
        json!({"scheme":"studio-file","path":path,"range":"bytes=9999-"}),
    );
    assert_eq!(outside["status"], 416);
    let group = tool(host, connection, "[compare]", "sentfiles", "sentFiles");
    assert_eq!(group["compare"], true);
    assert_eq!(group["files"][1]["label"], "After");
    let models = tool(host, connection, "[models]", "sentfiles", "sentFiles");
    assert_eq!(models["compare"], true);
    assert_eq!(models["files"][0]["label"], "Small");
    let page = tool(host, connection, "[artifact]", "artifact", "artifact");
    assert_eq!(page["source"], PAGE);
    assert_eq!(page["language"], "html");
    assert!(page.get("path").is_none());
    let export = json!({"source":page["source"],"filename":"../Atlas.html","language":"html"});
    let saved = call(host, "save_artifact", export.clone());
    let new = call(host, "save_artifact", export);
    assert_ne!(saved, new);
    for path in [saved, new] {
        let file = Path::new(path.as_str().unwrap());
        assert!(file.starts_with(root.join("exports")));
        assert_eq!(std::fs::read_to_string(file).unwrap(), PAGE);
    }
    let card = tool(host, connection, "[screen]", "screen", "screen");
    assert_eq!(card["title"], "Locations");
    let id = &card["id"];
    let manage = |request: Value| call(host, "manage_screen", json!({"request":request}));
    let detail = manage(json!({"op":"read","id":id}));
    assert_eq!(detail["html"], screen()["html"]);
    assert_eq!(detail["revision"], card["revision"]);
    let action = manage(json!({"op":"run","id":id,"action":"count"}));
    assert_eq!(action["stdout"].as_str().unwrap().trim(), r#"{"count":3}"#);
    manage(json!({"op":"save","id":id,"key":"count","value":3}));
    assert_eq!(manage(json!({"op":"load","id":id}))["values"]["count"], 3);
    manage(json!({"op":"save","id":id,"key":"count","value":null}));
    assert!(manage(json!({"op":"load","id":id}))["values"]
        .get("count")
        .is_none());
    saved_values(host, root, id);
    let started = manage(json!({"op":"start","id":id,"action":"count","keep":true}));
    let job = started["id"].as_str().unwrap();
    let (mut after, mut output) = (0u64, String::new());
    loop {
        let part = manage(json!({"op":"output","id":id,"job":job,"after":after,"wait":true}));
        after = part["next"].as_u64().unwrap();
        for chunk in part["chunks"].as_array().unwrap() {
            output.push_str(chunk["text"].as_str().unwrap());
        }
        if part["job"]["state"] != "running" {
            assert_eq!(part["job"]["state"], "done");
            assert_eq!(part["job"]["exitCode"], 0);
            break;
        }
    }
    assert_eq!(output.trim(), r#"{"count":3}"#);
    assert_eq!(manage(json!({"op":"jobs","id":id}))["jobs"][0]["id"], job);
    manage(json!({"op":"forget","id":id,"job":job}));
    assert_eq!(manage(json!({"op":"jobs","id":id}))["jobs"], json!([]));
    let state = call(host, "pc_state", json!({}));
    assert!(state["reservations"].is_array());
    assert!(state["turns"].is_array());
    assert!(!error(
        host,
        "manage_screen",
        json!({"request":{"op":"run","id":id,"action":"missing"}})
    )
    .is_empty());
}
