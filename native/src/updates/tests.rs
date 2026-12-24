//! The updater against a server laid out like GitHub Releases.
use super::*;
use std::{collections::HashMap, sync::atomic::AtomicUsize};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

/// What release.rs's test key signed, as version 2.0.1.
const KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEExREFDMDcyMkI2N0U2REMKUldUYzVtY3Jjc0Rhb1JrNThqejl2SFBHUytTejh4cnlEeTg4aHcrQ2Zsakg3RG9JLzZvWC9oRUMK";
const PACKAGE: &[u8] = b"MZ a new release";
const SIGNED: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUYzVtY3Jjc0Rhb2I0ZW93UHdnd24zck9RcDlMenlVUTlDam5DL1NpY0JPamxHZHY5dEV5MlNnOHJWTW5wdFhKOThRTkVHN3U2eS9VaVJoaTNZQWcyTk94NE1qQStUWkFrPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk3OTA5NDIyCWZpbGU6cGFja2FnZS5leGUJdmVyc2lvbjoyLjAuMQp2eVFyeS9GUnhraER4cFNMRkFDYjVuT04vWjZqandlMWxkTzBxVmpEZ200MEdTQWNIZ3R4QU8vZ0JNTGlqZlYxcktPLzk0ZnRka090ZmxCckd4c3RBZz09Cg==";

type Files = HashMap<String, Vec<u8>>;

/// A server that answers `files` by path, and 404 for anything else.
async fn serve(files: impl FnOnce(&Url) -> Files) -> (Url, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let root: Url = format!("http://127.0.0.1:{port}").parse().unwrap();
    let files = Arc::new(files(&root));
    let asked = Arc::new(AtomicUsize::new(0));
    let counted = asked.clone();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let files = files.clone();
            tokio::spawn(async move {
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let mut part = [0; 1024];
                    match socket.read(&mut part).await {
                        Ok(0) | Err(_) => return,
                        Ok(read) => request.extend_from_slice(&part[..read]),
                    }
                }
                let line = String::from_utf8_lossy(&request);
                let path = line.split(' ').nth(1).unwrap_or_default();
                let (status, body) = match files.get(path) {
                    Some(body) => ("200 OK", body.as_slice()),
                    None => ("404 Not Found", b"".as_slice()),
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(body).await;
            });
        }
    });
    (root, asked)
}

fn described(root: &Url, version: &str) -> Vec<u8> {
    let package = serde_json::json!({
        "url": root.join("/package.exe").unwrap(),
        "signature": SIGNED,
    });
    serde_json::to_vec(&serde_json::json!({
        "version": version,
        "notes": "- Fix\tsync\r\n- Add updates\u{7}\n",
        "platforms": { release::system(): package },
    }))
    .unwrap()
}

fn releases(stable: &'static str, beta: Option<&'static str>) -> impl FnOnce(&Url) -> Files {
    move |root| {
        let mut files = Files::from([
            (format!("{STABLE_FEED}latest.json"), described(root, stable)),
            ("/package.exe".into(), PACKAGE.to_vec()),
        ]);
        if let Some(beta) = beta {
            files.insert(format!("{BETA_FEED}latest.json"), described(root, beta));
        }
        files
    }
}

fn updates(root: &Url, folder: &Path) -> Updates {
    let core = Core::headless(folder);
    agent_studio_core::manage_states(&core);
    let feed = Feed {
        current: "2.0.0".parse().unwrap(),
        bundle: Ok(Bundle::Nsis),
        stable: vec![root.join(&format!("{STABLE_FEED}latest.json")).unwrap()],
        key: KEY,
    };
    Updates::with(&core, feed, |_| {})
}

#[tokio::test]
async fn a_newer_release_is_downloaded_verified_and_kept_ready() {
    let folder = tempfile::tempdir().unwrap();
    let (root, _) = serve(releases("2.0.1", None)).await;
    let updates = updates(&root, folder.path());
    assert_eq!(updates.take().err().as_deref(), Some(NOT_READY));
    let status = updates.check().await;
    assert_eq!(status.phase, Phase::Ready);
    assert_eq!(status.version, Some("2.0.1".parse().unwrap()));
    assert_eq!(status.notes.as_deref(), Some("- Fix sync\n- Add updates"));
    assert_eq!(status.downloaded, Some(PACKAGE.len() as u64));
    assert!(status.checked_at.is_some());
    // Another check leaves what is ready alone.
    assert_eq!(updates.check().await.phase, Phase::Ready);
    let package = updates.take().unwrap();
    assert!(updates.installing());
    assert_eq!(package.bytes, PACKAGE);
    updates.put_back(package, None);
    assert!(updates.take_for_close().is_some());
}

#[tokio::test]
async fn a_package_signed_as_another_version_is_discarded() {
    let folder = tempfile::tempdir().unwrap();
    // The feed announces a newer version over an older signed package.
    let (root, _) = serve(releases("2.0.9", None)).await;
    let updates = updates(&root, folder.path());
    let status = updates.check().await;
    assert_eq!(status.phase, Phase::Failed);
    assert!(status.message.unwrap().contains("signature verification"));
    assert!(updates.take_for_close().is_none());
}

