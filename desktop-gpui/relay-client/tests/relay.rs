#![cfg(not(target_family = "wasm"))]
mod common;

use common::Fixture;
use serde_json::json;
use studio_relay::{Error, EventCursor, JobStatus, Relay, image_hash};
use uuid::Uuid;
fn id() -> String {
    Uuid::new_v4().to_string()
}

#[tokio::test]
async fn foreground_leases_bind_to_authenticated_connections() {
    let server = Fixture::start();
    let relay = Relay::pair(&server.origin, &id(), &server.key, None)
        .await
        .unwrap();
    let view = id();
    for (revision, chat) in [(1, Some(id())), (2, None)] {
        let response = relay
            .notification_view(&json!({"viewId":view,"revision":revision,"conversationId":chat}))
            .await
            .unwrap();
        assert_eq!(response, json!({"ok":true,"close":[]}));
    }
    assert!(matches!(
        relay.notification_view(&json!({})).await,
        Err(Error::Http(400))
    ));
    relay.retire();
    assert!(matches!(
        relay.notification_view(&json!({})).await,
        Err(Error::SignedOut)
    ));
}

#[tokio::test]
async fn workflows_keep_cas_history_and_driver_ownership_across_installations() {
    use serde_json::Value;
    use std::collections::BTreeMap;
    let mut server = Fixture::start();
    let (a, b, run) = (id(), id(), id());
    let first = Relay::pair(&server.origin, &a, &server.key, None)
        .await
        .unwrap();
    let second = Relay::pair(&server.origin, &b, &server.key, None)
        .await
        .unwrap();
    assert_eq!(first.initial_revision().workflows, Some(0));
    let observer = first.workflow_changes();
    let retained = first.clone().workflow_changes();
    first.revision().await.unwrap();
    assert!(observer.is_empty());
    let body = json!({"mode":"static","title":"Run","status":"running"});
    let created: Value = first
        .workflow_put(
            &run,
            "run",
            None,
            &body,
            &[json!({"kind":"begin","text":"Started"})],
        )
        .await
        .unwrap();
    assert_eq!(created["doc"]["revision"], 1);
    assert_eq!(created["seq"], 1);
    let added = first.revision().await.unwrap().workflows.unwrap();
    assert_eq!(observer.try_recv(), Ok(added));
    first.revision().await.unwrap();
    assert!(observer.is_empty());
    let conflict: Value = second
        .workflow_put(
            &run,
            "run",
            None,
            &json!({"status":"failed"}),
            &[] as &[Value],
        )
        .await
        .unwrap();
    assert_eq!(conflict["ok"], false);
    assert_eq!(conflict["current"]["body"], body);
    let granted: Value = first.workflow_lease(&run, 60000, false).await.unwrap();
    assert_eq!(granted["granted"], true);
    let denied: Value = second.workflow_lease(&run, 60000, false).await.unwrap();
    assert_eq!(denied["granted"], false);
    assert_eq!(denied["lease"]["holder"], a);
    let released: Value = first.workflow_lease(&run, 60000, true).await.unwrap();
    assert!(released["lease"].is_null());
    let granted: Value = second.workflow_lease(&run, 60000, false).await.unwrap();
    assert_eq!(granted["granted"], true);
    let next: Value = second
        .workflow_put(
            &run,
            "run",
            Some(1),
            &json!({"status":"completed"}),
            &[json!({"kind":"end","text":"Done"})],
        )
        .await
        .unwrap();
    assert_eq!(next["seq"], 2);
    server.command("restart");
    let result: Value = first
        .workflow_read(
            std::slice::from_ref(&run),
            &BTreeMap::from([(run.clone(), 1)]),
        )
        .await
        .unwrap();
    assert_eq!(result["events"][&run].as_array().unwrap().len(), 1);
    assert_eq!(result["events"][&run][0]["text"], "Done");
    assert_eq!(result["docs"][0]["seq"], 2);
    let rev = result["revision"].as_u64().unwrap();
    let stale: Value = first.workflow_remove(&run, 1).await.unwrap();
    assert_eq!(stale["current"]["revision"], 2);
    let removed: Value = second.workflow_remove(&run, 2).await.unwrap();
    assert_eq!(removed["ok"], true);
    let update: Value = first.workflow_list(rev).await.unwrap();
    assert_eq!(update["removed"], json!([run]));
    assert_eq!(update["leases"], json!({}));
    let latest = first.revision().await.unwrap().workflows.unwrap();
    assert!(latest > added);
    assert_eq!(observer.try_recv(), Ok(latest));
    assert_eq!(retained.try_recv(), Ok(latest));
    assert!(retained.is_empty());
    let late: Value = first
        .workflow_put(&run, "run", None, &body, &[] as &[Value])
        .await
        .unwrap();
    assert_eq!(late, json!({"ok":false,"current":null}));
    assert_eq!(
        first.workflow_remove::<Value>("../unsafe", 2).await,
        Err(Error::InvalidId)
    );
    first.retire();
    assert!(observer.is_closed());
    assert!(retained.is_closed());
    assert!(first.workflow_changes().is_closed());
}

