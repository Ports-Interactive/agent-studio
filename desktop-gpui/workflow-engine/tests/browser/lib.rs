//! Minimal event consumer for the Rust controller. Test controls reach the
//! same command channels, physical storage and HTTP paths used by GPUI.
#![cfg(target_family = "wasm")]
use futures::FutureExt;
use serde_json::{Value, json};
use studio_bridge::{Bridge, BridgeEvent as E, Command as C};
use studio_domain::millis;
use studio_workflow::{WorkflowAction as A, WorkflowUpdate as U, *};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct Viewer {
    bridge: Bridge,
    service: WorkflowService,
    sessions: async_channel::Receiver<E>,
    events: async_channel::Receiver<U>,
}
#[wasm_bindgen]
pub fn viewer() -> Viewer {
    let (bridge, sessions) = Bridge::viewer();
    let (service, events) = WorkflowService::viewer(bridge.sessions());
    Viewer {
        bridge,
        service,
        sessions,
        events,
    }
}
fn definition() -> Result<WorkflowDefinition, String> {
    let mut def = new_definition("From browser", json!({"kind":"user"}), millis())?;
    def.graph.nodes[0].config = node_config("start", &json!({"inputs":[{"name":"topic"}]}))?;
    for kind in ["wait", "end"] {
        let mut node = new_node(kind, Point::default(), &def.graph)?;
        node.config = if kind == "wait" {
            node_config(kind, &json!({"mode":"for","amount":1,"unit":"seconds"}))?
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
                body: Box::new(definition()?),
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
                    U::Opened(doc)=>json!({"kind":"doc","id":doc.doc.id,"body":doc.doc.body,"revision":doc.doc.revision,"seq":doc.seq,"events":doc.events}),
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