#[tokio::test]
async fn an_older_release_leaves_this_copy_ahead_and_none_new_current() {
    let folder = tempfile::tempdir().unwrap();
    let (root, _) = serve(releases("1.9.0", Some("2.0.0"))).await;
    let updates = updates(&root, folder.path());
    let status = updates.check().await;
    assert_eq!((status.phase, status.ahead), (Phase::Current, true));
    updates.follow(Channel::Beta).await.unwrap();
    while updates.status().phase != Phase::Current {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(!updates.status().ahead);
}

#[tokio::test]
async fn another_channel_drops_what_the_one_before_found_and_is_kept() {
    let folder = tempfile::tempdir().unwrap();
    let (root, _) = serve(releases("2.0.1", Some("2.0.0"))).await;
    let found = updates(&root, folder.path());
    assert_eq!(found.check().await.phase, Phase::Ready);
    found.follow(Channel::Beta).await.unwrap();
    assert_eq!(found.take().err().as_deref(), Some(NOT_READY));
    let text = std::fs::read_to_string(folder.path().join(FILE)).unwrap();
    assert_eq!(text, r#"{"channel":"beta"}"#);
    assert_eq!(
        updates(&root, folder.path()).status().channel,
        Channel::Beta
    );
}

#[tokio::test]
async fn what_cannot_be_reached_or_read_fails_with_its_reason() {
    let folder = tempfile::tempdir().unwrap();
    let failed = async |files: Files| {
        let (root, _) = serve(move |_| files).await;
        let status = updates(&root, folder.path()).check().await;
        assert_eq!(status.phase, Phase::Failed);
        status.message.unwrap()
    };
    let feed = |body: &[u8]| Files::from([(format!("{STABLE_FEED}latest.json"), body.to_vec())]);
    assert!(
        failed(Files::new())
            .await
            .contains("Could not reach GitHub")
    );
    assert!(failed(feed(b"<html>")).await.contains("could not be read"));
    let elsewhere = br#"{"version":"3.0.0","platforms":{}}"#;
    assert!(
        failed(feed(elsewhere))
            .await
            .contains("no update for this computer")
    );
}

/// A beta made for another system is none for this copy, which goes on with the stable releases.
#[tokio::test]
async fn a_beta_without_a_package_for_this_system_leaves_its_copy_with_stable() {
    let folder = tempfile::tempdir().unwrap();
    let check = async |stable: &'static str| {
        let with_beta = move |root: &Url| {
            let mut files = releases(stable, None)(root);
            let elsewhere = br#"{"version":"3.0.0","platforms":{}}"#;
            files.insert(format!("{BETA_FEED}latest.json"), elsewhere.to_vec());
            files
        };
        let (root, _) = serve(with_beta).await;
        write(
            folder.path(),
            Settings {
                channel: Channel::Beta,
            },
        )
        .unwrap();
        updates(&root, folder.path()).check().await
    };
    let status = check("2.0.1").await;
    assert_eq!(
        (status.phase, status.channel),
        (Phase::Ready, Channel::Beta)
    );
    assert_eq!(status.version, Some("2.0.1".parse().unwrap()));
    assert_eq!(check("2.0.0").await.phase, Phase::Current);
}

#[test]
fn only_installed_release_packages_update_themselves() {
    for bundle in [Bundle::Nsis, Bundle::Msi, Bundle::App] {
        assert_eq!(available(false, Some(bundle)), Ok(bundle));
        assert!(available(true, Some(bundle)).is_err());
    }
    assert!(available(false, Some(Bundle::Linux)).is_err());
    assert!(available(false, None).is_err());
    // This is a development build.
    let folder = tempfile::tempdir().unwrap();
    let updates = Updates::new(&Core::headless(folder.path()), |_| {});
    assert_eq!(updates.status().phase, Phase::Unavailable);
    assert!(updates.status().message.is_some());
}

#[test]
fn installing_requires_a_ready_package_and_no_running_reply() {
    assert!(install_gate(Phase::Ready, false).is_ok());
    assert_eq!(install_gate(Phase::Ready, true), Err(REPLY_RUNNING));
    for phase in [Phase::Idle, Phase::Downloading, Phase::Installing] {
        assert_eq!(install_gate(phase, false), Err(NOT_READY));
    }
}

#[test]
fn the_beta_feed_sits_beside_the_stable_one() {
    let feed = Feed::of_this_copy();
    let beta = &feed.endpoints(Channel::Beta)[0];
    assert_eq!(
        beta.as_str(),
        "https://github.com/Ports-Interactive/agent-studio/releases/download/beta-channel/latest.json"
    );
    assert_eq!(
        super::beta(&"http://127.0.0.1:1471/latest.json".parse().unwrap()),
        None
    );
}

#[test]
fn the_channel_is_stable_unless_this_device_chose_beta() {
    let folder = tempfile::tempdir().unwrap();
    assert_eq!(read(folder.path()).channel, Channel::Stable);
    for (text, channel) in [
        ("{}", Channel::Stable),
        (r#"{"channel":"beta"}"#, Channel::Beta),
        (r#"{"channel":"nightly"}"#, Channel::Stable),
    ] {
        std::fs::write(folder.path().join(FILE), text).unwrap();
        assert_eq!(read(folder.path()).channel, channel);
    }
}
