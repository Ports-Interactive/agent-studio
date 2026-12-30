//! What came of a step last time, a try of it alone with what the steps before it gave then, where a run
//! goes on from it, and what it does as it fails.
use super::{
    Side, kinds,
    parts::{num, sect, sect_with, seg},
    step::Step,
};
use crate::{
    format,
    kit::{Child, Choice, El, el, icon, opt, pick, rich, time},
    model::HasModel,
    text::selectable,
    workflows::{
        changes::Tried,
        flows::tried,
        going,
        graph::{
            Status, activation_status, took,
            values::{self, Values, gives},
            ways,
        },
        page::Failure,
        replies::{Part, said},
        words::run_time,
    },
};
use agent_studio_core::workflows::{
    model::{Activation, Definition, Edge, Graph, MessageRef, Node, Run, Stage, Summary},
    templates::{placeholders, value_text},
};
use gpui_kit::{App, Context, IntoElement as _, SharedString, Task, Window};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

/// How many runs are looked through by themselves for one that came by a step. Further back one asks.
const BACK: usize = 20;

/// A run that came by a step, and its last time there.
pub struct Came {
    pub run: Arc<Run>,
    pub at: usize,
    pub tried: bool,
}

impl Came {
    pub fn step(&self) -> &Activation {
        &self.run.activations[self.at]
    }
}

/// What the replies runs name said.
pub fn answers(cx: &App) -> impl Fn(&MessageRef) -> Option<String> + '_ {
    |from| {
        said(
            &from.conversation_id,
            Part::Reply(from.message_id.clone().into()),
            cx,
        )
    }
}

/// The last time a run came by a step, that it ended there one way or the other.
fn ended(run: &Run, node: &str) -> Option<usize> {
    run.activations.iter().rposition(|step| {
        step.node_id == node && matches!(step.status, Stage::Done | Stage::Failed)
    })
}

impl Side {
    /// The workflow's runs but for tries, the newest first.
    fn whole_runs(&self, cx: &App) -> Vec<Arc<Summary>> {
        let runs = cx
            .model()
            .flows
            .read(cx)
            .runs_of(self.id())
            .cloned()
            .unwrap_or_default();
        runs.iter().filter(|run| !tried(run)).cloned().collect()
    }

    fn read(&self, run: &str, cx: &App) -> Option<Arc<Run>> {
        cx.model().flows.read(cx).doc(run)?.body.run().cloned()
    }

    /// The runs of it that were read, the newest first.
    fn known_runs(&self, cx: &App) -> Vec<Arc<Run>> {
        self.whole_runs(cx)
            .iter()
            .filter_map(|run| self.read(&run.id, cx))
            .collect()
    }

    /// Reads runs one after another until one came by `node`, or was made before that was there.
    pub fn look_for(&mut self, node: Option<&str>, cx: &mut Context<Self>) {
        let mut wanted: Vec<SharedString> = Vec::new();
        if let Some(own) = node.and_then(|node| self.try_of(node, cx)) {
            wanted.push(own);
        }
        for run in self.whole_runs(cx).iter().take(self.back.max(BACK)) {
            let id = SharedString::from(run.id.clone());
            let read = self.read(&run.id, cx);
            wanted.push(id);
            let Some(read) = read else { break };
            let Some(node) = node else { break };
            let was_there = read.graph.nodes.iter().any(|own| own.id == node);
            if !was_there || ended(&read, node).is_some() {
                break;
            }
        }
        for id in wanted {
            if !self.held.iter().any(|(known, _)| *known == id) {
                let flows = cx.model().flows.clone();
                let following = flows.update(cx, |flows, cx| flows.follow(&id, cx));
                self.held.push((id, following));
            }
        }
    }

