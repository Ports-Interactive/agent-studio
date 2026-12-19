//! The isolated app-server's two-page history. Synthetic data only. A folder
//! marker is created by the dedicated history fixture, never by a real CLI.
use serde_json::{json, Value};
use std::{env, path::PathBuf};

fn source() -> Option<(PathBuf, String)> {
    let home = super::super::home();
    let profile = home.parent()?;
    let codex = PathBuf::from(env::var_os("CODEX_HOME")?);
    if !codex.starts_with(profile.join("profiles/codex")) || !profile.join(".studio-qa").is_file() {
        return None;
    }
    let thread = std::fs::read_to_string(codex.join(".history-fixture")).ok()?;
    Some((profile.join("projects/Revise"), thread))
}

pub(super) fn response(method: &str, params: &Value) -> Value {
    let Some((project, id)) = source() else {
        return json!({"data":[],"nextCursor":null});
    };
    let thread = json!({
        "id":id,"name":"Prune pear trees","preview":"Count the green leaves",
        "model":"fixture","reasoningEffort":"high","cwd":project,
        "createdAt":1790000000,"updatedAt":1790000100,"source":"cli"
    });
    match method {
        "thread/list" if params["archived"] == false => json!({"data":[thread],"nextCursor":null}),
        "thread/list" => json!({"data":[],"nextCursor":null}),
        "thread/read" => {
            assert_eq!(params["threadId"], id);
            assert_eq!(params["includeTurns"], false);
            json!({"thread":thread})
        }
        "thread/turns/list" => {
            assert_eq!(params["threadId"], id);
            assert_eq!(params["sortDirection"], "asc");
            assert_eq!(params["itemsView"], "full");
            if params["cursor"].is_null() {
                json!({"data":[{"id":"turn1","status":"completed","startedAt":1790000000,"durationMs":9308,"items":[
                   {"type":"userMessage","id":"u1","content":[
                       {"type":"text","text":"Count the green leaves","text_elements":[]},
                       {"type":"localImage","path":project.join("leaf.png")},
                       {"type":"localImage","path":project.parent().unwrap().parent().unwrap().join("not-a-project.png")}
                   ]},
                   {"type":"reasoning","id":"r1","summary":["Checking the picture"],"content":[]},
                   {"type":"commandExecution","id":"c1","command":"count leaves","cwd":project,"status":"completed","exitCode":0,"aggregatedOutput":"three\n","durationMs":1200},
                   {"type":"userMessage","id":"u2","content":[{"type":"text","text":"Include yellow","text_elements":[]}]},
                   {"type":"agentMessage","id":"m1","text":"Three green and two yellow.","phase":"final_answer"}
                ]}],"nextCursor":"second"})
            } else {
                assert_eq!(params["cursor"], "second");
                json!({"data":[{"id":"turn2","status":"interrupted","startedAt":1790000050,"items":[
                   {"type":"userMessage","id":"u3","content":[{"type":"text","text":"Now the pears","text_elements":[]}]},
                   {"type":"agentMessage","id":"m3","text":"Checking for pears.","phase":"commentary"}
                ]}],"nextCursor":null})
            }
        }
        _ => unreachable!(),
    }
}

// The disposable project already contains the reported final bytes. Only the
// host's own checkpoint code reads them, and only after the event is delivered.
pub(super) fn edit() -> Value {
    assert!(source().is_some(), "Use the isolated history fixture.");
    json!({"item":{"id":crate::id(),"type":"fileChange","status":"completed","changes":[
        {"path":"fruit.txt","kind":{"type":"update"},"diff":"@@ -1 +1 @@\n-Pear\n+Peach\n"},
        {"path":"leaf.txt","kind":{"type":"add"},"diff":"Green\n"}
    ]}})
}
