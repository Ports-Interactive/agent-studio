//! What a text of a step can name: what the steps before it give, what started the run, and the run
//! itself, each by a name one can read. In the workflow a value stays written as `{{step.output}}`.
use super::{Family, family, step_icon};
use agent_studio_core::workflows::{
    model::{
        Activation, Graph, MessageRef, Node, Output, Run, Stage, StartConfig, TriggerKind, config,
        trigger_of,
    },
    templates::{placeholders, value_at, value_text},
};
use gpui_kit::SharedString;
use serde_json::{Value, json};
use std::collections::HashSet;

/// A value as a text shows it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Named {
    pub name: SharedString,
    /// The step it comes from.
    pub from: SharedString,
    pub family: Family,
    /// Nothing gives it any more.
    pub gone: bool,
}

/// What gives values: a step, or the run itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Giver {
    pub name: SharedString,
    pub icon: &'static str,
    pub family: Family,
    /// Each value's path and name.
    pub values: Vec<(String, SharedString)>,
}

/// A name as one says it: `release_notes` and `releaseNotes` as Release notes.
pub fn spoken(name: &str) -> String {
    let mut words = String::with_capacity(name.len() + 4);
    let mut before = ' ';
    for letter in name.chars() {
        let begins = letter.is_uppercase() && (before.is_lowercase() || before.is_ascii_digit());
        let parts = matches!(letter, '_' | '-' | ' ') || begins;
        if parts && !words.is_empty() && !words.ends_with(' ') {
            words.push(' ');
        }
        if !matches!(letter, '_' | '-' | ' ') {
            match words.is_empty() {
                true => words.extend(letter.to_uppercase()),
                false if begins => words.extend(letter.to_lowercase()),
                false => words.push(letter),
            }
        }
        before = letter;
    }
    words.trim_end().to_owned()
}

/// A field of an answer an agent gives in fields: its key, its name and its type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub key: String,
    pub name: String,
    pub kind: FieldKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Text,
    Number,
    YesNo,
    List,
}

impl FieldKind {
    pub const ALL: [Self; 4] = [Self::Text, Self::Number, Self::YesNo, Self::List];

    pub fn name(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Number => "Number",
            Self::YesNo => "Yes or no",
            Self::List => "List",
        }
    }

    fn schema(self) -> Value {
        match self {
            Self::Text => json!({ "type": "string" }),
            Self::Number => json!({ "type": "number" }),
            Self::YesNo => json!({ "type": "boolean" }),
            Self::List => json!({ "type": "array", "items": { "type": "string" } }),
        }
    }

    fn of(schema: &Value) -> Option<Self> {
        let mut plain = schema.as_object()?.clone();
        plain.remove("title");
        let kinds = Self::ALL.into_iter();
        kinds
            .into_iter()
            .find(|kind| kind.schema() == Value::Object(plain.clone()))
    }
}

/// The fields a JSON schema asks for, where it asks for nothing else: any other is written by hand.
pub fn fields_of(schema: &str) -> Option<Vec<Field>> {
    if schema.trim().is_empty() {
        return Some(Vec::new());
    }
    let schema: Value = serde_json::from_str(schema).ok()?;
    let own = schema.as_object()?;
    let known = ["type", "properties", "required", "additionalProperties"];
    if own.get("type")? != "object" || own.keys().any(|key| !known.contains(&key.as_str())) {
        return None;
    }
    let fields = own
        .get("properties")?
        .as_object()?
        .iter()
        .map(|(key, field)| {
            Some(Field {
                key: key.clone(),
                name: match field["title"].as_str() {
                    Some(title) => title.to_owned(),
                    None => spoken(key),
                },
                kind: FieldKind::of(field)?,
            })
        });
    fields.collect()
}

/// The schema that asks for these fields, all of them.
pub fn schema_of(fields: &[Field]) -> String {
    let mut properties = serde_json::Map::new();
    for field in fields {
        let mut own = field.kind.schema();
        own["title"] = field.name.clone().into();
        properties.insert(field.key.clone(), own);
    }
    let required: Vec<&str> = fields.iter().map(|field| field.key.as_str()).collect();
    let schema = json!({
        "type": "object", "properties": properties, "required": required,
        "additionalProperties": false,
    });
    // Its fields stay in the order they are asked for.
    serde_json::to_string_pretty(&schema).unwrap_or_default()
}

