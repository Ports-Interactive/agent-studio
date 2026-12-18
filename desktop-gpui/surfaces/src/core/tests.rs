use super::*;
use crate::{Action, Operation};
use async_channel::Receiver;
use serde_json::json;
use std::cell::RefCell;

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
