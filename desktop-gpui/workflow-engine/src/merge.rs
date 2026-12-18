//! Three-way convergence of concurrent editor, agent and driver writes. The editor
//! works at step-field granularity. Runs keep independent per-record revisions.
use crate::*;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

/// Retained only for delivery to a newly online device. The append-only history stays complete.
pub const KEPT_ALERTS: usize = 20;

fn pick<T: PartialEq + Clone>(base: &T, mine: &T, theirs: &T) -> T {
    if base == mine {
        theirs.clone()
    } else {
        mine.clone()
    }
}
fn fields(
    base: &Map<String, Value>,
    mine: &Map<String, Value>,
    theirs: &Map<String, Value>,
) -> Map<String, Value> {
    let mut merged = theirs.clone();
    for (k, v) in mine {
        if base.get(k) != Some(v) {
            merged.insert(k.clone(), v.clone());
        }
    }
    for k in base.keys().filter(|k| !mine.contains_key(*k)) {
        merged.remove(k);
    }
    merged
}

fn merge_node(before: &WorkflowNode, own: &WorkflowNode, newer: &WorkflowNode) -> WorkflowNode {
    let mut node = newer.clone();
    macro_rules! select{
        ($($field:ident),*)=>{$(node.$field=pick(&before.$field,&own.$field,&newer.$field);)*}
    }
    select!(
        key,
        kind,
        title,
        position,
        on_error,
        retries,
        retry_delay,
        notes
    );
    node.extra = fields(&before.extra, &own.extra, &newer.extra);
    node.config = match (
        before.config.as_object(),
        own.config.as_object(),
        newer.config.as_object(),
    ) {
        (Some(a), Some(b), Some(c)) => Value::Object(fields(a, b, c)),
        _ => pick(&before.config, &own.config, &newer.config),
    };
    node
}
fn merge_items<T: Clone>(
    base: &[T],
    mine: &[T],
    theirs: &[T],
    id: fn(&T) -> &str,
    merge: fn(&T, &T, &T) -> T,
) -> Vec<T> {
    let before: HashMap<_, _> = base.iter().map(|item| (id(item), item)).collect();
    let ours: HashMap<_, _> = mine.iter().map(|item| (id(item), item)).collect();
    let mut out = Vec::new();
    let mut present = HashSet::new();
    for newer in theirs {
        let key = id(newer);
        present.insert(key);
        match (before.get(key), ours.get(key)) {
            (Some(_), None) => {}
            (Some(old), Some(own)) => out.push(merge(old, own, newer)),
            (None, Some(own)) => out.push((*own).clone()),
            (_, None) => out.push(newer.clone()),
        }
    }
    out.extend(
        mine.iter()
            .filter(|item| !present.contains(id(item)) && !before.contains_key(id(item)))
            .cloned(),
    );
    out
}

pub fn merge_definition(
    base: &WorkflowDefinition,
    mine: &WorkflowDefinition,
    theirs: &WorkflowDefinition,
) -> WorkflowDefinition {
    let mut nodes = merge_items(
        &base.graph.nodes,
        &mine.graph.nodes,
        &theirs.graph.nodes,
        |n| &n.id,
        merge_node,
    );
    let known: HashSet<_> = theirs.graph.nodes.iter().map(|n| &n.id).collect();
    let mut used: HashSet<_> = nodes
        .iter()
        .filter(|n| known.contains(&n.id))
        .map(|n| n.key.clone())
        .collect();
    for n in nodes.iter_mut().filter(|n| !known.contains(&n.id)) {
        if used.contains(&n.key) {
            n.key = fresh_key(&n.kind, used.iter().map(String::as_str));
        }
        used.insert(n.key.clone());
    }
    let ids: HashSet<_> = nodes.iter().map(|n| &n.id).collect();
    let mut edges = merge_items(
        &base.graph.edges,
        &mine.graph.edges,
        &theirs.graph.edges,
        |e| &e.id,
        |b, m, t| WorkflowEdge {
            id: t.id.clone(),
            source: pick(&b.source, &m.source, &t.source),
            source_port: pick(&b.source_port, &m.source_port, &t.source_port),
            target: pick(&b.target, &m.target, &t.target),
        },
    );
    edges.retain(|e| ids.contains(&e.source) && ids.contains(&e.target));
    let mut out = theirs.clone();
    macro_rules! select{
        ($($field:ident),*)=>{$(out.$field=pick(&base.$field,&mine.$field,&theirs.$field);)*}
    }
    select!(
        name,
        description,
        runs_on,
        elsewhere,
        continue_on,
        assistant,
        automatic,
        created_at,
        updated_at,
        created_by,
        updated_by
    );
    out.extra = fields(&base.extra, &mine.extra, &theirs.extra);
    out.graph = WorkflowGraph { nodes, edges };
    out
}

