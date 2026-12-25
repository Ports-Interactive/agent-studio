//! What one does with workflows in the window (tests/workflows.spec.ts and tests/app-workflows.spec.ts
//! for 1.x's), over the core's own store and the workspace the pictures stand on.
use super::flows::Body;
use crate::{
    format,
    model::{HasModel, Model, Place, staged::Staged},
    shell::Shell,
    testing::{choose_all, click, keys, place, settle, stage},
};
use agent_studio_core::workflows::{
    model::{Definition, DocKind, EventInput, Run},
    store::{Store, Write},
};
use gpui_kit::{
    AppContext as _, Bounds, Entity, IntoElement, Modifiers, MouseButton, ParentElement, Pixels,
    Point, SharedString, Styled, TestAppContext, VisualTestContext, div, px, size,
};
use serde_json::{Value, json};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc, sync::Arc};

mod aloud;
mod beginning;
mod editing;
mod moving;
mod opening;
mod running;

const WORKSPACE: &str = include_str!("../../pictures/workspaces/workflows.json");
/// The time the pictures' window shows.
const NOW: &str = "2026-12-22T15:00:00.000Z";

/// The window over a store of its own.
struct Shown<'a> {
    app: Staged,
    store: Arc<Store>,
    /// The ids of the documents, by their titles: a workflow's, and those of its runs by how they went.
    ids: BTreeMap<String, String>,
    cx: &'a mut VisualTestContext,
    _folder: tempfile::TempDir,
}

/// What the store answers to a call of the window's, as the app's does (`store_request` in the core's
/// workflows/calls.rs).
fn answer(store: &Store, asked: &Value) -> Result<Value, String> {
    let request = &asked["request"];
    let text = |field: &str| request[field].as_str().unwrap_or_default().to_owned();
    let read = |value: &Value| serde_json::from_value(value.clone()).unwrap_or_default();
    let mut answer = match request["op"].as_str() {
        Some("list") => store.list(request["since"].as_u64().unwrap_or_default())?,
        Some("read") => {
            let ids: Vec<String> = serde_json::from_value(request["ids"].clone()).unwrap();
            store.read(&ids, &read(&request["events"]))?
        }
        Some("put") => store.put(serde_json::from_value(request.clone()).unwrap())?,
        Some("remove") => store.remove(&text("id"), request["expected"].as_u64().unwrap())?,
        other => panic!("the store does not {other:?}"),
    };
    answer["store"] = "local".into();
    Ok(answer)
}

/// The pictures' workspace, with `change` made to it.
fn workspace(change: impl FnOnce(&mut Value)) -> Value {
    let mut workspace: Value = serde_json::from_str(WORKSPACE).expect("the workspace is JSON");
    change(&mut workspace);
    workspace
}

fn open(workspace: Value, cx: &mut TestAppContext) -> Shown<'_> {
    let folder = tempfile::tempdir().unwrap();
    let now = || 1_797_951_600_000;
    let store = Arc::new(Store::at(folder.path().to_owned(), now));
    let mut ids = BTreeMap::new();
    let kept = &workspace["answers"]["workflow_store"];
    for doc in kept["docs"].as_array().unwrap() {
        let id = doc["id"].as_str().unwrap().to_owned();
        let kind: DocKind = serde_json::from_value(doc["kind"].clone()).unwrap();
        let mut name = doc["title"].as_str().unwrap().to_owned();
        if kind == DocKind::Run {
            name = format!("{name}, {}", doc["status"].as_str().unwrap());
        }
        ids.insert(name, id.clone());
        let events = serde_json::from_value(kept["events"][&id].clone()).unwrap_or_default();
        let (body, expected) = (doc["body"].clone(), None);
        let write = Write {
            id,
            kind,
            expected,
            body,
            events,
        };
        store.put(write).unwrap();
    }
    let app = cx.update(|cx| {
        format::set_locale("en-US");
        Model::stage(workspace, format::parse(NOW).unwrap(), cx)
    });
    let answers = store.clone();
    app.answers("workflow_store", move |asked| answer(&answers, asked));
    let shell: Rc<RefCell<Option<Entity<Shell>>>> = Rc::default();
    let (_, cx) = stage(cx, move |window, cx| {
        let mut shell = shell.borrow_mut();
        let shell = shell.get_or_insert_with(|| cx.new(|cx| Shell::new(window, cx)));
        div().size_full().child(shell.clone()).into_any_element()
    });
    // High enough for a graph of a few steps, at the size it reads at.
    cx.simulate_resize(size(px(1440.), px(1200.)));
    settle(cx);
    Shown {
        app,
        store,
        ids,
        cx,
        _folder: folder,
    }
}

