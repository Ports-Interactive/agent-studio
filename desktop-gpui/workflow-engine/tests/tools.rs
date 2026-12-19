//! Real host tool registration, provider JSONL and live v1 workflow documents.
//! The Codex test binary runs entirely under a new fixture profile on loopback.
#[cfg(target_family = "wasm")]
fn main() {}
#[cfg(not(target_family="wasm"))]
#[rustfmt::skip]
#[path="../../relay-client/tests/common/mod.rs"]
mod common;
#[cfg(not(target_family = "wasm"))]
#[path = "tools/cli.rs"]
mod cli;
#[cfg(not(target_family = "wasm"))]
#[path = "tools/handover.rs"]
mod handover;
#[cfg(not(target_family = "wasm"))]
#[path = "tools/pipe.rs"]
mod pipe;
#[cfg(not(target_family = "wasm"))]
fn main() {
    if cli::fixture() || studio_host::run_helper() {
        return;
    }
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
        .block_on(platform::exercise());
}
#[cfg(not(target_family = "wasm"))]
mod platform {
    use super::{cli, common::Fixture};
    use serde_json::{Value, json};
    use std::{
        collections::HashMap,
        sync::mpsc::Receiver,
        time::{Duration, Instant},
    };
    use studio_domain::{Input, RunOptions, Status, Store, decode, iso, millis, new_id};
    use studio_host::{Client, Reply};
    use studio_relay::Relay;
    use studio_workflow::{WorkflowAction as A, WorkflowUpdate as U, *};
    pub(super) fn call(client: &Client, method: &str, args: Value) -> Value {
        match client
            .request(method, args)
            .recv_timeout(Duration::from_secs(30))
            .unwrap()
        {
            Reply::Done(answer) => answer.unwrap_or_else(|msg| panic!("{method} failed: {msg}")),
            Reply::Event(_) => panic!("unexpected event"),
        }
    }
    pub(super) struct Harness {
        pub client: Client,
        pub bridge: Option<studio_bridge::Bridge>,
        diagnostic: std::path::PathBuf,
        pub store: Store,
        pub service: Option<WorkflowService>,
        active: HashMap<String, Receiver<Reply>>,
        sessions: HashMap<String, Value>,
        releases: Vec<Value>,
        answers: Vec<String>,
    }
    impl Harness {
        pub(super) fn native(client: Client, store: Store, diagnostic: std::path::PathBuf) -> Self {
            Self {
                client,
                bridge: None,
                diagnostic,
                store,
                service: None,
                active: Default::default(),
                sessions: Default::default(),
                releases: vec![],
                answers: vec![],
            }
        }
        pub(super) fn idle_after(&self, reply: &str) -> bool {
            self.active.is_empty() && self.answers.iter().any(|s| s == reply)
        }
        pub fn sync(&mut self) {
            if let Some(patch) = self.store.patch() {
                call(&self.client, "save_workspace_patch", patch.args());
                self.store.saved(patch.revision);
                if let Some(bridge) = &self.bridge {
                    bridge
                        .send(studio_bridge::Command::Publish(patch.clone()))
                        .unwrap();
                }
                if let Some(service) = &self.service {
                    service.send(A::Sync(patch)).unwrap();
                }
            }
        }
        fn run(&mut self, chat: &str, text: &str) -> Value {
            let options = RunOptions {
                mission: self.sessions.get(chat).cloned(),
                ..Default::default()
            };
            let run = self
                .store
                .start(chat, Some(Input::from(text)), options, millis())
                .unwrap();
            self.sync();
            let id = run.chat.messages.last().unwrap().id.clone();
            let receiver = self.client.request("run_agent", run.args().unwrap());
            self.active.insert(run.run_id.clone(), receiver);
            json!({"replyId":id})
        }
        pub fn poll(&mut self) {
            let mut done = vec![];
            for (run, rx) in &self.active {
                while let Ok(reply) = rx.try_recv() {
                    match reply {
                        Reply::Event(value) => {
                            self.store.apply(run, decode(value).unwrap());
                        }
                        Reply::Done(result) => {
                            assert_eq!(
                                result.unwrap_or_else(|e| panic!(
                                    "{e} {}",
                                    std::fs::read_to_string(&self.diagnostic).unwrap_or_default()
                                )),
                                "complete"
                            );
                            let chat = self
                                .store
                                .finish(run, Status::Complete, None, None, millis())
                                .unwrap();
                            self.answers.push(
                                self.store
                                    .get(&chat)
                                    .unwrap()
                                    .messages
                                    .last()
                                    .unwrap()
                                    .text(),
                            );
                            done.push(run.clone());
                            break;
                        }
                    }
                }
            }
            if !done.is_empty() {
                for run in done {
                    self.active.remove(&run);
                }
                self.sync();
            }
            self.releases.retain(|args| {
                let chat = args["conversationId"].as_str().unwrap();
                if self.store.get(chat).unwrap().running().is_some() {
                    return true;
                }
                call(&self.client, "release_conversation", args.clone());
                false
            });
        }
        pub fn update(&mut self, update: U) {
            match update {
                U::Host { id, method, args } => {
                    let response = match method.as_str() {
                        "startChat" => {
                            let chat = args["id"].as_str().unwrap();
                            let at = iso(millis());
                            let row = json!({"id":chat,"settings":args["settings"],"title":args["title"],"location":args["location"],"createdAt":at,"updatedAt":at,"messages":[]});
                            self.store.insert(decode(row).unwrap()).unwrap();
                            if let Some(binding) = args.get("mission") {
                                self.sessions.insert(chat.into(), binding.clone());
                            }
                            self.run(chat, args["text"].as_str().unwrap())
                        }
                        "sendToChat" => self.run(
                            args["conversationId"].as_str().unwrap(),
                            args["text"].as_str().unwrap(),
                        ),
                        "releaseChat" => {
                            self.releases.push(args);
                            Value::Null
                        }
                        "refreshUsage" => Value::Null,
                        "screens" => call(
                            &self.client,
                            "manage_screen",
                            json!({"request":args["request"]}),
                        ),
                        _ => panic!("unexpected host request: {method}"),
                    };
                    self.service
                        .as_ref()
                        .unwrap()
                        .send(A::HostResult {
                            id,
                            result: Ok(response),
                        })
                        .unwrap();
                }
                U::Alert { run_id, alert } if self.bridge.is_none() && alert.kind == "question" => {
                    let request = self.service.as_ref().unwrap();
                    request.send(A::Watch(vec![run_id])).unwrap();
                }
                U::Opened(doc) if self.bridge.is_none() => {
                    let body = doc.doc.run().unwrap();
                    if let Some(q) = body.questions.iter().find(|q| q.status == "pending") {
                        self.service
                            .as_ref()
                            .unwrap()
                            .send(A::Answer {
                                id: doc.doc.id.clone(),
                                request_id: q.id.clone(),
                                answers: vec![json!({"id":"name","values":["Yes"]})],
                                skipped: false,
                            })
                            .unwrap();
                    }
                }
                U::Error(e) => panic!("Service error: {e}"),
                _ => {}
            }
        }
    }
    pub(super) async fn exercise() {
        let temp = tempfile::Builder::new()
            .prefix("qa-workflow-tools-")
            .tempdir_in("target")
            .unwrap();
        let dir = temp.path().join("cli");
        cli::stage(&dir);
        let client = Client::start_with_cli_dir(&temp.path().join("profile"), &dir).unwrap();
        let mut install = call(&client, "get_installation", json!({}));
        install["name"] = "Loopback".into();
        let local = install["id"].as_str().unwrap().to_owned();
        let (account, connection, caller) = (new_id(), new_id(), new_id());
        let at = iso(millis());
        let mut store=Store::open(json!({"version":3,"preferences":studio_domain::Meta::default().preferences,"fleet":{
        "computers":[{"id":install["computerId"],"name":"Desk"}],"environments":[install],
        "accounts":[{"id":account,"name":"Fixture","purpose":"work","provider":"codex"}],
        "connections":[{"id":connection,"environmentId":local,"accountId":account,"profile":"isolated","sharedContext":"none"}]
    },"conversations":[{"id":caller,"title":"Caller","settings":{"provider":"codex","connectionId":connection,"model":"","reasoning":"","instructions":""},"createdAt":at,"updatedAt":at,"messages":[]}]})).unwrap();
        store.mark_all();
        let mut harness = Harness::native(client.clone(), store, dir.join("fixture-failure.txt"));
        if std::env::args().any(|s| s == "--pipe") {
            return super::pipe::paired(
                harness,
                temp.path().join("profile"),
                local,
                connection,
                caller,
            )
            .await;
        }
        let mut relay = Fixture::start();
        let signals = client.events();
        harness.run(&caller, "Trial parent agent");
        // The first call predates the service. Recovery must read the authoritative
        // pending list, without a broadcast or a second provider request.
        let first = loop {
            let (name, signal) = signals.recv_timeout(Duration::from_secs(20)).unwrap();
            if name == "studio-workflow-call" {
                break signal;
            }
        };
        assert_eq!(first["tool"], "workflow_list");
        let session = Relay::pair(&relay.origin, &local, &relay.key, None)
            .await
            .unwrap();
        let mut records = WorkflowStore::remote(session.clone()).unwrap();
        let (tx, rx) = async_channel::unbounded();
        tx.try_send(Some(session)).unwrap();
        let (service, events) = WorkflowService::desktop(client.clone(), local.clone(), rx);
        harness.service = Some(service.clone());
        harness.store.mark_all();
        harness.sync();
        service.send(A::Presence(decode(json!([{"environmentId":local,"online":true,"seenAt":millis(),"running":[],"connections":[{"connectionId":connection,"installed":true,"auth":"ready","detail":""}]}])).unwrap())).unwrap();
        let start = Instant::now();
        let mut tools = vec!["workflow_list".to_owned()];
        loop {
            assert!(
                start.elapsed() < Duration::from_secs(90),
                "timed out after {tools:?}, answers {:?}",
                harness.answers
            );
            while let Ok((name, mut value)) = signals.try_recv() {
                if name == "studio-workflow-call" {
                    tools.push(value["tool"].as_str().unwrap().to_owned());
                    // The actual host must own the parameters. A deliberately altered
                    // duplicate notification must not create a second definition.
                    let original = value.clone();
                    value["tool"] = "workflow_save".into();
                    value["input"] = json!({"name":"Forged","nodes":[],"edges":[]});
                    service.send(A::Tool(value)).unwrap();
                    service.send(A::Tool(original)).unwrap();
                }
            }
            while let Ok(update) = events.try_recv() {
                harness.update(update);
            }
            harness.poll();
            if harness.active.is_empty()
                && harness
                    .answers
                    .iter()
                    .any(|s| s == "Parent received both results")
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(harness.answers.iter().any(|s| s == "Worker delivered"));
        assert!(harness.answers.iter().any(|s| s == "Coordinator finished"));
        assert_eq!(tools.iter().filter(|s| *s == "workflow_status").count(), 2);
        let index = records.list(0).await.unwrap();
        assert_eq!(index.docs.len(), 4);
        assert!(
            index
                .docs
                .iter()
                .filter(|d| d.kind == "run")
                .all(|d| d.status.as_deref() == Some("completed"))
        );
        let id = &index
            .docs
            .iter()
            .find(|d| d.mode.as_deref() == Some("dynamic"))
            .unwrap()
            .id;
        let run = records.one(id).await.unwrap().unwrap().run().unwrap();
        assert_eq!(run.tasks[0].status, "done");
        assert_eq!(run.questions[0].status, "answered");
        assert_eq!(run.sessions.len(), 1);
        assert_eq!(run.children.len(), 1);
        assert_eq!(run.children[0].status, "completed");
        assert_eq!(run.timers[0].status, "fired");
        assert!(harness.answers.iter().any(|s| s == "Worker revised"));
        assert_eq!(
            call(&client, "pending_workflow_calls", json!({})),
            json!([])
        );
        assert!(
            relay.command("counts")["POST /v1/workflows/read"]
                .as_u64()
                .unwrap()
                > 0
        );
        service.send(A::Shutdown).unwrap();
        while events.recv().await.is_ok() {}
        client.shutdown();
        super::handover::exercise().await;
        println!(
            "Passed Codex protocol journey with pending call recovery, modified duplicate events, a static run, two blocking waits, autonomous mission and worker, answer and completion. Calls: {tools:?}"
        );
    }
}
