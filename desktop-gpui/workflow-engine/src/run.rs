//! Initialization of immutable definition snapshots and dynamic sessions.
use crate::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use studio_domain::{iso, new_id};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowChat {
    pub conversation_id: String,
    pub environment_id: String,
    pub connection_id: Option<String>,
}
pub fn first_words(text: &str) -> String {
    let line = text.trim().lines().next().unwrap_or_default();
    if line.is_empty() {
        return "Dynamic workflow".into();
    }
    if line.encode_utf16().count() <= 60 {
        return line.into();
    }
    let mut length = 0;
    let prefix: String = line
        .chars()
        .take_while(|ch| {
            length += ch.len_utf16();
            length <= 57
        })
        .collect();
    format!("{}…", prefix.trim_end())
}
fn start(
    mode: &str,
    title: String,
    driver: RunDriverChoice,
    actor: Value,
    now: u64,
) -> WorkflowRun {
    let at = iso(now);
    WorkflowRun {
        mode: mode.into(),
        status: "running".into(),
        title,
        created_at: at.clone(),
        updated_at: at.clone(),
        started_at: at,
        created_by: actor,
        driver,
        ..Default::default()
    }
}
pub fn new_mission(
    title: &str,
    mission: Mission,
    driver: RunDriverChoice,
    actor: Value,
    now: u64,
    chat: Option<WorkflowChat>,
) -> Result<WorkflowRun, String> {
    let title = if title.trim().is_empty() {
        first_words(&mission.text)
    } else {
        title.trim().to_owned()
    };
    let mut run = start("dynamic", title, driver, actor, now);
    if let Some(chat) = chat {
        run.sessions.push(OrchestratorSession {
            conversation_id: chat.conversation_id.clone(),
            environment_id: chat.environment_id.clone(),
            connection_id: chat.connection_id.clone(),
            started_at: run.started_at.clone(),
            reason: "start".into(),
            turns: 1,
            ..Default::default()
        });
        run.agents.push(RunAgent {
            conversation_id: chat.conversation_id,
            environment_id: chat.environment_id,
            connection_id: chat.connection_id,
            revision: 1,
            role: "orchestrator".into(),
            title: "Orchestrator 1".into(),
            status: "running".into(),
            provider: mission.orchestrator.provider.clone(),
            model: mission.orchestrator.model.clone(),
            reasoning: mission.orchestrator.reasoning.clone(),
            location: mission.location.clone(),
            started_at: run.started_at.clone(),
            ..Default::default()
        });
    }
    run.mission = Some(mission);
    run.validate()?;
    Ok(run)
}

pub fn static_run(
    doc: &WorkflowDoc,
    inputs: BTreeMap<String, String>,
    driver: RunDriverChoice,
    actor: Value,
    now: u64,
    trigger: Option<RunTrigger>,
) -> Result<WorkflowRun, String> {
    static_snapshot(
        (&doc.id, doc.revision),
        doc.definition()?,
        inputs,
        driver,
        actor,
        now,
        trigger,
    )
}

pub(crate) fn static_snapshot(
    (id, revision): (&str, u64),
    def: WorkflowDefinition,
    inputs: BTreeMap<String, String>,
    driver: RunDriverChoice,
    actor: Value,
    now: u64,
    trigger: Option<RunTrigger>,
) -> Result<WorkflowRun, String> {
    let mut run = start("static", def.name.clone(), driver, actor, now);
    run.definition = Some(DefinitionRef {
        id: id.to_owned(),
        revision,
        name: def.name,
    });
    let starts: Vec<_> = def
        .graph
        .nodes
        .iter()
        .filter(|n| n.kind == "start")
        .collect();
    let first = trigger
        .as_ref()
        .and_then(|t| starts.iter().copied().find(|n| n.id == t.node_id))
        .or_else(|| starts.iter().copied().find(|n| trigger_of(n) == "manual"))
        .or_else(|| starts.first().copied());
    run.inputs = inputs;
    for node in first.into_iter().chain(
        starts
            .iter()
            .copied()
            .filter(|n| first.is_none_or(|f| f.id != n.id)),
    ) {
        let config = node_config("start", &node.config)?;
        for item in crate::summary::list(&config["inputs"]) {
            let key = crate::summary::text(&item["name"]);
            run.inputs
                .entry(key.into())
                .or_insert_with(|| crate::summary::text(&item["default"]).into());
        }
    }
    if let Some(node) = first {
        let mut details = trigger.unwrap_or_default();
        details.node_id = node.id.clone();
        if details.kind.is_empty() {
            details.kind = trigger_of(node).into();
        }
        run.trigger = Some(details);
        run.activations.push(Activation {
            id: new_id(),
            revision: 1,
            node_id: node.id.clone(),
            status: "queued".into(),
            created_at: run.created_at.clone(),
            ..Default::default()
        });
    }
    run.graph = def.graph;
    run.validate()?;
    Ok(run)
}
