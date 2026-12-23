//! A workflow being edited (`WorkflowView.svelte`): it is saved as the user goes, and merged with what
//! its agent or another device saves meanwhile.
use crate::{
    format,
    model::{HasModel, Provider},
    workflows::{
        cards::{CARD_WIDTH, Cards, definition_cards, flows_sideways},
        changes::user,
        flows::Following,
        live::Live,
        pickers, preferences,
        steps::{Kind, keys, new_edge, new_node, node_ports, takes_input},
    },
};
use agent_studio_core::workflows::{
    layout::arrange,
    merge::merge_definition,
    model::{
        Actor, Definition, DriverChoice, Edge, Graph, Issue, Node, Position, TriggerKind,
        WORKFLOW_ACCOUNT, fresh_key, fresh_node_id, graph_issues, read_definition,
        restart_schedules, trigger_of, webhook_secret,
    },
};
use gpui_kit::{App, AppContext as _, Context, Entity, SharedString, Subscription, Task};
use serde_json::Value;
use std::{rc::Rc, sync::Arc, time::Duration};

/// How long after the last edit a workflow is saved, and how long a save waits for the one under way.
const SAVES: Duration = Duration::from_millis(600);
const WAITS: Duration = Duration::from_millis(300);
/// A step's height before it is measured, and the room its next ones leave.
const STEP: f64 = 96.0;
const BELOW: f64 = 64.0;
const BESIDE: f64 = 40.0;

/// Where a step is added from: a step and the port of it that leads there.
pub type From = (SharedString, SharedString);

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
    /// The step whose settings show, or whether the workflow's own do.
    selected: Option<SharedString>,
    settings: bool,
    /// Changes when the graph is to be fitted into view.
    fit: u64,
    error: Option<SharedString>,
    issues: Rc<Vec<Issue>>,
    /// The graph as it draws, until something of it changes.
    cards: Option<Rc<Cards>>,
    _hears: [Subscription; 2],
}

fn short_id() -> String {
    let id = crate::model::new_id();
    id[..8].to_owned()
}

fn is_start(node: &Node) -> bool {
    node.kind == "start"
}

/// How many triggers a workflow has, of which it keeps one.
pub fn triggers(graph: &Graph) -> usize {
    graph.nodes.iter().filter(|node| is_start(node)).count()
}

/// Where a step added after `source` by its port `port` goes: below it, its branches side by side in
/// their ports' order and the one for a failure beside it.
fn place_after(source: &Node, port: &str) -> Position {
    let ports: Vec<&str> = node_ports(&source.kind)
        .iter()
        .copied()
        .filter(|port| *port != "error")
        .collect();
    let column = CARD_WIDTH + BESIDE;
    let at = ports.iter().position(|known| *known == port);
    let aside = match at {
        _ if port == "error" => column,
        Some(at) if ports.len() > 1 => (at as f64 - (ports.len() - 1) as f64 / 2.0) * column,
        _ => 0.0,
    };
    Position {
        x: source.position.x + aside,
        y: source.position.y + STEP + BELOW,
    }
}

/// Where a step on its own goes: below the lowest one.
fn place_below(graph: &Graph) -> Position {
    let mut lowest: Option<&Node> = None;
    for node in &graph.nodes {
        if lowest.is_none_or(|low| node.position.y > low.position.y) {
            lowest = Some(node);
        }
    }
    lowest.map_or(Position::default(), |low| Position {
        x: low.position.x,
        y: low.position.y + STEP + BELOW,
    })
}

/// Lays the steps out again, in rows below each other.
fn lay_out(graph: &mut Graph) {
    let places = arrange(graph);
    for node in &mut graph.nodes {
        if let Some(place) = places.get(&node.id) {
            node.position = *place;
        }
    }
}

/// `mine`, edited since `sent` was, over what the store holds now.
fn merged(sent: &Definition, mine: &Definition, saved: &Definition) -> Option<Definition> {
    let value = |of: &Definition| serde_json::to_value(of).unwrap_or_default();
    read_definition(&merge_definition(&value(sent), &value(mine), &value(saved)))
}

impl Editor {
    pub fn new(id: &SharedString, cx: &mut App) -> Entity<Self> {
        let flows = cx.model().flows.clone();
        let workspace = cx.model().workspace.clone();
        let following = flows.update(cx, |flows, cx| flows.follow(id, cx));
        cx.new(|cx| {
            let hears = [
                cx.observe(&flows, |editor: &mut Self, _, cx| {
                    editor.cards = None;
                    editor.take(cx);
                    cx.notify();
                }),
                // The names of computers and accounts its steps tell.
                cx.observe(&workspace, |editor, _, _| editor.cards = None),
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
                settings: false,
                fit: 0,
                error: None,
                issues: Rc::default(),
                cards: None,
                _hears: hears,
            };
            editor.take(cx);
            editor
        })
    }

