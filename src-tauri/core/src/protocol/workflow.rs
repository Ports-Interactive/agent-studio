//! Native Claude Workflow observations only; this module never executes scripts.
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    revision: u64,
    runs: Vec<WorkflowRun>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct WorkflowRun {
    id: String,
    task_id: String,
    run_id: String,
    name: String,
    status: String,
    description: String,
    script_path: String,
    error: String,
    phases: Vec<Phase>,
    agents: Vec<Agent>,
    tokens: Option<u64>,
    duration_ms: Option<u64>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
struct Phase {
    index: u64,
    title: String,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Agent {
    index: u64,
    id: String,
    label: String,
    phase_index: Option<u64>,
    model: String,
    status: String,
    tokens: Option<u64>,
    duration_ms: Option<u64>,
    result: String,
}
#[derive(Default)]
pub struct WorkflowDecoder {
    snapshot: Snapshot,
}
fn text(value: &Value, key: &str) -> String {
    value[key]
        .as_str()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}
fn state(value: &str) -> &'static str {
    match value {
        "pending" | "queued" => "pending",
        "running" | "start" | "progress" => "running",
        "completed" | "done" | "cached" => "complete",
        "failed" | "error" => "error",
        "killed" | "stopped" | "cancelled" => "cancelled",
        "paused" => "paused",
        _ => "unknown",
    }
}
/// A workflow agent's status from its `workflow_progress` entry. Claude Code (2.1.353, probed on
/// 2026-12-20) says `start` from the moment the agent is queued, with `queuedAt` alone until it
/// begins and `startedAt` from then on, `progress` once it has done some work, then `done` or
/// `error`. Until then `progress` read as unknown, so every agent at work showed Unknown.
pub(crate) fn agent_state(entry: &Value) -> &'static str {
    match entry["state"].as_str().unwrap_or_default() {
        "start" if entry["startedAt"].is_null() && !entry["queuedAt"].is_null() => "pending",
        value => state(value),
    }
}
impl WorkflowDecoder {
    fn ensure(&mut self, id: &str) -> Option<&mut WorkflowRun> {
        if id.is_empty() {
            return None;
        }
        if let Some(index) = self.snapshot.runs.iter().position(|r| r.id == id) {
            return self.snapshot.runs.get_mut(index);
        }
        self.snapshot.runs.push(WorkflowRun {
            id: id.into(),
            task_id: String::new(),
            run_id: String::new(),
            name: "Claude workflow".into(),
            status: "pending".into(),
            description: String::new(),
            script_path: String::new(),
            error: String::new(),
            phases: vec![],
            agents: vec![],
            tokens: None,
            duration_ms: None,
        });
        self.snapshot.runs.last_mut()
    }
    pub fn decode(&mut self, v: &Value) -> Option<Snapshot> {
        if v["parent_tool_use_id"].as_str().is_some() {
            return None;
        }
        let previous = self.snapshot.clone();
        match v["type"].as_str().unwrap_or_default() {
            "assistant" => {
                for block in v["message"]["content"].as_array().into_iter().flatten() {
                    if block["type"] != "tool_use" || block["name"] != "Workflow" {
                        continue;
                    }
                    if let Some(run) = self.ensure(&text(block, "id")) {
                        let name = text(&block["input"], "name");
                        if !name.is_empty() {
                            run.name = name;
                        }
                        // Inline scripts and args are deliberately not forwarded.
                    }
                }
            }
            "user" => {
                for block in v["message"]["content"].as_array().into_iter().flatten() {
                    if block["type"] != "tool_result" {
                        continue;
                    }
                    let id = text(block, "tool_use_id");
                    let Some(run) = self.snapshot.runs.iter_mut().find(|r| r.id == id) else {
                        continue;
                    };
                    let result = &v["tool_use_result"];
                    if block["is_error"] == true || result["error"].is_string() {
                        run.status = "error".into();
                        run.error =
                            "Claude could not launch this workflow. See its reply for details."
                                .into();
                        continue;
                    }
                    if result["status"] == "async_launched" || result["status"] == "remote_launched"
                    {
                        run.task_id = text(result, "taskId");
                        run.run_id = text(result, "runId");
                        run.name = text(result, "workflowName");
                        run.description = text(result, "summary");
                        run.script_path = text(result, "scriptPath");
                        if matches!(run.status.as_str(), "pending" | "running") {
                            run.status = "running".into();
                        }
                    }
                }
            }
            "system" => {
                let task = text(v, "task_id");
                if v["subtype"] == "task_started" && v["task_type"] == "local_workflow" {
                    let id = text(v, "tool_use_id");
                    if let Some(run) = self.ensure(if id.is_empty() { &task } else { &id }) {
                        run.task_id = task.clone();
                        run.name = text(v, "workflow_name");
                        run.description = text(v, "description");
                        if run.status == "pending" {
                            run.status = "running".into();
                        }
                    }
                }
                if let Some(run) = self
                    .snapshot
                    .runs
                    .iter_mut()
                    .find(|r| !task.is_empty() && r.task_id == task)
                {
                    match v["subtype"].as_str().unwrap_or_default() {
                        "task_updated" => {
                            if let Some(status) = v["patch"]["status"].as_str() {
                                run.status = state(status).into();
                            }
                        }
                        "task_notification" => {
                            run.status = state(v["status"].as_str().unwrap_or_default()).into();
                            // Its agents as they ended, which no frame may have said before.
                            progress(run, v);
                        }
                        "task_progress" => progress(run, v),
                        _ => {}
                    }
                    if let Some(tokens) = v["usage"]["total_tokens"].as_u64() {
                        run.tokens = Some(tokens);
                    }
                    if let Some(duration) = v["usage"]["duration_ms"].as_u64() {
                        run.duration_ms = Some(duration);
                    }
                }
            }
            _ => {}
        }
        if self.snapshot == previous {
            return None;
        }
        self.snapshot.revision += 1;
        Some(self.snapshot.clone())
    }
    /// Whether a CLI line reports on the task of one of these workflows.
    pub fn owns(&self, v: &Value) -> bool {
        let task = v["task_id"].as_str().unwrap_or_default();
        v["type"] == "system"
            && !task.is_empty()
            && self.snapshot.runs.iter().any(|run| run.task_id == task)
    }
    /// Whether one of these workflows may still report.
    pub fn running(&self) -> bool {
        self.snapshot.runs.iter().any(|run| unfinished(&run.status))
    }
    /// The workflows that still ran ended with their CLI process.
    pub fn stop(&mut self) -> Option<Snapshot> {
        let mut stopped = false;
        for run in self
            .snapshot
            .runs
            .iter_mut()
            .filter(|run| unfinished(&run.status))
        {
            run.status = "cancelled".into();
            stopped = true;
        }
        if !stopped {
            return None;
        }
        self.snapshot.revision += 1;
        Some(self.snapshot.clone())
    }
}
fn unfinished(status: &str) -> bool {
    matches!(status, "pending" | "running" | "paused")
}
/// The phases and agents a line's `workflow_progress` reports, each replacing its earlier self.
/// Lines that only count the agents' tool calls (`workflow_agent_tool_calls`) carry none.
fn progress(run: &mut WorkflowRun, v: &Value) {
    for entry in v["workflow_progress"].as_array().into_iter().flatten() {
        let Some(index) = entry["index"].as_u64() else {
            continue;
        };
        if entry["type"] == "workflow_phase" {
            let phase = Phase {
                index,
                title: text(entry, "title"),
            };
            if let Some(old) = run.phases.iter_mut().find(|p| p.index == index) {
                *old = phase;
            } else {
                run.phases.push(phase);
            }
        } else if entry["type"] == "workflow_agent" {
            let agent = Agent {
                index,
                id: text(entry, "agentId"),
                label: text(entry, "label"),
                phase_index: entry["phaseIndex"].as_u64(),
                model: text(entry, "model"),
                status: agent_state(entry).into(),
                tokens: entry["tokens"].as_u64(),
                duration_ms: entry["durationMs"].as_u64(),
                result: text(entry, "resultPreview"),
            };
            if let Some(old) = run.agents.iter_mut().find(|a| a.index == index) {
                *old = agent;
            } else {
                run.agents.push(agent);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn native_launch_progress_and_completion_are_distinct() {
        let mut d = WorkflowDecoder::default();
        d.decode(&json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"call","name":"Workflow","input":{"script":"private script"}}]}}));
        d.decode(&json!({"type":"system","subtype":"task_started","task_id":"task","tool_use_id":"call","task_type":"local_workflow","workflow_name":"audit"}));
        let result = json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"call"}]},"tool_use_result":{"status":"async_launched","taskId":"task","runId":"wf_1","workflowName":"audit"}});
        assert_eq!(d.decode(&result).unwrap().runs[0].status, "running");
        let progress = json!({"type":"system","subtype":"task_progress","task_id":"task","workflow_progress":[{"type":"workflow_phase","index":1,"title":"Review"},{"type":"workflow_agent","index":1,"agentId":"agent","phaseIndex":1,"label":"Route","state":"done","resultPreview":"Checked","promptPreview":"private prompt","toolCalls":[{"input":"private arguments"}]}]});
        let snapshot = d.decode(&progress).unwrap();
        assert_eq!(snapshot.runs[0].agents[0].status, "complete");
        assert_eq!(snapshot.runs[0].status, "running");
        assert!(!serde_json::to_string(&snapshot)
            .unwrap()
            .contains("private"));
        assert!(d.decode(&progress).is_none());
        let done = d.decode(&json!({"type":"system","subtype":"task_notification","task_id":"task","status":"completed"})).unwrap();
        assert_eq!(done.runs[0].status, "complete");
        assert!(d.decode(&json!({"type":"system","subtype":"task_notification","task_id":"other","status":"failed"})).is_none());
    }
    /// The frames Claude Code 2.1.353 printed for a run of three agents on 2026-12-20, trimmed.
    #[test]
    fn agents_read_queued_at_work_and_ended_as_claude_code_reports_them() {
        let mut d = WorkflowDecoder::default();
        d.decode(&json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"call","name":"Workflow","input":{"script":"…"}}]}}));
        d.decode(&json!({"type":"system","subtype":"task_started","task_id":"wfivg8c9h","run_id":"0mxvbphhg-aad9faf3","tool_use_id":"call","description":"Three harmless agents","task_type":"local_workflow","workflow_name":"studio-state-probe"}));
        let agent = |index: u64, label: &str, extra: Value| {
            let mut entry = json!({"type":"workflow_agent","index":index,"label":label,"phaseIndex":1,"phaseTitle":"First","model":"claude-haiku-5-5","queuedAt":1797739543527u64,"promptPreview":"private prompt","lastProgressAt":1797739543528u64});
            for (key, value) in extra.as_object().unwrap() {
                entry[key] = value.clone();
            }
            entry
        };
        let frame = |agents: Vec<Value>| {
            let mut progress = vec![json!({"type":"workflow_phase","index":1,"title":"First"})];
            progress.extend(agents);
            json!({"type":"system","subtype":"task_progress","task_id":"wfivg8c9h","tool_use_id":"call","description":"First: Sleeper","usage":{"total_tokens":0,"tool_uses":0,"duration_ms":48},"workflow_progress":progress})
        };
        let started = json!({"agentId":"ad3c7cc54f53b61b6","state":"start","startedAt":1797739543528u64,"attempt":1});
        let first = d
            .decode(&frame(vec![
                agent(1, "Sleeper", started.clone()),
                agent(2, "Quick", json!({"state":"start"})),
            ]))
            .unwrap();
        let statuses = |s: &Snapshot| -> Vec<String> {
            s.runs[0].agents.iter().map(|a| a.status.clone()).collect()
        };
        assert_eq!(statuses(&first), ["running", "pending"]);
        let at_work = json!({"agentId":"ad3c7cc54f53b61b6","state":"progress","startedAt":1797739543528u64,"lastToolName":"Bash","lastToolSummary":"sleep 12 && echo SLEPT","tokens":22113,"toolCalls":1});
        let done = json!({"agentId":"ac9fd13a8baabe01d","state":"done","startedAt":1797739543528u64,"tokens":22073,"toolCalls":0,"durationMs":848,"resultPreview":"STATE_PROBE_B"});
        let failed = json!({"agentId":"a4c1","state":"error","startedAt":1797739543528u64,"error":"There's an issue with the selected model (claude-nonexistent-9).","tokens":0,"toolCalls":0,"durationMs":484});
        let later = d
            .decode(&frame(vec![
                agent(1, "Sleeper", at_work),
                agent(2, "Quick", done),
                agent(3, "BadModel", failed),
            ]))
            .unwrap();
        assert_eq!(statuses(&later), ["running", "complete", "error"]);
        assert_eq!(later.runs[0].agents[0].tokens, Some(22113));
        assert_eq!(later.runs[0].agents[1].result, "STATE_PROBE_B");
        let shown = serde_json::to_string(&later).unwrap();
        assert!(
            !shown.contains("sleep 12")
                && !shown.contains("private")
                && !shown.contains("nonexistent")
        );
        // Lines between frames count tool calls alone: the agents stay as they were.
        let counted = d
            .decode(&json!({"type":"system","subtype":"task_progress","task_id":"wfivg8c9h","tool_use_id":"call","description":"First: Sleeper","usage":{"total_tokens":44186,"tool_uses":1,"duration_ms":1696},"workflow_agent_tool_calls":[{"index":1,"toolCalls":2}]}))
            .unwrap();
        assert_eq!(statuses(&counted), ["running", "complete", "error"]);
        assert_eq!(counted.runs[0].tokens, Some(44186));
        d.decode(&json!({"type":"system","subtype":"task_updated","task_id":"wfivg8c9h","patch":{"status":"completed","end_time":1797739558411u64}}));
        let ended = d.decode(&json!({"type":"system","subtype":"task_notification","task_id":"wfivg8c9h","tool_use_id":"call","status":"completed","usage":{"total_tokens":66382,"tool_uses":1,"duration_ms":14890},"workflow_progress":[{"type":"workflow_phase","index":1,"title":"First"},agent(1, "Sleeper", json!({"agentId":"ad3c7cc54f53b61b6","state":"done","startedAt":1797739543528u64,"durationMs":14168,"resultPreview":"STATE_PROBE_A"}))]})).unwrap();
        assert_eq!(ended.runs[0].status, "complete");
        assert_eq!(statuses(&ended), ["complete", "complete", "error"]);
    }
    #[test]
    fn failed_launch_and_child_events_cannot_claim_success() {
        let mut d = WorkflowDecoder::default();
        let call = json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"x","name":"Workflow"}]}});
        let mut child = call.clone();
        child["parent_tool_use_id"] = json!("parent");
        assert!(d.decode(&child).is_none());
        d.decode(&call);
        let failed = d.decode(&json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"x"}]},"tool_use_result":{"status":"async_launched","error":"Syntax error private source"}})).unwrap();
        assert_eq!(failed.runs[0].status, "error");
        assert!(failed.runs[0].task_id.is_empty());
    }
}