#[tokio::test]
async fn native_host_adaptor_receives_the_same_v1_request_without_an_extra_pairing() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    use studio_relay::{DesktopLink, ServiceReply};
    struct Link {
        child: Relay,
        stopped: Arc<AtomicBool>,
    }
    impl DesktopLink for Link {
        fn request(
            &self,
            method: &str,
            path: &str,
            body: Option<Vec<u8>>,
        ) -> ServiceReply<(u16, Vec<u8>)> {
            let child = self.child.clone();
            let (method, path) = (method.to_owned(), path.to_owned());
            Box::pin(async move {
                let response = match (method.as_str(), path.as_str()) {
                    ("GET", "v1/state/revision") => {
                        let rev = child.revision().await?;
                        json!({"instanceId":rev.instance_id,"workspaceId":rev.workspace_id,"revision":rev.revision})
                    }
                    ("POST", "v1/heartbeat") => {
                        let request: serde_json::Value =
                            serde_json::from_slice(&body.unwrap()).unwrap();
                        assert_eq!(request["environmentId"], child.environment());
                        json!(child.heartbeat(&request).await?)
                    }
                    _ => return Err(Error::Unsupported),
                };
                Ok((200, serde_json::to_vec(&response).unwrap()))
            })
        }
        fn disconnect(&self) -> ServiceReply<()> {
            self.stopped.store(true, Ordering::Release);
            Box::pin(async { Ok(()) })
        }
    }
    let server = Fixture::start();
    let host = id();
    let child = Relay::pair(&server.origin, &host, &server.key, None)
        .await
        .unwrap();
    let expected = child.binding().clone();
    let stopped = Arc::new(AtomicBool::new(false));
    let relay = Relay::from_service(
        &server.origin,
        &host,
        Link {
            child,
            stopped: stopped.clone(),
        },
        Some(&expected),
    )
    .await
    .unwrap();
    assert_eq!(relay.binding(), &expected);
    assert_eq!(
        relay.heartbeat(&json!({})).await.unwrap()[0].environment_id,
        host
    );
    relay.disconnect().await.unwrap();
    assert!(stopped.load(Ordering::Acquire));
}

#[tokio::test]
async fn pairing_binding_restart_and_revocation_of_local_handles() {
    let mut server = Fixture::start();
    let host = id();
    assert_eq!(
        Relay::pair(&server.origin, &host, &"x".repeat(35), None)
            .await
            .err(),
        Some(Error::IncorrectKey)
    );
    let connection = Relay::pair(&server.origin, &host, &server.key, None)
        .await
        .unwrap();
    assert_eq!(connection.binding().workspace_id, "owner");
    let mut expected = connection.binding().clone();
    expected.instance_id = id();
    assert_eq!(
        Relay::pair(&server.origin, &host, &server.key, Some(&expected))
            .await
            .err(),
        Some(Error::Replaced)
    );
    server.command("offline");
    assert!(connection.revision().await.unwrap_err().transient());
    assert!(connection.is_connected());
    server.command("online");
    server.command("restart");
    assert_eq!(
        connection.revision().await.unwrap().instance_id,
        connection.binding().instance_id
    );
    let second = connection.clone();
    connection.disconnect().await.unwrap();
    assert_eq!(second.revision().await, Err(Error::SignedOut));
}

#[tokio::test]
async fn a_new_server_on_the_same_origin_cannot_receive_the_old_installation() {
    let mut server = Fixture::start();
    let installation = id();
    let (origin, key) = (server.origin.clone(), server.key.clone());
    let pair = |expected| Relay::pair(&origin, &installation, &key, expected);
    let connection = pair(None).await.unwrap();
    let expected = connection.binding().clone();
    server.command("replace");
    assert_eq!(connection.revision().await.unwrap_err(), Error::Replaced);
    assert!(!connection.is_connected());
    assert_eq!(pair(Some(&expected)).await.err(), Some(Error::Replaced));
    let separate = pair(None).await.unwrap();
    assert_ne!(separate.binding().instance_id, expected.instance_id);
    assert_eq!(separate.binding().workspace_id, expected.workspace_id);
    server.command("original");
    let restored = pair(Some(&expected)).await.unwrap();
    assert_eq!(restored.binding(), &expected);
    assert_eq!(separate.revision().await.unwrap_err(), Error::Replaced);
    assert_eq!(connection.revision().await.unwrap_err(), Error::SignedOut);
}