    /// The last time a run, or a try, came by `node`.
    pub fn came(&self, node: &str, cx: &App) -> Option<Came> {
        let tried = self.try_of(node, cx).and_then(|run| self.read(&run, cx));
        let tried = tried.and_then(|run| {
            Some(Came {
                at: ended(&run, node)?,
                run,
                tried: true,
            })
        });
        tried.or_else(|| {
            let runs = self.known_runs(cx).into_iter();
            { runs }.find_map(|run| {
                Some(Came {
                    at: ended(&run, node)?,
                    run,
                    tried: false,
                })
            })
        })
    }

    /// Whether older runs may have come by a step that none of those read did.
    fn has_older(&self, node: &str, cx: &App) -> bool {
        let runs = self.whole_runs(cx);
        let looked = self.back.max(BACK);
        let last = runs
            .get(..looked)
            .and_then(|runs| self.read(&runs.last()?.id, cx));
        runs.len() > looked
            && last.is_some_and(|run| run.graph.nodes.iter().any(|own| own.id == node))
    }

    /// The value at `path` as it was last time.
    pub fn last_value(&self, path: &str, cx: &App) -> Option<Value> {
        let answers = answers(cx);
        let head = path.split('.').next().unwrap_or_default();
        let graph = self.editor()?.read(cx).graph().clone();
        // What a try of a step gave is what it gave last.
        let own = graph
            .nodes
            .iter()
            .find(|node| node.key == head && node.kind != "start");
        let own = own.and_then(|node| self.try_of(&node.id, cx));
        let own = own.and_then(|run| self.read(&run, cx));
        let runs = own.into_iter().chain(self.known_runs(cx));
        { runs }.find_map(|run| {
            Values {
                run: &run,
                replies: &answers,
            }
            .at(path)
        })
    }

    pub fn last_text(&self, path: &str, cx: &App) -> Option<String> {
        let text = match self.last_value(path, cx)? {
            Value::Array(items) if items.iter().all(Value::is_string) => {
                let items = items.iter().filter_map(Value::as_str);
                items.collect::<Vec<_>>().join(", ")
            }
            value => value_text(Some(&value)),
        };
        (!text.is_empty()).then_some(text)
    }

    // ---------- tries ----------
    /// The run that tried `node` last.
    fn try_of(&self, node: &str, cx: &App) -> Option<SharedString> {
        cx.model().flows.read(cx).try_of(self.id(), node).cloned()
    }

    /// Whether `node` is being tried.
    pub fn tries(&self, node: &str, cx: &App) -> bool {
        let Some(run) = self.try_of(node, cx) else {
            return false;
        };
        let flows = cx.model().flows.read(cx);
        flows.summary(&run).is_some_and(|run| run.active())
    }

    /// Runs a step alone, with what the steps before it gave last time.
    pub fn try_step(&mut self, node: &str, cx: &mut Context<Self>) -> Task<()> {
        let editor = self.editor().cloned().filter(|_| !self.tries(node, cx));
        let Some((editor, draft)) =
            editor.and_then(|own| Some((own.clone(), own.read(cx).draft()?.clone())))
        else {
            return Task::ready(());
        };
        let Some(own) = draft.graph.node(node) else {
            return Task::ready(());
        };
        // One that writes to the chat of a step does it in the one that step had last.
        let chat = match chat_step(own, &draft.graph) {
            None => None,
            Some(step) => {
                let had = self.came(&step.id, cx);
                let had = had.and_then(|came| came.step().conversation_id.clone());
                if had.is_none() {
                    let says = format!("“{}” has no chat yet.", step.name());
                    editor.update(cx, |editor, cx| editor.tell(Some(says.into()), cx));
                    return Task::ready(());
                }
                had
            }
        };
        let was = |path: &str| self.last_value(path, cx).map(|own| value_text(Some(&own)));
        let (alone, inputs) = alone(&draft, own, was, chat);
        let start = Tried {
            workflow: self.id().clone(),
            node: node.to_owned().into(),
            alone,
            inputs,
        };
        let flows = cx.model().flows.clone();
        let started = flows.update(cx, |flows, cx| flows.start_try(start, cx));
        cx.notify();
        cx.spawn(async move |side, cx| {
            let started = started.await;
            let _ = side.update(cx, |_, cx| {
                editor.update(cx, |editor, cx| {
                    editor.tell(started.err().map(Into::into), cx)
                });
                cx.notify();
            });
        })
    }
}

