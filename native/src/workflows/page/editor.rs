//! A workflow being edited: it is saved as the user goes, merged with what its agent or another device
//! saves meanwhile, and whatever changed its graph can be undone. Its steps arrange themselves, so what
//! is kept of where they lie is how far each was put aside.
use crate::{
    format,
    model::{HasModel, Place::Workflow, Provider},
    workflows::{
        changes::{StartRun, user},
        flows::Following,
        going,
        graph::{self, Cards, Family, definition_cards, flows_sideways, values},
        live::Live,
        pickers, preferences,
        steps::{Kind, keys, new_edge, new_node, takes_input},
    },
};
use agent_studio_core::workflows::{
    layout::arrange,
    merge::merge_definition,
    model::{
        Actor, Definition, DriverChoice, Edge, Graph, Issue, Node, OnError, Overlap, Position,
        TriggerKind, WORKFLOW_ACCOUNT, fresh_key, fresh_node_id, graph_issues, is_node_key,
        read_definition, restart_schedules, trigger_of, webhook_secret,
    },
};
use gpui_kit::{App, AppContext as _, Context, Entity, SharedString, Subscription, Task};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

/// How long after the last edit a workflow is saved, and how long a save waits for the one under way.
const SAVES: Duration = Duration::from_millis(600);
const WAITS: Duration = Duration::from_millis(300);
/// What is written without a pause as long as this is undone at once.
const PAUSE: Duration = Duration::from_millis(1500);

/// Where a step is added: after a way out of a step, or on a line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub from: Option<(SharedString, SharedString)>,
    pub line: Option<SharedString>,
}

pub struct Editor {
    id: SharedString,
    _following: Following,
    /// The workflow as it shows, once it was read.
    draft: Option<Arc<Definition>>,
    /// What it was as it was read or saved last, which the user's edits are told from.
    base: Arc<Definition>,
    revision: u64,
    dirty: bool,
    saving: bool,
    timer: Option<Task<()>>,
    /// The step whose settings show, and the one that was just added.
    selected: Option<SharedString>,
    fresh: Option<SharedString>,
    /// The graphs before what changed, and those that were undone.
    before: Vec<Arc<Graph>>,
    ahead: Vec<Arc<Graph>>,
    /// What was written last, and when.
    wrote: Option<(SharedString, Instant)>,
    /// The steps whose way for a failure shows, though nothing leaves by it yet.
    fails: HashSet<SharedString>,
    error: Option<SharedString>,
    issues: Rc<Vec<Issue>>,
    /// Its graph, which is another one once anything of it is.
    graph: Arc<Graph>,
    /// The graph as it draws, until something of it changes.
    cards: Option<Rc<Cards>>,
    /// The cards it drew last, which stay the same ones where they come out as they were.
    drew: Option<Rc<Cards>>,
    /// The graph as its reader left it, until the workflow is read again.
    left: Option<Arc<Graph>>,
    _hears: [Subscription; 3],
}

/// What stays of one that is let go of (`left.rs`).
pub struct Kept {
    /// Its graph as it was left: what another device made of it since can be undone.
    graph: Arc<Graph>,
    selected: Option<SharedString>,
    before: Vec<Arc<Graph>>,
    ahead: Vec<Arc<Graph>>,
    fails: HashSet<SharedString>,
    unsaved: Option<Unsaved>,
}

/// What was written and the store has yet to take.
#[derive(Clone)]
pub struct Unsaved {
    draft: Arc<Definition>,
    base: Arc<Definition>,
    revision: u64,
    body: Arc<Definition>,
}

impl Kept {
    pub fn unsaved(&self) -> Option<&Unsaved> {
        self.unsaved.as_ref()
    }

    /// The store took `own`.
    pub fn saved(&mut self, own: &Unsaved) {
        self.unsaved
            .take_if(|now| Arc::ptr_eq(&now.draft, &own.draft));
    }
}

impl Unsaved {
    /// What the store is sent of it: over which revision, what that was, and what it is now.
    pub fn sends(&self) -> (u64, Arc<Definition>, Arc<Definition>) {
        (self.revision, self.base.clone(), self.body.clone())
    }
}

fn short_id() -> String {
    let id = crate::model::new_id();
    id[..8].to_owned()
}

pub fn is_start(node: &Node) -> bool {
    node.kind == "start"
}

/// How many triggers a workflow has, of which it keeps one.
pub fn triggers(graph: &Graph) -> usize {
    graph.nodes.iter().filter(|node| is_start(node)).count()
}

/// The way out of a step that goes straight on.
fn main_way(node: &Node) -> Option<&'static str> {
    graph::ways(node, false).first().map(|(port, _)| *port)
}

/// `mine`, edited since `sent` was, over what the store holds now.
fn merged(sent: &Definition, mine: &Definition, saved: &Definition) -> Option<Definition> {
    let value = |of: &Definition| serde_json::to_value(of).unwrap_or_default();
    read_definition(&merge_definition(&value(sent), &value(mine), &value(saved)))
}