#[tokio::test]
async fn two_devices_route_one_remote_turn_and_cancel_only_the_target_job() {
    let mut server = Fixture::start();
    let (actor, environment, connection, run, other) = (id(), id(), id(), id(), id());
    let viewer = Relay::pair(&server.origin, &actor, &server.key, None)
        .await
        .unwrap();
    let host = Relay::pair(&server.origin, &environment, &server.key, None)
        .await
        .unwrap();
    let request = json!({"connectionId":connection,"request":{"runId":run,"agent":{"connectionId":connection},"messages":[]}});
    let fleet = json!({"connections":[{"id":connection,"environmentId":environment}],"environments":[{"id":environment}]});
    assert_eq!(
        viewer
            .submit(&run, &environment, "run", &request)
            .await
            .err(),
        Some(Error::HostOffline)
    );
    host.heartbeat(&json!({"connections":[{"connectionId":connection,"installed":true,"auth":"ready","detail":"Available","version":null}],"queues":true})).await.unwrap();
    let peers = viewer.heartbeat(&json!({})).await.unwrap();
    assert!(
        peers
            .iter()
            .find(|p| p.environment_id == environment)
            .unwrap()
            .available(&connection)
    );
    let queued = viewer
        .submit(&run, &environment, "run", &request)
        .await
        .unwrap();
    assert_eq!(queued.status, JobStatus::Queued);
    let mut running = host.claim().await.unwrap().pop().unwrap();
    assert!(host.claim().await.unwrap().is_empty());
    running.authorize(&host, &fleet).unwrap();
    assert_eq!(running.authorize(&viewer, &fleet), Err(Error::WrongHost));
    assert_eq!(viewer.update(&running).await.err(), Some(Error::WrongHost));
    running.push_event(json!({"kind":"text","text":"Hello"}));
    host.update(&running).await.unwrap();
    let mut events = EventCursor::default();
    let job = viewer.job(&run).await.unwrap();
    assert_eq!(events.changed(&job).len(), 1);
    assert!(events.changed(&job).is_empty());
    running.push_event(json!({"kind":"text","text":"Hello, 世界"}));
    host.update(&running).await.unwrap();
    let job = viewer.job(&run).await.unwrap();
    assert_eq!(events.changed(&job)[0]["text"], "Hello, 世界");
    viewer
        .submit(
            &other,
            &environment,
            "models",
            &json!({"connectionId":connection}),
        )
        .await
        .unwrap();
    viewer.cancel(&run).await.unwrap();
    assert!(host.update(&running).await.unwrap().cancel);
    assert!(!viewer.job(&other).await.unwrap().cancel);
    running.status = JobStatus::Cancelled;
    host.update(&running).await.unwrap();
    assert_eq!(viewer.job(&run).await.unwrap().status, JobStatus::Cancelled);
    viewer.cancel(&other).await.unwrap();
    assert!(host.claim().await.unwrap().is_empty());
    server.command("restart");
    assert_eq!(viewer.job(&run).await.err(), Some(Error::Http(404)));
    assert!(host.claim().await.unwrap().is_empty());
}

#[tokio::test]
async fn images_are_content_addressed_and_validated_at_both_ends() {
    let mut server = Fixture::start();
    let reader = Relay::pair(&server.origin, &id(), &server.key, None)
        .await
        .unwrap();
    let writer = Relay::pair(&server.origin, &id(), &server.key, None)
        .await
        .unwrap();
    let bytes = b"RIFF1234WEBPsynthetic".to_vec();
    let hash = image_hash(&bytes);
    assert_eq!(
        reader.missing_images(&[&hash]).await.unwrap(),
        std::slice::from_ref(&hash)
    );
    assert_eq!(
        writer.upload_image(&hash, b"other".to_vec()).await,
        Err(Error::Integrity)
    );
    assert_eq!(
        writer
            .attach_image("sample.webp", bytes.clone())
            .await
            .unwrap()["hash"],
        hash
    );
    assert_eq!(
        writer
            .attach_image("again.webp", bytes.clone())
            .await
            .unwrap()["hash"],
        hash
    );
    server.command("restart");
    assert_eq!(reader.download_image(&hash).await.unwrap(), bytes);
    assert_eq!(
        server.command("counts")[format!("PUT /v1/images/{hash}")],
        1
    );
}