/// The step whose chat `node` writes to or reads.
fn chat_step<'a>(node: &Node, graph: &'a Graph) -> Option<&'a Node> {
    if !matches!(node.kind.as_str(), "message" | "read") {
        return None;
    }
    if node.config.get("target").and_then(Value::as_str) == Some("chat") {
        return None;
    }
    let step = node.config.get("step")?.as_str()?;
    graph.nodes.iter().find(|own| own.key == step)
}

/// A step can be tried where it does something by itself.
pub fn can_try(node: &Node) -> bool {
    matches!(
        node.kind.as_str(),
        "agent"
            | "message"
            | "command"
            | "read"
            | "notify"
            | "screen"
            | "screenAction"
            | "screenData"
            | "workflow"
    )
}

/// A workflow of `node` alone after a start by hand, whose inputs are what its texts name: a value is
/// handed over rather than written into the text, where it could read as another one.
fn alone(
    draft: &Definition,
    node: &Node,
    was: impl Fn(&str) -> Option<String>,
    chat: Option<String>,
) -> (Definition, BTreeMap<String, String>) {
    fn named(value: &mut Value, names: &mut HashMap<String, String>) {
        match value {
            Value::String(text) if text.contains("{{") => {
                let mut whole = String::with_capacity(text.len());
                let mut from = 0;
                for (place, path) in placeholders(text) {
                    let count = names.len() + 1;
                    let name = names
                        .entry(path.to_owned())
                        .or_insert_with(|| format!("v{count}"));
                    whole.push_str(&text[from..place.start]);
                    whole.push_str(&values::written(&format!("input.{name}")));
                    from = place.end;
                }
                whole.push_str(&text[from..]);
                *text = whole;
            }
            Value::Array(all) => all.iter_mut().for_each(|own| named(own, names)),
            Value::Object(all) => all.values_mut().for_each(|own| named(own, names)),
            _ => {}
        }
    }
    let mut names = HashMap::new();
    let mut own = node.clone();
    for value in own.config.values_mut() {
        named(value, &mut names);
    }
    if let Some(chat) = chat {
        own.config.insert("target".into(), "chat".into());
        own.config.insert("conversationId".into(), chat.into());
    }
    // It tells what went wrong at once.
    own.on_error = agent_studio_core::workflows::model::OnError::Stop;
    own.retries = 0;
    let inputs: BTreeMap<String, String> = names
        .into_iter()
        .map(|(path, name)| (name, was(&path).unwrap_or_default()))
        .collect();
    let asked: Vec<Value> = inputs.keys().map(|name| json!({ "name": name })).collect();
    let mut start = Node {
        config: serde_json::Map::new(),
        ..node.clone()
    };
    start.id = format!("try-{}", node.id);
    start.key = "start".into();
    start.kind = "start".into();
    start.title = "Start".into();
    start.config.insert("inputs".into(), asked.into());
    let edge = Edge {
        id: "try".into(),
        source: start.id.clone(),
        source_port: "out".into(),
        target: own.id.clone(),
    };
    let graph = Graph {
        nodes: vec![start, own],
        edges: vec![edge],
    };
    (
        Definition {
            graph,
            ..draft.clone()
        },
        inputs,
    )
}

// ---------- drawn ----------
/// How much of a text shows until all of it is asked for.
const SHOWN: usize = 900;
const LINES: usize = 14;

/// Where the beginning of `text` that shows at first ends, where that is not all of it.
fn first_part(text: &str) -> Option<usize> {
    let lines = text.match_indices('\n').nth(LINES - 1).map(|(at, _)| at);
    let letters = text.char_indices().nth(SHOWN).map(|(at, _)| at);
    // A line or two more is no reason to ask.
    let cut = lines.into_iter().chain(letters).min()?;
    (text.len() - cut > 160).then_some(cut)
}