/// Calls the values of the step `was` by its new key wherever a step names them.
fn rename_key(graph: &mut Graph, was: &str, now: &str) {
    fn renamed(value: &mut Value, was: &str, now: &str) {
        match value {
            Value::String(text) if text.contains("{{") => {
                let mut whole = String::with_capacity(text.len());
                let mut from = 0;
                for (place, path) in agent_studio_core::workflows::templates::placeholders(text) {
                    let rest = path.strip_prefix(was);
                    let own = rest.filter(|rest| rest.is_empty() || rest.starts_with('.'));
                    if let Some(rest) = own {
                        whole.push_str(&text[from..place.start]);
                        whole.push_str(&values::written(&format!("{now}{rest}")));
                        from = place.end;
                    }
                }
                whole.push_str(&text[from..]);
                *text = whole;
            }
            Value::Array(all) => all.iter_mut().for_each(|one| renamed(one, was, now)),
            Value::Object(all) => all.values_mut().for_each(|one| renamed(one, was, now)),
            _ => {}
        }
    }
    for node in &mut graph.nodes {
        for (name, value) in &mut node.config {
            match (name.as_str(), &value) {
                // A step writes to the chat of another by its key.
                ("step", Value::String(step)) if step == was => *value = now.into(),
                _ => renamed(value, was, now),
            }
        }
    }
}

/// The step `id` goes, and what led to it leads on to what came after it.
fn take_out(graph: &mut Graph, id: &str) {
    let node = graph.nodes.iter().find(|node| node.id == id);
    let main = node.and_then(main_way);
    let next = graph
        .edges
        .iter()
        .find(|edge| edge.source == id && Some(edge.source_port.as_str()) == main)
        .map(|edge| edge.target.clone());
    let edges = std::mem::take(&mut graph.edges);
    let mut kept: Vec<Edge> = Vec::with_capacity(edges.len());
    for mut edge in edges {
        if edge.source == id {
            continue;
        }
        if edge.target == id {
            let Some(next) = next
                .as_ref()
                .filter(|next| **next != edge.source && *next != id)
            else {
                continue;
            };
            edge.target.clone_from(next);
        }
        let same = |known: &Edge| {
            (&known.source, &known.source_port, &known.target)
                == (&edge.source, &edge.source_port, &edge.target)
        };
        if !kept.iter().any(same) {
            kept.push(edge);
        }
    }
    graph.edges = kept;
    graph.nodes.retain(|node| node.id != id);
}

impl Editor {
    /// The workflow `id`, with what was `kept` of it.
    pub fn new(id: &SharedString, kept: Option<Kept>, cx: &mut App) -> Entity<Self> {
        let model = cx.model();
        let (flows, workspace) = (model.flows.clone(), model.workspace.clone());
        let accounts = model.accounts.clone();
        let following = flows.update(cx, |flows, cx| flows.follow(id, cx));
        cx.new(|cx| {
            let hears = [
                cx.observe(&flows, |editor: &mut Self, _, cx| {
                    editor.cards = None;
                    editor.take(cx);
                    cx.notify();
                }),
                // The names of computers, accounts and models its steps tell.
                cx.observe(&workspace, |editor, _, _| editor.cards = None),
                cx.observe(&accounts, |editor, _, _| editor.cards = None),
            ];
            // What was not saved yet is saved as the window leaves it.
            cx.on_release(|editor, cx| {
                if editor.dirty
                    && let Some(body) = editor.body(cx)
                {
                    let (id, revision, base) =
                        (editor.id.clone(), editor.revision, editor.base.clone());
                    let flows = cx.model().flows.clone();
                    flows
                        .update(cx, |flows, cx| {
                            flows.save_draft(&id, revision, base, body, cx)
                        })
                        .detach();
                }
            })
            .detach();
            let empty = crate::workflows::steps::new_definition("", user(cx), "");
            let mut editor = Self {
                id: id.clone(),
                _following: following,
                draft: None,
                base: Arc::new(empty),
                revision: 0,
                dirty: false,
                saving: false,
                timer: None,
                selected: None,
                fresh: None,
                before: Vec::new(),
                ahead: Vec::new(),
                wrote: None,
                fails: HashSet::new(),
                error: None,
                issues: Rc::default(),
                graph: Arc::default(),
                cards: None,
                drew: None,
                left: None,
                _hears: hears,
            };
            if let Some(kept) = kept {
                editor.selected = kept.selected;
                (editor.before, editor.ahead) = (kept.before, kept.ahead);
                (editor.fails, editor.left) = (kept.fails, Some(kept.graph));
                if let Some(unsaved) = kept.unsaved {
                    (editor.base, editor.revision) = (unsaved.base, unsaved.revision);
                    (editor.dirty, editor.left) = (true, None);
                    editor.show(unsaved.draft, cx);
                    editor.save_in(SAVES, cx);
                }
            }
            editor.take(cx);
            editor
        })
    }