/// A key for something called `name`, as none of `taken` is called.
pub fn key_for(name: &str, taken: &HashSet<String>) -> String {
    let mut key = String::new();
    for letter in name.trim().chars().flat_map(char::to_lowercase) {
        match letter {
            letter if letter.is_ascii_alphanumeric() => key.push(letter),
            _ if !key.is_empty() && !key.ends_with('_') => key.push('_'),
            _ => {}
        }
    }
    let key = key.trim_end_matches('_');
    let key = match key.chars().next() {
        Some(first) if first.is_ascii_alphabetic() => key.to_owned(),
        Some(_) => format!("field_{key}"),
        None => "field".to_owned(),
    };
    let key: String = key.chars().take(48).collect();
    if !taken.contains(&key) {
        return key;
    }
    let mut more = (2..).map(|count| format!("{key}_{count}"));
    more.find(|key| !taken.contains(key)).unwrap_or(key)
}

fn text<'a>(node: &'a Node, field: &str) -> &'a str {
    node.config
        .get(field)
        .and_then(Value::as_str)
        .unwrap_or_default()
}

fn is_on(node: &Node, field: &str) -> bool {
    node.config
        .get(field)
        .and_then(Value::as_bool)
        .unwrap_or_default()
}

/// Whether a step waits for what it starts, as it does unless told otherwise.
fn waits(node: &Node) -> bool {
    node.config
        .get("wait")
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

/// What a trigger hands the run it starts.
fn started(node: &Node) -> Vec<(String, String)> {
    let own = |values: &[(&str, &str)]| -> Vec<(String, String)> {
        let values = values.iter();
        values
            .map(|(path, name)| ((*path).to_owned(), (*name).to_owned()))
            .collect()
    };
    match trigger_of(node) {
        TriggerKind::Manual => {
            let raw = node.config.get("inputs").and_then(Value::as_array);
            let inputs = raw.into_iter().flatten().filter_map(|input| {
                let name = input["name"].as_str()?;
                let label = input["label"]
                    .as_str()
                    .filter(|label| !label.trim().is_empty());
                let label = label.map_or_else(|| spoken(name), str::to_owned);
                Some((format!("input.{name}"), label))
            });
            inputs.collect()
        }
        TriggerKind::Schedule => Vec::new(),
        TriggerKind::Chat => own(&[
            ("trigger.json.title", "Name of the chat"),
            ("trigger.output", "Its last answer"),
            ("trigger.json.conversationId", "The chat"),
            ("trigger.json.folder", "Its folder"),
        ]),
        TriggerKind::Workflow => own(&[
            ("trigger.json.title", "Name of the workflow"),
            ("trigger.json.status", "How it ended"),
            ("trigger.output", "What went wrong"),
        ]),
        TriggerKind::Webhook => own(&[
            ("trigger.json", "What was sent"),
            ("trigger.headers", "Its headers"),
        ]),
        TriggerKind::Computer => own(&[
            ("trigger.json.computer", "The computer"),
            ("trigger.output", "What happened"),
        ]),
        TriggerKind::Usage => own(&[
            ("trigger.json.account", "Whose limit"),
            ("trigger.output", "What happened"),
        ]),
        TriggerKind::Watch => own(&[
            ("trigger.json", "What it found"),
            ("trigger.id", "Its id"),
            ("trigger.previous", "What it was before"),
        ]),
    }
}

/// What a step gives to those after it: each value's path and its name.
pub fn gives(node: &Node) -> Vec<(String, String)> {
    let key = &node.key;
    let own = |values: &[(&str, &str)]| -> Vec<(String, String)> {
        let values = values.iter();
        values
            .map(|(path, name)| (format!("{key}.{path}"), (*name).to_owned()))
            .collect()
    };
    match node.kind.as_str() {
        "start" => started(node),
        "agent" => {
            let mut all = own(&[("output", "Its answer")]);
            if is_on(node, "json") {
                match fields_of(text(node, "schema")).filter(|fields| !fields.is_empty()) {
                    Some(fields) => all.extend(fields.into_iter().map(|field| {
                        let name = match field.name.trim().is_empty() {
                            true => spoken(&field.key),
                            false => field.name,
                        };
                        (format!("{key}.json.{}", field.key), name)
                    })),
                    None => all.extend(own(&[("json", "Its fields")])),
                }
            }
            all
        }
        "message" if !waits(node) => Vec::new(),
        "message" => own(&[("output", "Its answer")]),
        "read" => own(&[("output", "What it read")]),
        "command" => own(&[("output", "What it printed"), ("json", "The same as data")]),
        "screenAction" => own(&[("output", "What it printed")]),
        "screenData" => own(&[("output", "The value")]),
        "screen" => own(&[("output", "The screen")]),
        "ask" => own(&[("output", "Your answer")]),
        "merge" => own(&[("output", "What came of all")]),
        "loop" => {
            let mut all = vec![
                ("item".to_owned(), "This one".to_owned()),
                ("index".to_owned(), "Its number".to_owned()),
            ];
            all.extend(own(&[("output", "What came of all")]));
            all
        }
        "set" => {
            let values = node.config.get("values").and_then(Value::as_array);
            let named = values
                .into_iter()
                .flatten()
                .filter_map(|value| value["name"].as_str());
            named
                .map(|name| (format!("{key}.json.{name}"), spoken(name)))
                .collect()
        }
        "workflow" => {
            let mut all = own(&[("run", "Its run")]);
            if waits(node) {
                all.splice(
                    0..0,
                    own(&[("output", "What it gave"), ("json", "The same as data")]),
                );
            }
            all
        }
        _ => Vec::new(),
    }
}

/// What every step can name of the run itself.
const OF_THE_RUN: [(&str, &str); 3] = [
    ("previous.output", "What the step before gave"),
    ("now", "Date and time"),
    ("run.title", "Name of the run"),
];

/// What the value at `path` is called in `graph`.
pub fn named(graph: &Graph, path: &str) -> Named {
    let gives_it = graph.nodes.iter().find_map(|node| {
        let values = gives(node).into_iter();
        let (_, name) = values.into_iter().find(|(own, _)| own == path)?;
        Some((node, name))
    });
    let known = |node: &Node, name: String| Named {
        name: name.into(),
        from: node.name().to_owned().into(),
        family: family(&node.kind),
        gone: false,
    };
    if let Some((node, name)) = gives_it {
        return known(node, name);
    }
    let of_run = |name: String| Named {
        name: name.into(),
        from: "This run".into(),
        family: Family::Order,
        gone: false,
    };
    if let Some((_, name)) = OF_THE_RUN.iter().find(|(own, _)| *own == path) {
        return of_run((*name).to_owned());
    }
    // One that is written by hand: a part of what a step or the trigger gives.
    let mut parts = path.split('.');
    let head = parts.next().unwrap_or_default();
    let rest: Vec<&str> = parts.collect();
    let last = rest.last().copied().unwrap_or(head);
    let part = match rest.as_slice() {
        [] | ["output"] => None,
        ["json"] => Some("As data".to_owned()),
        _ => Some(spoken(last)),
    };
    if let Some(node) = graph.nodes.iter().find(|node| node.key == head) {
        return known(node, part.unwrap_or_else(|| "What it gave".into()));
    }
    let first = || graph.nodes.iter().find(|node| node.kind == "start");
    match head {
        "trigger" => match first() {
            Some(node) => known(node, part.unwrap_or_else(|| "What started it".into())),
            None => of_run("What started it".into()),
        },
        "previous" => of_run(part.unwrap_or_else(|| "What the step before gave".into())),
        "item" => of_run(part.unwrap_or_else(|| "This one".into())),
        "index" => of_run("Its number".into()),
        "run" => of_run(spoken(last)),
        _ => Named {
            name: "Gone".into(),
            from: path.to_owned().into(),
            family: Family::Order,
            gone: true,
        },
    }
}

/// The steps that have run before `id`, in the graph's own order: those a value can come from.
pub fn before<'a>(graph: &'a Graph, id: &str) -> Vec<&'a Node> {
    let mut known: HashSet<&str> = HashSet::new();
    let mut from = vec![id];
    while let Some(at) = from.pop() {
        for edge in graph.edges.iter().filter(|edge| edge.target == at) {
            if known.insert(&edge.source) {
                from.push(&edge.source);
            }
        }
    }
    known.remove(id);
    let nodes = graph.nodes.iter();
    nodes
        .filter(|node| known.contains(node.id.as_str()))
        .collect()
}

