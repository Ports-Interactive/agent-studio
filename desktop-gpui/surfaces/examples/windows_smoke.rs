//! Creates a hidden, process-owned window and a new QA WebView2 profile.
//! No actual shell, clipboard, website or provider operation is dispatched.
#[cfg(not(windows))]
fn main() {}
#[cfg(windows)]
fn main() {
    smoke::check();
}

#[cfg(windows)]
mod smoke {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde_json::{Value, json};
    use std::{
        fs, ptr,
        sync::mpsc,
        thread,
        time::{Duration, Instant},
    };
    use studio_surfaces::{Action, Bounds, Content, Event, Key, Look, Operation, Surfaces};
    use windows_sys::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DispatchMessageW, GetMessageW, IsWindow, MSG, PostMessageW,
            TranslateMessage, WM_CLOSE, WS_OVERLAPPEDWINDOW,
        },
    };
    const SCREEN: &str = "3f69ad0a-2f31-4a8d-8f91-89067d8b1e27";
    const RUN: &str = "7be36a76-96ba-4c31-b9c6-3923b434873d";
    const TOOL: &str = "qa/tool +9";
    const OBJ: &str = "o Front\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
    const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jR9sAAAAASUVORK5CYII=";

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
    fn until(s: &Surfaces, label: &str, mut check: impl FnMut(Event) -> bool) {
        println!("Checking {label}");
        let deadline = Instant::now() + Duration::from_secs(45);
        loop {
            assert!(Instant::now() < deadline, "No answer for {label}");
            let Some(event) = s.poll() else {
                thread::sleep(Duration::from_millis(12));
                continue;
            };
            if let Event::Failure { message, .. } = &event {
                panic!("{label} failed: {message}")
            }
            if let Event::Focus { .. } = event {
                continue;
            }
            if check(event) {
                return;
            }
        }
    }
    fn mount(s: &Surfaces, id: &str, content: Content) -> Key {
        let key = Key::new("synthetic", id);
        s.open(key.clone(), content).unwrap();
        s.place(
            &key,
            Bounds::new(24, -40, 600, 460).clipped_to(Bounds::new(0, 0, 660, 500)),
        );
        key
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
        s.set_local_environment(Some("here".into()));
        let artifact = mount(
            &s,
            "artifact",
            Content::artifact(
                r#"<div style="height:2000px">Preview</div>
            <script>
              parent.postMessage({type:"studio-screen",method:"jobs",id:1},"*");
              setTimeout(()=>scrollTo(0,148),200);
            </script>"#,
            ),
        );
        let mut ready = false;
        until(&s, "sandboxed artifact and scroll", |event| match event {
            Event::Ready { key } => {
                assert_eq!(key, artifact);
                ready = true;
                false
            }
            Event::Scroll { key, places } => {
                assert_eq!(key, artifact);
                assert!(ready);
                places.iter().any(|p| (p.y - 148.).abs() <= 1.)
            }
            other => panic!("unexpected artifact message {other:?}"),
        });
        assert!(dir.path().join("web-content").is_dir());
        s.close(&artifact);
        // Confirm the final script, a large SVG's exact Unicode metadata,
        // and an independently scrollable child all survive the WebView2
        // message boundary. Neither the native host nor the network is used.
        let count = 11 * 1024 * 1024;
        let large = mount(
            &s,
            "large-svg",
            Content::artifact(format!(
                r#"
            <div style="height:180px;overflow:auto" id="inside">
              <svg width="300" height="3200" xmlns="http://www.w3.org/2000/svg">
                <metadata>{}☀</metadata><text y="46">Diagram</text>
              </svg>
            </div>
            <script>
              const body=document.querySelector('metadata').textContent;
              parent.postMessage({{type:"studio-screen",method:"jobs",id:2}},"*");
              if (body.length === {count} + 1 && body.endsWith('☀'))
                setTimeout(()=>document.getElementById('inside').scrollTop=621,200);
            </script>"#,
                "a".repeat(count)
            )),
        );
        let mut loaded = false;
        until(
            &s,
            "large Unicode SVG and nested scroll",
            |event| match event {
                Event::Ready { key } => {
                    assert_eq!(key, large);
                    loaded = true;
                    false
                }
                Event::Scroll { key, places } => {
                    assert_eq!(key, large);
                    assert!(loaded);
                    places
                        .iter()
                        .any(|p| !p.path.is_empty() && (p.y - 621.).abs() <= 1.)
                }
                other => panic!("unexpected SVG message {other:?}"),
            },
        );
        s.close(&large);
        let visual = mount(
            &s,
            "visual",
            Content::visual(r#"<div style="height:191px">Bounded visual</div>"#),
        );
        until(&s, "visual height", |event| match event {
            Event::Ready { .. } => false,
            Event::Height { height, .. } => height >= 191.,
            other => panic!("unexpected visual message {other:?}"),
        });
        s.set_look(
            &visual,
            Look {
                scale: Some(1.5),
                ..Look::light()
            },
        )
        .unwrap();
        until(
            &s,
            "scaled visual",
            |event| matches!(event,Event::Height{height,..} if height>=286.),
        );
        s.close(&visual);

        let page=Content::screen("here",json!({
            "id":SCREEN, "title":"QA screen","environmentId":"here",
            "html":r#"<p>Bridge</p><script>
                (async()=>{
                  let opaque=false;
                  try{ localStorage.getItem('never'); }catch{ opaque=true; }
                  if(!opaque || typeof window.ipc!=='undefined'||document.referrer) return studio.copy('not isolated');
                  const n=await studio.load('counter');
                  await studio.save('counter',n+1);
                  await studio.chat(String(studio.values.counter),{send:true});
                })().catch(e=>studio.copy(String(e)));
            </script>"#
        }),json!({"counter":0}),"powershell").unwrap();
        let screen = mount(&s, "screen", page);
        let mut loaded = false;
        let mut saved = false;
        until(
            &s,
            "private screen request, state and reply",
            |event| match event {
                Event::Ready { .. } => false,
                Event::Request(r) => {
                    assert_eq!(r.environment, "here");
                    assert_eq!(r.command(), "manage_screen");
                    let args = &r.args()["request"];
                    assert_eq!(args["id"], SCREEN);
                    match args["op"].as_str().unwrap() {
                        "load" => {
                            loaded = true;
                            s.complete(r.id, Ok(json!({"values":{"counter":23}})));
                        }
                        "save" => {
                            assert!(loaded);
                            assert_eq!(args["value"], 24);
                            saved = true;
                            s.complete(r.id, Ok(Value::Null));
                        }
                        _ => panic!("unrequested host operation"),
                    }
                    false
                }
                Event::Action {
                    id,
                    action: Action::Chat { text, send },
                    ..
                } => {
                    assert!(saved && send);
                    assert_eq!(text, "24");
                    s.complete(id, Ok(Value::Null));
                    true
                }
                other => panic!("unexpected screen message {other:?}"),
            },
        );
        s.retain_chat("another-chat");
        s.place(&screen, Bounds::new(0, 0, 460, 340));
        s.close(&screen);

        let group = json!({"runId":RUN,"toolId":TOOL,"files":[
            {"name":"sample.png","mediaType":"image/png","index":3,"bytes":68}]});
        let image = mount(&s, "picture", Content::files("here", group, 0).unwrap());
        until(&s, "bound image stream", |event| match event {
            Event::Ready { .. } => false,
            Event::Request(r) => {
                assert_eq!(r.operation, Operation::Media);
                assert_eq!(r.args()["path"], format!("/image/{RUN}/3/qa%2Ftool%20%2B9"));
                s.complete(
                    r.id,
                    Ok(json!({"status":200,"headers":{"content-type":"image/png"},"body":PIXEL})),
                );
                true
            }
            other => panic!("unexpected image message {other:?}"),
        });
        s.close(&image);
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
