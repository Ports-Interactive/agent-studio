//! Native scheduler and persistent queue against isolated host files and a real v1
//! relay. A test command emits constant JSON in the fixture directory.
#[cfg(not(target_family="wasm"))]
#[rustfmt::skip]
#[path="../../relay-client/tests/common/mod.rs"]
mod common;
#[cfg(target_family = "wasm")]
fn main() {}
#[cfg(not(target_family = "wasm"))]
fn main() {
    if studio_host::run_helper() {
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
    use super::common::Fixture;
    use serde_json::{Value, json};
    use std::{
        process::{Command, Stdio},
        sync::Arc,
        time::{Duration, Instant},
    };
    use studio_domain::{Meta, Patch, decode, iso, millis, new_id};
    use studio_host::{Client, Reply};
    use studio_relay::Relay;
    use studio_workflow::{WorkflowAction as A, WorkflowUpdate as U, *};

    fn host(client: &Client, method: &str, args: Value) -> Value {
        let reply = client
            .request(method, args)
            .recv_timeout(Duration::from_secs(30))
            .unwrap();
        let Reply::Done(value) = reply else {
            panic!("unexpected provider event")
        };
        value.unwrap_or_else(|e| panic!("Host request {method} failed: {e}"))
    }
    fn delivery(
        origin: &str,
        definition: &str,
        node: &str,
        secret: &str,
        signing: &str,
    ) -> [String; 2] {
        let mut helper = Command::new("node")
            .arg("tests/hooks.mjs")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        serde_json::to_writer(helper.stdin.take().unwrap(),&json!({"origin":origin,"definition":definition,"node":node,"secret":secret,"signing":signing})).unwrap();
        let result = helper.wait_with_output().unwrap();
        assert!(result.status.success());
        serde_json::from_slice(&result.stdout).unwrap()
    }
    async fn define(
        store: &mut WorkflowStore,
        local: &str,
        config: Value,
        output: &str,
        ask: bool,
    ) -> (String, String) {
        let id = new_id();
        let mut def = new_definition(
            config["trigger"].as_str().unwrap(),
            json!({"kind":"user"}),
            millis(),
        )
        .unwrap();
        def.runs_on = local.into();
        let start = &mut def.graph.nodes[0];
        start.config = node_config("start", &config).unwrap();
        let point = start.id.clone();
        for kind in ["ask", "end"] {
            if kind == "ask" && !ask {
                continue;
            }
            let mut node = new_node(kind, Point::default(), &def.graph).unwrap();
            node.config = if kind == "ask" {
                node_config("ask", &json!({"question":"Continue?"})).unwrap()
            } else {
                node_config("end", &json!({"output":output})).unwrap()
            };
            def.graph.edges.push(WorkflowEdge {
                id: fresh_node_id(),
                source: def.graph.nodes.last().unwrap().id.clone(),
                source_port: "out".into(),
                target: node.id.clone(),
            });
            def.graph.nodes.push(node);
        }
        def.validate().unwrap();
        assert!(matches!(
            store
                .put(&id, "definition", None, &json!(def), &[])
                .await
                .unwrap(),
            PutResult::Written { .. }
        ));
        (id, point)
    }
    struct Run {
        client: Client,
        service: WorkflowService,
        events: async_channel::Receiver<U>,
        _sessions: async_channel::Sender<Option<Relay>>,
        index: Arc<WorkflowIndex>,
        commands: u32,
        refreshes: u32,
    }
    impl Run {
        fn open(client: &Client, session: &Relay) -> Self {
            let (tx, rx) = async_channel::unbounded();
            tx.try_send(Some(session.clone())).unwrap();
            let (service, events) =
                WorkflowService::desktop(client.clone(), session.environment().into(), rx);
            Self {
                client: client.clone(),
                service,
                events,
                _sessions: tx,
                index: Default::default(),
                commands: 0,
                refreshes: 0,
            }
        }
        fn send(&self, msg: A) {
            self.service.send(msg).unwrap();
        }
        async fn close(self) {
            self.send(A::Shutdown);
            while self.events.recv().await.is_ok() {}
        }
        fn observe(&mut self, event: U) {
            match event {
                U::Index(index) => self.index = index,
                U::Host { id, method, args } => {
                    let value = match method.as_str() {
                        "refreshUsage" => {
                            self.refreshes += 1;
                            Value::Null
                        }
                        "screens" => {
                            if args["request"]["op"] == "command" {
                                self.commands += 1;
                            }
                            host(
                                &self.client,
                                "manage_screen",
                                json!({"request":args["request"]}),
                            )
                        }
                        _ => panic!("unexpected workflow method {method}"),
                    };
                    self.send(A::HostResult {
                        id,
                        result: Ok(value),
                    });
                }
                U::Error(e) | U::Response { result: Err(e), .. } => panic!("Workflow error: {e}"),
                _ => {}
            }
        }
        async fn until(&mut self, label: &str, done: impl Fn(&Self) -> bool) {
            let started = Instant::now();
            while !done(self) {
                assert!(
                    started.elapsed() < Duration::from_secs(45),
                    "{label}: {:?} / {:?}",
                    self.index
                        .summaries
                        .values()
                        .map(|s| (&s.title, &s.status, s.questions, s.pending))
                        .collect::<Vec<_>>(),
                    self.index.watches
                );
                match tokio::time::timeout(Duration::from_millis(900), self.events.recv()).await {
                    Ok(Ok(e)) => self.observe(e),
                    Ok(Err(_)) => panic!("workflow service closed"),
                    Err(_) => self.send(A::Refresh),
                }
            }
        }
        fn runs(&self, kind: &str) -> Vec<&WorkflowSummary> {
            self.index
                .summaries
                .values()
                .filter(|s| s.kind == "run" && s.title == kind)
                .collect()
        }
        fn finished(&self, kind: &str) -> Vec<&WorkflowSummary> {
            self.runs(kind)
                .into_iter()
                .filter(|s| s.status.as_deref() == Some("completed"))
                .collect()
        }
        async fn answer(&self, store: &mut WorkflowStore, id: &str) {
            let run = store.one(id).await.unwrap().unwrap().run().unwrap();
            let q = run
                .questions
                .iter()
                .find(|q| q.status == "pending")
                .unwrap();
            self.send(A::Answer {
                id: id.into(),
                request_id: q.id.clone(),
                answers: vec![json!({"id":q.questions[0]["id"],"values":["Yes"]})],
                skipped: false,
            });
        }
        fn chat(&self, patch: &Patch, msg: &str) {
            let mut copy = patch.clone();
            let chat = Arc::make_mut(&mut copy.upsert[0]);
            Arc::make_mut(&mut chat.messages[0]).id = msg.into();
            self.send(A::Sync(copy));
        }
        fn usage(&self, connection: &str, pct: u32) {
            self.send(A::Usage{connection_id:connection.into(),snapshot:json!({
                "provider":"codex","connectionId":connection,"checkedAt":millis(),"detail":"",
                "windows":[{"id":"short","label":"5h","usedPercent":pct,"bucket":"codex","windowMinutes":300,"resetsAt":iso(millis()+3_600_000)}]
            })});
        }
        fn presence(&self, env: &str, online: bool) {
            self.send(A::Presence(decode(json!([{"environmentId":env,"online":online,"seenAt":millis(),"running":[],"connections":[]}])).unwrap()));
        }
    }
    async fn output(store: &mut WorkflowStore, id: &str) -> String {
        store
            .one(id)
            .await
            .unwrap()
            .unwrap()
            .run()
            .unwrap()
            .output
            .unwrap()
    }
    pub(super) async fn exercise() {
        let mut fixture = Fixture::start();
        let tmp = tempfile::Builder::new()
            .prefix("qa-automatic-")
            .tempdir_in("target")
            .unwrap();
        let cli = tmp.path().join("empty-cli");
        std::fs::create_dir_all(&cli).unwrap();
        let client = Client::start_with_cli_dir(&tmp.path().join("profile"), &cli).unwrap();
        let install = host(&client, "get_installation", json!({}));
        let local = install["id"].as_str().unwrap();
        let remote = new_id();
        let session = Relay::pair(&fixture.origin, local, &fixture.key, None)
            .await
            .unwrap();
        let mut store = WorkflowStore::remote(session.clone()).unwrap();
        let (account, connection, computer, chat) = (new_id(), new_id(), new_id(), new_id());
        let at = iso(millis());
        let meta=Meta{fleet:decode(json!({
            "computers":[{"id":install["computerId"],"name":"Desk"},{"id":computer,"name":"Other"}],
            "environments":[install,{"id":remote,"name":"Remote","computerId":computer,"platform":"windows"}],
            "accounts":[{"id":account,"provider":"codex","name":"Trial account","purpose":"work"}],
            "connections":[{"id":connection,"accountId":account,"environmentId":local,"profile":"isolated","sharedContext":"none"}]
        })).unwrap(),..Default::default()};
        let row=decode(json!({"id":chat,"title":"Test topic","createdAt":at,"updatedAt":at,
            "settings":{"provider":"codex","connectionId":connection,"model":"fixture","reasoning":"","instructions":""},
            "location":{"environmentId":remote,"executionEnvironmentId":local,"computerId":computer,"path":"worktree"},
            "worktree":{"folder":"C:/Project/repo"},
            "messages":[{"id":new_id(),"role":"assistant","status":"complete","createdAt":at,"blocks":[{"type":"markdown","text":"Answer"}]}]
        })).unwrap();
        let patch = Patch {
            revision: 1,
            index: Arc::new(meta),
            observed: None,
            order: vec![chat],
            removed: Vec::new(),
            upsert: vec![Arc::new(row)],
            restore: Default::default(),
        };
        define(
            &mut store,
            local,
            json!({"trigger":"schedule","schedules":[{"id":"s1","every":"hours","interval":6}]}),
            "{{trigger.kind}}",
            false,
        )
        .await;
        let (chat_def,chat_node)=define(&mut store,local,json!({"trigger":"chat","chat":{"title":"TEST","path":"c:\\project","environmentId":local,"provider":"codex","events":["completed"]},"overlap":"queue"}),"{{trigger.json.reply}}",true).await;
        define(&mut store,local,json!({"trigger":"workflow","workflow":{"workflowId":chat_def,"statuses":["completed"]}}),"{{trigger.json.status}}",false).await;
        define(
            &mut store,
            local,
            json!({"trigger":"usage","usage":{"connectionId":connection}}),
            "{{trigger.json.account}}",
            false,
        )
        .await;
        define(
            &mut store,
            local,
            json!({"trigger":"computer","computer":{"event":"online","environmentId":remote}}),
            "{{trigger.json.computer}}",
            false,
        )
        .await;
        let secret = webhook_secret().unwrap();
        let signing = webhook_secret().unwrap();
        let (hook,node)=define(&mut store,local,json!({"trigger":"webhook","webhook":{"secret":secret,"signing":signing},"overlap":"queue"}),"{{trigger.json.title}} {{trigger.headers.x-github-event}}",true).await;
        let items = tmp.path().join("watch-items.json");
        let nested = format!("{}42{}", "[".repeat(512), "]".repeat(512));
        std::fs::write(
            &items,
            format!(r#"[{{"id":"a","v":1,"nested":{nested}}},{{"id":"a","v":2}}]"#),
        )
        .unwrap();
        let script = if cfg!(windows) {
            "Get-Content -LiteralPath ./watch-items.json -Raw"
        } else {
            "cat ./watch-items.json"
        };
        let (watch,watch_node)=define(&mut store,local,json!({"trigger":"watch","watch":{"initial":true,"version":"v","every":30,
            "location":{"environmentId":local,"computerId":install["computerId"],"path":tmp.path().canonicalize().unwrap()},
            "shell":if cfg!(windows){"powershell"}else{"bash"},"script":script}}),"{{trigger.id}} {{trigger.json.v}}",false).await;
        let mut app = Run::open(&client, &session);
        app.presence(&remote, false);
        app.usage(&connection, 100);
        app.send(A::Sync(patch.clone()));
        app.until("initial watch and schedule", |a| {
            !a.finished("schedule").is_empty() && !a.finished("watch").is_empty()
        })
        .await;
        assert_eq!(app.commands, 1);
        assert_eq!(app.refreshes, 1);
        assert_eq!(app.index.watches.values().next().unwrap().items, Some(1));
        assert_eq!(
            output(&mut store, &app.finished("watch")[0].id).await,
            "a 1"
        );
        let nested_watch = app.finished("watch")[0].id.clone();
        let watch_result = store
            .one(&nested_watch)
            .await
            .unwrap()
            .unwrap()
            .run()
            .unwrap();
        assert_eq!(watch_result, watch_result.clone());
        let first_step = watch_result.activations[0].output.as_ref().unwrap();
        let mut leaf = &first_step.json.as_ref().unwrap()["nested"];
        for _ in 0..512 {
            leaf = &leaf[0];
        }
        assert_eq!(leaf, 42);
        // The portable archive preserves every document with its body.
        // Check that a saved nested worker result reconstructs the exact
        // typed run and matches the event sequence, without recursive Value.
        #[derive(serde::Deserialize)]
        struct Section<'a> {
            #[serde(borrow)]
            docs: Vec<&'a serde_json::value::RawValue>,
            events: std::collections::BTreeMap<String, Vec<WorkflowEvent>>,
        }
        let encoded = store.export_all().await.unwrap().compact();
        let Section { docs, events } = serde_json::from_str(&encoded).unwrap();
        let mut found = false;
        for item in docs {
            let doc = WorkflowDoc::from_json(item.get()).unwrap();
            if doc.id == nested_watch {
                assert!(!found);
                assert_eq!(doc.run().unwrap(), watch_result);
                assert!(!events[&nested_watch].is_empty());
                assert!(WorkflowDoc::from_json(&item.get()[..item.get().len() - 1]).is_err());
                found = true;
            }
        }
        assert!(found);
        for kind in ["chat", "usage", "workflow", "computer"] {
            assert!(app.runs(kind).is_empty(), "{kind} fired on startup");
        }
        let [first, second] = delivery(&fixture.origin, &hook, &node, &secret, &signing);
        assert_eq!(first, delivery_run_id(&hook, &node, "first"));
        app.send(A::Refresh);
        let (a, b) = (new_id(), new_id());
        app.chat(&patch, &a);
        app.presence(&remote, true);
        app.usage(&connection, 20);
        app.until(
            "hook and chat awaiting answers, usage reset, computer online",
            |app| {
                app.runs("chat").iter().any(|s| s.questions == 1)
                    && app.runs("webhook").iter().any(|s| s.questions == 1)
                    && app.finished("computer").len() == 1
                    && app.finished("usage").len() == 1
            },
        )
        .await;
        assert_eq!(app.runs("webhook").len(), 2);
        assert_eq!(app.index.summaries[&second].pending, Some(true));
        assert_eq!(
            output(&mut store, &app.finished("usage")[0].id).await,
            "Trial account"
        );
        assert_eq!(
            output(&mut store, &app.finished("computer")[0].id).await,
            "Other"
        );
        let first_run = store.one(&first).await.unwrap().unwrap().run().unwrap();
        assert!(
            first_run
                .trigger
                .unwrap()
                .headers
                .unwrap()
                .keys()
                .all(|k| !k.contains("secret") && !k.contains("signature"))
        );
        let key = |id: &str| event_run_id(&chat_def, &chat_node, &format!("chat:completed:{id}"));
        assert!(app.index.summaries.contains_key(&key(&a)));
        app.chat(&patch, &b);
        let start = Instant::now();
        loop {
            let body = host(
                &client,
                "workflow_file_read",
                json!({"name":"triggers.json"}),
            );
            let saved: Value = serde_json::from_str(body.as_str().unwrap()).unwrap();
            if saved["queue"][0]["runId"] == key(&b) {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(12),
                "chat event did not enter its queue"
            );
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
        assert_eq!(app.runs("chat").len(), 1);
        app.close().await;
        fixture.command("restart");
        let mut app = Run::open(&client, &session);
        app.presence(&remote, true);
        app.usage(&connection, 20);
        app.chat(&patch, &b);
        app.until("historical watch", |a| {
            !a.index.watches.is_empty() && a.runs("chat").len() == 1
        })
        .await;
        assert_eq!(app.commands, 0);
        app.answer(&mut store, &first).await;
        app.answer(&mut store, &key(&a)).await;
        app.until("queue and second hook", |app| {
            app.index
                .summaries
                .get(&key(&b))
                .is_some_and(|s| s.questions == 1)
                && app
                    .index
                    .summaries
                    .get(&second)
                    .is_some_and(|s| s.questions == 1)
        })
        .await;
        app.answer(&mut store, &second).await;
        app.answer(&mut store, &key(&b)).await;
        app.until("both workflow-ending triggers", |app| {
            app.finished("workflow").len() == 2 && app.finished("webhook").len() == 2
        })
        .await;
        assert_eq!(app.commands, 0);
        assert_eq!(app.finished("watch").len(), 1);
        assert_eq!(
            store
                .one(&nested_watch)
                .await
                .unwrap()
                .unwrap()
                .run()
                .unwrap(),
            watch_result
        );
        assert_eq!(app.finished("chat").len(), 2);
        assert_eq!(app.finished("usage").len(), 1);
        assert_eq!(app.finished("computer").len(), 1);
        assert_eq!(output(&mut store, &first).await, "First push");
        assert_eq!(output(&mut store, &second).await, "Second push");
        assert_eq!(output(&mut store, &key(&b)).await, "Answer");
        for run in app.finished("workflow") {
            assert_eq!(output(&mut store, &run.id).await, "completed");
        }
        app.close().await;
        // Simulate an hour away, changing only this test profile's recorded check
        // time. The host and relay retain the original signature and version.
        let saved = host(
            &client,
            "workflow_file_read",
            json!({"name":"triggers.json"}),
        );
        let mut saved: Value = serde_json::from_str(saved.as_str().unwrap()).unwrap();
        let key = format!("{watch}:{watch_node}");
        assert_eq!(saved["watches"][&key]["seen"]["a"], "1");
        assert_eq!(saved["queue"], json!([]));
        saved["watches"][&key]["checkedAt"] = iso(millis() - 3_600_000).into();
        host(
            &client,
            "workflow_file_write",
            json!({"name":"triggers.json","text":saved.to_string()}),
        );
        std::fs::write(&items, r#"[{"id":"a","v":2},{"id":"b","v":1}]"#).unwrap();
        let mut app = Run::open(&client, &session);
        app.chat(&patch, &b);
        app.until("watch changes after absence", |app| {
            app.finished("watch").len() == 3
        })
        .await;
        assert_eq!(app.commands, 1);
        let id = event_run_id(&watch, &watch_node, "watch:a:1>2");
        let changed = store.one(&id).await.unwrap().unwrap().run().unwrap();
        assert_eq!(changed.output.as_deref(), Some("a 2"));
        assert_eq!(changed.trigger.unwrap().previous.as_deref(), Some("1"));
        let id = event_run_id(&watch, &watch_node, "watch:b:>1");
        assert_eq!(output(&mut store, &id).await, "b 1");
        app.close().await;

        // A single JSON object is a one-item observation, just like one
        // line in NDJSON. Refusing its first write must not consume the
        // version. Only the check time in this synthetic profile advances.
        let history = || -> Value {
            let file = host(
                &client,
                "workflow_file_read",
                json!({"name":"triggers.json"}),
            );
            serde_json::from_str(file.as_str().unwrap()).unwrap()
        };
        let next_check = || {
            let mut file = history();
            file["watches"][&key]["checkedAt"] = iso(millis() - 3_600_000).into();
            host(
                &client,
                "workflow_file_write",
                json!({"name":"triggers.json","text":file.to_string()}),
            );
        };
        std::fs::write(&items, r#"{"id":"b","v":2}"#).unwrap();
        next_check();
        let retry = event_run_id(&watch, &watch_node, "watch:b:1>2");
        fixture.command(&format!("fail-workflow:{retry}"));
        let mut app = Run::open(&client, &session);
        app.chat(&patch, &b);
        app.until("refused single item", |app| {
            app.index
                .watches
                .get(&key)
                .and_then(|watch| watch.error.as_deref())
                .is_some_and(|error| error.starts_with("Could not start a run:"))
        })
        .await;
        assert_eq!(app.commands, 1);
        assert_eq!(app.finished("watch").len(), 3);
        app.close().await;
        assert!(store.one(&retry).await.unwrap().is_none());
        assert_eq!(history()["watches"][&key]["seen"]["b"], "1");

        next_check();
        let mut app = Run::open(&client, &session);
        app.chat(&patch, &b);
        app.until("retry the same item", |app| {
            app.finished("watch").len() == 4
        })
        .await;
        assert_eq!(app.commands, 1);
        assert_eq!(output(&mut store, &retry).await, "b 2");
        app.close().await;
        assert_eq!(history()["watches"][&key]["seen"]["b"], "2");
        let accepted = store.one(&retry).await.unwrap().unwrap();

        next_check();
        let mut app = Run::open(&client, &session);
        app.chat(&patch, &b);
        app.until("do not retry a committed item", |app| {
            app.commands == 1
                && app
                    .index
                    .watches
                    .get(&key)
                    .is_some_and(|v| !v.looking && v.error.is_none() && v.items == Some(1))
        })
        .await;
        assert_eq!(app.runs("watch").len(), 4);
        app.close().await;
        assert_eq!(store.one(&retry).await.unwrap().unwrap(), accepted);
        client.shutdown();
        println!(
            "Passed all seven automatic trigger types with a native watch job, signed webhook deduplication, restart, queued events and output handoff."
        );
    }
}