/// Whether the step `id` is one of what the loop `node` does for each entry.
fn is_within(graph: &Graph, node: &Node, id: &str) -> bool {
    let mut known: HashSet<&str> = HashSet::new();
    let leads = |from: &str, port: Option<&str>| -> Vec<&str> {
        let edges = graph.edges.iter();
        let edges = edges.filter(|edge| edge.source == from);
        let edges = edges.filter(|edge| port.is_none_or(|port| edge.source_port == port));
        edges.map(|edge| edge.target.as_str()).collect()
    };
    let mut from = leads(&node.id, Some("each"));
    while let Some(at) = from.pop() {
        if at != node.id && known.insert(at) {
            from.extend(leads(at, None));
        }
    }
    known.contains(id)
}

/// What the texts of the step `id` can name, from the nearest step to the run itself.
pub fn givers(graph: &Graph, id: &str) -> Vec<Giver> {
    let shared = |values: Vec<(String, String)>| -> Vec<(String, SharedString)> {
        values
            .into_iter()
            .map(|(path, name)| (path, name.into()))
            .collect()
    };
    let steps = before(graph, id).into_iter().rev().map(|node| {
        let mut values = gives(node);
        if node.kind == "loop" {
            // Within it this entry, and after it what came of all.
            let within = is_within(graph, node, id);
            values.retain(|(path, _)| matches!(path.as_str(), "item" | "index") == within);
        }
        Giver {
            name: node.name().to_owned().into(),
            icon: step_icon(node),
            family: family(&node.kind),
            values: shared(values),
        }
    });
    let run = Giver {
        name: "This run".into(),
        icon: "play",
        family: Family::Order,
        values: OF_THE_RUN
            .map(|(path, name)| (path.to_owned(), name.into()))
            .to_vec(),
    };
    steps
        .chain([run])
        .filter(|giver| !giver.values.is_empty())
        .collect()
}

