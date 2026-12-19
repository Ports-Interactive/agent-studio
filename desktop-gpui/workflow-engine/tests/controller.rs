//! Native control plane connected to an isolated, live v1 relay and host. No provider credentials.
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
    use std::sync::Arc;
    use studio_domain::{iso, millis, new_id};
    use studio_host::Client;
    use studio_relay::Relay;
    use studio_workflow::{WorkflowAction as A, WorkflowUpdate as U, *};

    async fn event(rx: &async_channel::Receiver<U>) -> U {
        tokio::time::timeout(std::time::Duration::from_secs(20), rx.recv())
            .await
            .unwrap()
            .unwrap()
    }
    async fn index(rx: &async_channel::Receiver<U>, mode: &str) -> Arc<WorkflowIndex> {
        loop {
            match event(rx).await {
                U::Index(i) if i.mode == mode => return i,
                U::Error(e) => panic!("unexpected service error: {e}"),
                _ => {}
            }
        }
    }
    async fn open(rx: &async_channel::Receiver<U>, id: &str) -> Arc<OpenDoc> {
        loop {
            match event(rx).await {
                U::Opened(d) if d.doc.id == id => return d,
                U::Error(e) => panic!("unexpected service error: {e}"),
                _ => {}
            }
        }
    }
    async fn response(rx: &async_channel::Receiver<U>, id: &str) -> Result<Value, String> {
        loop {
            match event(rx).await {
                U::Response { id: key, result } if key == id => return result,
                U::Error(e) => panic!("unexpected service error: {e}"),
                _ => {}
            }
        }
    }
    pub(super) async fn exercise() {
        let mut relay = Fixture::start();
        let tmp = tempfile::Builder::new()
            .prefix("qa-workflow-service-")
            .tempdir_in("target")
            .unwrap();
        let cli = tmp.path().join("empty-clis");
        std::fs::create_dir(&cli).unwrap();
        let root = tmp.path().join("profile");
        let client = Client::start_with_cli_dir(&root, &cli).unwrap();
        let host = new_id();
        let other = new_id();
        let (session, rx) = async_channel::unbounded();
        session.try_send(None).unwrap();
        let (service, events) = WorkflowService::desktop(client.clone(), host.clone(), rx);
        assert!(index(&events, "local").await.summaries.is_empty());
        assert_eq!(
            service.export().await.unwrap().unwrap(),
            json!({"docs":[],"events":{}})
        );
        let id = new_id();
        let original = new_definition("Local", json!({"kind":"user"}), millis()).unwrap();
        service.send(A::Watch(vec![id.clone()])).unwrap();
        service
            .send(A::Save {
                id: id.clone(),
                expected: None,
                base: None,
                body: Box::new(original.clone()),
            })
            .unwrap();
        assert_eq!(response(&events, &id).await.unwrap()["revision"], 1);
        assert_eq!(open(&events, &id).await.doc.revision, 1);
        let archived = service.export().await.unwrap().unwrap();
        assert_eq!(archived["docs"][0]["id"], id);
        assert_eq!(archived["docs"][0]["body"]["name"], "Local");
        assert!(archived["docs"][0].get("seq").is_none());
        assert!(archived.get("leases").is_none());
        let expired_export = service.export();
        let a = Relay::pair(&relay.origin, &host, &relay.key, None)
            .await
            .unwrap();
        let b = Relay::pair(&relay.origin, &other, &relay.key, None)
            .await
            .unwrap();
        let mut second = WorkflowStore::remote(b).unwrap();
        // A lost PUT acknowledgement can look exactly like a refused request
        // to the viewer. Confirm only this device's actual durable document.
        let future = new_id();
        let temporary = A::Save {
            id: future.clone(),
            expected: None,
            base: None,
            body: Box::new(new_definition("Disposable", json!({"kind":"user"}), millis()).unwrap()),
        };
        relay.command("fail-workflow");
        assert!(
            second
                .action(temporary.clone(), &other, millis())
                .await
                .is_err()
        );
        assert!(second.one(&future).await.unwrap().is_none());
        relay.command("lose-workflow");
        let written = second
            .action(temporary.clone(), &other, millis())
            .await
            .unwrap();
        assert_eq!(written["revision"], 1);
        assert_eq!(written["body"]["name"], "Disposable");
        // A new write rejected by the real document CAS is not a lost success.
        assert!(second.action(temporary, &other, millis()).await.is_err());
        let base = second
            .one(&future)
            .await
            .unwrap()
            .unwrap()
            .definition()
            .unwrap();
        let mut changed = base.clone();
        changed.name = "Revised".into();
        let edit = A::Save {
            id: future.clone(),
            expected: Some(1),
            base: Some(Box::new(base)),
            body: Box::new(changed),
        };
        relay.command("fail-workflow");
        assert!(second.action(edit.clone(), &other, millis()).await.is_err());
        assert_eq!(second.one(&future).await.unwrap().unwrap().revision, 1);
        relay.command("lose-workflow");
        assert_eq!(
            second.action(edit, &other, millis()).await.unwrap()["revision"],
            2
        );
        assert_eq!(
            second.one(&future).await.unwrap().unwrap().body["name"],
            "Revised"
        );
        second.remove(&future, 2).await.unwrap();
        // The v1 relay accepted the migration but the client lost its receipt.
        relay.command("lose-workflow");
        session.try_send(Some(a.clone())).unwrap();
        assert!(matches!(event(&events).await, U::Clear));
        assert_eq!(index(&events, "relay").await.summaries[&id].title, "Local");
        assert!(expired_export.await.is_err());
        let mut remote = second
            .one(&id)
            .await
            .unwrap()
            .unwrap()
            .definition()
            .unwrap();
        remote.description = "Written by another device".into();
        second
            .put(&id, "definition", Some(1), &json!(remote), &[])
            .await
            .unwrap();
        let mut mine = original.clone();
        mine.name = "My edits".into();
        service.send(A::Watch(vec![id.clone()])).unwrap();
        open(&events, &id).await;
        service
            .send(A::Save {
                id: id.clone(),
                expected: Some(1),
                base: Some(Box::new(original)),
                body: Box::new(mine),
            })
            .unwrap();
        let saved = response(&events, &id).await.unwrap();
        assert_eq!(saved["action"], "save");
        assert_eq!(saved["revision"], 3);
        assert_eq!(saved["body"]["description"], remote.description);
        assert_eq!(saved["body"]["name"], "My edits");
        assert_eq!(open(&events, &id).await.doc.revision, 3);

        let run = new_id();
        let driver = RunDriverChoice {
            preferred: other.clone(),
            elsewhere: false,
            continue_on: None,
        };
        service
            .send(A::Watch(vec![id.clone(), run.clone()]))
            .unwrap();
        relay.command("lose-workflow");
        service
            .send(A::Start {
                id: run.clone(),
                definition_id: id.clone(),
                inputs: Default::default(),
                driver: driver.clone(),
                trigger: None,
            })
            .unwrap();
        assert_eq!(response(&events, &run).await.unwrap()["runId"], run);
        let opened = open(&events, &run).await;
        assert_eq!(opened.events.len(), 1);
        assert_eq!(opened.seq, 1);
        let archived = service.export().await.unwrap().unwrap();
        assert_eq!(archived["docs"].as_array().unwrap().len(), 2);
        assert_eq!(archived["events"][&run], json!(opened.events));
        assert!(
            archived["docs"]
                .as_array()
                .unwrap()
                .iter()
                .all(|doc| doc.get("seq").is_none())
        );
        let mut active = opened.doc.run().unwrap();
        let question = new_id();
        active.questions.push(RunQuestion {
            id: question.clone(),
            status: "pending".into(),
            source: "step".into(),
            revision: 1,
            created_at: iso(millis()),
            questions: vec![json!({"id":"shape","question":"Which?"})],
            ..Default::default()
        });
        active.alerts.push(RunAlert {
            id: new_id(),
            kind: "question".into(),
            title: "Test".into(),
            text: "Which?".into(),
            at: iso(millis()),
        });
        second
            .put(
                &run,
                "run",
                Some(1),
                &json!(active),
                &[WorkflowEvent {
                    at: iso(millis()),
                    kind: "question".into(),
                    text: "Which?".into(),
                    ..Default::default()
                }],
            )
            .await
            .unwrap();
        // A routine workspace probe wakes the subscriber, even though there
        // are no new chat files. Do not wait for the 10 s fallback.
        a.revision().await.unwrap();
        let notice = tokio::time::timeout(std::time::Duration::from_secs(5), event(&events))
            .await
            .expect("workflow revision did not wake the controller");
        assert!(matches!(notice,U::Alert{run_id,..} if run_id==run));
        let updated = open(&events, &run).await;
        assert_eq!(updated.seq, 2);
        assert_eq!(updated.events[0].kind, "started");
        let answer = A::Answer {
            id: run.clone(),
            request_id: question.clone(),
            skipped: false,
            answers: vec![json!({"id":"shape","values":["Round"]})],
        };
        relay.command("lose-workflow");
        service.send(answer.clone()).unwrap();
        assert_eq!(response(&events, &run).await.unwrap()["action"], "answer");
        assert_eq!(
            answer_text(&open(&events, &run).await.doc.run().unwrap().questions[0]),
            "Round"
        );
        service.send(answer).unwrap();
        assert!(response(&events, &run).await.is_err());
        relay.command("lose-workflow");
        service
            .send(A::Command {
                id: run.clone(),
                kind: "pause".into(),
                activation_id: None,
                driver: None,
            })
            .unwrap();
        response(&events, &run).await.unwrap();
        assert_eq!(
            open(&events, &run).await.doc.run().unwrap().status,
            "paused"
        );
        let dynamic = new_id();
        relay.command("lose-workflow");
        service
            .send(A::Dynamic {
                id: dynamic.clone(),
                title: "".into(),
                mission: Box::new(Mission {
                    text: "A goal".into(),
                    ..Default::default()
                }),
                driver,
            })
            .unwrap();
        assert_eq!(
            response(&events, &dynamic).await.unwrap()["action"],
            "dynamic"
        );
        relay.command("lose-workflow");
        service
            .send(A::Note {
                id: dynamic.clone(),
                note_id: None,
                title: "Decision".into(),
                text: "One".into(),
                deleted: false,
            })
            .unwrap();
        response(&events, &dynamic).await.unwrap();
        let dynamic_run = second.one(&dynamic).await.unwrap().unwrap().run().unwrap();
        assert_eq!(dynamic_run.notes[0].text, "One");
        assert_eq!(dynamic_run.inbox[0].kind, "note");
        service
            .send(A::Remove {
                id: id.clone(),
                expected: 1,
            })
            .unwrap();
        assert!(response(&events, &id).await.is_err());
        service
            .send(A::Remove {
                id: id.clone(),
                expected: 3,
            })
            .unwrap();
        assert_eq!(response(&events, &id).await.unwrap()["action"], "remove");
        // A write acknowledgement precedes the incremental list. Observe both before
        // interrupting the next refresh, so the test controls exactly one failed request.
        assert!(!index(&events, "relay").await.summaries.contains_key(&id));
        relay.command("offline");
        service.send(A::Refresh).unwrap();
        while !matches!(event(&events).await, U::Error(_)) {}
        relay.command("online");
        relay.command("restart");
        service.send(A::Refresh).unwrap();
        service.send(A::Watch(vec![dynamic.clone()])).unwrap();
        assert_eq!(
            open(&events, &dynamic).await.doc.run().unwrap(),
            dynamic_run
        );
        a.retire();
        session.try_send(None).unwrap();
        while !matches!(event(&events).await, U::Clear) {}
        assert!(index(&events, "local").await.summaries.is_empty());
        let next = Relay::pair(&relay.origin, &host, &relay.key, None)
            .await
            .unwrap();
        session.try_send(Some(next)).unwrap();
        assert!(matches!(event(&events).await, U::Clear));
        assert!(
            matches!(event(&events).await,U::Index(i) if i.mode=="relay"&&i.summaries.contains_key(&run))
        );
        service.send(A::Shutdown).unwrap();
        assert!(events.recv().await.is_err());
        client.shutdown();
        println!(
            "Workflow service passed local migration, CAS, answer race, remote controls, reconnect and receipt suppression."
        );
    }
}
