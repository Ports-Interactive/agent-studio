use super::*;
use crate::{Action, Operation};
use async_channel::Receiver;
use serde_json::json;
use std::cell::RefCell;

#[test]
fn a_preview_revision_shares_the_exact_source_until_the_sandbox_boundary() {
    use std::sync::Arc;
    let page = Arc::<str>::from(format!("<svg>{}</svg>", "Δ ☀".repeat(1024 * 1024)));
    let original = Content::artifact(page.clone());
    let copy = original.clone();
    let Content::Artifact { source } = &copy else {
        unreachable!()
    };
    assert!(Arc::ptr_eq(&page, source));
    assert!(original.same_page(&copy));
    assert!(!original.same_page(&Content::visual(page.clone())));
    assert!(!original.same_page(&Content::artifact("<svg/>")));
    let payload = serde_json::to_value(&copy).unwrap();
    assert_eq!(payload["kind"], "artifact");
    assert_eq!(payload["source"].as_str(), Some(page.as_ref()));
    assert!(original.same_page(&Content::artifact(payload["source"].as_str().unwrap())));
}

#[derive(Default)]
struct TestFactory {
    mounted: Vec<Session>,
}

#[derive(Default)]
struct View {
    bounds: Option<Bounds>,
    sent: RefCell<Vec<Value>>,
}

impl Renderer for View {
    fn place(&mut self, bounds: Option<Bounds>) -> Result<(), String> {
        self.bounds = bounds;
        Ok(())
    }
    fn send(&self, message: String) -> Result<(), String> {
        self.sent
            .borrow_mut()
            .push(serde_json::from_str(&message).unwrap());
        Ok(())
    }
}

impl Factory for TestFactory {
    type View = View;
    fn create(&mut self, session: &Session, _: &Content) -> Result<View, String> {
        self.mounted.push(session.clone());
        Ok(View::default())
    }
}

type Test = Controller<TestFactory>;

fn new() -> (Test, Receiver<Event>) {
    let (tx, rx) = async_channel::unbounded();
    (Controller::new(TestFactory::default(), tx), rx)
}

fn screen() -> Content {
    Content::screen(
        "local",
        json!({
            "title":"Tracker","id":"b44b11d4-47b5-4c59-a517-1273b86ad135","html":"<main>Test</main>"
        }),
        json!({}),
        "powershell",
    )
    .unwrap()
}

#[test]
fn external_navigation_stays_with_a_live_published_slot() {
    let (mut cx, events) = new();
    let address = "https://claude.ai/artifact/123456789ABCDEFGHJKLMN";
    let key = Key::new("one", "page");
    let screen = mount(&mut cx, &key, screen());
    let outside = |s: &Session, url: &str| Command::External(s.clone(), url.into());
    cx.handle(outside(&screen, address));
    assert!(events.is_empty());
    let publication = mount(
        &mut cx,
        &key,
        Content::published("dda65492-b72b-442a-9354-bbf05f84d697", address),
    );
    assert!(
        cx.slots[&key]
            .view
            .as_ref()
            .unwrap()
            .sent
            .borrow()
            .is_empty(),
        "published page has no message channel"
    );
    #[cfg(windows)]
    {
        cx.handle(outside(&publication, address));
        assert!(events.is_empty());
        cx.handle(Command::Loaded(publication.clone()));
        assert!(matches!(events.try_recv(), Ok(Event::Ready { .. })));
    }
    cx.handle(outside(&screen, address));
    cx.handle(outside(&publication, "file:///invalid"));
    assert!(events.is_empty());
    cx.handle(outside(&publication, address));
    assert!(matches!(events.try_recv(), Ok(Event::External{key:k,url}) if k==key && url==address));
    cx.handle(Command::Place(key.clone(), None));
    assert!(matches!(
        events.try_recv(),
        Ok(Event::Focus { focused: false, .. })
    ));
    cx.handle(outside(&publication, address));
    cx.handle(Command::Close(key));
    cx.handle(outside(&publication, address));
    assert!(events.is_empty());
}

#[test]
fn saved_values_keep_screen_ready_but_content_or_host_changes_reload() {
    let original = screen();
    let mut saved = screen();
    if let Content::Screen { values, .. } = &mut saved {
        *values = json!({"total":3});
    }
    assert!(original.same_page(&saved));
    if let Content::Screen { detail, .. } = &mut saved {
        detail.html.push('!');
    }
    assert!(!original.same_page(&saved));
    let mut remote = screen();
    if let Content::Screen { environment, .. } = &mut remote {
        *environment = "remote".into();
    }
    assert!(!original.same_page(&remote));
}