/// The path of the value `text` is, where it is one and nothing else.
pub fn only_value(text: &str) -> Option<&str> {
    let (place, path) = placeholders(text).next()?;
    (place == (0..text.len())).then_some(path)
}

pub fn written(path: &str) -> String {
    format!("{{{{{path}}}}}")
}

// ---------- what the values were ----------
/// The answer of a reply a step hands on by its name.
pub type Replies<'a> = &'a dyn Fn(&MessageRef) -> Option<String>;

/// The values of a run, as its steps could name them.
pub struct Values<'a> {
    pub run: &'a Run,
    pub replies: Replies<'a>,
}

impl<'a> Values<'a> {
    fn latest(&self, node: &str) -> Option<&'a Activation> {
        let ran = self.run.activations.iter().rev();
        ran.into_iter()
            .find(|step| step.node_id == node && step.status == Stage::Done)
    }

    /// What `output` is as text: its own text, the reply it names, or its value.
    pub fn output(&self, output: Option<&Output>) -> String {
        let Some(output) = output else {
            return String::new();
        };
        if let Some(text) = &output.text {
            return text.clone();
        }
        if let Some(said) = output.reply.as_ref().and_then(self.replies) {
            return said;
        }
        output
            .json
            .as_ref()
            .map(|json| value_text(Some(json)))
            .unwrap_or_default()
    }

    fn field(&self, output: Option<&Output>, rest: &[&str]) -> Option<Value> {
        match rest.first().copied() {
            None | Some("output") => {
                let text = self.output(output);
                (!text.is_empty()).then(|| text.into())
            }
            Some("json") => {
                let json = output?.json.clone().or_else(|| {
                    agent_studio_core::workflows::templates::reply_json(&self.output(output))
                });
                value_at(json.as_ref(), &rest[1..]).cloned()
            }
            _ => None,
        }
    }

    /// What the value at `path` was, or is by now.
    pub fn at(&self, path: &str) -> Option<Value> {
        let path: Vec<&str> = path.split('.').collect();
        let (head, rest) = path.split_first()?;
        match *head {
            "input" => return value_at(Some(&json!(self.run.inputs)), rest).cloned(),
            "run" => {
                let own = json!({ "title": self.run.title });
                return value_at(Some(&own), rest).cloned();
            }
            "now" => return Some(self.run.started_at.clone().into()),
            "item" | "index" => {
                let loops = self.run.activations.iter().rev();
                let state = loops.into_iter().find_map(|step| step.repeats.as_ref())?;
                let last = state.items.len().checked_sub(1)?;
                return match *head == "index" {
                    true => Some(last.into()),
                    false => value_at(state.items.last(), rest).cloned(),
                };
            }
            "trigger" => {
                let trigger = self.run.trigger.as_ref()?;
                return match rest.first().copied() {
                    Some("id") => trigger.key.clone().map(Value::from),
                    Some("previous") => trigger.previous.clone().map(Value::from),
                    Some("headers") => {
                        let headers = json!(trigger.headers.clone()?);
                        value_at(Some(&headers), &rest[1..]).cloned()
                    }
                    Some("json") => value_at(trigger.payload.as_ref(), &rest[1..]).cloned(),
                    _ => Some(trigger.text.clone())
                        .filter(|text| !text.is_empty())
                        .map(Value::from),
                };
            }
            _ => {}
        }
        let node = self.run.graph.nodes.iter().find(|node| node.key == *head)?;
        let source = self.latest(&node.id)?;
        match rest.first().copied() {
            Some("chat") => source.conversation_id.clone().map(Value::from),
            Some("run") => source.child_run_id.clone().map(Value::from),
            _ => self.field(source.output.as_ref(), rest),
        }
    }

    /// The same as text.
    pub fn text(&self, path: &str) -> Option<String> {
        let value = self.at(path)?;
        let text = match &value {
            Value::Array(items) if items.iter().all(Value::is_string) => {
                let items = items.iter().filter_map(Value::as_str);
                items.collect::<Vec<_>>().join(", ")
            }
            value => value_text(Some(value)),
        };
        (!text.is_empty()).then_some(text)
    }
}

