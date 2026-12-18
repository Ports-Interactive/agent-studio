//! Lightweight document projection shared by the native store, editor and engine.
use crate::*;
use serde_json::{Value, json};

pub(crate) fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
pub(crate) fn string(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_owned)
}
pub(crate) fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
pub(crate) fn strings(v: &Value) -> Option<Vec<String>> {
    v.as_array().map(|a| {
        a.iter()
            .filter_map(|i| i.as_str().map(str::to_owned))
            .collect()
    })
}

/// Read only recognized fields. Unknown bodies from another release still appear in the list.
/// In particular, a webhook's secret and signing key never enter the index.
pub fn summarize(doc: &WorkflowDoc) -> WorkflowSummary {
    let body = &doc.body;
    let nodes = list(&body["graph"]["nodes"]);
    let mut summary = WorkflowSummary {
        id: doc.id.clone(),
        kind: doc.kind.clone(),
        revision: doc.revision,
        updated_at: doc.updated_at.clone(),
        steps: nodes.len() as u64,
        ..Default::default()
    };
    if doc.kind == "definition" {
        summary.title = string(&body["name"]).unwrap_or_else(|| "Workflow".into());
        summary.description = text(&body["description"]).into();
        summary.runs_on = string(&body["runsOn"]);
        summary.automatic = (body["automatic"] == false).then_some(false);
        summary.elsewhere = Some(body["elsewhere"] != false);
        summary.continue_on = strings(&body["continueOn"]);
        summary.chat = string(&body["assistant"]["conversationId"]);
        summary.conversations.extend(summary.chat.clone());
        for node in nodes {
            if node["type"] != "start" {
                continue;
            }
            let Some(node_id) = node["id"].as_str() else {
                continue;
            };
            let c = &node["config"];
            let kind = trigger_kind(c);
            match kind {
                "schedule" => {
                    for item in list(&c["schedules"]) {
                        if let Ok(s) = studio_domain::decode::<Schedule>(item.clone())
                            && s.enabled
                            && s.valid()
                        {
                            summary.schedules.push(SummarySchedule {
                                id: s.id,
                                node_id: Some(node_id.into()),
                                every: s.every,
                                interval: s.interval,
                                at: s.at,
                                days: s.days,
                                timezone: s.timezone,
                                since: s.since,
                            })
                        }
                    }
                }
                "manual" => {}
                _ => summary.triggers.push(SummaryTrigger {
                    node_id: node_id.into(),
                    kind: kind.into(),
                    config: if kind != "webhook" && c[kind].is_object() {
                        c[kind].clone()
                    } else {
                        json!({})
                    },
                }),
            }
        }
        return summary;
    }
    let dynamic = body["mode"] == "dynamic";
    summary.mode = Some(if dynamic { "dynamic" } else { "static" }.into());
    summary.title = string(&body["title"]).unwrap_or_else(|| "Workflow".into());
    summary.status = string(&body["status"]).filter(|s| RUN_STATUSES.contains(&s.as_str()));
    summary.detail = text(&body["detail"]).into();
    summary.definition_id = string(&body["definition"]["id"]);
    summary.created_at = string(&body["createdAt"]);
    summary.ended_at = string(&body["endedAt"]);
    summary.questions = list(&body["questions"])
        .iter()
        .filter(|q| q["status"] == "pending")
        .count() as u64;
    for agent in list(&body["agents"]) {
        if !text(&agent["asking"]).is_empty() {
            summary.questions += 1;
        }
        if agent["status"] == "running" {
            summary.running += 1;
        }
        if let Some(id) = agent["conversationId"].as_str() {
            if dynamic && agent["external"] == true {
                summary.listed.push(id.into());
            } else {
                summary.conversations.push(id.into());
            }
        }
    }
    let driver = &body["driver"];
    summary.preferred = string(&driver["preferred"]);
    summary.elsewhere = Some(driver["elsewhere"] != false);
    summary.continue_on = strings(&driver["continueOn"]);
    if dynamic {
        let sessions = list(&body["sessions"]);
        summary.chat = sessions
            .iter()
            .rfind(|s| text(&s["endedAt"]).is_empty())
            .or_else(|| sessions.last())
            .and_then(|s| string(&s["conversationId"]));
    }
    summary.trigger = string(&body["trigger"]["kind"]);
    summary.pending = (body["pending"] == true).then_some(true);
    summary.parent = string(&body["parent"]["runId"]);
    let by = &body["createdBy"]["kind"];
    summary.background =
        Some(body["parent"].is_object() || by == "workflow" || (!dynamic && by == "agent"));
    // Match the v1 alert display window. Full histories are append-only.
    summary.alerts = list(&body["alerts"])
        .iter()
        .rev()
        .filter_map(|item| {
            studio_domain::decode::<RunAlert>(item.clone())
                .ok()
                .filter(RunAlert::valid)
        })
        .take(5)
        .collect();
    summary.alerts.reverse();
    summary
}
pub fn question_request(question: &RunQuestion) -> Value {
    let revision = match question.status.as_str() {
        "pending" => 1,
        "answered" => 2,
        _ => 3,
    };
    let questions:Vec<_>=question.questions.iter().map(|q|{
        let options:Vec<_>=list(&q["options"]).iter().map(|o|json!({"label":text(&o["label"]),"description":text(&o["description"])})).collect();
        json!({"id":text(&q["id"]),"header":text(&q["header"]),"question":text(&q["question"]),"options":options,"multiSelect":q["multiSelect"]==true})
    }).collect();
    let mut result = json!({"id":question.id,"revision":revision,"status":question.status,"questions":questions});
    if question.status == "answered" {
        result["response"] = json!({"requestId":question.id,"skipped":question.skipped==Some(true),"answers":question.answers.as_deref().unwrap_or_default()});
    }
    result
}
pub fn answer_text(question: &RunQuestion) -> String {
    if question.status == "cancelled" {
        return "(The question was withdrawn.)".into();
    }
    if question.skipped == Some(true) {
        return "(Skipped.)".into();
    }
    let answers = question.answers.as_deref().unwrap_or_default();
    let values = |a: Option<&Value>| {
        a.and_then(|v| strings(&v["values"]))
            .unwrap_or_default()
            .join(", ")
    };
    if question.questions.len() == 1 {
        return values(answers.first());
    }
    question
        .questions
        .iter()
        .map(|q| {
            let header = if text(&q["header"]).is_empty() {
                text(&q["question"])
            } else {
                text(&q["header"])
            };
            let value = values(answers.iter().find(|a| a["id"] == q["id"]));
            format!("{header}: {value}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}