/// A text as it was given, all of it once that is asked for.
pub fn long(
    step_side: &gpui_kit::Entity<Side>,
    id: &str,
    text: &str,
    code: bool,
    cx: &App,
) -> Vec<Child> {
    let key = SharedString::from(format!("whole/{id}"));
    let cut = first_part(text).filter(|_| !step_side.read(cx).is_open(&key));
    let shown = cut.map_or(text, |cut| &text[..cut]);
    let own: Child = match code {
        true => {
            let words = selectable(key.clone(), shown.to_owned());
            el("pre").child(Child::Any(words.into_any_element())).into()
        }
        false => el("div.w-said").children(rich(shown)).into(),
    };
    let more = first_part(text).map(|_| {
        let (side, whole) = (step_side.clone(), cut.is_none());
        let button = el("button.link").key(key.clone());
        button
            .child(if whole { "Show less" } else { "Show all" })
            .press(move |_, _, cx| {
                side.update(cx, |side, cx| side.open(&key, !whole, cx));
            })
    });
    [own].into_iter().chain(more.map(Into::into)).collect()
}

/// What a step gave in `run`, value by value.
pub fn gave(
    side: &gpui_kit::Entity<Side>,
    run: &Run,
    node: &Node,
    step: &Activation,
    cx: &App,
) -> Option<El> {
    let answers = answers(cx);
    let of_run = Values {
        run,
        replies: &answers,
    };
    let whole = of_run.output(step.output.as_ref());
    let list = gives(node).into_iter().filter_map(|(path, name)| {
        let field = path.strip_prefix(&format!("{}.", node.key));
        let (text, code) = match field {
            // What this very time of it gave, which later ones may have given otherwise.
            Some("output") => (
                whole.clone(),
                matches!(
                    node.kind.as_str(),
                    "command" | "screenAction" | "loop" | "merge"
                ),
            ),
            // The same once more.
            Some("json") => return None,
            Some("run") | Some("chat") => return None,
            _ => (of_run.text(&path)?, false),
        };
        (!text.trim().is_empty()).then_some((path, name, text, code))
    });
    let list: Vec<El> = list
        .map(|(path, name, text, code)| {
            let id = format!("{}/{}/{path}", side.entity_id(), step.id);
            let own = el("dd").children(long(side, &id, &text, code, cx));
            el("div")
                .key(SharedString::from(path))
                .child(el("dt").child(name))
                .child(own)
        })
        .collect();
    (!list.is_empty()).then(|| el("dl.w-gave").children(list))
}

/// The buttons that lead to what a step did: its chat, and the run it started.
pub fn leads(step: &Activation, cx: &App) -> Vec<El> {
    let button = |glyph: &str, name: &'static str| {
        el("button.quiet.w-chat")
            .key(name)
            .child(icon(glyph, 13.))
            .child(name)
    };
    let chat = step
        .conversation_id
        .clone()
        .filter(|chat| cx.model().workspace.read(cx).row(chat).is_some());
    let chat = chat.map(|chat| {
        button("message-circle", "Its chat").press(move |_, _, cx| going::open_chat(&chat, cx))
    });
    let run = step
        .child_run_id
        .clone()
        .map(|run| button("workflow", "Its run").press(move |_, _, cx| going::open(&run, cx)));
    chat.into_iter().chain(run).collect()
}

