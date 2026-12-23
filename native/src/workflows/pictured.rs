//! What a picture shows of the workflows alone, beside 1.x's: the canvas, over the documents
//! native/pictures/workspaces/workflows-graphs.json holds, and a text of a step.
use super::{
    canvas::{Canvas, Shows},
    cards::{Cards, Chats, definition_cards, mission_cards, static_run_cards},
    form::{Last, Template, template},
    words::Names,
};
use agent_studio_core::workflows::model::{graph_issues, read_definition, read_run};
use gpui_kit::{AnyView, App, Entity, SharedString, Window};
use serde_json::Value;
use std::{collections::HashSet, rc::Rc};

/// What the documents say of their computers, accounts and chats.
struct Told<'a>(&'a Value);

impl Told<'_> {
    fn text(&self, of: &str, id: &str) -> Option<String> {
        Some(self.0[of].get(id)?.as_str()?.to_owned())
    }
}

impl Names for Told<'_> {
    fn computer(&self, environment: &str) -> Option<String> {
        self.text("computers", environment)
    }

    fn account(&self, connection: &str) -> Option<String> {
        self.text("accounts", connection)
    }

    fn workflow(&self, _: &str) -> Option<String> {
        None
    }
}

impl Chats for Told<'_> {
    fn doing(&self, chat: &str) -> Option<SharedString> {
        match self.0["chats"][chat]["does"].as_str()? {
            "thinking" => Some("Thinking".into()),
            _ => Some("Writing".into()),
        }
    }

    fn asks(&self, _: &str) -> bool {
        false
    }

    fn title(&self, chat: &str) -> Option<SharedString> {
        let title = self.0["chats"][chat]["title"].as_str()?;
        Some(title.to_owned().into())
    }
}

/// The graph `name` of `docs`: `editor`, `run`, `ended` or `mission`.
fn graph(name: &str, docs: &Value) -> Cards {
    let told = Told(docs);
    let run = |name: &str| read_run(&docs[name]).expect("the store reads the run");
    match name {
        "editor" => {
            let definition = read_definition(&docs["definition"]);
            let definition = definition.expect("the store reads the workflow");
            definition_cards(&definition, &graph_issues(&definition.graph), &told)
        }
        "mission" => mission_cards(&run(name), &told, &told),
        name => static_run_cards(&run(name), &told, &told),
    }
}

/// A text of a step named `label`, whose values may name the step `research`.
pub fn step_text(id: &'static str, label: &'static str, value: &'static str) -> Template {
    let known = Rc::new(HashSet::from(["research".to_owned()]));
    template(id, label, value, &known, &Last::default())
}

/// A canvas of the graph `name` of `docs`.
pub fn canvas(name: &'static str, docs: &Value, window: &mut Window, cx: &mut App) -> AnyView {
    entity(name, docs, window, cx).into()
}

pub(super) fn entity(
    name: &'static str,
    docs: &Value,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Canvas> {
    let shows = Shows {
        graph: Rc::new(graph(name, docs)),
        editable: name == "editor",
        selected: None,
        fit: 0,
    };
    Canvas::new(name, shows, window, cx)
}