    /// Lets go of it, with what stays of it. What is not saved is its keeper's to save.
    pub fn leaves(&mut self, cx: &mut Context<Self>) -> Kept {
        let body = self.dirty.then(|| self.body(cx)).flatten();
        let unsaved = body.zip(self.draft.clone()).map(|(body, draft)| Unsaved {
            draft,
            base: self.base.clone(),
            revision: self.revision,
            body,
        });
        (self.dirty, self.timer) = (false, None);
        Kept {
            graph: self.graph.clone(),
            selected: self.selected.take(),
            before: std::mem::take(&mut self.before),
            ahead: std::mem::take(&mut self.ahead),
            fails: std::mem::take(&mut self.fails),
            unsaved,
        }
    }

    /// Whether something was written that the store has yet to take.
    pub fn is_unsaved(&self) -> bool {
        self.dirty || self.saving
    }

    pub fn id(&self) -> &SharedString {
        &self.id
    }

    /// The workflow as it shows.
    pub fn draft(&self) -> Option<&Arc<Definition>> {
        self.draft.as_ref()
    }

    /// Its graph.
    pub fn graph(&self) -> &Arc<Graph> {
        &self.graph
    }

    pub fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }

    pub fn tell(&mut self, error: Option<SharedString>, cx: &mut Context<Self>) {
        self.error = error;
        cx.notify();
    }

    pub fn issues(&self) -> &Rc<Vec<Issue>> {
        &self.issues
    }

    /// What keeps it from running.
    pub fn blocking(&self) -> impl Iterator<Item = &Issue> {
        self.issues.iter().filter(|issue| issue.blocking)
    }

    /// Its triggers start no run by themselves.
    pub fn is_paused(&self) -> bool {
        let draft = self.draft.as_ref();
        draft.is_some_and(|draft| draft.automatic == Some(false))
    }

    pub fn selected(&self) -> Option<&SharedString> {
        self.selected.as_ref()
    }

    pub fn fresh(&self) -> Option<&SharedString> {
        self.fresh.as_ref()
    }

    /// Whether something can be undone, and done again.
    pub fn steps(&self) -> (bool, bool) {
        (!self.before.is_empty(), !self.ahead.is_empty())
    }

    /// The step whose settings show.
    pub fn step(&self) -> Option<&Node> {
        self.node(self.selected.as_ref()?)
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.draft
            .as_ref()?
            .graph
            .nodes
            .iter()
            .find(|node| node.id == id)
    }

    /// Shows the settings of a step, or of the workflow.
    pub fn select(&mut self, step: Option<SharedString>, cx: &mut Context<Self>) {
        self.selected = step.filter(|id| self.node(id).is_some());
        self.fresh = None;
        cx.notify();
    }

    /// Its graph as it draws.
    pub fn cards(&mut self, cx: &App) -> Option<Rc<Cards>> {
        let draft = self.draft.as_ref()?;
        let cards = self.cards.get_or_insert_with(|| {
            let cards = definition_cards(draft, &self.issues, &self.fails, &Live(cx));
            let same = self.drew.take().filter(|drew| **drew == cards);
            same.unwrap_or_else(|| Rc::new(cards))
        });
        self.drew = Some(cards.clone());
        Some(cards.clone())
    }

    /// Takes what the store holds now, unless the user's own edits are still to be saved over it.
    fn take(&mut self, cx: &mut Context<Self>) {
        let (revision, body) = {
            let flows = cx.model().flows.read(cx);
            let Some(doc) = flows.doc(&self.id) else {
                return;
            };
            let Some(body) = doc.body.definition() else {
                return;
            };
            (doc.revision, body.clone())
        };
        let known = self.draft.is_some();
        if known && (self.revision == revision || self.dirty || self.saving) {
            return;
        }
        self.base = body.clone();
        self.revision = revision;
        let mut draft = body;
        // Steps laid out from left to right, before graphs flowed downwards, are laid out again.
        if flows_sideways(&draft.graph) {
            let graph = &mut Arc::make_mut(&mut draft).graph;
            let places = arrange(graph);
            for node in &mut graph.nodes {
                if let Some(place) = places.get(&node.id) {
                    node.position = *place;
                }
            }
        }
        // What its chat changed can be undone as anything else, also while its reader was elsewhere.
        let own = self.draft.as_ref().map(|own| Arc::new(own.graph.clone()));
        if let Some(own) = own.or(self.left.take())
            && *own != draft.graph
        {
            self.before.push(own);
            self.ahead.clear();
        }
        self.show(draft, cx);
    }

    fn show(&mut self, draft: Arc<Definition>, cx: &mut Context<Self>) {
        if *self.graph != draft.graph {
            self.graph = Arc::new(draft.graph.clone());
            self.issues = Rc::new(graph_issues(&draft.graph));
        }
        self.draft = Some(draft);
        if self.selected.is_some() && self.step().is_none() {
            self.selected = None;
        }
        self.cards = None;
        cx.notify();
    }

    /// Changes the workflow, which is saved a moment after the last change.
    pub fn edit(&mut self, change: impl FnOnce(&mut Definition), cx: &mut Context<Self>) {
        self.change(None, change, |_| {}, cx);
    }

    /// The same with something written, called `what`, whose letters are one step of Undo.
    pub fn write(
        &mut self,
        what: impl Into<SharedString>,
        change: impl FnOnce(&mut Definition),
        cx: &mut Context<Self>,
    ) {
        self.change(Some(what.into()), change, |_| {}, cx);
    }

    /// Changes the workflow, and then with `moves` how far aside its steps stand.
    fn change(
        &mut self,
        what: Option<SharedString>,
        change: impl FnOnce(&mut Definition),
        moves: impl FnOnce(&mut HashMap<String, (f64, f64)>),
        cx: &mut Context<Self>,
    ) {
        let Some(mut draft) = self.draft.clone() else {
            return;
        };
        let was = Arc::new(draft.graph.clone());
        let mut away = graph::aside(&was);
        let own = Arc::make_mut(&mut draft);
        change(own);
        moves(&mut away);
        let of = |id: &str| away.get(id).copied().unwrap_or_default();
        let places: HashMap<String, Position> = graph::places(&own.graph, of).into_iter().collect();
        for node in &mut own.graph.nodes {
            if let Some(place) = places.get(&node.id) {
                node.position = *place;
            }
        }
        if own.graph != *was {
            let now = cx.background_executor().now();
            let goes_on = what.as_ref().is_some_and(|what| {
                let last = self.wrote.as_ref();
                last.is_some_and(|(own, at)| own == what && now.duration_since(*at) < PAUSE)
            });
            self.wrote = what.map(|what| (what, now));
            if !goes_on {
                self.before.push(was);
            }
            self.ahead.clear();
        }
        self.dirty = true;
        self.show(draft, cx);
        self.save_in(SAVES, cx);
    }

    /// Takes the last change of the graph back, or does it again.
    pub fn step_back(&mut self, back: bool, cx: &mut Context<Self>) {
        let (from, to) = match back {
            true => (&mut self.before, &mut self.ahead),
            false => (&mut self.ahead, &mut self.before),
        };
        let (Some(graph), Some(draft)) = (from.pop(), &self.draft) else {
            return;
        };
        to.push(Arc::new(draft.graph.clone()));
        let mut draft = draft.clone();
        Arc::make_mut(&mut draft).graph = (*graph).clone();
        self.wrote = None;
        self.fresh = None;
        self.dirty = true;
        self.show(draft, cx);
        self.save_in(SAVES, cx);
    }

    fn save_in(&mut self, wait: Duration, cx: &mut Context<Self>) {
        self.timer = Some(cx.spawn(async move |editor, cx| {
            cx.background_executor().timer(wait).await;
            let _ = editor.update(cx, |editor, cx| editor.save(cx).detach());
        }));
    }

    /// The workflow as it is saved: by the user, now, and with a computer that watches its triggers.
    fn body(&self, cx: &App) -> Option<Arc<Definition>> {
        let mut body = (**self.draft.as_ref()?).clone();
        body.updated_at = format::iso(cx.now());
        body.updated_by = Actor::User {
            environment_id: None,
        };
        let mut starts = body.graph.nodes.iter().filter(|node| is_start(node));
        let watches = starts.any(|node| trigger_of(node) != TriggerKind::Manual);
        if body.runs_on.is_empty() && watches {
            body.runs_on = pickers::here(cx).to_string();
        }
        Some(Arc::new(body))
    }

    /// Saves what was edited.
    pub fn save(&mut self, cx: &mut Context<Self>) -> Task<()> {
        self.timer = None;
        if !self.dirty {
            return Task::ready(());
        }
        if self.saving {
            self.save_in(WAITS, cx);
            return Task::ready(());
        }
        let (Some(sent), Some(body)) = (self.draft.clone(), self.body(cx)) else {
            return Task::ready(());
        };
        self.saving = true;
        self.error = None;
        cx.notify();
        let flows = cx.model().flows.clone();
        let saved = flows.update(cx, |flows, cx| {
            flows.save_draft(&self.id, self.revision, self.base.clone(), body, cx)
        });
        cx.spawn(async move |editor, cx| {
            let saved = saved.await;
            let _ = editor.update(cx, |editor, cx| {
                editor.saving = false;
                match saved {
                    Ok((revision, body)) => editor.saved(&sent, revision, body, cx),
                    Err(error) => editor.error = Some(error.into()),
                }
                cx.notify();
            });
        })
    }

    /// The store took `sent`, and holds `body` now.
    fn saved(
        &mut self,
        sent: &Arc<Definition>,
        revision: u64,
        body: Arc<Definition>,
        cx: &mut Context<Self>,
    ) {
        self.base = body.clone();
        self.revision = revision;
        let now = self.draft.clone().unwrap_or_else(|| sent.clone());
        if Arc::ptr_eq(&now, sent) || now == *sent {
            self.dirty = false;
            return self.show(body, cx);
        }
        // Edited while it was saved: those edits go over what was saved, in the next save.
        if let Some(draft) = merged(sent, &now, &body) {
            self.show(Arc::new(draft), cx);
        }
        self.save_in(WAITS, cx);
    }

    /// Starts a run of it as it stands here, which shows once it began.
    pub fn start(
        &mut self,
        start: StartRun,
        cx: &mut Context<Self>,
    ) -> Task<Result<SharedString, String>> {
        self.error = None;
        let (id, flows) = (self.id.clone(), cx.model().flows.clone());
        cx.spawn(async move |editor, cx| {
            // A run begins from what the store holds: what was edited is saved first.
            loop {
                let saving = editor.update(cx, |editor, cx| {
                    (editor.dirty || editor.saving).then(|| editor.save(cx))
                });
                let Some(saving) = saving.map_err(|error| error.to_string())? else {
                    break;
                };
                saving.await;
                let why = editor.read_with(cx, |editor, _| editor.error.clone());
                if let Ok(Some(why)) = why {
                    return Err(why.to_string());
                }
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
            }
            let start = StartRun {
                workflow: id.clone(),
                ..start
            };
            let run = flows
                .update(cx, |flows, cx| flows.start_run(start, cx))
                .await?;
            cx.update(|cx| {
                going::show_run(&id, Some(run.clone()), cx);
                let nav = cx.model().nav.clone();
                nav.update(cx, |nav, cx| nav.used_place(&Workflow(id), cx));
            });
            Ok(run)
        })
    }

    // ---------- what the user does to it ----------
    /// Adds a step at `place`, set to whatever can be told from the steps before it. Answers its id.
    pub fn add_step(
        &mut self,
        kind: &'static Kind,
        place: &Place,
        cx: &mut Context<Self>,
    ) -> Option<SharedString> {
        let draft = self.draft.clone()?;
        let edges = &draft.graph.edges;
        let line = place
            .line
            .as_ref()
            .and_then(|id| edges.iter().find(|edge| edge.id == *id));
        let from = match line {
            Some(line) => Some((line.source.clone(), line.source_port.clone())),
            None => place
                .from
                .as_ref()
                .map(|(node, port)| (node.to_string(), port.to_string())),
        };
        let near: Vec<&Node> = match &from {
            Some((id, _)) => {
                let mut near = values::before(&draft.graph, id);
                near.extend(draft.graph.nodes.iter().find(|node| node.id == *id));
                near
            }
            None => draft.graph.nodes.iter().collect(),
        };
        let mut node = new_node(kind, Position::default(), &keys(&draft.graph));
        first_set(&mut node, &near, &draft, cx);
        let id = node.id.clone();
        let (line, main) = (line.map(|line| line.id.clone()), main_way(&node));
        self.selected = Some(id.clone().into());
        let own = id.clone();
        self.edit(
            move |definition| {
                let graph = &mut definition.graph;
                let takes = takes_input(&node);
                graph.nodes.push(node);
                let split = graph
                    .edges
                    .iter_mut()
                    .find(|edge| Some(&edge.id) == line.as_ref());
                if let Some(split) = split.filter(|_| takes) {
                    let next = std::mem::replace(&mut split.target, own.clone());
                    // What came after it follows the new step, unless that ends the run.
                    graph
                        .edges
                        .extend(main.map(|port| new_edge(&own, port, &next)));
                } else if let Some((source, port)) = from.filter(|_| takes) {
                    graph.edges.push(new_edge(&source, &port, &own));
                }
            },
            cx,
        );
        self.fresh = Some(id.clone().into());
        Some(id.into())
    }

    /// Has the steps stand so far aside from their places.
    pub fn put_aside(&mut self, moved: &[(SharedString, (f64, f64))], cx: &mut Context<Self>) {
        let moves = |away: &mut HashMap<String, (f64, f64)>| {
            for (id, by) in moved {
                away.insert(id.to_string(), *by);
            }
        };
        let what = moved
            .first()
            .map(|(id, _)| SharedString::from(format!("move {id}")));
        self.change(what, |_| {}, moves, cx);
        // A drag is one step of Undo, and another drag another.
        self.wrote = None;
    }

    /// Every step goes back to its place.
    pub fn arrange(&mut self, cx: &mut Context<Self>) {
        self.change(None, |_| {}, HashMap::clear, cx);
    }

    pub fn connect(&mut self, source: &str, port: &str, target: &str, cx: &mut Context<Self>) {
        let is_there = |edge: &Edge| {
            edge.source == source && edge.source_port == port && edge.target == target
        };
        let draft = self.draft.as_ref();
        if source == target || draft.is_none_or(|draft| draft.graph.edges.iter().any(is_there)) {
            return;
        }
        let edge = new_edge(source, port, target);
        self.edit(|definition| definition.graph.edges.push(edge), cx);
    }

    /// Has the way `port` out of a step lead to `target` in place of where the line `was` did, or
    /// nowhere.
    pub fn lead(
        &mut self,
        source: &str,
        port: &str,
        was: Option<&str>,
        target: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.edit(
            |definition| {
                let edges = &mut definition.graph.edges;
                let at = edges.iter().position(|edge| Some(edge.id.as_str()) == was);
                match (at, target) {
                    (Some(at), Some(target)) => edges[at].target = target.into(),
                    (Some(at), None) => _ = edges.remove(at),
                    (None, Some(target)) => edges.push(new_edge(source, port, target)),
                    (None, None) => {}
                }
            },
            cx,
        );
    }

    pub fn disconnect(&mut self, line: &str, cx: &mut Context<Self>) {
        self.edit(
            |definition| definition.graph.edges.retain(|edge| edge.id != line),
            cx,
        );
    }

    /// Changes a step.
    pub fn change_step(
        &mut self,
        id: &str,
        change: impl FnOnce(&mut Node),
        cx: &mut Context<Self>,
    ) {
        self.edit(
            |definition| {
                let mut nodes = definition.graph.nodes.iter_mut();
                if let Some(node) = nodes.find(|node| node.id == id) {
                    change(node);
                }
            },
            cx,
        );
    }

    /// The same with something written in its field `what`.
    pub fn write_step(
        &mut self,
        id: &str,
        what: &str,
        change: impl FnOnce(&mut Node),
        cx: &mut Context<Self>,
    ) {
        self.write(
            format!("{id}/{what}"),
            |definition| {
                let mut nodes = definition.graph.nodes.iter_mut();
                if let Some(node) = nodes.find(|node| node.id == id) {
                    change(node);
                }
            },
            cx,
        );
    }

    /// Calls the values of a step by another key, and wherever they are named. Answers why it cannot.
    pub fn call_step(
        &mut self,
        id: &str,
        key: &str,
        cx: &mut Context<Self>,
    ) -> Option<&'static str> {
        if !is_node_key(key) {
            return Some("Lowercase letters, digits and _ alone.");
        }
        let draft = self.draft.as_ref()?;
        let was = self.node(id)?.key.clone();
        if draft
            .graph
            .nodes
            .iter()
            .any(|node| node.id != id && node.key == key)
        {
            return Some("Another step has this key.");
        }
        self.write(
            format!("{id}/key"),
            |definition| {
                rename_key(&mut definition.graph, &was, key);
                let mut nodes = definition.graph.nodes.iter_mut();
                if let Some(node) = nodes.find(|node| node.id == id) {
                    node.key = key.into();
                }
            },
            cx,
        );
        None
    }

    /// Calls a field of a step's answer by another key wherever that is named.
    pub fn call_field(&mut self, id: &str, was: &str, now: &str, cx: &mut Context<Self>) {
        let Some(key) = self.node(id).map(|node| node.key.clone()) else {
            return;
        };
        let (was, now) = (format!("{key}.json.{was}"), format!("{key}.json.{now}"));
        if was != now {
            self.write(
                format!("{id}/schema"),
                |definition| rename_key(&mut definition.graph, &was, &now),
                cx,
            );
        }
    }

    /// Calls what a run by hand is asked for by another key wherever that is named.
    pub fn call_input(&mut self, was: &str, now: &str, cx: &mut Context<Self>) {
        let (was, now) = (format!("input.{was}"), format!("input.{now}"));
        self.edit(
            |definition| rename_key(&mut definition.graph, &was, &now),
            cx,
        );
    }

    /// Whether a step can be deleted: every one but a workflow's last trigger.
    pub fn can_remove(&self, id: &str) -> bool {
        let Some(draft) = &self.draft else {
            return false;
        };
        self.node(id)
            .is_some_and(|node| !is_start(node) || triggers(&draft.graph) > 1)
    }

    /// A copy of a step, which the same way leads to as to what follows it, with a key, schedules and a
    /// webhook's address of its own.
    pub fn duplicate(&mut self, id: &str, cx: &mut Context<Self>) {
        let (Some(node), Some(draft)) = (self.node(id), &self.draft) else {
            return;
        };
        let mut copy = node.clone();
        copy.id = fresh_node_id(&crate::model::new_id());
        copy.key = fresh_key(&node.kind, &keys(&draft.graph));
        copy.title = format!("{} 2", node.name());
        if let Some(Value::Array(schedules)) = copy.config.get_mut("schedules") {
            for schedule in schedules {
                schedule["id"] = short_id().into();
            }
        }
        if let Some(webhook) = copy.config.get_mut("webhook")
            && webhook["secret"]
                .as_str()
                .is_some_and(|secret| !secret.is_empty())
        {
            webhook["secret"] = webhook_secret().into();
        }
        let link = main_way(node).filter(|_| takes_input(&copy));
        let link = link.map(|port| new_edge(id, port, &copy.id));
        let own: SharedString = copy.id.clone().into();
        self.selected = Some(own.clone());
        self.edit(
            |definition| {
                definition.graph.nodes.push(copy);
                definition.graph.edges.extend(link);
            },
            cx,
        );
        self.fresh = Some(own);
    }

    /// Deletes steps, whose place in the graph closes, keeping a workflow's last trigger. Answers what
    /// was deleted, by name.
    pub fn remove(&mut self, steps: &[SharedString], cx: &mut Context<Self>) -> Vec<SharedString> {
        let Some(draft) = &self.draft else {
            return Vec::new();
        };
        let mut left = triggers(&draft.graph);
        let mut gone: Vec<(String, SharedString)> = Vec::new();
        for node in draft
            .graph
            .nodes
            .iter()
            .filter(|node| steps.iter().any(|id| *id == node.id))
        {
            if is_start(node) {
                if left == 1 {
                    continue;
                }
                left -= 1;
            }
            gone.push((node.id.clone(), node.name().to_owned().into()));
        }
        if gone.is_empty() {
            return Vec::new();
        }
        if self
            .selected
            .as_ref()
            .is_some_and(|id| gone.iter().any(|(gone, _)| id == gone))
        {
            self.selected = None;
        }
        self.edit(
            |definition| {
                for (id, _) in &gone {
                    take_out(&mut definition.graph, id);
                }
            },
            cx,
        );
        gone.into_iter().map(|(_, name)| name).collect()
    }

    /// What a step does as it fails: its run fails, goes on, or goes another way.
    pub fn failure(&self, id: &str) -> Failure {
        let edges = self
            .draft
            .as_ref()
            .map(|draft| draft.graph.edges.as_slice());
        let mut edges = edges.unwrap_or_default().iter();
        if edges.any(|edge| edge.source == id && edge.source_port == "error")
            || self.fails.contains(id)
        {
            return Failure::Way;
        }
        match self.node(id).map(|node| node.on_error) {
            Some(OnError::Continue) => Failure::GoesOn,
            _ => Failure::Stops,
        }
    }

    pub fn set_failure(&mut self, id: &str, failure: Failure, cx: &mut Context<Self>) {
        match failure {
            Failure::Way => _ = self.fails.insert(id.to_owned().into()),
            _ => _ = self.fails.remove(id),
        }
        self.edit(
            |definition| {
                let graph = &mut definition.graph;
                if failure != Failure::Way {
                    graph
                        .edges
                        .retain(|edge| edge.source != id || edge.source_port != "error");
                }
                if let Some(node) = graph.nodes.iter_mut().find(|node| node.id == id) {
                    node.on_error = match failure {
                        Failure::GoesOn => OnError::Continue,
                        _ => OnError::Stop,
                    };
                }
            },
            cx,
        );
    }

    /// What its triggers do while an earlier run goes on, where all of them do the same.
    /// What its starts do while the last run goes on, if they agree: those that begin by themselves, since
    /// a run begun by hand always begins.
    pub fn overlap(&self) -> Option<Overlap> {
        let draft = self.draft.as_ref()?;
        let starts = draft.graph.nodes.iter().filter(|node| is_start(node));
        let starts = starts.filter(|node| trigger_of(node) != TriggerKind::Manual);
        let mut all = starts.map(|node| {
            let config: agent_studio_core::workflows::model::StartConfig =
                agent_studio_core::workflows::model::config(node, "start");
            config.overlap
        });
        let first = all.next()?;
        all.all(|own| own == first).then_some(first)
    }

    pub fn set_overlap(&mut self, overlap: Overlap, cx: &mut Context<Self>) {
        self.edit(
            |definition| {
                for node in definition
                    .graph
                    .nodes
                    .iter_mut()
                    .filter(|node| is_start(node))
                {
                    node.config.insert("overlap".into(), overlap.word().into());
                }
            },
            cx,
        );
    }

    /// Lets its triggers start runs by themselves again, its schedules from now so the slots held
    /// back never start late, or no more.
    pub fn set_automatic(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.draft.is_none() || on != self.is_paused() {
            return;
        }
        let now = format::iso(cx.now());
        self.edit(
            |definition| {
                definition.automatic = (!on).then_some(false);
                if on {
                    restart_schedules(&mut definition.graph, &now);
                }
            },
            cx,
        );
    }

    /// Where its runs start and go on (`runsOn`, `elsewhere`, `continueOn`).
    pub fn driver(&self, cx: &App) -> DriverChoice {
        let draft = self.draft.as_ref();
        let runs_on = draft.map(|draft| draft.runs_on.clone()).unwrap_or_default();
        DriverChoice {
            preferred: match runs_on.is_empty() {
                true => pickers::here(cx).to_string(),
                false => runs_on,
            },
            elsewhere: draft.is_none_or(|draft| draft.elsewhere),
            continue_on: draft.and_then(|draft| draft.continue_on.clone()),
        }
    }

    pub fn set_driver(&mut self, driver: DriverChoice, cx: &mut Context<Self>) {
        self.edit(
            |definition| {
                definition.runs_on = driver.preferred;
                definition.elsewhere = driver.elsewhere;
                definition.continue_on = driver.continue_on;
            },
            cx,
        );
    }
}