/// What came of a step the last time it ran, whichever run that was in.
pub fn last_time(step: &Step, cx: &mut App) -> Option<El> {
    let node = &*step.node;
    if matches!(
        node.kind.as_str(),
        "condition" | "merge" | "wait" | "end" | "start"
    ) {
        return None;
    }
    let side = step.side.read(cx);
    if side.tries(&node.id, cx) {
        let run = side.try_of(&node.id, cx);
        let word = if node.kind == "command" {
            "Runs"
        } else {
            "Works"
        };
        let opens = run.map(|run| {
            el("button.quiet.w-chat")
                .key("run")
                .child(icon("workflow", 13.))
                .child("Its run")
                .press(move |_, _, cx| going::open(&run, cx))
        });
        let whole = sect_with("Last time", Some(el("i.light.work").into()));
        let says = format!("{word} with the values of the last run.");
        return Some(whole.child(el("p.none").child(says)).children(opens));
    }
    let Some(came) = side.came(&node.id, cx) else {
        let older = side.has_older(&node.id, cx);
        let own = sect("Last time");
        return Some(match older {
            true => {
                let side = step.side.clone();
                let count = side.read(cx).back.max(BACK);
                let looks = el("button.link")
                    .child("Look further back")
                    .press(move |_, _, cx| {
                        side.update(cx, |side, cx| {
                            side.back = side.back.max(BACK) * 4;
                            cx.notify();
                        });
                    });
                own.child(
                    el("p.none")
                        .child(format!("Not in the last {count} runs. "))
                        .child(looks),
                )
            }
            false => own.child(el("p.none").child("Never ran.")),
        });
    };
    let (run, own) = (&came.run, came.step());
    let now = cx.now();
    let mut when = match came.tried {
        true => "Tried just now".to_owned(),
        false => run_time(Some(&run.started_at), now),
    };
    if came.tried
        && let Some(at) = own.ended_at.as_deref().and_then(format::parse)
        && now - at > 60 * 60 * 1000
    {
        when = format!("Tried {}", run_time(own.ended_at.as_deref(), now));
    }
    if let Some(took) = took(own).filter(|took| *took >= 2000) {
        when = format!("{when}, {}", time(took as f64 / 1000.));
    }
    let whole = sect_with("Last time", Some(el("small").child(when).into()));
    if activation_status(own) == Status::Failed {
        let why = own.error.clone().unwrap_or_else(|| "It has failed.".into());
        let why = el("div.w-gave").child(el("div").child(el("p.bad").child(why)));
        return Some(whole.child(why).children(leads(own, cx)));
    }
    if node.kind == "confirm" {
        let port = own
            .output
            .as_ref()
            .and_then(|output| output.port.as_deref());
        let named = ways(node, false);
        let named = named.iter().find(|(own, _)| Some(*own) == port);
        let named = named.map(|(_, name)| name.clone()).unwrap_or_default();
        return Some(whole.child(el("div.w-came").child(el("b").child(named))));
    }
    let gave = gave(&step.side, run, node, own, cx);
    let leads = leads(own, cx);
    if gave.is_none() && leads.is_empty() && node.kind != "notify" {
        return None;
    }
    Some(whole.children(gave).children(leads))
}

/// Where a run goes on from here, chosen without drawing a line.
pub fn goes_on(step: &Step, cx: &App) -> Option<El> {
    let fails = step.editor.read(cx).failure(&step.id) == Failure::Way;
    let ways = ways(&step.node, fails);
    if ways.is_empty() {
        return None;
    }
    let graph = step.graph();
    let others = graph
        .nodes
        .iter()
        .filter(|node| node.id != *step.id && node.kind != "start");
    let others: Vec<Choice<SharedString>> = others
        .map(|node| Choice::new(node.id.clone().into(), node.name().to_owned()))
        .collect();
    let several = ways.len() > 1;
    let mut drawn: Vec<El> = Vec::new();
    for (port, name) in ways {
        let edges = graph.edges.iter();
        let leads: Vec<&Edge> = edges
            .filter(|edge| edge.source == *step.id && edge.source_port == port)
            .collect();
        let name: SharedString = match (&*name, several) {
            ("", true) => "If it goes well".into(),
            ("", false) => "With".into(),
            _ => name,
        };
        let nothing = if port == "each" {
            "Nothing"
        } else {
            "The run ends"
        };
        let mut row = |edge: Option<&Edge>, at: usize| {
            let mut list = vec![Choice::new(SharedString::default(), nothing)];
            list.extend(others.iter().cloned());
            let now = edge.map(|edge| edge.target.clone()).unwrap_or_default();
            let (editor, id) = (step.editor.clone(), step.id.clone());
            let was = edge.map(|edge| edge.id.clone());
            let picks = pick(
                name.clone(),
                SharedString::from(now),
                list,
                move |to: SharedString, _, cx| {
                    let to = Some(&*to).filter(|to| !to.is_empty());
                    editor.update(cx, |editor, cx| {
                        editor.lead(&id, port, was.as_deref(), to, cx)
                    });
                },
            );
            let says = if at == 0 { name.clone() } else { "And".into() };
            let key = SharedString::from(format!("{port}/{at}"));
            drawn.push(opt(says, None, vec![picks.unknown("Gone").draw().into()]).key(key));
        };
        if leads.is_empty() {
            row(None, 0);
        }
        for (at, edge) in leads.into_iter().enumerate() {
            row(Some(edge), at);
        }
    }
    Some(sect("Goes on").children(drawn))
}

