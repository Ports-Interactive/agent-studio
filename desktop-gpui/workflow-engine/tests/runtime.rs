//! Two real v1 relay clients, an isolated host and a synthetic Codex executable.
//! No live workspace, account, network provider or desktop notification service.
#[cfg(target_family = "wasm")]
fn main() {}
#[cfg(not(target_family="wasm"))]
#[rustfmt::skip]
#[path="../../relay-client/tests/common/mod.rs"]
mod common;
#[cfg(not(target_family="wasm"))]
#[rustfmt::skip]
#[path="../../host/tests/support/mod.rs"]
mod support;
#[cfg(not(target_family = "wasm"))]
fn id() -> String {
    studio_domain::new_id()
}
#[cfg(not(target_family = "wasm"))]
fn main() {
    if support::fixture(|_, _| panic!("terminal profile in isolated relay test"))
        || studio_host::run_helper()
    {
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
    use super::{common::Fixture, id as uuid, support};
    use serde_json::{Value, json};
    use std::time::Duration;
    use studio_domain::{Input, RunOptions, Status, Store, decode, iso, millis};
    use studio_host::{Client, Reply};
    use studio_relay::Relay;
    use studio_workflow::{WorkflowAction as A, WorkflowUpdate as U, *};

    const WAIT: Duration = Duration::from_secs(30);
    fn call(client: &Client, method: &str, args: Value) -> Value {
        match client.request(method, args).recv_timeout(WAIT).unwrap() {
            Reply::Done(answer) => answer.unwrap_or_else(|e| panic!("{method} failed: {e}")),
            Reply::Event(_) => panic!("unexpected event from {method}"),
        }
    }
    struct Desktop {
        client: Client,
        service: WorkflowService,
        events: async_channel::Receiver<U>,
        store: Store,
        notices: Vec<RunAlert>,
        released: Vec<bool>,
    }
    impl Desktop {
        async fn wait_for_drivers(&self, count: usize) {
            tokio::time::timeout(WAIT, async {
                while self.service.driven_runs() != count {
                    tokio::time::sleep(Duration::from_millis(30)).await;
                }
            })
            .await
            .expect("workflow driver count");
        }
        fn sync(&mut self) {
            let patch = self.store.patch().unwrap();
            call(&self.client, "save_workspace_patch", patch.args());
            self.store.saved(patch.revision);
            self.service.send(A::Sync(patch)).unwrap();
        }
        fn provider(&mut self, args: &Value) -> String {
            let chat = args["id"].as_str().unwrap();
            let at = iso(millis());
            let row = json!({"id":chat,"title":args["title"],"settings":args["settings"],"location":args["location"],
            "createdAt":at,"updatedAt":at,"messages":[]});
            self.store.insert(decode(row).unwrap()).unwrap();
            let text = args["text"].as_str().unwrap();
            assert_eq!(text, "CLI TEST MESSAGE blue");
            let run = self
                .store
                .start(
                    chat,
                    Some(Input::from(text)),
                    RunOptions::default(),
                    millis(),
                )
                .unwrap();
            let reply = run.chat.messages.last().unwrap().id.clone();
            self.sync();
            let events = self.client.request("run_agent", run.args().unwrap());
            let mut streamed = false;
            loop {
                match events.recv_timeout(WAIT).unwrap() {
                    Reply::Event(event) => {
                        streamed |= event["kind"] == "text" && event["text"] == "Codex answer";
                        self.store.apply(&run.run_id, decode(event).unwrap());
                    }
                    Reply::Done(result) => {
                        assert_eq!(result.unwrap(), "complete");
                        break;
                    }
                }
            }
            assert!(streamed);
            self.store
                .finish(&run.run_id, Status::Complete, None, None, millis())
                .unwrap();
            self.sync();
            assert_eq!(
                self.store
                    .get(chat)
                    .unwrap()
                    .messages
                    .last()
                    .unwrap()
                    .text(),
                "Codex answer"
            );
            reply
        }
        async fn next(&mut self) -> U {
            loop {
                let update = tokio::time::timeout(WAIT, self.events.recv())
                    .await
                    .unwrap()
                    .unwrap();
                match update {
                    U::Alert { alert, .. } => self.notices.push(alert),
                    U::Host { id, method, args } if method == "releaseChat" => {
                        self.released.push(args["closed"].as_bool().unwrap());
                        let result = call(&self.client, "release_conversation", args);
                        self.service
                            .send(A::HostResult {
                                id,
                                result: Ok(result),
                            })
                            .unwrap();
                    }
                    U::Host { id, method, .. } if method == "refreshUsage" => {
                        self.service
                            .send(A::HostResult {
                                id,
                                result: Ok(Value::Null),
                            })
                            .unwrap();
                    }
                    other => return other,
                }
            }
        }
        async fn until(&mut self, test: impl Fn(&U) -> bool) -> U {
            loop {
                let event = self.next().await;
                if test(&event) {
                    return event;
                }
                match event {
                    U::Host { method, .. } => panic!("Unexpected {method}"),
                    U::Error(e) => panic!("Unexpected error: {e}"),
                    U::Response { result: Err(e), .. } => panic!("Unexpected failure: {e}"),
                    _ => {}
                }
            }
        }
        async fn status(&mut self, test: impl Fn(&WorkflowRun) -> bool) -> WorkflowRun {
            let event = self
                .until(|u| matches!(u,U::Opened(doc) if test(&doc.doc.run().unwrap())))
                .await;
            let U::Opened(doc) = event else {
                unreachable!()
            };
            doc.doc.run().unwrap()
        }
        fn refresh(&self) {
            self.service.send(A::Refresh).unwrap();
        }
    }
    mod late_commands;
    pub(super) async fn exercise() {
        let mut relay = Fixture::start();
        let temp = tempfile::Builder::new()
            .prefix("qa-workflow-run-")
            .tempdir_in("target")
            .unwrap();
        let dir = temp.path().join("cli");
        support::stage(&dir);
        let client = Client::start_with_cli_dir(&temp.path().join("profile"), &dir).unwrap();
        let mut install = call(&client, "get_installation", json!({}));
        install["name"] = "Loopback".into();
        let local = install["id"].as_str().unwrap().to_owned();
        let (account, connection, other) = (uuid(), uuid(), uuid());
        let mut store=Store::open(json!({"version":3,"preferences":studio_domain::Meta::default().preferences,"fleet":{
        "computers":[{"id":install["computerId"],"name":"Desk"}],"environments":[install],
        "accounts":[{"id":account,"name":"Fixture","purpose":"work","provider":"codex"}],
        "connections":[{"id":connection,"environmentId":local,"accountId":account,"profile":"isolated","sharedContext":"none"}]
    },"conversations":[]})).unwrap();
        store.mark_all();
        let first = Relay::pair(&relay.origin, &local, &relay.key, None)
            .await
            .unwrap();
        let second = Relay::pair(&relay.origin, &other, &relay.key, None)
            .await
            .unwrap();
        let mut remote = WorkflowStore::remote(second).unwrap();
        let (doc, run) = (uuid(), uuid());
        let mut def = new_definition("Runtime", json!({"kind":"user"}), millis()).unwrap();
        let mut prev = def.graph.nodes[0].id.clone();
        for (kind, key, config) in [
            (
                "ask",
                "color",
                json!({"question":"Color?","choices":["blue","green"]}),
            ),
            (
                "agent",
                "work",
                json!({"provider":"codex","connectionId":connection,"prompt":"CLI TEST MESSAGE {{color.output}}"}),
            ),
            ("end", "done", json!({"output":"Result: {{work.output}}"})),
        ] {
            let node = WorkflowNode {
                kind: kind.into(),
                id: key.into(),
                key: key.into(),
                title: key.into(),
                config,
                ..Default::default()
            };
            def.graph.edges.push(WorkflowEdge {
                id: uuid(),
                source: prev,
                target: key.into(),
                ..Default::default()
            });
            prev = node.id.clone();
            def.graph.nodes.push(node);
        }
        remote
            .action(
                A::Save {
                    id: doc.clone(),
                    expected: None,
                    base: None,
                    body: Box::new(def),
                },
                &other,
                millis(),
            )
            .await
            .unwrap();
        remote
            .action(
                A::Start {
                    id: run.clone(),
                    definition_id: doc,
                    inputs: Default::default(),
                    driver: RunDriverChoice {
                        preferred: local.clone(),
                        ..Default::default()
                    },
                    trigger: None,
                },
                &other,
                millis(),
            )
            .await
            .unwrap();
        assert!(remote.lease(&run, 60_000, false).await.unwrap().granted);
        let (tx, rx) = async_channel::unbounded();
        tx.try_send(Some(first)).unwrap();
        let (service, events) = WorkflowService::desktop(client.clone(), local.clone(), rx);
        let mut desktop = Desktop {
            client: client.clone(),
            service,
            events,
            store,
            notices: vec![],
            released: vec![],
        };
        desktop.sync();
        desktop.service.send(A::Presence(decode(json!([{"environmentId":local,"online":true,"seenAt":millis(),"running":[],"connections":[{"connectionId":connection,"installed":true,"auth":"ready","detail":""}]}])).unwrap())).unwrap();
        desktop.service.send(A::Watch(vec![run.clone()])).unwrap();
        desktop.status(|body| body.questions.is_empty()).await;
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(desktop.service.driven_runs(), 0, "lease is held elsewhere");
        assert!(
            remote
                .one(&run)
                .await
                .unwrap()
                .unwrap()
                .run()
                .unwrap()
                .questions
                .is_empty()
        );
        remote.lease(&run, 60_000, true).await.unwrap();
        desktop.refresh();
        let question = desktop
            .status(|body| !body.questions.is_empty())
            .await
            .questions
            .remove(0);
        assert_eq!(question.status, "pending");
        desktop.wait_for_drivers(1).await;
        assert_eq!(desktop.notices.len(), 1);
        assert!(!remote.lease(&run, 60_000, false).await.unwrap().granted);
        let command = |kind: &str| A::Command {
            id: run.clone(),
            kind: kind.into(),
            activation_id: None,
            driver: None,
        };
        remote
            .action(command("pause"), &other, millis())
            .await
            .unwrap();
        remote
            .action(
                A::Answer {
                    id: run.clone(),
                    request_id: question.id,
                    answers: vec![json!({"id":"answer","values":["blue"]})],
                    skipped: false,
                },
                &other,
                millis(),
            )
            .await
            .unwrap();
        desktop.refresh();
        desktop
            .status(|body| body.status == "paused" && !body.handled.is_empty())
            .await;
        desktop.wait_for_drivers(0).await;
        remote
            .action(command("resume"), &other, millis())
            .await
            .unwrap();
        // The write is initially rejected. The next succeeds but loses the response.
        // No provider is allowed to start until a subsequent read confirms it.
        relay.command("fail-workflow");
        desktop.refresh();
        desktop.until(|event| matches!(event, U::Error(_))).await;
        assert!(
            remote
                .one(&run)
                .await
                .unwrap()
                .unwrap()
                .run()
                .unwrap()
                .agents
                .is_empty()
        );
        relay.command("lose-workflow");
        desktop.refresh();
        desktop.until(|event| matches!(event, U::Error(_))).await;
        let intent = remote.one(&run).await.unwrap().unwrap().run().unwrap();
        assert_eq!(intent.agents.len(), 1);
        desktop.refresh();
        let U::Host { id, args, .. } = desktop
            .until(|event| matches!(event,U::Host{method,..} if method=="startChat"))
            .await
        else {
            unreachable!()
        };
        assert_eq!(args["id"], intent.agents[0].conversation_id);
        desktop.wait_for_drivers(1).await;
        let reply = desktop.provider(&args);
        desktop
            .service
            .send(A::HostResult {
                id,
                result: Ok(json!({"replyId":reply})),
            })
            .unwrap();
        let ended = desktop.status(|body| !body.active()).await;
        assert_eq!(ended.status, "completed");
        desktop.wait_for_drivers(0).await;
        assert_eq!(ended.output.as_deref(), Some("Result: Codex answer"));
        assert_eq!(desktop.released, vec![false, true]);
        assert_eq!(desktop.notices.len(), 2);
        let history = remote
            .read(
                std::slice::from_ref(&run),
                &std::collections::BTreeMap::from([(run.clone(), 0)]),
            )
            .await
            .unwrap();
        assert_eq!(
            history.events[&run]
                .iter()
                .filter(|e| e.text == "work started")
                .count(),
            1
        );
        assert_eq!(
            history.events[&run]
                .iter()
                .filter(|e| e.kind == "driver")
                .count(),
            1
        );
        assert!(remote.lease(&run, 60_000, false).await.unwrap().granted);
        late_commands::exercise(&mut desktop, &mut remote, &local, &other, &tx).await;
        desktop.service.send(A::Shutdown).unwrap();
        while let Ok(update) = tokio::time::timeout(WAIT, desktop.events.recv())
            .await
            .unwrap()
        {
            assert!(!matches!(update, U::Host { .. } | U::Error(_)));
        }
        client.shutdown();
        println!(
            "Passed two desktops, lease exclusion, answer while paused, lost save response, one synthetic Codex CLI run, streamed answer and release."
        );
    }
}
