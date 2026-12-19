//! Two live workflow supervisors with independent temporary host processes.
//! A third loopback device writes and observes documents. There is no login,
//! provider, scheduled automation, outbound request or OS delivery.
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
    use serde_json::json;
    use std::{collections::BTreeMap, path::Path, time::Duration};
    use studio_domain::{Patch, decode, millis, new_id};
    use studio_host::Client;
    use studio_relay::Relay;
    use studio_workflow::{WorkflowAction as A, WorkflowUpdate as U, *};

    const WAIT: Duration = Duration::from_secs(32);
    struct Desktop {
        service: WorkflowService,
        events: async_channel::Receiver<U>,
        sessions: async_channel::Sender<Option<Relay>>,
        client: Client,
    }
    fn observe(update: U) {
        match update {
            U::Error(msg) => panic!("Unexpected service error: {msg}"),
            U::Host { method, .. } => panic!("Unexpected native action: {method}"),
            U::Response {
                result: Err(msg), ..
            } => panic!("Unexpected action failure: {msg}"),
            _ => {}
        }
    }
    impl Desktop {
        async fn connect(root: &Path, session: &Relay, preferred: &str, spare: &str) -> Self {
            let cli = root.join("empty-cli");
            std::fs::create_dir_all(&cli).unwrap();
            let client = Client::start_with_cli_dir(&root.join("data"), &cli).unwrap();
            let (sessions, rx) = async_channel::unbounded();
            sessions.try_send(Some(session.clone())).unwrap();
            let (service, events) =
                WorkflowService::desktop(client.clone(), session.environment().to_owned(), rx);
            let instance = Self {
                service,
                events,
                sessions,
                client,
            };
            instance.presence(preferred, spare, true);
            instance.send(A::Sync(Patch {
                revision: 1,
                index: Default::default(),
                observed: None,
                order: vec![],
                removed: vec![],
                upsert: vec![],
                restore: Default::default(),
            }));
            instance.refresh().await;
            instance
        }
        fn send(&self, action: A) {
            self.service.send(action).unwrap()
        }
        fn presence(&self, preferred: &str, spare: &str, online: bool) {
            self.send(A::Presence(decode(json!([
                {"environmentId":preferred,"online":online,"seenAt":millis(),"running":[],"connections":[]},
                {"environmentId":spare,"online":true,"seenAt":millis(),"running":[],"features":["server"],"connections":[]}
            ])).unwrap()))
        }
        async fn refresh(&self) {
            self.send(A::Refresh);
            // A FIFO export completes only after previously queued work. It
            // returns documents through its own response channel.
            self.service.export().await.unwrap().unwrap();
            while let Ok(u) = self.events.try_recv() {
                observe(u)
            }
        }
        async fn retire(self) {
            self.send(A::Shutdown);
            tokio::time::timeout(WAIT, async {
                while let Ok(u) = self.events.recv().await {
                    observe(u)
                }
            })
            .await
            .unwrap();
            assert_eq!(self.service.driven_runs(), 0);
            drop(self.sessions);
            self.client.shutdown();
        }
    }
    async fn wait(mut ready: impl AsyncFnMut() -> bool) {
        tokio::time::timeout(WAIT, async {
            loop {
                if ready().await {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .expect("workflow handoff");
    }
    async fn committed(store: &mut WorkflowStore, id: &str) -> WorkflowRun {
        store.one(id).await.unwrap().unwrap().run().unwrap()
    }
    async fn seed(
        store: &mut WorkflowStore,
        viewer: &str,
        first: &str,
        spare: &str,
    ) -> (String, String) {
        let id = new_id();
        let mut def =
            new_definition("Choose a destination", json!({"kind":"user"}), millis()).unwrap();
        let mut source = def.graph.nodes[0].id.clone();
        for (key, kind, config) in [
            (
                "city",
                "ask",
                json!({"question":"City?", "choices":["Kyoto","Tokyo"]}),
            ),
            ("done", "end", json!({"output":"Visit {{city.output}}"})),
        ] {
            def.graph.nodes.push(WorkflowNode {
                kind: kind.into(),
                id: key.into(),
                key: key.into(),
                config,
                ..Default::default()
            });
            def.graph.edges.push(WorkflowEdge {
                id: new_id(),
                source,
                target: key.into(),
                ..Default::default()
            });
            source = key.into();
        }
        store
            .action(
                A::Save {
                    id: id.clone(),
                    expected: None,
                    base: None,
                    body: Box::new(def),
                },
                viewer,
                millis(),
            )
            .await
            .unwrap();
        let allowed = new_id();
        let pinned = new_id();
        for (run, permitted) in [(&allowed, spare), (&pinned, first)] {
            store
                .action(
                    A::Start {
                        id: run.clone(),
                        definition_id: id.clone(),
                        inputs: Default::default(),
                        trigger: None,
                        driver: RunDriverChoice {
                            preferred: first.to_owned(),
                            elsewhere: true,
                            continue_on: Some(vec![permitted.to_owned()]),
                        },
                    },
                    viewer,
                    millis(),
                )
                .await
                .unwrap();
        }
        (allowed, pinned)
    }
    async fn answer(store: &mut WorkflowStore, viewer: &str, id: &str, question: &str, city: &str) {
        let action = A::Answer {
            id: id.into(),
            request_id: question.into(),
            answers: vec![json!({"id":"answer","values":[city]})],
            skipped: false,
        };
        store
            .action(action.clone(), viewer, millis())
            .await
            .unwrap();
        assert!(
            store.action(action, viewer, millis()).await.is_err(),
            "a second device cannot answer twice"
        );
    }
    pub async fn exercise() {
        let mut fixture = Fixture::start();
        let temp = tempfile::Builder::new()
            .prefix("qa-wf-move-")
            .tempdir_in("target")
            .unwrap();
        let (first, spare, viewer) = (new_id(), new_id(), new_id());
        let a = Relay::pair(&fixture.origin, &first, &fixture.key, None)
            .await
            .unwrap();
        let b = Relay::pair(&fixture.origin, &spare, &fixture.key, None)
            .await
            .unwrap();
        let c = Relay::pair(&fixture.origin, &viewer, &fixture.key, None)
            .await
            .unwrap();
        let mut store = WorkflowStore::remote(c).unwrap();
        let (allowed, pinned) = seed(&mut store, &viewer, &first, &spare).await;
        let one = Desktop::connect(&temp.path().join("one"), &a, &first, &spare).await;
        wait(async || {
            one.refresh().await;
            one.service.driven_runs() == 2
                && committed(&mut store, &allowed).await.questions.len() == 1
                && committed(&mut store, &pinned).await.questions.len() == 1
        })
        .await;
        let q1 = committed(&mut store, &allowed).await.questions[0]
            .id
            .clone();
        let q2 = committed(&mut store, &pinned).await.questions[0].id.clone();
        let two = Desktop::connect(&temp.path().join("two"), &b, &first, &spare).await;
        two.refresh().await;
        let index = store.list(0).await.unwrap();
        assert_eq!(index.leases[&allowed].holder, first);
        assert_eq!(index.leases[&pinned].holder, first);
        assert_eq!(two.service.driven_runs(), 0);

        // The first service retires normally. The second must wait even
        // after release while presence still calls the preferred host online.
        one.retire().await;
        two.refresh().await;
        assert!(store.list(0).await.unwrap().leases.is_empty());
        assert_eq!(two.service.driven_runs(), 0);
        two.presence(&first, &spare, false);
        wait(async || {
            two.refresh().await;
            two.service.driven_runs() == 1
                && store
                    .list(0)
                    .await
                    .unwrap()
                    .leases
                    .get(&allowed)
                    .is_some_and(|l| l.holder == spare)
        })
        .await;
        assert_eq!(committed(&mut store, &allowed).await.questions[0].id, q1);
        assert!(!store.list(0).await.unwrap().leases.contains_key(&pinned));
        // Persist both answers while one run has no active driver.
        answer(&mut store, &viewer, &allowed, &q1, "Kyoto").await;
        answer(&mut store, &viewer, &pinned, &q2, "Tokyo").await;
        wait(async || {
            two.refresh().await;
            two.service.driven_runs() == 0
                && committed(&mut store, &allowed).await.status == "completed"
        })
        .await;
        assert_eq!(committed(&mut store, &pinned).await.status, "running");
        two.presence(&first, &spare, true);
        let one = Desktop::connect(&temp.path().join("one"), &a, &first, &spare).await;
        wait(async || {
            one.refresh().await;
            one.service.driven_runs() == 0
                && committed(&mut store, &pinned).await.status == "completed"
        })
        .await;
        for (id, city, holder) in [(&allowed, "Kyoto", &spare), (&pinned, "Tokyo", &first)] {
            let saved = store
                .read(std::slice::from_ref(id), &BTreeMap::from([(id.clone(), 0)]))
                .await
                .unwrap();
            let body = saved.docs[0].doc.run().unwrap();
            assert_eq!(body.output, Some(format!("Visit {city}")));
            assert_eq!(body.questions.len(), 1);
            assert_eq!(body.activations.len(), 3);
            assert_eq!(
                body.alerts.iter().filter(|a| a.kind == "question").count(),
                1
            );
            let events = &saved.events[id];
            assert_eq!(events.len() as u64, saved.docs[0].seq);
            assert_eq!(events.iter().filter(|e| e.kind == "question").count(), 1);
            assert_eq!(
                events
                    .iter()
                    .filter(|e| e.kind == "driver")
                    .filter_map(|e| e.environment_id.as_ref())
                    .collect::<Vec<_>>(),
                vec![&first, holder]
            );
        }
        let index = store.list(0).await.unwrap();
        assert!(index.leases.is_empty());
        one.refresh().await;
        two.refresh().await;
        assert_eq!(store.list(0).await.unwrap().revision, index.revision);
        one.retire().await;
        two.retire().await;
        let counts = fixture.command("counts");
        assert!(counts["POST /v1/workflows/read"].as_u64().unwrap() > 0);
        assert!(counts["POST /v1/jobs"].is_null());
        println!(
            "Two isolated desktops preserved pending questions, continuation restrictions, completions and idle lease cleanup through failover and restart."
        );
    }
}