fn change(step: &Step, change: impl FnOnce(&mut Node), cx: &mut App) {
    step.editor
        .update(cx, |editor, cx| editor.change_step(&step.id, change, cx));
}

/// One of a few numbers that have a name, or any other, written beside.
#[allow(clippy::too_many_arguments)]
fn number_of(
    step: &Step,
    label: &'static str,
    now: f64,
    known: &[(f64, &'static str)],
    unit: &'static str,
    put: fn(&mut Node, f64),
    window: &mut Window,
    cx: &mut App,
) -> Vec<Child> {
    const OTHER: f64 = -1.;
    let key = step.field_id(&format!("{label}/other"));
    let is_known = known.iter().any(|(own, _)| *own == now);
    let other = !is_known || step.side.read(cx).is_open(&key);
    let mut list: Vec<Choice<f64>> = known
        .iter()
        .map(|(own, name)| Choice::new(*own, *name))
        .collect();
    list.push(Choice::new(OTHER, "Another number"));
    let (own, side, opens) = (step.clone(), step.side.clone(), key.clone());
    let picks = pick(
        label,
        if other { OTHER } else { now },
        list,
        move |to, _, cx| {
            side.update(cx, |side, cx| side.open(&opens, to == OTHER, cx));
            if to != OTHER {
                change(&own, |node| put(node, to), cx);
            }
        },
    );
    let mut all: Vec<Child> = vec![
        opt(label, None, vec![picks.draw().into()])
            .key(label)
            .into(),
    ];
    if other {
        let own = step.clone();
        let puts = move |to: f64, cx: &mut App| change(&own, |node| put(node, to), cx);
        let number = num(key, label, now, 0., puts, window, cx);
        all.push(el("div.w-say-line").child(number).child(unit).into());
    }
    all
}

/// What stands under More: what a step does as it fails, what is set rarely, and its notes.
pub fn more(step: &Step, window: &mut Window, cx: &mut App) -> El {
    let key = "w-more";
    let open = step.side.read(cx).is_open(key);
    let side = step.side.clone();
    let turn = el("button.quiet.turn-line")
        .key(key)
        .expanded(open)
        .child(
            icon("chevron-right", 13.)
                .class("turn")
                .class_if(open, "down"),
        )
        .child("More")
        .press(move |_, _, cx| side.update(cx, |side, cx| side.open(key, !open, cx)));
    let whole = el("section.w-sect").key("more").child(turn);
    if !open {
        return whole;
    }
    let node = step.node.clone();
    let mut all: Vec<Child> = kinds::more_of(step, window, cx)
        .into_iter()
        .map(Into::into)
        .collect();
    let cannot = matches!(
        node.kind.as_str(),
        "start" | "condition" | "merge" | "end" | "loop" | "set" | "wait"
    );
    if !cannot {
        let (editor, id) = (step.editor.clone(), step.id.clone());
        let list = [
            (Failure::Stops, "Stop"),
            (Failure::GoesOn, "Go on"),
            (Failure::Way, "Another way"),
        ];
        let fails = seg(
            "If it fails",
            &editor.read(cx).failure(&id),
            list,
            move |to, _, cx| {
                editor.update(cx, |editor, cx| editor.set_failure(&id, to, cx));
            },
        );
        let own = el("div")
            .key("fails")
            .child(el("small").child("If it fails"))
            .child(fails);
        all.push(own.into());
        let tries = [(0., "Never"), (1., "Once"), (2., "Twice"), (5., "5 times")];
        let retries = |node: &mut Node, to: f64| node.retries = to.floor() as u64;
        let now = node.retries as f64;
        all.extend(number_of(
            step,
            "Try again",
            now,
            &tries,
            "times",
            retries,
            window,
            cx,
        ));
        if node.retries > 0 {
            let known = [
                (0., "At once"),
                (30., "30 seconds"),
                (300., "5 minutes"),
                (3600., "1 hour"),
            ];
            let after = |node: &mut Node, to: f64| node.retry_delay = to;
            all.extend(number_of(
                step,
                "After",
                node.retry_delay,
                &known,
                "seconds",
                after,
                window,
                cx,
            ));
        }
    }
    all.extend(kinds::of_every(step, window, cx));
    whole.child(el("div.w-in-more").children(all))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::fixtures::{definition, edge, node};

    #[test]
    fn a_step_is_tried_with_values_that_are_handed_over() {
        let mut check = node("check", "command", 0., 0.);
        check["config"] = json!({
            "script": "echo {{draft.output}} {{draft.output}} {{input.branch}}",
            "params": { "SUM": "{{ draft.json.sum }}" },
        });
        let draft = definition(json!({ "graph": {
            "nodes": [node("start", "start", 0., 0.), node("draft", "agent", 0., 0.), check],
            "edges": [edge("start", "out", "draft"), edge("draft", "out", "check")],
        } }));
        let own = draft.graph.node("check").unwrap();
        let was = |path: &str| (path == "draft.output").then(|| "Uses {{now}} too".to_owned());
        let (alone, inputs) = alone(&draft, own, was, None);
        assert_eq!(alone.graph.nodes.len(), 2);
        let own = &alone.graph.nodes[1];
        // A value is named once, however often it is written, and what it holds is no part of the text.
        assert_eq!(
            own.config["script"],
            "echo {{input.v1}} {{input.v1}} {{input.v2}}"
        );
        assert_eq!(own.config["params"]["SUM"], "{{input.v3}}");
        assert_eq!(inputs["v1"], "Uses {{now}} too");
        assert_eq!((inputs["v2"].as_str(), inputs.len()), ("", 3));
        assert_eq!(alone.graph.edges[0].target, "check");
    }

    #[test]
    fn a_step_that_writes_to_anothers_chat_does_so_in_the_one_that_had() {
        let mut mend = node("mend", "message", 0., 0.);
        mend["config"] = json!({ "target": "step", "step": "draft", "text": "Go on" });
        let draft = definition(json!({ "graph": {
            "nodes": [node("start", "start", 0., 0.), node("draft", "agent", 0., 0.), mend],
            "edges": [],
        } }));
        let own = draft.graph.node("mend").unwrap();
        assert_eq!(chat_step(own, &draft.graph).unwrap().id, "draft");
        let (alone, _) = alone(&draft, own, |_| None, Some("chat-1".into()));
        let own = &alone.graph.nodes[1].config;
        assert_eq!(
            (&own["target"], &own["conversationId"]),
            (&json!("chat"), &json!("chat-1"))
        );
    }

    #[test]
    fn a_long_text_shows_its_beginning() {
        assert_eq!(first_part("short"), None);
        let lines = "line\n".repeat(60);
        assert_eq!(first_part(&lines), Some(5 * LINES - 1));
        // Two letters to a byte or more.
        let letters = "é".repeat(2000);
        assert_eq!(first_part(&letters), Some(2 * SHOWN));
    }
}
