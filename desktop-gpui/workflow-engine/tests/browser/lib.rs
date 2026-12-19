//! Minimal event consumer for the Rust controller. Test controls reach the
//! same command channels, physical storage and HTTP paths used by GPUI.
#![cfg(target_family = "wasm")]
use futures::FutureExt;
use serde_json::{Value, json};
use studio_bridge::{Bridge, BridgeEvent as E, Command as C};
use studio_domain::millis;
use studio_workflow::{WorkflowAction as A, WorkflowUpdate as U, *};
use wasm_bindgen::prelude::*;
#[path = "../conditions/mod.rs"]
mod conditions;

#[wasm_bindgen]
pub fn verify_templates(input: &str) {
    conditions::verify(input);
}

#[wasm_bindgen]
pub struct Viewer {
    bridge: Bridge,
    service: WorkflowService,
    sessions: async_channel::Receiver<E>,
    events: async_channel::Receiver<U>,
}
#[wasm_bindgen]
pub fn viewer() -> Viewer {
    // Exercise the browser's actual Wasm stack, including cleanup of
    // ignored records and malformed newline-delimited command output.
    let event = format!("{}42{}", "[".repeat(8192), "]".repeat(8192));
    let item = format!(r#"{{"id":"test","change":{event}}}"#);
    let read = watch_items(&format!("{item}\n{item}"), "id", "change");
    assert_eq!(read.items.len(), 1);
    assert_eq!(read.items[0].version, event);
    assert_eq!(
        stable_text(&read.items[0].clone().item),
        format!(r#"{{"change":{event},"id":"test"}}"#)
    );
    assert!(
        watch_items(&format!("{item}\nbad"), "id", "change")
            .problem
            .is_some()
    );
    let (bridge, sessions) = Bridge::viewer();
    let (service, events) = WorkflowService::viewer(bridge.sessions());
    Viewer {
        bridge,
        service,
        sessions,
        events,
    }
}
fn definition(nested: bool) -> Result<WorkflowDefinition, String> {
    let mut def = new_definition("From browser", json!({"kind":"user"}), millis())?;
    def.graph.nodes[0].config = node_config("start", &json!({"inputs":[{"name":"topic"}]}))?;
    for kind in ["set", "wait", "end"] {
        if kind == "set" && !nested {
            continue;
        }
        let mut node = new_node(kind, Point::default(), &def.graph)?;
        node.config = if kind == "set" {
            node.key = "result".into();
            let text = format!("{}42{}", "[".repeat(512), "]".repeat(512));
            node_config(
                kind,
                &json!({"values":[{"name":"record","value":text,"json":true}]}),
            )?
        } else if kind == "wait" {
            node_config(kind, &json!({"mode":"for","amount":1,"unit":"seconds"}))?
        } else if nested {
            let text = format!("{{{{result.json.record{}}}}}", ".0".repeat(512));
            node_config(kind, &json!({"output":text}))?
        } else {
            node_config(kind, &json!({"output":"Stored {{input.topic}}"}))?
        };
        def.graph.edges.push(WorkflowEdge {
            id: fresh_node_id(),
            source: def.graph.nodes.last().unwrap().id.clone(),
            source_port: "out".into(),
            target: node.id.clone(),
        });
        def.graph.nodes.push(node);
    }
    Ok(def)
}
#[wasm_bindgen]
impl Viewer {
    pub async fn deep_results(&self) -> Result<(), String> {
        let relay = self
            .bridge
            .sessions()
            .try_recv()
            .ok()
            .flatten()
            .ok_or("No verified session")?;
        let mut store = WorkflowStore::remote(relay)?;
        let id = studio_domain::new_id();
        let mut record = WorkflowDoc {
            id: id.clone(),
            kind: "run".into(),
            revision: 1,
            updated_at: studio_domain::iso(millis()),
            body: json!({"mode":"static","status":"completed","title":"Nested worker output"}),
        };
        let mut payload = Value::Bool(true);
        for _ in 0..512 {
            payload = Value::Array(vec![payload]);
        }
        record.body["output"] = payload;
        assert!(matches!(
            store.put(&id, "run", None, &record.body, &[]).await?,
            PutResult::Written { .. }
        ));
        let PutResult::Conflict(Some(current)) =
            store.put(&id, "run", None, &record.body, &[]).await?
        else {
            return Err("The relay lost the current result.".into());
        };
        let restored = store.one(&id).await?.ok_or("The result is missing.")?;
        for item in [&current, &restored] {
            let mut value = &item.body["output"];
            for _ in 0..512 {
                value = &value[0];
            }
            assert_eq!(value, true);
        }
        assert!(matches!(
            store.remove(&id, current.revision).await?,
            PutResult::Written { .. }
        ));
        Ok(())
    }
    pub fn act(&self, text: &str) -> Result<(), String> {
        let args: Value = serde_json::from_str(text).map_err(|_| "Invalid input")?;
        let key = |k: &str| args[k].as_str().unwrap_or_default().to_owned();
        let id = key("id");
        let driver = RunDriverChoice {
            preferred: key("environment"),
            elsewhere: false,
            continue_on: None,
        };
        let action = match key("op").as_str() {
            "pair" => {
                return self.bridge.send(C::Pair {
                    origin: String::new(),
                    key: key("key"),
                });
            }
            "restore" => return self.bridge.send(C::Restore),
            "logout" => return self.bridge.send(C::Disconnect),
            "refresh" => A::Refresh,
            "watch" => A::Watch(studio_domain::decode(args["ids"].clone())?),
            "save" => A::Save {
                id,
                expected: None,
                base: None,
                body: Box::new(definition(args["nested"] == true)?),
            },
            "remove" => A::Remove {
                id,
                expected: args["revision"].as_u64().unwrap_or_default(),
            },
            "start" => A::Start {
                id,
                definition_id: key("definition"),
                driver,
                inputs: std::collections::BTreeMap::from([("topic".into(), "browser".into())]),
                trigger: None,
            },
            "mission" => A::Dynamic {
                id,
                title: "Viewer test".into(),
                driver,
                mission: Box::new(Mission {
                    text: "Trial dynamic coordinator".into(),
                    orchestrator: AgentChoice {
                        provider: "codex".into(),
                        connection_id: key("connection"),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            },
            "control" => A::Command {
                id,
                kind: key("action"),
                activation_id: None,
                driver: None,
            },
            "answer" => A::Answer {
                id,
                request_id: key("question"),
                answers: vec![json!({"id":"name","values":["Yes"]})],
                skipped: false,
            },
            "note" => A::Note {
                id,
                note_id: None,
                title: "Viewer".into(),
                text: "Continue with the saved plan.".into(),
                deleted: false,
            },
            _ => return Err("Unknown command".into()),
        };
        self.service.send(action)
    }
    pub async fn next(&self) -> Result<String, String> {
        loop {
            let event = futures::select! {
                ev=self.sessions.recv().fuse()=>match ev.map_err(|_|"Disconnected")?{
                    E::Ready{environment_id,binding}=>json!({"kind":"ready","environment":environment_id,"workspace":binding.workspace_id}),
                    E::Changes{upsert,..}=>json!({"kind":"chats","items":upsert.iter().map(|c|json!({"id":c.id,"answer":c.messages.last().map(|m|m.text())})).collect::<Vec<_>>()}),
                    E::Connection{phase,detail}=>json!({"kind":"phase","value":format!("{phase:?}"),"detail":detail}),
                    E::Error(message)=>json!({"kind":"error","message":message}),
                    _=>continue,
                },
                ev=self.events.recv().fuse()=>match ev.map_err(|_|"Workflow session closed")?{
                    U::Index(i)=>json!({"kind":"index","mode":i.mode,"revision":i.revision,"summaries":i.summaries,"leases":i.leases}),
                    U::Opened(doc)=>{
                        if doc.doc.kind=="run" && doc.doc.body.get("driver").is_some(){
                            let typed = doc.doc.run()?;
                            assert_eq!(typed,typed.clone());
                        }
                        let mut event=json!({"kind":"doc","id":doc.doc.id,"revision":doc.doc.revision,"seq":doc.seq,"events":doc.events});
                        event["body"]=doc.doc.clone().body.take();
                        return Ok(WorkflowValue::from(event).compact());
                    },
                    U::Response{id,result}=>json!({"kind":"reply","id":id,"result":result}),
                    U::Error(message)=>json!({"kind":"error","message":message}),
                    U::Alert{run_id,alert}=>json!({"kind":"alert","id":run_id,"alert":alert}),
                    U::Clear=>json!({"kind":"clear"}),
                    U::Host{..}=>return Err("The Viewer tried to execute a native host action".into()),
                }
            };
            return Ok(event.to_string());
        }
    }
}