/// What a step does as it fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Stops,
    GoesOn,
    Way,
}

/// What a new step is set to: whatever can be told from the steps `near` it, the nearest last.
fn first_set(node: &mut Node, near: &[&Node], draft: &Definition, cx: &App) {
    let last_agent = near
        .iter()
        .rev()
        .find(|step| matches!(&*step.kind, "agent" | "screen"));
    let giver = near
        .iter()
        .rev()
        .map(|step| values::gives(step))
        .find(|gives| !gives.is_empty());
    let place = near
        .iter()
        .rev()
        .find_map(|step| step.config.get("location").cloned());
    let set = |node: &mut Node, more: Value| {
        node.config
            .extend(more.as_object().cloned().unwrap_or_default());
    };
    match node.kind.as_str() {
        "agent" | "screen" => {
            start_with_agent(node, cx);
            if let Some(place) = place {
                node.config.insert("location".into(), place);
            }
            if node.kind == "agent" {
                set(node, json!({ "chat": "new" }));
            }
        }
        "command" => {
            if let Some(place) = place {
                node.config.insert("location".into(), place);
            }
        }
        "message" | "read" => {
            if let Some(step) = last_agent {
                set(node, json!({ "target": "step", "step": step.key }));
            }
        }
        "ask" => set(node, json!({ "choices": ["Yes", "No"] })),
        "confirm" => set(node, json!({ "question": "Go on?" })),
        "notify" => set(node, json!({ "title": draft.name })),
        "condition" => {
            let left = giver.as_ref().and_then(|gives| gives.first());
            if let Some((path, _)) = left {
                set(node, json!({ "left": values::written(path) }));
            }
        }
        "loop" => {
            let items = giver.as_ref().and_then(|gives| gives.last());
            if let Some((path, _)) = items {
                set(node, json!({ "items": values::written(path) }));
            }
        }
        "wait" => set(node, json!({ "amount": 10 })),
        "set" => set(
            node,
            json!({ "values": [{ "name": "value", "value": "", "json": false }] }),
        ),
        "workflow" => {
            let flows = cx.model().flows.read(cx);
            let mut saved = flows.summaries().filter(|summary| !summary.is_run());
            if let Some(other) = saved.find(|summary| summary.title != draft.name) {
                set(node, json!({ "workflowId": other.id }));
            }
        }
        _ => {}
    }
    debug_assert!(graph::family(&node.kind) != Family::Order || !node.key.is_empty());
}

