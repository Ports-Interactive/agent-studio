//! Compiled only into the unit-test executable. Even the synthetic sites use
//! the real per-account paths and WebView2 settings. No public opening may
//! select this route and the isolated profile still refuses every real URL.
use super::*;
use crate::{
    Key,
    windows::{Apartment, Wake},
};
use std::{
    borrow::Cow,
    fs,
    time::{Duration, Instant},
};
use windows::{
    Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
    core::BOOL,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage, WS_OVERLAPPEDWINDOW,
};

const PAGE: &str = "https://studio-surface.localhost/sample";
const ERROR: &str = "https://studio-surface.localhost/unavailable";
const BODY: &[u8] = br#"<!doctype html><title>loading</title>
<script>
const visit = 1+Number(localStorage.getItem("visit")??"0");
localStorage.setItem("visit",String(visit));
document.title = "visit " + visit;
function tryPopup(source) {
  const active = navigator.userActivation.isActive;
  window.open("/" + source,"_blank");
  document.title = source + " " + active + " " + visit;
}
setTimeout(()=>tryPopup('unrequested'), 350);
</script>"#;

pub(super) fn matches(source: &str) -> bool {
    matches!(source, PAGE | ERROR)
}

pub(super) fn serve(builder: WebViewBuilder<'_>) -> WebViewBuilder<'_> {
    builder
        .with_https_scheme(true)
        .with_custom_protocol("studio-surface".into(), |_, request| {
            let (status, body) = if request.uri().path() == "/sample" {
                (200, BODY)
            } else {
                (503, b"Not available".as_slice())
            };
            wry::http::Response::builder()
                .status(status)
                .header("Content-Type", "text/html; charset=utf-8")
                .header("Cache-Control", "no-store")
                .body(Cow::Borrowed(body))
                .unwrap()
        })
}

fn pump(check: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        let mut message = MSG::default();
        // SAFETY: this STA owns both windows and pumps its own queue.
        unsafe {
            while PeekMessageW(&mut message, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        if check() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "The isolated published page did not update."
        );
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn title(mounted: &Mounted) -> String {
    let mut title = PWSTR::null();
    // SAFETY: the test owns its local WebView on this thread.
    unsafe {
        mounted.web.webview().DocumentTitle(&mut title).unwrap();
        take_pwstr(title)
    }
}

// WebView2 releases the synthetic profile shortly after its final
// controller. TempDir's single deletion attempt can leave a locked file.
struct Disposable(tempfile::TempDir);
impl Drop for Disposable {
    fn drop(&mut self) {
        let Ok(root) = std::path::absolute("target") else {
            return;
        };
        let Ok(dir) = std::path::absolute(self.0.path()) else {
            return;
        };
        if dir.parent() != Some(root.as_path())
            || !dir
                .file_name()
                .is_some_and(|s| s.to_string_lossy().starts_with("published-fixture-"))
        {
            return;
        }
        let until = Instant::now() + Duration::from_secs(10);
        while dir.is_dir() && super::super::plain(&dir, true) && Instant::now() < until {
            if fs::remove_dir_all(&dir).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

#[test]
fn isolated_accounts_retry_and_do_not_expose_host_channels() {
    // SAFETY: the test runs in a dedicated STA, balanced by Apartment below.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
    let _apartment = Apartment;
    fs::create_dir_all("target").unwrap();
    assert!(super::super::plain(std::path::Path::new("target"), true));
    let temp = Disposable(
        tempfile::Builder::new()
            .prefix("published-fixture-")
            .tempdir_in("target")
            .unwrap(),
    );
    let path = std::path::absolute(temp.0.path()).unwrap();
    fs::write(path.join(".studio-gpui"), "agent-studio/2").unwrap();
    fs::write(path.join(".studio-qa"), "").unwrap();
    let profile = Profile::check(path.clone()).unwrap();
    let a = uuid::Uuid::new_v4().to_string();
    let b = uuid::Uuid::new_v4().to_string();
    assert!(profile.isolated && profile.directory(Some(&a)).is_err());
    let (tx, rx) = async_channel::unbounded();
    let submit = Feedback::windows(tx, std::sync::Arc::new(Wake::new().unwrap()));
    // SAFETY: create a hidden, unowned local parent, destroyed by Holder.
    let parent = Holder(unsafe {
        CreateWindowExW(
            0,
            windows_sys::core::w!("STATIC"),
            ptr::null(),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            600,
            450,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
        )
    });
    assert!(!parent.0.is_null());
    let mut browser = Browser {
        parent: parent.0,
        profile,
        submit,
    };
    let mut start = |account: &str, url: &str| {
        let session = Session {
            key: Key::new("synthetic", "page"),
            token: uuid::Uuid::new_v4().to_string(),
        };
        let content = Content::published(account, url);
        if matches(url) {
            assert!(
                content.validate().is_err(),
                "Public route must refuse a synthetic origin"
            );
        }
        browser.create(&session, &content)
    };
    assert!(start(&a, "https://studio-surface.localhost/outside").is_err());
    assert!(!path.join("claude-ai").exists());
    for (account, source, visit) in [(&a, ERROR, 0), (&a, PAGE, 1), (&b, PAGE, 1), (&a, PAGE, 2)] {
        let mut mounted = start(account, source).unwrap();
        pump(|| !rx.is_empty());
        if visit == 0 {
            assert!(matches!(rx.try_recv(), Ok(Command::Failed(_, _))));
            continue;
        }
        assert!(matches!(rx.try_recv(), Ok(Command::Loaded(_))));
        assert!(title(&mounted).ends_with(&format!(" {visit}")));
        let (mut objects, mut messages) = (BOOL(1), BOOL(1));
        // SAFETY: read only settings on this test's STA.
        unsafe {
            let settings = mounted.web.webview().Settings().unwrap();
            settings.AreHostObjectsAllowed(&mut objects).unwrap();
            settings.IsWebMessageEnabled(&mut messages).unwrap();
        }
        assert!(!objects.as_bool() && !messages.as_bool());
        let dock = Bounds::new(0, 0, 600, 450);
        for pane in [
            dock,
            dock.rounded_bottom(11),
            Bounds::new(6, 6, 580, 400).rounded_bottom(15),
            dock,
        ] {
            mounted.place(Some(pane)).unwrap();
            outline::verify(&mounted.holder, pane.bottom_radius() > 0);
        }
        pump(|| title(&mounted).starts_with("unrequested"));
        assert_eq!(title(&mounted), format!("unrequested false {visit}"));
        while let Ok(event) = rx.try_recv() {
            assert!(
                matches!(event, Command::Focus(_, _)),
                "A timer must not open another window"
            );
        }
        // WebView2 grants transient user activation to ExecuteScript on
        // this runtime. Confirm both sides of that boundary explicitly.
        mounted.web.evaluate_script("tryPopup('invoked')").unwrap();
        pump(|| title(&mounted).starts_with("invoked"));
        assert_eq!(title(&mounted), format!("invoked true {visit}"));
        let mut outside = false;
        mounted.place(None).unwrap();
        assert!(!mounted.visible.get());
        mounted.web.evaluate_script("tryPopup('hidden')").unwrap();
        pump(|| title(&mounted).starts_with("hidden"));
        while let Ok(event) = rx.try_recv() {
            match event {
                Command::Focus(_, _) => {}
                Command::External(_, url) => {
                    assert_eq!(url, format!("{ORIGIN}invoked"));
                    assert!(!outside);
                    outside = true;
                }
                _ => panic!("Unexpected bridge event"),
            }
        }
        assert!(
            outside,
            "Only a WebView2 activation may request an external link"
        );
    }
    assert!(path.join("claude-ai").join(a).is_dir());
    assert!(path.join("claude-ai").join(b).is_dir());
}
