//! Creates a hidden, process-owned window and a new QA WebView2 profile.
//! No actual shell, clipboard, website or provider operation is dispatched.
#[cfg(windows)]
mod common;
#[cfg(not(windows))]
fn main() {}
#[cfg(windows)]
fn main() {
    smoke::check();
}

#[cfg(windows)]
mod smoke {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde_json::json;
    use std::{
        fs, ptr,
        sync::mpsc,
        thread,
        time::{Duration, Instant},
    };
    use studio_surfaces::{Event, Key, Operation, Surfaces};
    use windows_sys::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DispatchMessageW, GetMessageW, IsWindow, MSG, PostMessageW,
            TranslateMessage, WM_CLOSE, WS_OVERLAPPEDWINDOW,
        },
    };
    const OBJ: &str = "o Front\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
    use super::common::{RUN, TOOL, until};
    struct Window {
        hwnd: isize,
        worker: Option<thread::JoinHandle<()>>,
    }
    impl Window {
        fn new() -> Self {
            let (tx, rx) = mpsc::channel();
            let worker = thread::spawn(move || unsafe {
                let hwnd = CreateWindowExW(
                    0,
                    windows_sys::core::w!("STATIC"),
                    ptr::null(),
                    WS_OVERLAPPEDWINDOW,
                    0,
                    0,
                    680,
                    540,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null(),
                );
                assert!(!hwnd.is_null());
                tx.send(hwnd as isize).unwrap();
                let mut message = MSG::default();
                while IsWindow(hwnd) != 0 && GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            });
            Self {
                hwnd: rx.recv().unwrap(),
                worker: Some(worker),
            }
        }
    }
    impl Drop for Window {
        fn drop(&mut self) {
            unsafe {
                PostMessageW(self.hwnd as HWND, WM_CLOSE, 0, 0);
            }
            if let Some(worker) = self.worker.take() {
                worker.join().unwrap();
            }
        }
    }
    pub fn check() {
        let parent = Window::new();
        let dir = tempfile::Builder::new()
            .prefix("surface-test-")
            .tempdir_in("target")
            .unwrap();
        fs::write(dir.path().join(".studio-gpui"), "agent-studio/2").unwrap();
        fs::write(dir.path().join(".studio-qa"), "").unwrap();
        let s = Surfaces::windows(parent.hwnd, dir.path()).unwrap();
        super::common::documents(&s, || assert!(dir.path().join("web-content").is_dir()));
        let request = Key::new("relay", "model");
        s.model_views(
            request.clone(),
            "here",
            json!({
                "runId":RUN,"toolId":TOOL,"format":"obj","index":4
            }),
        )
        .unwrap();
        let mut cached = false;
        until(
            &s,
            "full model and eight 1600px views",
            |event| match event {
                Event::Ready { .. } => false,
                Event::Request(r) => {
                    assert_eq!(r.environment, "here");
                    assert_eq!(r.args()["index"], 4);
                    assert_eq!(r.args()["toolId"], TOOL);
                    match r.operation {
                        Operation::ModelFile => s.complete(r.id, Ok(json!(STANDARD.encode(OBJ)))),
                        Operation::KeepModelViews => {
                            assert_eq!(r.args()["renderer"], 2);
                            let views = r.args()["views"].as_array().unwrap();
                            assert_eq!(views.len(), 8);
                            assert!(
                                views
                                    .iter()
                                    .all(|v| STANDARD.decode(v.as_str().unwrap()).is_ok())
                            );
                            cached = true;
                            s.complete(r.id, Err("read-only cache".into()));
                        }
                        _ => panic!("unexpected model operation"),
                    }
                    false
                }
                Event::Views { key, result } => {
                    assert_eq!(key, request);
                    let response = result.unwrap();
                    assert!(cached);
                    let images = response["views"].as_array().unwrap();
                    assert_eq!(images.len(), 8);
                    assert!(
                        images
                            .iter()
                            .all(|v| v["width"] == 1600 && v["height"] == 1600)
                    );
                    assert!(images[0]["data"] != images[2]["data"]);
                    true
                }
                other => panic!("unexpected render message {other:?}"),
            },
        );
        s.shutdown();
        // WebView2 may still be releasing the cache after its controller
        // closes. Remove only this invocation's marked temporary directory.
        let profile = dir.path().canonicalize().unwrap();
        assert_eq!(
            profile.parent(),
            Some(fs::canonicalize("target").unwrap().as_path())
        );
        assert!(
            profile
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("surface-test-")
        );
        assert!(profile.join(".studio-qa").is_file());
        let until = Instant::now() + Duration::from_secs(10);
        if let Err(mut error) = dir.close() {
            loop {
                assert!(
                    Instant::now() < until,
                    "Test profile did not close ({error})"
                );
                thread::sleep(Duration::from_millis(100));
                match fs::remove_dir_all(&profile) {
                    Ok(()) => break,
                    Err(next) if next.kind() == std::io::ErrorKind::NotFound => break,
                    Err(next) => error = next,
                }
            }
        }
        println!("Passed native WebView2 checks on isolated synthetic inputs.");
    }
}
