// Included by the scoped host mirror only for unit tests. No native keyring
// API is called. Every private origin and pairing used here is temporary.
use super::{credentials::Pairing, Relay};
use std::{cell::RefCell, collections::BTreeMap, path::Path, time::Duration};
use uuid::Uuid;

mod common {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../relay-client/tests/common/mod.rs"
    ));
}

thread_local! {
    static PAIRINGS: RefCell<BTreeMap<String, (String, String)>> = const { RefCell::new(BTreeMap::new()) };
}

pub(super) fn save(name: &str, pairing: &Pairing) -> Result<(), String> {
    let url = super::endpoint(&pairing.url)?;
    if url.host_str() != Some("127.0.0.1") || url.scheme() != "http" {
        return Err("Only a private test relay is available.".into());
    }
    PAIRINGS.with(|db| {
        db.borrow_mut().insert(
            name.to_owned(),
            (pairing.url.clone(), pairing.token.clone()),
        )
    });
    Ok(())
}
pub(super) fn load(name: &str) -> Result<Option<Pairing>, String> {
    Ok(PAIRINGS.with(|db| {
        db.borrow().get(name).map(|(url, token)| Pairing {
            url: url.clone(),
            token: token.clone(),
        })
    }))
}
pub(super) fn remove(name: &str) -> Result<(), String> {
    PAIRINGS.with(|db| db.borrow_mut().remove(name));
    Ok(())
}

struct Installation {
    profile: tempfile::TempDir,
    identifier: String,
    environment: String,
}
impl Installation {
    fn new() -> Self {
        assert!(!crate::server::active());
        Self {
            profile: tempfile::tempdir().unwrap(),
            identifier: format!("test.studio.{}", Uuid::new_v4()),
            environment: Uuid::new_v4().to_string(),
        }
    }
    fn directory(&self) -> &Path {
        self.profile.path()
    }
    fn binding(&self) -> Vec<u8> {
        std::fs::read(self.directory().join("relay-workspace.json")).unwrap()
    }
    async fn pair(&self, state: &Relay, origin: &str, key: &str) -> Result<(), String> {
        assert!(origin.starts_with("http://127.0.0.1:"));
        super::connect(
            state,
            &self.identifier,
            origin.to_owned(),
            key.to_owned(),
            self.environment.clone(),
            self.directory(),
        )
        .await
    }
    async fn resume(&self, state: &Relay) -> Result<Option<String>, String> {
        super::resume(
            state,
            &self.identifier,
            self.environment.clone(),
            self.directory(),
        )
        .await
    }
    async fn disconnect(&self, state: &Relay) -> Result<(), String> {
        super::disconnect(state, &self.identifier, &self.environment).await
    }
    fn check_binding(&self, service: &common::Fixture) {
        let data = self.binding();
        let binding: serde_json::Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(binding.as_object().unwrap().len(), 3);
        assert_eq!(binding["url"], format!("{}/", service.origin));
        assert_eq!(binding["workspaceId"], "owner");
        assert!(Uuid::parse_str(binding["instanceId"].as_str().unwrap()).is_ok());
        assert!(!String::from_utf8(data).unwrap().contains(&service.key));
    }
}

