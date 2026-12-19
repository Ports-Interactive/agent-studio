//! Hold command receipts while a user stops the run from another relay
//! client. No script is executed. Only the host's answers are synthetic.
use super::*;
use std::collections::HashMap;

impl Desktop {
    async fn job_request(&mut self) -> (String, Value) {
        let U::Host { id, args, .. } = self
            .until(|u| matches!(u, U::Host {method, ..} if method=="screens"))
            .await
        else {
            unreachable!()
        };
        (id, args)
    }
    fn accept(&self, id: &str, body: Value) {
        self.service
            .send(A::HostResult {
                id: id.into(),
                result: Ok(body),
            })
            .unwrap();
    }
}

pub(super) async fn exercise(
    desktop: &mut Desktop,
    remote: &mut WorkflowStore,
    driver: &str,
    user: &str,
    sessions: &async_channel::Sender<Option<Relay>>,
) {
    let workflow = uuid();
    let mut def = new_definition("Receipts", json!({"kind":"user"}), millis()).unwrap();
    let cmd = WorkflowNode {
        id: "shell".into(),
        key: "shell".into(),
        title: "Step".into(),
        kind: "command".into(),
        config: json!({"script":"printf 'synthetic'","shell":"bash"}),
        ..Default::default()
    };
    def.graph.edges.push(WorkflowEdge {
        id: uuid(),
        source: def.graph.nodes[0].id.clone(),
        target: cmd.id.clone(),
        ..Default::default()
    });
    def.graph.nodes.push(cmd);
    remote
        .action(
            A::Save {
                id: workflow.clone(),
                expected: None,
                base: None,
                body: Box::new(def),
            },
            user,
            millis(),
        )
        .await
        .unwrap();

    let [stopped, malformed, detached, active, rejected] = [uuid(), uuid(), uuid(), uuid(), uuid()];
    let ids = [&stopped, &malformed, &detached, &active, &rejected];
    let cancelled = [&stopped, &malformed, &detached, &rejected];
    for id in ids {
        remote
            .action(
                A::Start {
                    id: id.clone(),
                    definition_id: workflow.clone(),
                    inputs: Default::default(),
                    driver: RunDriverChoice {
                        preferred: driver.into(),
                        ..Default::default()
                    },
                    trigger: None,
                },
                user,
                millis(),
            )
            .await
            .unwrap();
    }
    desktop
        .service
        .send(A::Watch(ids.into_iter().cloned().collect()))
        .unwrap();
    desktop.refresh();
    let mut starts = HashMap::new();
    for _ in ids {
        let (key, args) = desktop.job_request().await;
        assert_eq!(args["environmentId"], driver);
        assert_eq!(args["request"]["op"], "command");
        let owner = args["request"]["id"].as_str().unwrap();
        assert!(ids.iter().any(|i| i.as_str() == owner));
        assert!(starts.insert(owner.to_owned(), key).is_none());
    }
    desktop.wait_for_drivers(5).await;
    for id in cancelled {
        remote
            .action(
                A::Command {
                    id: id.clone(),
                    kind: "stop".into(),
                    activation_id: None,
                    driver: None,
                },
                user,
                millis(),
            )
            .await
            .unwrap();
    }
    desktop.refresh();
    desktop.wait_for_drivers(1).await;
    for id in cancelled {
        let saved = remote.one(id).await.unwrap().unwrap().run().unwrap();
        assert_eq!(saved.status, "stopped");
        assert!(saved.activations.iter().all(|a| a.job.is_none()));
    }
    // The next two requests must be Stop for the original owner and
    // Output for the still-active one. A wrong stop is visible immediately.
    let late_job = uuid();
    let active_job = uuid();
    desktop.accept(&starts[&malformed], json!({"id":"invalid"}));
    desktop.accept(&starts[&stopped], json!({"id":late_job}));
    desktop.accept(&starts[&stopped], json!({"id":active_job}));
    desktop.accept(&starts[&active], json!({"id":active_job}));
    let (cleanup, args) = desktop.job_request().await;
    assert_eq!(
        args,
        json!({"environmentId":driver,"request":{"op":"stop","id":stopped,"job":late_job}})
    );
    desktop.accept(&cleanup, Value::Null);
    for peek in [true, false] {
        let (key, args) = desktop.job_request().await;
        assert_eq!(args["request"]["op"], "output");
        assert_eq!(args["request"]["peek"], peek);
        assert_eq!(args["request"]["job"], active_job);
        assert_eq!(args["request"]["id"], active);
        let body = json!({
            "job":{"state":"complete","exitCode":0},
            "chunks":[{"stream":"stdout","text":"synthetic"}]
        });
        desktop.accept(&key, body);
    }
    desktop.until(|u| {
        matches!(u,U::Opened(open) if open.doc.id == active && open.doc.run().unwrap().status=="completed")
    }).await;
    desktop.wait_for_drivers(0).await;

    let refused_job = uuid();
    desktop.accept(&starts[&rejected], json!({"id":refused_job}));
    let (cleanup, args) = desktop.job_request().await;
    assert_eq!(
        args,
        json!({"environmentId":driver,"request":{"op":"stop","id":rejected,"job":refused_job}})
    );
    desktop
        .service
        .send(A::HostResult {
            id: cleanup.clone(),
            result: Err("test only".into()),
        })
        .unwrap();
    desktop.until(|u|matches!(u,U::Error(text) if text=="The host could not confirm stopping the command.")).await;
    desktop.accept(&cleanup, Value::Null);

    // Even a stale callback delivered through the new mailbox may never
    // cancel a job using the previous workspace's owner or environment.
    sessions.try_send(None).unwrap();
    desktop.until(|u| matches!(u, U::Clear)).await;
    desktop.accept(&starts[&detached], json!({"id":uuid()}));
    // The caller now drains the entire event stream and rejects host calls.
    println!(
        "Verified delayed command cleanup, malformed and duplicate receipts, independent completion and a binding change."
    );
}
