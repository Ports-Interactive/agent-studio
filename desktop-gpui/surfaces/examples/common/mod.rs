//! Exercise the real engine. Redirect every host request to a local assertion.
use serde_json::{Value, json};
use std::{
    thread,
    time::{Duration, Instant},
};
use studio_surfaces::{Action, Bounds, Content, Event, Key, Look, Operation, Surfaces};
const SCREEN: &str = "3f69ad0a-2f31-4a8d-8f91-89067d8b1e27";
pub const RUN: &str = "7be36a76-96ba-4c31-b9c6-3923b434873d";
pub const TOOL: &str = "qa/tool +9";
const PIXEL: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jR9sAAAAASUVORK5CYII=";

pub fn until(s: &Surfaces, label: &str, mut check: impl FnMut(Event) -> bool) {
    println!("Checking {label}");
    let deadline = Instant::now() + Duration::from_secs(if cfg!(windows) { 45 } else { 180 });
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

pub fn documents(s: &Surfaces, after_scroll: impl FnOnce()) {
    s.set_local_environment(Some("here".into()));
    let artifact = mount(
        s,
        "artifact",
        Content::artifact(
            r#"<style>body{margin:0;background:#16171b;color:#e5e7ed;font:18px sans-serif}</style><div style="height:2000px;padding:242px 40px"><div style="height:6px;background:#ccfc52;width:30px"></div><h2>Preview</h2>Document at 148px</div>
            <script>
              parent.postMessage({type:"studio-screen",method:"jobs",id:1},"*");
              setTimeout(()=>scrollTo(0,148),200);
            </script>"#,
        ),
    );
    let mut ready = false;
    until(s, "sandboxed artifact and scroll", |event| match event {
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
    after_scroll();
    s.close(&artifact);
    // Confirm the final script, a large SVG's exact Unicode metadata,
    // and an independently scrollable child all survive the browser
    // message boundary. Neither the native host nor the network is used.
    let count = 11 * 1024 * 1024;
    let large = mount(
        s,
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
        s,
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
        s,
        "visual",
        Content::visual(r#"<div style="height:191px">Bounded visual</div>"#),
    );
    until(s, "visual height", |event| match event {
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
        s,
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
                  if(!opaque || window.webkit?.messageHandlers?.studio || typeof window.ipc!=='undefined'||document.referrer) return studio.copy('not isolated');
                  const n=await studio.load('counter');
                  await studio.save('counter',n+1);
                  await studio.chat(String(studio.values.counter),{send:true});
                })().catch(e=>studio.copy(String(e)));
            </script>"#
        }),json!({"counter":0}),"powershell").unwrap();
    let screen = mount(s, "screen", page);
    let mut loaded = false;
    let mut saved = false;
    until(
        s,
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
    // Reload with a request still in flight. An old answer must never
    // satisfy the replacement page's request, even with the same key.
    let read = || {
        let mut found = None;
        until(s, "screen load after reload", |event| match event {
            Event::Ready { key } => {
                assert_eq!(key, screen);
                false
            }
            Event::Request(r) => {
                assert_eq!(r.command(), "manage_screen");
                assert_eq!(r.args()["request"]["op"], "load");
                found = Some(r.id);
                true
            }
            other => panic!("unexpected screen reload message {other:?}"),
        });
        found.unwrap()
    };
    s.reload(&screen);
    let retired = read();
    s.reload(&screen);
    let active = read();
    assert_ne!(retired, active);
    s.complete(retired, Ok(json!({"values":{"counter":97}})));
    s.complete(active, Ok(json!({"values":{"counter":40}})));
    until(s, "accept only the current document", |event| match event {
        Event::Request(r) => {
            assert_eq!(r.args()["request"]["op"], "save");
            assert_eq!(r.args()["request"]["value"], 41);
            s.retain_chat("another-chat");
            s.place(&screen, Bounds::new(0, 0, 460, 340));
            s.close(&screen);
            s.complete(r.id, Ok(Value::Null));
            true
        }
        other => panic!("unexpected stale screen action {other:?}"),
    });

    let group = json!({"runId":RUN,"toolId":TOOL,"files":[
            {"name":"sample.png","mediaType":"image/png","index":3,"bytes":68}]});
    let image = mount(s, "picture", Content::files("here", group, 0).unwrap());
    until(s, "bound image stream", |event| match event {
        Event::Ready { .. } => false,
        Event::Request(r) => {
            assert_eq!(r.environment, "here");
            #[cfg(windows)]
            {
                assert_eq!(r.operation, Operation::Media);
                assert_eq!(r.args()["path"], format!("/image/{RUN}/3/qa%2Ftool%20%2B9"));
                s.complete(
                    r.id,
                    Ok(json!({"status":200,"headers":{"content-type":"image/png"},"body":PIXEL})),
                );
            }
            #[cfg(target_os = "linux")]
            {
                assert_eq!(r.operation, Operation::Image);
                assert_eq!(r.args(), &json!({"runId":RUN,"toolId":TOOL,"index":3}));
                s.complete(r.id,Ok(json!({"mediaType":"image/png","width":1,"height":1,"data":PIXEL,"bytes":68})));
            }
            true
        }
        other => panic!("unexpected image message {other:?}"),
    });
    s.close(&image);
}