/// A new agent starts with the one chosen last for workflows, on the least used account while new
/// chats start on it.
pub fn start_with_agent(node: &mut Node, cx: &App) {
    let agent = preferences::agent(None, cx);
    let connected = |provider: Provider, id: &str| {
        let here = pickers::here(cx);
        let accounts = pickers::accounts(provider, &here, cx);
        accounts.iter().any(|account| account.id == id)
    };
    let kept = agent.connection == WORKFLOW_ACCOUNT
        || !pickers::balances(cx) && connected(agent.provider, &agent.connection);
    let connection = if kept { &*agent.connection } else { "" };
    node.config.extend([
        ("provider".to_owned(), agent.provider.id().into()),
        ("connectionId".to_owned(), connection.into()),
        ("model".to_owned(), agent.model.to_string().into()),
        ("reasoning".to_owned(), agent.reasoning.to_string().into()),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::fixtures::{definition, edge, node};

    fn graph() -> Graph {
        let made = definition(json!({ "graph": {
            "nodes": [node("start", "start", 0., 0.), node("draft", "agent", 0., 0.),
                node("passed", "condition", 0., 0.), node("mend", "message", 0., 0.),
                node("end", "end", 0., 0.)],
            "edges": [edge("start", "out", "draft"), edge("draft", "out", "passed"),
                edge("passed", "true", "end"), edge("passed", "false", "mend"),
                edge("mend", "out", "draft")],
        } }));
        made.graph
    }

    #[test]
    fn a_step_that_goes_leaves_no_gap() {
        let mut graph = graph();
        take_out(&mut graph, "passed");
        let lines = |graph: &Graph| -> Vec<String> {
            graph
                .edges
                .iter()
                .map(|edge| format!("{}>{}", edge.source, edge.target))
                .collect()
        };
        // What led to it leads on along its first way, and its other goes with it.
        assert_eq!(lines(&graph), ["start>draft", "draft>end", "mend>draft"]);
        take_out(&mut graph, "end");
        assert_eq!(lines(&graph), ["start>draft", "mend>draft"]);
        // One that leads back to what leads to it goes with both its lines.
        take_out(&mut graph, "draft");
        assert!(graph.edges.is_empty());
    }

    #[test]
    fn a_step_called_otherwise_is_wherever_it_is_named() {
        let mut graph = graph();
        let set = |graph: &mut Graph, id: &str, field: &str, value: Value| {
            let mut nodes = graph.nodes.iter_mut();
            let node = nodes.find(|node| node.id == id).unwrap();
            node.config.insert(field.into(), value);
        };
        set(
            &mut graph,
            "mend",
            "text",
            "{{draft.output}}, {{ draft.json.a }} and {{drafts.output}}".into(),
        );
        set(&mut graph, "mend", "step", "draft".into());
        set(
            &mut graph,
            "end",
            "values",
            json!([{ "value": "{{draft.output}}" }]),
        );
        rename_key(&mut graph, "draft", "write");
        let of = |id: &str| {
            &graph
                .nodes
                .iter()
                .find(|node| node.id == id)
                .unwrap()
                .config
        };
        assert_eq!(
            of("mend")["text"],
            "{{write.output}}, {{write.json.a}} and {{drafts.output}}"
        );
        assert_eq!(of("mend")["step"], "write");
        assert_eq!(of("end")["values"][0]["value"], "{{write.output}}");
    }
}