fn send(cx: &mut Test, session: &Session, mut data: Value) {
    data["token"] = json!(session.token);
    cx.handle(Command::Input(session.clone(), data.to_string()));
}

fn last(cx: &Test, key: &Key) -> Value {
    cx.slots[key]
        .view
        .as_ref()
        .unwrap()
        .sent
        .borrow()
        .last()
        .unwrap()
        .clone()
}

fn mount(cx: &mut Test, key: &Key, content: Content) -> Session {
    cx.handle(Command::Open(key.clone(), Box::new(content)));
    cx.handle(Command::Place(
        key.clone(),
        Some(Bounds::new(12, 15, 150, 230)),
    ));
    let session = cx.factory.mounted.last().unwrap().clone();
    send(cx, &session, json!({"type":"hello"}));
    session
}

fn media(host: &str, media_type: &str) -> Result<Content, String> {
    Content::card(
        host,
        serde_json::from_value(json!({
            "runId":"4fc7a82f-992d-4b5b-9ce1-55b607d981d1","toolId":"clip",
            "files":[{"name":"Sample","index":4,"mediaType":media_type,"bytes":4200}]
        }))
        .unwrap(),
    )
}

#[test]
fn the_device_light_changes_only_from_a_live_model_and_reaches_later_models() {
    let (mut c, events) = new();
    let (a, b) = (Key::new("a", "model"), Key::new("b", "movie"));
    let model = mount(&mut c, &a, media("desk", "model/obj").unwrap());
    let video = mount(&mut c, &b, media("desk", "video/mp4").unwrap());
    let ready = json!({"type":"ready"});
    let light = json!({"type":"light","mode":"flat"});
    send(&mut c, &model, light.clone());
    send(&mut c, &model, ready.clone());
    send(&mut c, &video, ready);
    assert_eq!(events.len(), 2);
    let _ = events.try_recv();
    let _ = events.try_recv();
    send(&mut c, &video, light.clone());
    send(&mut c, &model, json!({"type":"light","mode":"neon"}));
    assert_eq!(c.lighting, Lighting::Studio);
    assert!(events.is_empty());
    send(&mut c, &model, light.clone());
    assert!(matches!(
        events.try_recv(),
        Ok(Event::Lighting {
            mode: Lighting::Flat
        })
    ));
    assert_eq!(last(&c, &a), light);
    c.handle(Command::Place(a, None));
    send(&mut c, &model, json!({"type":"light","mode":"studio"}));
    assert_eq!(c.lighting, Lighting::Flat);
    let later = Key::new("b", "model");
    mount(&mut c, &later, media("desk", "model/stl").unwrap());
    assert_eq!(last(&c, &later)["lighting"], "flat");
    c.handle(Command::Lighting(Lighting::Realistic));
    assert_eq!(last(&c, &later)["mode"], "realistic");
}

#[test]
fn only_a_visible_media_card_can_expand_and_reposition_the_reader() {
    assert!(media("one", "text/markdown").is_err());
    let (mut controller, events) = new();
    let key = Key::new("c", "model");
    let card = media("one", "model/obj").unwrap();
    let session = mount(&mut controller, &key, card.clone());
    let scroll = json!({"type":"readPast","pixels":-15.0,"wheel":false});
    let open = json!({"type":"expand"});
    send(&mut controller, &session, open.clone());
    assert!(events.is_empty());
    send(&mut controller, &session, json!({"type":"ready"}));
    assert!(matches!(events.try_recv(), Ok(Event::Ready { .. })));
    send(&mut controller, &session, scroll.clone());
    assert!(matches!(
        events.try_recv(),
        Ok(Event::ReadPast {
            pixels: -15.,
            wheel: false,
            ..
        })
    ));
    send(&mut controller, &session, open.clone());
    assert!(matches!(events.try_recv(), Ok(Event::Expand { .. })));
    let expanded = card.clone().in_sequence(5, 7).unwrap();
    controller.handle(Command::Open(key.clone(), Box::new(expanded)));
    assert_eq!(
        last(&controller, &key),
        json!({"type":"fileView","sequence":[5,7],"inline":false})
    );
    send(&mut controller, &session, scroll.clone());
    send(&mut controller, &session, open.clone());
    assert!(events.is_empty());
    controller.handle(Command::Open(key.clone(), Box::new(card)));
    assert_eq!(
        last(&controller, &key),
        json!({"type":"fileView","sequence":null,"inline":true})
    );
    assert_eq!(controller.factory.mounted.len(), 1);
    controller.handle(Command::Place(key.clone(), None));
    assert!(matches!(
        events.try_recv(),
        Ok(Event::Focus { focused: false, .. })
    ));
    send(&mut controller, &session, scroll);
    send(&mut controller, &session, open);
    assert!(events.is_empty());
    controller.handle(Command::Place(key.clone(), Some(Bounds::new(1, 2, 50, 70))));
    controller.handle(Command::Open(
        key,
        Box::new(media("two", "model/obj").unwrap()),
    ));
    assert_eq!(controller.factory.mounted.len(), 2);
    assert!(!controller.current(&session));
}

