//! Take over an in-progress dynamic run on another real host process. Each
//! host has its own isolated Codex fixture and no access to the previous
//! transcript. The new session must get the plan, note and answered question
//! from the workflow record itself before the fixture can complete.
use super::{
    cli,
    common::Fixture,
    platform::{Harness, call},
};
use serde_json::json;
use std::{path::Path, time::Duration};
use studio_domain::{Store, decode, millis, new_id};
use studio_host::Client;
use studio_relay::Relay;
use studio_workflow::{WorkflowAction as A, WorkflowUpdate as U, *};

struct Machine {
    local: String,
    connection: String,
    session: Relay,
    host: Harness,
}
impl Machine {
    async fn new(root: &Path, fixture: &Fixture) -> Self {
        let dir = root.join("cli");
        std::fs::create_dir_all(root).unwrap();
        cli::stage(&dir);
        let client = Client::start_with_cli_dir(&root.join("profile"), &dir).unwrap();
        let mut install = call(&client, "get_installation", json!({}));
        install["name"] = "Temporary".into();
        let local = install["id"].as_str().unwrap().to_owned();
        let connection = new_id();
        let account = new_id();
        let mut store=Store::open(json!({"version":3,"preferences":studio_domain::Meta::default().preferences,"fleet":{
            "computers":[{"id":install["computerId"],"name":"Host"}],"environments":[install],
            "accounts":[{"id":account,"name":"Fixture","purpose":"work","provider":"codex"}],
            "connections":[{"id":connection,"environmentId":local,"accountId":account,"profile":"isolated","sharedContext":"none"}]
        },"conversations":[]})).unwrap();
        store.mark_all();
        let session = Relay::pair(&fixture.origin, &local, &fixture.key, None)
            .await
            .unwrap();
        let host = Harness::native(client, store, dir.join("fixture-failure.txt"));
        Self {
            local,
            connection,
            session,
            host,
        }
    }
    async fn drive(&mut self, previous: Option<(&str, &str)>, expected: &str) {
        let (tx, rx) = async_channel::unbounded();
        tx.try_send(Some(self.session.clone())).unwrap();
        let signals = self.host.client.events();
        let (service, events) =
            WorkflowService::desktop(self.host.client.clone(), self.local.clone(), rx);
        self.host.service = Some(service.clone());
        let mut presence = vec![
            json!({"environmentId":self.local,"online":true,"seenAt":millis(),"running":[],"features":["server"],"connections":[{"connectionId":self.connection,"installed":true,"auth":"ready","detail":""}]}),
        ];
        if let Some((first, _)) = previous {
            presence.push(json!({"environmentId":first,"online":false,"seenAt":millis(),"running":[],"connections":[]}));
        }
        service
            .send(A::Presence(decode(json!(presence)).unwrap()))
            .unwrap();
        self.host.sync();
        tokio::time::timeout(Duration::from_secs(60), async {
            loop {
                while let Ok((name, value)) = signals.try_recv() {
                    if name == "studio-workflow-call" {
                        service.send(A::Tool(value)).unwrap();
                    }
                }
                while let Ok(update) = events.try_recv() {
                    // A separate viewer will answer only after the first
                    // host has closed. No automatic answer from this fixture.
                    match update {
                        U::Alert { .. } | U::Opened(_) => (),
                        // On completion the driver releases every coordinator.
                        // The desktop and the service acknowledge an absent
                        // chat without trying the current account or profile.
                        U::Host { id, method, args }
                            if method == "releaseChat"
                                && previous
                                    .is_some_and(|(_, chat)| args["conversationId"] == chat) =>
                        {
                            assert_eq!(args["closed"], false);
                            assert!(
                                self.host
                                    .store
                                    .get(args["conversationId"].as_str().unwrap())
                                    .is_none()
                            );
                            service
                                .send(A::HostResult {
                                    id,
                                    result: Ok(serde_json::Value::Null),
                                })
                                .unwrap();
                        }
                        update => self.host.update(update),
                    }
                }
                self.host.poll();
                if self.host.idle_after(expected) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("synthetic coordinator handover");
        assert_eq!(
            call(&self.host.client, "pending_workflow_calls", json!({})),
            json!([])
        );
        service.send(A::Shutdown).unwrap();
        while events.recv().await.is_ok() {}
        assert_eq!(service.driven_runs(), 0);
        self.host.service.take();
        self.host.client.shutdown();
    }
}
pub(super) async fn exercise() {
    let fixture = Fixture::start();
    let temp = tempfile::Builder::new()
        .prefix("qa-wf-swap-")
        .tempdir_in("target")
        .unwrap();
    let mut first = Machine::new(&temp.path().join("a"), &fixture).await;
    let mut second = Machine::new(&temp.path().join("b"), &fixture).await;
    assert_ne!(first.local, second.local);
    let viewer = new_id();
    let observer = Relay::pair(&fixture.origin, &viewer, &fixture.key, None)
        .await
        .unwrap();
    let mut remote = WorkflowStore::remote(observer).unwrap();
    let id = new_id();
    remote
        .action(
            A::Dynamic {
                id: id.clone(),
                title: "Resumable visit".into(),
                mission: Box::new(Mission {
                    text: "Trial cross-host coordinator".into(),
                    orchestrator: AgentChoice {
                        provider: "codex".into(),
                        connection_id: first.connection.clone(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
                driver: RunDriverChoice {
                    preferred: first.local.clone(),
                    continue_on: Some(vec![second.local.clone()]),
                    elsewhere: true,
                },
            },
            &viewer,
            millis(),
        )
        .await
        .unwrap();
    first
        .drive(None, "First coordinator awaiting departure")
        .await;
    assert!(remote.list(0).await.unwrap().leases.is_empty());
    let body = remote.one(&id).await.unwrap().unwrap().run().unwrap();
    assert_eq!(body.status, "running");
    assert_eq!(body.questions[0].status, "pending");
    assert_eq!(body.sessions.len(), 1);
    let original = body.sessions[0].clone();
    assert_eq!(original.environment_id, first.local);
    assert_eq!(original.connection_id, Some(first.connection));
    remote
        .action(
            A::Answer {
                id: id.clone(),
                request_id: body.questions[0].id.clone(),
                answers: vec![json!({"id":"station","values":["Florence"]})],
                skipped: false,
            },
            &viewer,
            millis(),
        )
        .await
        .unwrap();
    second
        .drive(
            Some((&first.local, &original.conversation_id)),
            "Second coordinator received the answer",
        )
        .await;
    let body = remote.one(&id).await.unwrap().unwrap().run().unwrap();
    assert_eq!(body.status, "completed");
    assert_eq!(body.output.as_deref(), Some("Florence booking checked"));
    assert_eq!(body.sessions.len(), 2);
    assert_eq!(body.sessions[0].conversation_id, original.conversation_id);
    assert_ne!(body.sessions[1].conversation_id, original.conversation_id);
    assert_eq!(body.sessions[1].reason, "driver");
    assert_eq!(body.sessions[1].environment_id, second.local);
    assert_eq!(body.sessions[1].connection_id, Some(second.connection));
    assert!(body.sessions.iter().all(|s| s.ended_at.is_some()));
    assert_eq!(body.tasks[0].status, "done");
    assert_eq!(body.questions[0].status, "answered");
    assert_eq!(body.notes.len(), 1);
    assert_eq!(body.questions.len(), 1);
    assert!(remote.list(0).await.unwrap().leases.is_empty());
    println!(
        "Confirmed a second isolated host and Codex fixture inherited the first coordinator's durable plan, answer and note and completed the same run."
    );
}