#[tokio::test]
async fn resume_keeps_installation_and_workspace_boundaries() {
    let mut service = common::Fixture::start();
    let profile = Installation::new();
    let first = Relay::default();
    assert!(profile.resume(&first).await.unwrap().is_none());
    profile
        .pair(&first, &service.origin, &service.key)
        .await
        .unwrap();
    profile.check_binding(&service);
    let receipt = profile.binding();
    let other = Installation::new();
    assert!(super::resume(
        &Relay::default(),
        &profile.identifier,
        other.environment.clone(),
        other.directory()
    )
    .await
    .unwrap()
    .is_none());
    assert!(super::resume(
        &Relay::default(),
        &other.identifier,
        profile.environment.clone(),
        other.directory()
    )
    .await
    .unwrap()
    .is_none());

    // A working key for another workspace is still not this installation.
    let member = super::request(
        &first,
        "POST",
        "v1/workspace-admin/workspaces",
        Some(br#"{"name":"Local member","role":"member"}"#.to_vec()),
    )
    .await
    .unwrap();
    let member_key = member["body"]["token"].as_str().unwrap();
    assert!(profile
        .pair(&first, &service.origin, member_key)
        .await
        .unwrap_err()
        .contains("different private workspace"));
    let other_server = common::Fixture::start();
    assert!(profile
        .pair(&first, &other_server.origin, &other_server.key)
        .await
        .unwrap_err()
        .contains("different private workspace"));
    assert!(profile
        .pair(&first, &service.origin, &Uuid::new_v4().to_string())
        .await
        .unwrap_err()
        .contains("rejected"));
    assert!(profile.binding() == receipt);
    drop(first);
    service.command("restart");
    let restored = Relay::default();
    assert_eq!(
        profile.resume(&restored).await.unwrap(),
        Some(format!("{}/", service.origin))
    );
    assert_eq!(
        super::request(&restored, "GET", "v1/state/revision", None)
            .await
            .unwrap()["body"]["workspaceId"],
        "owner"
    );
    drop(restored);

    // A different backing directory on the exact same origin is refused.
    service.command("replace");
    let fresh = Relay::default();
    assert!(profile
        .resume(&fresh)
        .await
        .unwrap_err()
        .contains("different private workspace"));
    assert!(super::connection(&fresh).is_err());
    assert!(profile.binding() == receipt);
    service.command("original");
    assert!(profile.resume(&fresh).await.unwrap().is_some());
    profile.disconnect(&fresh).await.unwrap();
    assert!(profile.resume(&fresh).await.unwrap().is_none());
    assert!(profile.binding() == receipt);
    assert!(PAIRINGS.with(|db| db.borrow().is_empty()));
}

#[tokio::test]
async fn transient_identity_failure_is_retryable_without_a_full_read() {
    let mut service = common::Fixture::start();
    let profile = Installation::new();
    profile
        .pair(&Relay::default(), &service.origin, &service.key)
        .await
        .unwrap();
    let receipt = profile.binding();
    let restored = Relay::default();
    for fault in [
        "bad-session",
        "denied-session",
        "broken-rejection",
        "slow-session",
        "early-session",
        "busy-session",
        "unavailable-session",
        "proxy-session",
        "interrupted-session",
        "legacy-offline",
    ] {
        service.command("reset");
        service.command(fault);
        let failure = profile.resume(&restored).await.unwrap_err();
        let attempts = service.command("normal");
        assert_eq!(attempts["GET /v1/state/revision"], 1);
        assert_eq!(
            attempts["GET /v1/state"].as_u64().unwrap_or(0),
            u64::from(fault == "legacy-offline"),
            "Unexpected full state while testing {fault}"
        );
        if matches!(fault, "bad-session" | "denied-session" | "broken-rejection") {
            assert!(failure.contains("rejected"));
        } else if fault == "interrupted-session" {
            assert_eq!(failure, "Relay response interrupted");
        } else {
            assert!(
                failure.contains("reach the relay"),
                "Expected a temporary failure for {fault}"
            );
        }
        assert!(super::connection(&restored).is_err());
        assert!(profile.binding() == receipt);
    }
    service.command("reset");
    service.command("legacy-session");
    assert!(profile.resume(&restored).await.unwrap().is_some());
    let attempts = service.command("normal");
    assert_eq!(attempts["GET /v1/state/revision"], 1);
    assert_eq!(attempts["GET /v1/state"], 1);
    assert!(profile.binding() == receipt);
    // A cached resume goes through relay_request. Keep proxy pages and
    // truncated rejection bodies from hiding a definitive status code.
    for (fault, status) in [
        ("broken-rejection", 401),
        ("denied-session", 403),
        ("legacy-offline", 404),
        ("proxy-session", 502),
    ] {
        service.command(fault);
        assert!(profile.resume(&restored).await.unwrap().is_some());
        let answer = super::request(&restored, "GET", "v1/state/revision", None)
            .await
            .unwrap();
        assert_eq!(answer["status"], status);
        assert!(answer["body"].is_null());
        if status == 404 {
            let answer = super::request(&restored, "GET", "v1/state", None)
                .await
                .unwrap();
            assert_eq!(answer["status"], 503);
        }
    }
    service.command("normal");
    assert_eq!(
        super::request(&restored, "GET", "v1/state/revision", None)
            .await
            .unwrap()["body"]["workspaceId"],
        "owner"
    );
    profile.disconnect(&restored).await.unwrap();
}

#[tokio::test]
async fn disconnect_waiting_for_restore_forgets_the_same_installation_only() {
    let mut service = common::Fixture::start();
    let one = Installation::new();
    let two = Installation::new();
    for profile in [&one, &two] {
        profile
            .pair(&Relay::default(), &service.origin, &service.key)
            .await
            .unwrap();
    }
    let state = Relay::default();
    service.command("hold-restore");
    let stop = async {
        tokio::time::timeout(Duration::from_secs(10), async {
            while service.command("restoring") != true {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("Relay received the held revision request");
        let disconnect = one.disconnect(&state);
        tokio::pin!(disconnect);
        // Poll once before the identity request completes. Both operations
        // must use the same FIFO change lock, including in the mirror.
        tokio::select! {
            biased;
            _ = &mut disconnect => panic!("Disconnect overtook a pending restoration"),
            _ = std::future::ready(()) => {}
        }
        service.command("release-restore");
        disconnect.await
    };
    let (restore, stopped) = tokio::join!(one.resume(&state), stop);
    assert!(restore.unwrap().is_some());
    stopped.unwrap();
    assert!(super::connection(&state).is_err());
    assert!(one.resume(&Relay::default()).await.unwrap().is_none());
    one.check_binding(&service);
    let unaffected = Relay::default();
    assert!(two.resume(&unaffected).await.unwrap().is_some());
    two.disconnect(&unaffected).await.unwrap();
    assert!(PAIRINGS.with(|db| db.borrow().is_empty()));
}