fn ranked<T: Clone, R: PartialOrd>(
    mine: &[T],
    theirs: &[T],
    id: fn(&T) -> &str,
    rank: fn(&T) -> R,
) -> Vec<T> {
    let mut entries: Vec<_> = theirs.iter().collect();
    let mut indexes: HashMap<_, _> = entries
        .iter()
        .enumerate()
        .map(|(i, item)| (id(item), i))
        .collect();
    for item in mine {
        if let Some(&i) = indexes.get(id(item)) {
            if rank(item) > rank(entries[i]) {
                entries[i] = item;
            }
        } else {
            indexes.insert(id(item), entries.len());
            entries.push(item);
        }
    }
    entries.into_iter().cloned().collect()
}
fn status_rank(status: &str) -> u8 {
    match status {
        "stopped" => 3,
        "failed" | "completed" => 2,
        "paused" => 1,
        _ => 0,
    }
}
pub fn merge_run(base: &WorkflowRun, mine: &WorkflowRun, theirs: &WorkflowRun) -> WorkflowRun {
    let mut out = theirs.clone();
    macro_rules! changed {
        ($field:ident,$both:expr) => {
            if mine.$field != theirs.$field && mine.$field != base.$field {
                out.$field = if theirs.$field == base.$field {
                    mine.$field.clone()
                } else {
                    $both
                };
            }
        };
    }
    macro_rules! select{
        ($($field:ident),*)=>{$(
            if mine.$field!=base.$field&&theirs.$field==base.$field{out.$field=mine.$field.clone();}
        )*}
    }
    select!(
        mode, title, detail, created_at, updated_at, started_at, ended_at, created_by, driver,
        definition, trigger, pending, inputs, graph, mission, output, parent, idle, slot
    );
    for (key, value) in &mine.extra {
        if base.extra.get(key) == theirs.extra.get(key) {
            out.extra.insert(key.clone(), value.clone());
        }
    }
    for key in base
        .extra
        .keys()
        .filter(|k| !mine.extra.contains_key(*k) && base.extra.get(*k) == theirs.extra.get(*k))
    {
        out.extra.remove(key);
    }
    changed!(
        status,
        if status_rank(&mine.status) > status_rank(&theirs.status) {
            mine.status.clone()
        } else {
            theirs.status.clone()
        }
    );
    changed!(
        commands,
        ranked(&mine.commands, &theirs.commands, |c| &c.id, |_| 0)
    );
    changed!(
        handled,
        ranked(&mine.handled, &theirs.handled, |v| v, |_| 0)
    );
    macro_rules! records{
        ($($field:ident.$id:ident),*)=>{$(
            changed!($field,ranked(&mine.$field,&theirs.$field,|v|&v.$id,|v|v.revision));
        )*}
    }
    records!(
        questions.id,
        notes.id,
        activations.id,
        tasks.id,
        agents.conversation_id,
        children.run_id
    );
    changed!(alerts, {
        let mut all = ranked(&mine.alerts, &theirs.alerts, |v| &v.id, |_| 0);
        all.sort_by(|a, b| a.at.cmp(&b.at));
        all.drain(0..all.len().saturating_sub(KEPT_ALERTS));
        all
    });
    changed!(
        sessions,
        ranked(
            &mine.sessions,
            &theirs.sessions,
            |s| &s.conversation_id,
            |s| s.turns as u128 + u128::from(s.ended_at.is_some()) * 1_000_000_000
        )
    );
    changed!(
        timers,
        ranked(
            &mine.timers,
            &theirs.timers,
            |t| &t.id,
            |t| t.status != "pending"
        )
    );
    changed!(inbox, {
        let used: HashSet<_> = base.inbox.iter().map(|i| &i.id).collect();
        let ours: HashSet<_> = mine.inbox.iter().map(|i| &i.id).collect();
        let theirs_ids: HashSet<_> = theirs.inbox.iter().map(|i| &i.id).collect();
        let mut all = ranked(&mine.inbox, &theirs.inbox, |i| &i.id, |_| 0);
        all.retain(|i| {
            !used.contains(&i.id) || (ours.contains(&i.id) && theirs_ids.contains(&i.id))
        });
        all
    });
    if !out.active() && out.ended_at.is_none() {
        out.ended_at = mine.ended_at.clone().or_else(|| theirs.ended_at.clone());
    }
    out
}