#[test]
fn hidden_sounds_can_finish_but_cannot_interrupt_the_playing_sound() {
    let (mut controller, events) = new();
    let first = Key::new("c", "audio");
    let sound = mount(&mut controller, &first, media("one", "audio/wav").unwrap());
    let movie = mount(
        &mut controller,
        &Key::new("c", "video"),
        media("one", "video/webm").unwrap(),
    );
    for session in [&sound, &movie] {
        send(&mut controller, session, json!({"type":"ready"}));
        assert!(matches!(events.try_recv(), Ok(Event::Ready { .. })));
    }
    for seconds in [-1., 0.] {
        send(
            &mut controller,
            &sound,
            json!({"type":"duration","seconds":seconds}),
        );
    }
    send(
        &mut controller,
        &movie,
        json!({"type":"duration","seconds":16}),
    );
    send(&mut controller, &movie, json!({"type":"playing"}));
    assert!(events.is_empty());
    send(
        &mut controller,
        &sound,
        json!({"type":"duration","seconds":185.5}),
    );
    assert!(
        matches!(events.try_recv(),Ok(Event::Duration{key,seconds}) if key==first && seconds==185.5)
    );
    send(&mut controller, &sound, json!({"type":"playing"}));
    assert!(matches!(events.try_recv(),Ok(Event::Playback{key,playing:true}) if key==first));
    controller.handle(Command::Place(first.clone(), None));
    assert!(matches!(
        events.try_recv(),
        Ok(Event::Focus { focused: false, .. })
    ));
    send(&mut controller, &sound, json!({"type":"playing"}));
    assert!(events.is_empty());
    send(&mut controller, &sound, json!({"type":"paused"}));
    assert!(matches!(events.try_recv(),Ok(Event::Playback{key,playing:false}) if key==first));
}

#[test]
fn starting_audio_pauses_another_player_and_never_an_unrelated_view() {
    let (mut controller, _) = new();
    let start = |c: &mut Test, id: &str, kind: &str| {
        let k = Key::new("c", id);
        let session = mount(c, &k, media("one", kind).unwrap());
        send(c, &session, json!({"type":"ready"}));
        (k, session)
    };
    let (key, _) = start(&mut controller, "first", "audio/wav");
    let (movie, _) = start(&mut controller, "movie", "video/mp4");
    let (other, session) = start(&mut controller, "next", "audio/wav");
    send(&mut controller, &session, json!({"type":"playing"}));
    assert_eq!(last(&controller, &key), json!({"type":"pause"}));
    assert_ne!(last(&controller, &other), json!({"type":"pause"}));
    assert_ne!(last(&controller, &movie), json!({"type":"pause"}));
}

#[test]
fn a_real_slot_waits_for_bounds_and_authenticated_ready_before_displaying() {
    let (mut cx, events) = new();
    let key = Key::new("one", "artifact");
    cx.handle(Command::Open(
        key.clone(),
        Box::new(Content::artifact("<h1>Hello</h1>")),
    ));
    let bounds = Bounds::new(-11, 120, 300, 220);
    cx.handle(Command::Place(
        key.clone(),
        Some(bounds.clipped_to(Bounds::new(300, 0, 240, 100))),
    ));
    assert!(cx.factory.mounted.is_empty());
    cx.handle(Command::Look(key.clone(), Look::light()));
    cx.handle(Command::Place(key.clone(), Some(bounds)));
    let session = cx.factory.mounted[0].clone();
    send(&mut cx, &session, json!({"type":"ready"}));
    cx.handle(Command::Input(
        session.clone(),
        json!({"type":"hello","token":"forged"}).to_string(),
    ));
    let view = cx.slots[&key].view.as_ref().unwrap();
    assert!(view.sent.borrow().is_empty());
    assert_eq!(view.bounds, None);
    send(&mut cx, &session, json!({"type":"hello"}));
    assert_eq!(
        last(&cx, &key),
        json!({
            "type":"display","look":{"theme":"light"},"content":{"kind":"artifact","source":"<h1>Hello</h1>"},
            "scroll":[],"stream":false
        })
    );
    send(&mut cx, &session, json!({"type":"ready"}));
    send(&mut cx, &session, json!({"type":"ready"}));
    assert!(matches!(events.try_recv(),Ok(Event::Ready { key:k }) if k==key));
    assert!(events.is_empty());
    assert_eq!(cx.slots[&key].view.as_ref().unwrap().bounds, Some(bounds));
    cx.handle(Command::Place(key.clone(), None));
    assert_eq!(cx.slots[&key].view.as_ref().unwrap().bounds, None);
    assert_eq!(
        last(&cx, &key),
        json!({"type":"visibility","visible":false})
    );
}

