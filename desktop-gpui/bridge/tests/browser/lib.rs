#![cfg(target_family = "wasm")]

use serde_json::{Value, json};
use studio_bridge::{Bridge, BridgeEvent as E, Command as C};
use studio_domain::{Input, Meta, RunOptions, Store, millis};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct Viewer {
    bridge: Bridge,
    events: async_channel::Receiver<E>,
    sessions: async_channel::Receiver<Option<studio_bridge::Relay>>,
}

#[wasm_bindgen]
pub fn viewer() -> Viewer {
    let (bridge, events) = Bridge::viewer();
    let sessions = bridge.sessions();
    assert!(sessions.try_recv().unwrap().is_none());
    Viewer {
        bridge,
        events,
        sessions,
    }
}

#[wasm_bindgen]
impl Viewer {
    pub async fn resolve(&self, text: &str) -> Result<String, String> {
        let args: Value = serde_json::from_str(text).map_err(|_| "Bad fixture")?;
        let mut meta = Meta::default();
        meta.apply_shared(&args["meta"])?;
        meta.preferences = args["preferences"].clone();
        let order = studio_domain::decode(args["ids"].clone())?;
        match self.bridge.resolve_settings(meta.into(), order).await {
            Ok(value) => {
                assert_eq!(value.path, "this browser’s local backup");
                assert_eq!(value.missing_images, 0);
                Ok(json!(value.fleet).to_string())
            }
            Err(studio_relay::Error::Storage) => Ok("storage".into()),
            Err(studio_relay::Error::Conflict) => Ok("conflict".into()),
            Err(error) => Err(error.to_string()),
        }
    }
    /// The harness never serializes administration records or issued keys.
    pub async fn administration(&self, write: bool) -> String {
        use studio_relay::administration::{Answer, Failure, Request};
        let action = if write {
            Request::Create {
                name: "Unauthorized".into(),
            }
        } else {
            Request::Read
        };
        match self.bridge.administer(action).await {
            Ok(Answer::List(rows)) if !rows.is_empty() => "visible",
            Ok(Answer::Hidden) => "hidden",
            Err(Failure::AccessLost) => "denied",
            Err(Failure::Unavailable) => "unavailable",
            _ => "unexpected",
        }
        .into()
    }

    pub fn act(&self, text: &str) -> Result<String, String> {
        let mut args: Value = serde_json::from_str(text).map_err(|_| "Expected JSON")?;
        let string = |key: &str| args[key].as_str().map(str::to_owned).ok_or("Missing field");
        let mut response = String::new();
        let command = match string("op")?.as_str() {
            "restore" => C::Restore,
            "pair" => C::Pair {
                origin: String::new(),
                key: string("key")?,
            },
            "logout" => C::Disconnect,
            "publish" | "run" => {
                let mut meta = Meta::default();
                meta.apply_shared(&args["meta"])?;
                if let Some(preferences) = args.get("preferences") {
                    meta.preferences = preferences.clone();
                }
                let mut store = Store::from_meta(meta)?;
                for row in args["rows"]
                    .as_array_mut()
                    .ok_or("Expected rows")?
                    .drain(..)
                {
                    store.load(studio_domain::decode(row)?, Vec::new())?;
                }
                if args["op"] == "run" {
                    let run = store.start(
                        args["chat"].as_str().ok_or("Missing chat")?,
                        Some(Input::from(
                            args["text"].as_str().unwrap_or("CLI TEST MESSAGE 1"),
                        )),
                        RunOptions::default(),
                        millis(),
                    )?;
                    response = run.run_id.clone();
                    self.bridge
                        .send(C::Publish(store.patch().ok_or("Missing edit")?))?;
                    C::Run(run)
                } else {
                    store.mark_all();
                    let mut patch = store.patch().ok_or("Missing snapshot")?;
                    patch.revision = args["revision"].as_u64().ok_or("Missing revision")?;
                    C::Publish(patch)
                }
            }
            "hydrate" => C::Hydrate(string("id")?),
            "request" => C::Request {
                id: string("id")?,
                method: string("method")?,
                args: args["args"].take(),
            },
            "cancel" => C::Cancel(string("id")?),
            "upload" => C::AttachImage {
                id: string("id")?,
                name: "test.png".into(),
                bytes: vec![137, 80, 78, 71, 13, 10, 26, 10, 0],
            },
            "read" => C::ReadImage {
                id: string("id")?,
                hash: string("hash")?,
            },
            "draft" => C::Draft {
                key: string("key")?,
                text: string("text")?,
                details: Value::Null,
                updated_at: millis(),
                revision: args["revision"].as_u64().ok_or("No revision")?,
            },
            "flush" => C::Flush,
            "stop" => C::Shutdown,
            _ => return Err("Unexpected test instruction".into()),
        };
        self.bridge.send(command)?;
        Ok(response)
    }

    pub async fn next(&self) -> Result<String, String> {
        let event = self.events.recv().await.map_err(|_| "Closed")?;
        if matches!(event, E::Ready { .. }) {
            let session = self
                .sessions
                .try_recv()
                .map_err(|_| "No session")?
                .ok_or("Missing binding")?;
            assert!(session.is_connected());
        }
        if matches!(
            event,
            E::Connection {
                phase: studio_bridge::Phase::SigningOut,
                ..
            }
        ) {
            assert!(
                self.sessions
                    .try_recv()
                    .map_err(|_| "Missing sign out")?
                    .is_none()
            );
        }
        let event = match event {
            E::SyncStatus(status) => {
                json!({"kind":"sync","fleet":status.fleet_conflict,"error":status.problem.is_some(),"synced":status.synced_at.is_some(),"left":status.remaining})
            }
            E::Connection { phase, detail } => {
                json!({"kind":"phase","value":format!("{phase:?}"),"detail":detail})
            }
            E::Ready {
                binding,
                environment_id,
            } => {
                json!({"kind":"ready","workspace":binding.workspace_id,"environment":environment_id})
            }
            E::ViewerPreferences(preferences) => json!({"kind":"preferences","value":preferences}),
            E::Changes {
                changes_id,
                receipt: _,
                meta,
                upsert,
                remove,
                drafts,
                kept,
                display,
            } => {
                json!({"kind":"changes","changesId":changes_id,"meta":meta,"upsert":upsert,"remove":remove,"drafts":drafts,"kept":kept,"display":display})
            }
            E::Presence(items) => json!({"kind":"presence","items":items}),
            E::Saved(revision) => json!({"kind":"saved","revision":revision}),
            E::SaveFailed { revision, .. } => json!({"kind":"saveFailed","revision":revision}),
            E::DraftSaveFailed { revision, .. } => {
                json!({"kind":"draftSaveFailed","revision":revision})
            }
            E::DraftsSaved(revision) => json!({"kind":"draftsSaved","revision":revision}),
            E::Full(chat) => json!({"kind":"full","chat":chat}),
            E::HydrationFailed { id, error } => json!({"kind":"failed","id":id,"message":error}),
            E::CancelFailed { id, .. } => json!({"kind":"cancelFailed","id":id}),
            E::RunEvent { run_id, event } => json!({"kind":"event","id":run_id,"event":event}),
            E::Finished { run_id, result } => {
                json!({"kind":"finished","id":run_id,"result":result})
            }
            E::Response { id, result } => json!({"kind":"response","id":id,"result":result}),
            E::Image { id, result } => {
                json!({"kind":"image","id":id,"result":result.map(|data|data.len())})
            }
            E::Error(message) => json!({"kind":"error","message":message}),
            _ => return Err("Unexpected bridge event".into()),
        };
        Ok(event.to_string())
    }
}
