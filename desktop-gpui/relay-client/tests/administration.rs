//! End-to-end protocol tests using real, disposable v1 registry files.
#![cfg(not(target_family = "wasm"))]
mod common;
use common::Fixture;
use studio_relay::{
    Error, Relay,
    administration::{Answer, Failure, IssuedKey, Request, Role, Workspace},
};
use uuid::Uuid;

async fn connect(server: &Fixture, key: &str) -> Relay {
    Relay::pair(&server.origin, &Uuid::new_v4().to_string(), key, None)
        .await
        .expect("pair an isolated installation")
}
async fn list(session: &Relay) -> Vec<Workspace> {
    match session.administer(Request::Read).await.unwrap() {
        Answer::List(rows) => rows,
        _ => panic!("expected verified administrator"),
    }
}
async fn change(session: &Relay, request: Request) -> (Workspace, Option<IssuedKey>) {
    match session.administer(request).await.unwrap() {
        Answer::Changed { workspace, key } => (workspace, key),
        _ => panic!("expected receipt"),
    }
}
fn create(name: &str) -> Request {
    Request::Create { name: name.into() }
}
fn edit(id: &str, name: &str, role: Role) -> Request {
    Request::Update {
        id: id.into(),
        name: name.into(),
        role,
    }
}
fn disable(id: &str) -> Request {
    Request::Disable { id: id.into() }
}
fn rotate(id: &str) -> Request {
    Request::Rotate { id: id.into() }
}
async fn reject(session: &Relay, request: Request, expected: Failure) {
    match session.administer(request).await {
        Err(reason) => assert_eq!(reason, expected),
        Ok(_) => panic!("unexpected administration access"),
    }
}
async fn member(session: &Relay) {
    assert!(matches!(
        session.administer(Request::Read).await,
        Ok(Answer::Hidden)
    ));
    reject(session, create("Unauthorized"), Failure::AccessLost).await;
    reject(
        session,
        edit("owner", "Unauthorized", Role::Admin),
        Failure::AccessLost,
    )
    .await;
    assert!(session.is_connected());
    session.revision().await.unwrap();
}
#[tokio::test]
async fn transfer_rotations_and_disabled_users_are_enforced_by_v1() {
    let mut server = Fixture::start();
    let owner = connect(&server, &server.key).await;
    assert_eq!(list(&owner).await.len(), 1);
    let (row, key) = change(&owner, create("  North 🚀 ")).await;
    assert_eq!(row.name, "North 🚀");
    assert!(row.created_at.is_some() && row.enabled && row.role == Role::Member);
    let north = &row.id;
    let key = key.unwrap();
    let first = connect(&server, key.expose()).await;
    assert_eq!(first.binding().workspace_id, *north);
    member(&first).await;
    reject(&owner, create("NORTH 🚀"), Failure::DuplicateName).await;
    reject(
        &owner,
        edit(north, "Owner", Role::Member),
        Failure::DuplicateName,
    )
    .await;
    reject(
        &owner,
        edit(&Uuid::new_v4().to_string(), "Unknown", Role::Member),
        Failure::Missing,
    )
    .await;
    reject(&owner, rotate("owner"), Failure::Protected).await;
    reject(
        &owner,
        edit("owner", "Owner", Role::Member),
        Failure::FinalAdmin,
    )
    .await;
    let (renamed, none) = change(&owner, edit(north, "South", Role::Member)).await;
    assert!(none.is_none());
    assert_eq!(renamed.name, "South");
    let (disabled, _) = change(&owner, disable(north)).await;
    assert!(!disabled.enabled);
    assert!(matches!(first.revision().await, Err(Error::SignedOut)));
    assert!(!first.is_connected());
    reject(
        &owner,
        edit(north, "Disabled", Role::Admin),
        Failure::Disabled,
    )
    .await;
    let (again, next) = change(&owner, rotate(north)).await;
    assert!(again.enabled);
    let next = next.unwrap();
    assert!(key.expose() != next.expose());
    assert!(matches!(
        Relay::pair(
            &server.origin,
            &Uuid::new_v4().to_string(),
            key.expose(),
            None
        )
        .await,
        Err(Error::IncorrectKey | Error::SignedOut)
    ));
    let previous = connect(&server, next.expose()).await;
    let (_, replacement) = change(&owner, rotate(north)).await;
    let second = connect(&server, replacement.as_ref().unwrap().expose()).await;
    reject(&previous, Request::Read, Failure::Relay(Error::SignedOut)).await;
    assert!(!previous.is_connected());
    member(&second).await;
    let (transferred, _) = change(&owner, edit(north, "South", Role::Admin)).await;
    assert_eq!(transferred.role, Role::Admin);
    member(&owner).await;
    reject(&second, disable(north), Failure::Current).await;
    reject(&second, rotate("owner"), Failure::Protected).await;
    let live = list(&second).await;
    assert_eq!(live.len(), 2);
    assert_eq!(
        live.iter().find(|r| r.role == Role::Admin).unwrap().id,
        *north
    );
    server.command("restart");
    assert_eq!(list(&second).await, live);
    member(&owner).await;
    change(&second, edit("owner", "Home", Role::Admin)).await;
    member(&second).await;
    assert!(
        list(&owner)
            .await
            .iter()
            .any(|r| r.name == "Home" && r.id == "owner" && r.role == Role::Admin)
    );
}
#[tokio::test]
async fn older_relays_and_transient_storage_failures_are_distinct() {
    let mut server = Fixture::start();
    let owner = connect(&server, &server.key).await;
    server.command("no-administration");
    assert!(matches!(
        owner.administer(Request::Read).await,
        Ok(Answer::Hidden)
    ));
    reject(&owner, create("Missing feature"), Failure::Missing).await;
    owner.revision().await.unwrap();
    server.command("administration-unavailable");
    reject(&owner, Request::Read, Failure::Unavailable).await;
    reject(&owner, create("Temporary problem"), Failure::Unavailable).await;
    server.command("normal");
    assert_eq!(list(&owner).await.len(), 1);
    owner.retire();
    reject(&owner, Request::Read, Failure::Relay(Error::SignedOut)).await;
    let traffic = server.command("counts");
    assert!(traffic.get("GET /v1/state").is_none());
    assert_eq!(traffic["GET /v1/workspace-admin"], 3);
}