#[test]
fn opaque_screen_replies_keep_original_types_and_only_the_requested_key() {
    let (mut cx, events) = new();
    let key = Key::new("one", "screen");
    let target = mount(&mut cx, &key, screen());
    for (name, value) in [
        ("score", json!([1, 2, 3])),
        ("port", json!("42")),
        ("absent", Value::Null),
    ] {
        let call = json!({"type":"call","id":12,"call":{"method":"load","key":name}});
        send(&mut cx, &target, call);
        let Event::Request(request) = events.try_recv().unwrap() else {
            panic!("Expected load request")
        };
        let nested = format!("{}42{}", "[".repeat(8192), "]".repeat(8192));
        let values = format!(r#"{{"other":{nested},"score":[1,2,3],"port":"42"}}"#);
        cx.handle(Command::Complete(request.id, Ok(json!({"values":values}))));
        assert_eq!(
            last(&cx, &key),
            json!({"type":"reply","id":12,"result":{"Ok":value}})
        );
    }
    let nested = format!("{}42{}", "[".repeat(8192), "]".repeat(8192));
    let encoded = serde_json::to_string(&Message::SavedValue {
        id: 12,
        result: Ok(serde_json::from_str(&nested).unwrap()),
    })
    .unwrap();
    assert_eq!(
        encoded,
        format!(r#"{{"type":"reply","id":12,"result":{{"Ok":{nested}}}}}"#)
    );
}

#[test]
fn reloading_revokes_pending_messages_and_stale_completions() {
    let (mut cx, events) = new();
    let key = Key::new("one", "screen");
    let first = mount(&mut cx, &key, screen());
    let jobs = json!({"type":"call","id":37,"call":{"method":"jobs"}});
    send(&mut cx, &first, jobs.clone());
    let Event::Request(old) = events.try_recv().unwrap() else {
        panic!("No jobs request")
    };
    assert_eq!(old.operation, Operation::Screen);
    cx.handle(Command::Reload(key.clone()));
    let next = cx.factory.mounted[1].clone();
    assert_ne!(first.token, next.token);
    send(&mut cx, &next, json!({"type":"hello"}));
    send(&mut cx, &first, jobs.clone());
    cx.handle(Command::Failed(first.clone(), "late error".into()));
    cx.handle(Command::Complete(old.id, Ok(json!({"jobs":["stale"]}))));
    assert_eq!(last(&cx, &key)["type"], "display");
    assert!(events.is_empty());
    send(&mut cx, &next, jobs);
    let Event::Request(current) = events.try_recv().unwrap() else {
        panic!("Missing request")
    };
    assert_ne!(old.id, current.id);
    cx.handle(Command::Complete(current.id, Ok(json!({"jobs":["new"]}))));
    assert_eq!(
        last(&cx, &key),
        json!({"type":"reply","id":37,"result":{"Ok":["new"]}})
    );
    cx.handle(Command::Close(key));
    send(&mut cx, &next, json!({"type":"ready"}));
    assert!(events.is_empty() && cx.slots.is_empty() && cx.pending.is_empty());
}

#[test]
fn hidden_screens_keep_jobs_and_values_but_cannot_draft_chats() {
    let (mut cx, events) = new();
    let page = Key::new("one", "screen");
    let session = mount(&mut cx, &page, screen());
    let visual = Key::new("one", "graph");
    let graph = mount(&mut cx, &visual, Content::visual("plot"));
    let scroll = json!([{"path":[0,2],"x":30.0,"y":192.0}]);
    send(&mut cx, &graph, json!({"type":"scroll","places":scroll}));
    assert!(matches!(events.try_recv(), Ok(Event::Scroll { .. })));
    cx.handle(Command::Retain("two".into()));
    assert!(cx.current(&session));
    assert!(!cx.current(&graph));
    assert!(matches!(
        events.try_recv(),
        Ok(Event::Focus { focused: false, .. })
    ));
    let chat = json!({"type":"call","id":9,"call":{"method":"chat","text":"draft","send":false}});
    send(&mut cx, &session, chat.clone());
    assert!(events.is_empty());
    assert!(last(&cx, &page)["result"]["Err"].is_string());
    send(
        &mut cx,
        &session,
        json!({"type":"call","id":10,"call":{"method":"save","key":"filter","value":7}}),
    );
    let Event::Request(save) = events.try_recv().unwrap() else {
        panic!("Missing save")
    };
    cx.handle(Command::Complete(save.id, Ok(Value::Null)));
    cx.handle(Command::Open(page.clone(), Box::new(screen())));
    assert!(cx.current(&session));
    cx.handle(Command::Place(
        page.clone(),
        Some(Bounds::new(0, 0, 400, 400)),
    ));
    send(&mut cx, &session, chat);
    assert!(
        matches!(events.try_recv(),Ok(Event::Action{action:Action::Chat{text,send:false},..}) if text=="draft")
    );
    cx.handle(Command::Reload(page.clone()));
    let reopened = cx.factory.mounted.last().unwrap().clone();
    send(&mut cx, &reopened, json!({"type":"hello"}));
    assert_eq!(last(&cx, &page)["content"]["values"], json!({"filter":7}));
    let restored = mount(&mut cx, &visual, Content::visual("plot"));
    assert_ne!(graph.token, restored.token);
    assert_eq!(last(&cx, &visual)["scroll"], scroll);
    cx.handle(Command::Remove("one".into()));
    assert!(cx.slots.is_empty() && cx.pending.is_empty());
}

#[test]
fn a_failed_child_can_retry_without_revoking_other_pages() {
    let (mut cx, events) = new();
    let key = Key::new("one", "a");
    let first = mount(&mut cx, &key, Content::artifact("doc"));
    let other = mount(&mut cx, &Key::new("one", "b"), Content::visual("diagram"));
    cx.handle(Command::Failed(first, "viewer failed".into()));
    assert!(
        matches!(events.try_recv(),Ok(Event::Failure{key:Some(k),message}) if k==key && message=="viewer failed")
    );
    cx.handle(Command::Place(
        key.clone(),
        Some(Bounds::new(0, 0, 120, 120)),
    ));
    assert_eq!(cx.factory.mounted.len(), 2);
    cx.handle(Command::Reload(key));
    assert_eq!(cx.factory.mounted.len(), 3);
    assert!(cx.current(&other));
    assert!(!cx.handle(Command::Shutdown));
    assert!(cx.slots.is_empty());
}

#[cfg(windows)]
#[test]
fn local_model_jobs_run_in_order_and_clear_replies_to_every_caller() {
    let (mut cx, events) = new();
    cx.handle(Command::Local(Some("native".into())));
    let job = |id: &str, env: &str| {
        Command::Render(Key::new("bridge",id),Box::new(
        Content::render(env.to_string(),json!({"runId":Uuid::new_v4().to_string(),"toolId":"tool","index":6,"format":"obj"})).unwrap()
    ))
    };
    cx.handle(job("remote", "elsewhere"));
    assert!(matches!(
        events.try_recv(),
        Ok(Event::Views { result: Err(_), .. })
    ));
    assert!(cx.factory.mounted.is_empty());
    cx.handle(job("first", "native"));
    cx.handle(job("second", "native"));
    cx.handle(job("third", "native"));
    assert_eq!(cx.factory.mounted.len(), 1);
    let first = cx.factory.mounted[0].clone();
    send(&mut cx, &first, json!({"type":"hello"}));
    assert_eq!(
        last(&cx, &first.key)["content"],
        json!({"kind":"render","format":"obj"})
    );
    send(
        &mut cx,
        &first,
        json!({"type":"rendered","renderer":2,"views":[]}),
    );
    assert!(matches!(events.try_recv(), Ok(Event::Views{key,result:Err(_)}) if key.id=="first"));
    assert_eq!(cx.factory.mounted.len(), 2);
    cx.handle(Command::Clear);
    for id in ["second", "third"] {
        assert!(matches!(events.try_recv(), Ok(Event::Views{key,result:Err(_)}) if key.id==id));
    }
    assert!(cx.slots.is_empty() && cx.waiting.is_empty() && cx.rendering.is_none());
}