/// The inputs a run of `graph` by hand asks for: each one's name and what it is called.
pub fn inputs(graph: &Graph) -> Vec<(String, String)> {
    let starts = graph.nodes.iter().filter(|node| node.kind == "start");
    let mut all: Vec<(String, String)> = Vec::new();
    for node in starts {
        let known = config::<StartConfig>(node, "start").inputs;
        let named = started(node);
        for input in known {
            let path = format!("input.{}", input.name);
            let label = named.iter().find(|(own, _)| *own == path);
            let label = label.map_or_else(|| spoken(&input.name), |(_, name)| name.clone());
            if !all.iter().any(|(name, _)| *name == input.name) {
                all.push((input.name, label));
            }
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::fixtures::{activation, definition, edge, node, run};

    fn graph() -> Graph {
        let more = |mut whole: Value, config: Value| {
            whole["config"] = config;
            whole
        };
        let schema = schema_of(&[Field {
            key: "sum".into(),
            name: "In one line".into(),
            kind: FieldKind::Text,
        }]);
        let definition = definition(json!({ "graph": {
            "nodes": [
                more(node("start", "start", 0., 0.), json!({ "inputs": [
                    { "name": "change", "label": "What to change" }, { "name": "baseBranch" }] })),
                more(node("draft", "agent", 0., 0.), json!({ "json": true, "schema": schema })),
                node("each", "loop", 0., 0.), node("look", "command", 0., 0.),
                node("end", "end", 0., 0.), node("apart", "ask", 0., 0.),
            ],
            "edges": [edge("start", "out", "draft"), edge("draft", "out", "each"),
                edge("each", "each", "look"), edge("each", "done", "end")],
        } }));
        definition.graph
    }

    #[test]
    fn values_are_called_by_what_they_are() {
        let graph = graph();
        let name = |path: &str| {
            let named = named(&graph, path);
            (named.name.to_string(), named.from.to_string(), named.gone)
        };
        assert_eq!(
            name("input.change"),
            ("What to change".into(), "start".into(), false)
        );
        assert_eq!(name("input.baseBranch").0, "Base branch");
        assert_eq!(
            name("draft.json.sum"),
            ("In one line".into(), "draft".into(), false)
        );
        assert_eq!(name("draft.output").0, "Its answer");
        assert_eq!(name("look.json.failed.0").0, "0");
        assert_eq!(name("previous.output").0, "What the step before gave");
        assert_eq!(name("item.name"), ("Name".into(), "This run".into(), false));
        assert!(name("nobody.output").2);
    }

    #[test]
    fn a_step_can_name_what_ran_before_it() {
        let graph = graph();
        let of = |id: &str| -> Vec<(String, Vec<String>)> {
            let givers = givers(&graph, id).into_iter();
            let paths = |giver: Giver| giver.values.into_iter().map(|(path, _)| path).collect();
            givers
                .map(|giver| (giver.name.to_string(), paths(giver)))
                .collect()
        };
        let look = of("look");
        assert_eq!(
            look[0],
            ("each".into(), vec!["item".into(), "index".into()])
        );
        assert_eq!(look[1].1, ["draft.output", "draft.json.sum"]);
        assert_eq!(look.last().unwrap().0, "This run");
        // After the loop, what came of all of it.
        assert_eq!(of("end")[0].1, ["each.output"]);
        assert_eq!(of("apart").len(), 1);
    }

    #[test]
    fn an_answer_in_fields_is_a_schema_of_them() {
        let fields = vec![
            Field {
                key: "sum".into(),
                name: "In one line".into(),
                kind: FieldKind::Text,
            },
            Field {
                key: "files".into(),
                name: "Files".into(),
                kind: FieldKind::List,
            },
            Field {
                key: "ok".into(),
                name: "All done".into(),
                kind: FieldKind::YesNo,
            },
        ];
        assert_eq!(fields_of(&schema_of(&fields)), Some(fields));
        assert_eq!(fields_of(""), Some(Vec::new()));
        // One that asks for more is written by hand.
        assert_eq!(
            fields_of(r#"{"type":"object","properties":{"a":{"type":"string","enum":["x"]}}}"#),
            None
        );
        assert_eq!(fields_of("{"), None);
        let taken = HashSet::from(["in_one_line".to_owned()]);
        assert_eq!(key_for("In one line!", &taken), "in_one_line_2");
        assert_eq!(key_for("  3 things", &taken), "field_3_things");
        assert_eq!(key_for("…", &taken), "field");
    }

    #[test]
    fn a_runs_values_read_as_its_steps_had_them() {
        let run = run(json!({
            "inputs": { "change": "The toolbar" },
            "graph": { "nodes": [node("draft", "agent", 0., 0.), node("list", "command", 0., 0.)],
                "edges": [] },
            "activations": [
                activation(1, "draft", "done", json!({ "output": {
                    "ref": { "conversationId": "#chat", "messageId": "#m" },
                    "json": { "files": ["a.rs", "b.rs"] } } })),
                activation(2, "list", "failed", json!({ "output": { "text": "no" } })),
            ],
        }));
        let replies = |_: &MessageRef| Some("Two files changed.".to_owned());
        let values = Values {
            run: &run,
            replies: &replies,
        };
        assert_eq!(values.text("input.change").as_deref(), Some("The toolbar"));
        assert_eq!(
            values.text("draft.output").as_deref(),
            Some("Two files changed.")
        );
        assert_eq!(
            values.text("draft.json.files").as_deref(),
            Some("a.rs, b.rs")
        );
        assert_eq!(values.text("draft.json.files.1").as_deref(), Some("b.rs"));
        assert_eq!(values.text("list.output"), None, "it never finished");
        assert_eq!(only_value("{{ draft.output }}"), Some("draft.output"));
        assert_eq!(only_value("{{draft.output}}!"), None);
    }

    #[test]
    fn names_read_as_words() {
        assert_eq!(spoken("release_notes"), "Release notes");
        assert_eq!(spoken("releaseNotes"), "Release notes");
        assert_eq!(spoken("PR"), "PR");
        assert_eq!(spoken(""), "");
    }
}
