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