    pub fn id(&self) -> &SharedString {
        &self.id
    }

    /// The workflow as it shows.
    pub fn draft(&self) -> Option<&Arc<Definition>> {
        self.draft.as_ref()
    }

    pub fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }

    pub fn tell(&mut self, error: Option<SharedString>, cx: &mut Context<Self>) {
        self.error = error;
        cx.notify();
    }

    /// Something is still to be saved.
    pub fn is_saving(&self) -> bool {
        self.saving || self.dirty
    }

    pub fn fit(&self) -> u64 {
        self.fit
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

    /// The step whose settings show.
    pub fn step(&self) -> Option<&Node> {
        let selected = self.selected.as_ref()?;
        self.node(selected)
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        let nodes = &self.draft.as_ref()?.graph.nodes;
        nodes.iter().find(|node| node.id == id)
    }

    /// The workflow's own settings show.
    pub fn shows_settings(&self) -> bool {
        self.settings && self.step().is_none()
    }

    /// Shows the settings of a step, or of none.
    pub fn select(&mut self, step: Option<SharedString>, cx: &mut Context<Self>) {
        self.settings &= step.is_none();
        self.selected = step;
        cx.notify();
    }

    pub fn show_settings(&mut self, shows: bool, cx: &mut Context<Self>) {
        self.settings = shows;
        if shows {
            self.selected = None;
        }
        cx.notify();
    }

    pub fn fit_again(&mut self, cx: &mut Context<Self>) {
        self.fit += 1;
        cx.notify();
    }

    /// Its graph as it draws.
    pub fn cards(&mut self, cx: &App) -> Option<Rc<Cards>> {
        let draft = self.draft.as_ref()?;
        let cards = self
            .cards
            .get_or_insert_with(|| Rc::new(definition_cards(draft, &self.issues, &Live(cx))));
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
            lay_out(&mut Arc::make_mut(&mut draft).graph);
        }
        self.show(draft, cx);
        // A newer version saved elsewhere, as by the agent, is fitted into view again.
        self.fit += u64::from(known);
    }

    fn show(&mut self, draft: Arc<Definition>, cx: &mut Context<Self>) {
        self.issues = Rc::new(graph_issues(&draft.graph));
        self.draft = Some(draft);
        self.cards = None;
        cx.notify();
    }

    /// Changes the workflow, which is saved a moment after the last change.
    pub fn edit(&mut self, change: impl FnOnce(&mut Definition), cx: &mut Context<Self>) {
        let Some(mut draft) = self.draft.clone() else {
            return;
        };
        change(Arc::make_mut(&mut draft));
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
        body.updated_at = format::iso(cx.model().clock.read(cx).now());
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

    // ---- What the user does to it --------------------------------------------------------------

    /// Adds a step: at `at`, or after the step it is added from or whose settings show, else below
    /// the lowest one.
    pub fn add_step(
        &mut self,
        kind: &'static Kind,
        at: Option<Position>,
        from: Option<From>,
        cx: &mut Context<Self>,
    ) {
        let Some(draft) = self.draft.as_ref() else {
            return;
        };
        let after = from
            .as_ref()
            .map(|(node, _)| node)
            .or(self.selected.as_ref());
        let source = after.and_then(|id| self.node(id));
        let port = match (&from, source) {
            (Some((_, port)), _) => Some(port.clone()),
            (None, Some(source)) => node_ports(&source.kind)
                .first()
                .map(|port| SharedString::from(*port)),
            (None, None) => None,
        };
        let place = at.unwrap_or_else(|| match source {
            Some(source) => place_after(source, port.as_deref().unwrap_or("out")),
            None => place_below(&draft.graph),
        });
        let mut node = new_node(kind, place, &keys(&draft.graph));
        if kind.id == "start" {
            node.title = "Manual".into();
        }
        if matches!(kind.id, "agent" | "screen") {
            start_with_agent(&mut node, cx);
        }
        let link = source.zip(port).filter(|_| takes_input(&node));
        let link = link.map(|(source, port)| new_edge(&source.id, &port, &node.id));
        self.selected = Some(node.id.clone().into());
        self.settings = false;
        self.edit(
            move |definition| {
                definition.graph.nodes.push(node);
                definition.graph.edges.extend(link);
            },
            cx,
        );
        self.fit += u64::from(at.is_none());
    }

    /// Lays the steps out neatly.
    pub fn arrange(&mut self, cx: &mut Context<Self>) {
        self.edit(|definition| lay_out(&mut definition.graph), cx);
        self.fit += 1;
    }

    pub fn connect(&mut self, source: &str, port: &str, target: &str, cx: &mut Context<Self>) {
        let is_there = |edge: &Edge| {
            edge.source == source && edge.source_port == port && edge.target == target
        };
        let draft = self.draft.as_ref();
        if draft.is_none_or(|draft| draft.graph.edges.iter().any(is_there)) {
            return;
        }
        let edge = new_edge(source, port, target);
        self.edit(|definition| definition.graph.edges.push(edge), cx);
    }

    pub fn move_steps(&mut self, places: &[(SharedString, Position)], cx: &mut Context<Self>) {
        self.edit(
            |definition| {
                for node in &mut definition.graph.nodes {
                    if let Some((_, place)) = places.iter().find(|(id, _)| *id == node.id) {
                        node.position = *place;
                    }
                }
            },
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

    /// Whether a step can be deleted: every one but a workflow's last trigger.
    pub fn can_remove(&self, id: &str) -> bool {
        let Some(draft) = &self.draft else {
            return false;
        };
        self.node(id)
            .is_some_and(|node| !is_start(node) || triggers(&draft.graph) > 1)
    }

    /// A copy of a step beside it, with a key, schedules and a webhook's address of its own.
    pub fn duplicate(&mut self, id: &str, cx: &mut Context<Self>) {
        let (Some(node), Some(draft)) = (self.node(id), &self.draft) else {
            return;
        };
        let mut copy = node.clone();
        copy.id = fresh_node_id(&crate::model::new_id());
        copy.key = fresh_key(&node.kind, &keys(&draft.graph));
        copy.position.x += 40.0;
        copy.position.y += 40.0;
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
        self.selected = Some(copy.id.clone().into());
        self.settings = false;
        self.edit(|definition| definition.graph.nodes.push(copy), cx);
    }

    /// Deletes steps with their connections, and connections, keeping a workflow's last trigger.
    pub fn remove(
        &mut self,
        steps: &[SharedString],
        links: &[SharedString],
        cx: &mut Context<Self>,
    ) {
        let Some(draft) = &self.draft else { return };
        let named = |ids: &[SharedString], id: &str| ids.iter().any(|known| known == id);
        let mut left = triggers(&draft.graph);
        let mut gone: Vec<String> = Vec::new();
        for node in draft
            .graph
            .nodes
            .iter()
            .filter(|node| named(steps, &node.id))
        {
            if is_start(node) {
                if left == 1 {
                    continue;
                }
                left -= 1;
            }
            gone.push(node.id.clone());
        }
        let known = |edge: &Edge| named(links, &edge.id);
        if gone.is_empty() && !draft.graph.edges.iter().any(known) {
            return;
        }
        if self
            .selected
            .as_ref()
            .is_some_and(|id| gone.iter().any(|gone| id == gone))
        {
            self.selected = None;
        }
        self.edit(
            |definition| {
                let graph = &mut definition.graph;
                graph.nodes.retain(|node| !gone.contains(&node.id));
                graph.edges.retain(|edge| {
                    !named(links, &edge.id)
                        && !gone.contains(&edge.source)
                        && !gone.contains(&edge.target)
                });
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
        let now = format::iso(cx.model().clock.read(cx).now());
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
}

/// A new agent starts with the one chosen last for workflows, on the least used account while new
/// chats start on it.
fn start_with_agent(node: &mut Node, cx: &App) {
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
    use crate::workflows::steps::kind;
    use std::collections::HashSet;

    fn step(of: &str, x: f64, y: f64) -> Node {
        new_node(kind(of).unwrap(), Position { x, y }, &HashSet::new())
    }

    #[test]
    fn a_step_goes_below_the_one_it_follows() {
        let agent = step("agent", 100.0, 50.0);
        let after = place_after(&agent, "out");
        assert_eq!((after.x, after.y), (100.0, 210.0));
        // A failure's goes beside the others.
        assert_eq!(place_after(&agent, "error").x, 388.0);
        // Branches stand side by side in their ports' order.
        let condition = step("condition", 0.0, 0.0);
        assert_eq!(place_after(&condition, "true").x, -144.0);
        assert_eq!(place_after(&condition, "false").x, 144.0);
    }

    #[test]
    fn a_step_on_its_own_goes_below_the_lowest() {
        let graph = Graph {
            nodes: vec![
                step("start", 5.0, 0.0),
                step("agent", 40.0, 320.0),
                step("end", 0.0, 160.0),
            ],
            edges: Vec::new(),
        };
        let place = place_below(&graph);
        assert_eq!((place.x, place.y), (40.0, 480.0));
        let empty = Graph {
            nodes: Vec::new(),
            edges: Vec::new(),
        };
        assert_eq!(place_below(&empty), Position::default());
    }
}