/// The window over the pictures' workspace as it is, showing the workflow or run called `name`.
fn show<'a>(name: &str, cx: &'a mut TestAppContext) -> Shown<'a> {
    let mut shown = open(workspace(|_| {}), cx);
    shown.go(name);
    shown
}

impl Shown<'_> {
    fn id(&self, name: &str) -> SharedString {
        let id = self.ids.get(name);
        id.unwrap_or_else(|| panic!("there is no {name}"))
            .clone()
            .into()
    }

    /// Opens a workflow or a run, as its row in the sidebar does.
    fn go(&mut self, name: &str) {
        let id = self.id(name);
        self.cx.update(|_, cx| super::open(&id, cx));
        settle(self.cx);
    }

    /// Makes the window high enough for everything beside a graph to be in sight.
    fn stretch(&mut self) {
        self.cx.simulate_resize(size(px(1440.), px(2600.)));
        settle(self.cx);
    }

    fn at(&mut self) -> Place {
        let nav = |cx: &mut gpui_kit::App| cx.model().nav.read(cx).place().clone();
        self.cx.update(|_, cx| nav(cx))
    }

    fn place(&mut self, name: &str) -> Option<Bounds<Pixels>> {
        place(name, self.cx)
    }

    fn has(&mut self, name: &str) -> bool {
        self.place(name).is_some()
    }

    fn click(&mut self, name: &str) {
        click(name, self.cx);
    }

    /// Presses the other button where `name` is.
    fn menu(&mut self, name: &str) {
        let at = self
            .place(name)
            .unwrap_or_else(|| panic!("there is no {name}"));
        let (at, none) = (at.center(), Modifiers::default());
        self.cx.simulate_mouse_move(at, None, none);
        self.cx.simulate_mouse_down(at, MouseButton::Right, none);
        self.cx.simulate_mouse_up(at, MouseButton::Right, none);
        settle(self.cx);
    }

    /// Writes `text` in the field `name` in place of what it holds.
    fn write(&mut self, name: &str, text: &str) {
        self.click(name);
        choose_all(self.cx);
        self.cx.simulate_input(text);
        settle(self.cx);
    }

    fn keys(&mut self, pressed: &str) {
        keys(pressed, self.cx);
    }

    fn press_at(&mut self, at: Point<Pixels>) {
        self.cx.simulate_mouse_move(at, None, Modifiers::default());
        self.cx.simulate_click(at, Modifiers::default());
        settle(self.cx);
    }

    /// Where the window draws `text`, within what is called `within` where that is given.
    fn text_at(&mut self, text: &str, within: Option<&str>) -> Option<Point<Pixels>> {
        let within = match within {
            Some(name) => Some(self.place(name)?),
            None => {
                self.place("");
                None
            }
        };
        let texts = self.cx.update(|window, _| window.drawn_texts()).into_iter();
        let is_in = |at: &Bounds<Pixels>| within.is_none_or(|own| own.contains(&at.center()));
        // What lies under others is drawn before them.
        let mut own = texts
            .rev()
            .filter(|(own, at)| own.trim() == text && is_in(at));
        own.next().map(|(_, at)| at.center())
    }

    /// Whether the window shows `text`.
    fn shows(&mut self, text: &str) -> bool {
        self.text_at(text, None).is_some()
    }

    /// Whether `text` stands in the panel beside the graph.
    fn beside(&mut self, text: &str) -> bool {
        self.text_at(text, Some("workflow-side")).is_some()
    }

    /// Presses `text` where it stands in the panel beside the graph.
    fn presses(&mut self, text: &str) {
        let at = self.text_at(text, Some("workflow-side"));
        let at = at.unwrap_or_else(|| panic!("the panel has no {text}"));
        self.press_at(at);
    }

    /// Presses the entry `name` of the open menu.
    fn chooses(&mut self, name: &str) {
        let at = self.text_at(name, Some("menu"));
        let at = at.unwrap_or_else(|| panic!("the menu has no {name}"));
        self.press_at(at);
    }

    /// Chooses `to` with what the panel calls `name`, which shows `now`.
    fn picks(&mut self, now: &str, to: &str) {
        self.presses(now);
        self.chooses(to);
    }

    /// The app drives the run `run`, whose orchestrator's chat `chat` is, and tells so.
    fn drives(&mut self, run: &SharedString, chat: &SharedString) {
        let revision = self.store.list(0).unwrap()["revision"].clone();
        let mut missions = serde_json::Map::new();
        missions.insert(chat.to_string(), run.to_string().into());
        let told = json!({ "mode": "local", "revision": revision, "missions": missions });
        self.cx.update(|_, cx| {
            let client = cx.model().client.clone();
            client.tell("studio-workflows", &told, cx);
        });
        settle(self.cx);
    }

    /// The document `id` as the store holds it.
    fn body(&self, id: &str) -> Body {
        let read = self.store.read(&[id.to_owned()], &BTreeMap::new()).unwrap();
        let doc = &read["docs"][0];
        match doc["kind"].as_str() {
            Some("run") => {
                let run: Run = agent_studio_core::workflows::model::read_run(&doc["body"]).unwrap();
                Body::Run(Arc::new(run))
            }
            Some(_) => {
                let read = agent_studio_core::workflows::model::read_definition(&doc["body"]);
                Body::Definition(Arc::new(read.unwrap()))
            }
            None => Body::Unread,
        }
    }

    fn definition(&self, name: &str) -> Arc<Definition> {
        let body = self.body(&self.id(name));
        body.definition().expect("it is a workflow").clone()
    }

    fn run(&self, id: &str) -> Arc<Run> {
        self.body(id).run().expect("it is a run").clone()
    }

    /// The runs the store holds that it did not at first.
    fn new_runs(&self) -> Vec<String> {
        let listed = self.store.list(0).unwrap();
        let docs = listed["docs"].as_array().unwrap().iter();
        let known: Vec<&String> = self.ids.values().collect();
        docs.filter(|doc| doc["kind"] == "run")
            .map(|doc| doc["id"].as_str().unwrap().to_owned())
            .filter(|id| !known.contains(&id))
            .collect()
    }

    /// Another device or an agent changes the document `id` in the store, which the app then tells.
    fn changes(&mut self, id: &str, change: impl FnOnce(&mut Value)) {
        let read = self.store.read(&[id.to_owned()], &BTreeMap::new()).unwrap();
        let doc = &read["docs"][0];
        let mut body = doc["body"].clone();
        change(&mut body);
        let write = Write {
            id: id.to_owned(),
            kind: serde_json::from_value(doc["kind"].clone()).unwrap(),
            expected: doc["revision"].as_u64(),
            body,
            events: vec![EventInput::new("changed", "Changed")],
        };
        assert_eq!(self.store.put(write).unwrap()["ok"], true);
        self.cx.update(|_, cx| {
            let flows = cx.model().flows.clone();
            flows.update(cx, |flows, cx| flows.refresh(cx));
        });
        settle(self.cx);
    }

    /// What the window reads of `name` to assistive programs.
    fn reads(&mut self, name: &str) -> bool {
        let lines = crate::testing::reads(self.cx);
        lines.iter().any(|line| line.contains(name))
    }
}
