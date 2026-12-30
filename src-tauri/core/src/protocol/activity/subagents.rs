//! Child-authored text is activity kept whole, never parent answer/reasoning/usage.
use super::*;
use std::{collections::HashSet, time::Duration};

/// How often a child's streamed text is sent on while it grows: every update carries the
/// sub-agents' whole record, which grows with everything they have written.
pub(super) const STREAMED_TEXT_EVERY: Duration = Duration::from_millis(250);

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(super) struct AgentMessage {
    id: String,
    text: String,
    complete: bool,
    /// How many of the child's own calls were recorded before this message began, which
    /// places it among them in the child's conversation.
    after: usize,
}

/// What the chat's user wrote to a sub-agent on its page while it worked, which that one reads at its
/// next step (`background_work::tells`).
#[derive(Clone, Debug, Serialize)]
pub struct Told {
    pub id: String,
    pub text: String,
    /// When it was written, by this computer's clock (RFC 3339).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// References to the image store, which the reply keeps too (`reply_record::apply`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<crate::providers::ChatImage>,
    /// How many of its own calls, and of its messages, were there as it read this. None while it waits,
    /// and for good where the sub-agent ended first.
    #[serde(skip_serializing_if = "Option::is_none")]
    after: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    said: Option<usize>,
}

impl Told {
    pub fn new(id: String, text: String, images: Vec<crate::providers::ChatImage>) -> Self {
        Self {
            id,
            text,
            at: crate::protocol::moment(None),
            images,
            after: None,
            said: None,
        }
    }
}

/// A sub-agent as what its user writes to it goes by.
pub struct SubAgent {
    pub name: String,
    /// The task of the sub-agent that started it, or none where the chat's own agent did.
    pub by: Option<String>,
    pub runs: bool,
}

impl PartialEq for Told {
    /// Its text and its images never change.
    fn eq(&self, other: &Self) -> bool {
        (&self.id, self.after, self.said) == (&other.id, other.after, other.said)
    }
}

fn identity(value: &Value) -> Option<&str> {
    value
        .as_str()
        .filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
}

/// A model a CLI reports a sub-agent runs, such as `claude-sonnet-5-5`; never the one Claude
/// Code names its own messages with, which ran no model.
pub(super) fn reported_model(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(clean)
        .filter(|model| !model.is_empty() && model != crate::protocol::usage_limit::SYNTHETIC_MODEL)
}

/// What the model of a sub-agent's parent read of its report, which stands in for the result
/// where the call carries no `tool_use_result`, as the calls a sub-agent makes do.
pub(super) enum HandBack {
    Report(String),
    /// Claude Code's placeholder for a report too large for that model, which reads it from a
    /// file instead (`<persisted-output>`, `<truncated-output>`), with a preview of its start.
    Placeholder,
}

/// The report inside what a parent's model read. Claude Code 2.1.348 puts its notes for the
/// model and a `[Subagent hand-back]` header line before the report, indents each of its lines
/// by two spaces, and names the agent and its usage after it at column zero; earlier versions
/// handed the report back as it was.
pub(super) fn handed_back(text: &str) -> HandBack {
    let start = text.trim_start();
    if start.starts_with("<persisted-output>") || start.starts_with("<truncated-output>") {
        return HandBack::Placeholder;
    }
    let mut lines = text.lines();
    if !lines.any(|line| line.starts_with("[Subagent hand-back]")) {
        return HandBack::Report(text.into());
    }
    let mut report = vec![];
    for line in lines {
        match line.strip_prefix("  ") {
            Some(line) => report.push(line),
            None if line.trim().is_empty() => report.push(""),
            None => break,
        }
    }
    HandBack::Report(report.join("\n").trim_matches('\n').into())
}

/// A sub-agent an earlier reply started, which a SendMessage call of this reply resumed. Claude
/// Code starts its task under that call, while the sub-agent's own lines answer the call that
/// started it, which this reply never saw: the first of them names that call.
pub(super) struct Resumed {
    /// The description it was started with, which Claude Code reports again.
    name: Option<String>,
    /// The summary of the message that resumed it; the message itself stays private.
    task: Option<String>,
}

impl AgentActivity {
    /// Every message a child writes is kept whole, however many it writes. A streamed one
    /// grows by its new text alone.
    fn message(&mut self, id: &str, text: &str, append: bool, complete: bool, after: usize) {
        let index = match self.messages.iter().position(|m| m.id == id) {
            Some(index) => index,
            None => {
                self.messages.push(AgentMessage {
                    id: id.into(),
                    text: String::new(),
                    complete: false,
                    after,
                });
                self.messages.len() - 1
            }
        };
        let message = &mut self.messages[index];
        if message.complete {
            return;
        }
        if !append {
            message.text.clear();
        }
        message.text.push_str(&clean(text));
        message.complete = complete;
    }
}

impl ToolDecoder {
    /// The calls a child has made so far, among those this reply recorded.
    fn child_calls(&self, agent: &str) -> usize {
        self.tools
            .iter()
            .filter(|t| t.parent_id.as_deref() == Some(agent))
            .count()
    }

    pub(super) fn claude_child_text(&mut self, v: &Value, out: &mut Vec<ToolActivity>) {
        let Some(parent) = identity(&v["parent_tool_use_id"]) else {
            return;
        };
        if v["type"] != "assistant" {
            return;
        }
        // Text comes before the calls of its own line, which are decoded after it.
        let calls = self.child_calls(parent);
        let mut group = self.group("claude");
        let Some(agent) = group.agents.iter_mut().find(|a| a.id == parent) else {
            return;
        };
        // Each of its messages names the model that wrote it.
        if let Some(model) = reported_model(&v["message"]["model"]) {
            agent.model = Some(model);
        }
        // Claude delivers individual completed blocks under the same API
        // message ID with distinct SDK UUIDs. Prefer the UUID so later blocks
        // survive; ignore partial echoes, tool inputs and thinking.
        let text = v["message"]["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let id = identity(&v["uuid"]).or_else(|| identity(&v["message"]["id"]));
        // A block seen before changes neither its messages nor its result.
        if !text.is_empty() && !id.is_some_and(|id| agent.messages.iter().any(|m| m.id == id)) {
            if let Some(id) = id {
                agent.message(id, &text, false, true, calls);
            }
            // Compatibility with CLI versions that omit message identities.
            agent.result = Some(clean(&text));
        }
        self.publish_group(group, out);
    }

    /// The record a sub-agent of this reply has, by the id of its task: the last of those that has it, for older
    /// CLIs went on with one under another call.
    fn agent_of(&self, group: &ToolActivity, task: &str) -> Option<String> {
        let named = |a: &&AgentActivity| a.agent_id.as_deref() == Some(task);
        let own = group.agents.iter().rfind(named).map(|a| a.id.clone());
        let started = || {
            let id = self.tasks.get(task)?;
            group.agents.iter().any(|a| &a.id == id).then(|| id.clone())
        };
        own.or_else(started)
    }

    /// Changes what the user wrote to the sub-agent whose record `of` finds, where this reply holds that one.
    fn told(
        &mut self,
        of: impl FnOnce(&Self, &ToolActivity) -> Option<String>,
        change: impl FnOnce(&mut AgentActivity, usize),
    ) -> Vec<ToolActivity> {
        let mut group = self.group("claude");
        let Some(id) = of(self, &group) else {
            return vec![];
        };
        let calls = self.child_calls(&id);
        if let Some(agent) = group.agents.iter_mut().find(|a| a.id == id) {
            change(agent, calls);
        }
        let mut out = vec![];
        self.publish_group(group, &mut out);
        out
    }

    /// The sub-agent of the task `task`, where this reply holds its record.
    pub fn sub_agent(&self, task: &str) -> Option<SubAgent> {
        let group = self.tools.iter().find(|t| t.id == "claude:agents")?;
        let id = self.agent_of(group, task)?;
        let agent = group.agents.iter().find(|a| a.id == id)?;
        // The one that started it is known by its call as this one is.
        let by = agent.parent_id.as_ref().map(|call| {
            let mut started = self.tasks.iter().filter(|(_, own)| *own == call);
            let named = group.agents.iter().find(|a| &a.id == call);
            let named = named.and_then(|a| a.agent_id.clone());
            named.or_else(|| started.next().map(|(task, _)| task.clone()))
        });
        Some(SubAgent {
            name: agent.name.clone(),
            by: by.flatten(),
            runs: agent.status == "running",
        })
    }

    /// Whether the sub-agent the user wrote `id` to has read that, or none where no record here has such words.
    pub fn has_read(&self, id: &str) -> Option<bool> {
        let group = self.tools.iter().find(|t| t.id == "claude:agents")?;
        let mut told = group.agents.iter().flat_map(|agent| &agent.told);
        Some(told.find(|told| told.id == id)?.after.is_some())
    }

    /// The chat's user wrote `told` to a sub-agent, which is to read it at its next step.
    pub fn tells(&mut self, task: &str, told: Told) -> Vec<ToolActivity> {
        let of = |own: &Self, group: &ToolActivity| own.agent_of(group, task);
        self.told(of, |agent, _| agent.told.push(told))
    }

    /// They took back what a sub-agent has not read, which the words' own id finds: one that went on under another
    /// call has two records.
    pub fn takes_back(&mut self, id: &str) -> Vec<ToolActivity> {
        let is_it = |own: &Told| own.id == id && own.after.is_none();
        let has = |agent: &&AgentActivity| agent.told.iter().any(is_it);
        let of = |_: &Self, group: &ToolActivity| Some(group.agents.iter().find(has)?.id.clone());
        self.told(of, |agent, _| agent.told.retain(|own| !is_it(own)))
    }

    /// A sub-agent reads what the user wrote now, after all it called and said until then.
    pub fn reads(&mut self, ids: &HashSet<&str>) -> Vec<ToolActivity> {
        let mut group = self.group("claude");
        let is_read = |own: &Told| ids.contains(&*own.id);
        let has = |agent: &&mut AgentActivity| agent.told.iter().any(is_read);
        for agent in group.agents.iter_mut().filter(has) {
            let (calls, said) = (self.child_calls(&agent.id), agent.messages.len());
            for told in agent.told.iter_mut().filter(|own| is_read(own)) {
                (told.after, told.said) = (Some(calls), Some(said));
            }
        }
        let mut out = vec![];
        self.publish_group(group, &mut out);
        out
    }

    /// What a hook of this app's, answered for a call of a sub-agent, tells of it: the
    /// reasoning effort its turn runs at, which Claude Code reports nowhere else, and its model.
    /// Each call it makes runs the hooks (`reservations::tools::hooks`), which name it by the
    /// id of its task.
    pub fn claude_hook_input(&mut self, value: &Value) -> Vec<ToolActivity> {
        let request = &value["request"];
        if value["type"] != "control_request" || request["subtype"] != "hook_callback" {
            return vec![];
        }
        let input = &request["input"];
        let Some(task) = identity(&input["agent_id"]) else {
            return vec![];
        };
        let effort = field(&input["effort"], "level").or_else(|| field(input, "effort"));
        let model = reported_model(&input["model"]);
        if effort.is_none() && model.is_none() {
            return vec![];
        }
        let mut group = self.group("claude");
        let id = self.agent_of(&group, task);
        let Some(agent) = id.and_then(|id| group.agents.iter_mut().find(|a| a.id == id)) else {
            return vec![];
        };
        if effort.is_some() {
            agent.reasoning = effort;
        }
        // Its own messages name its model already, without the context suffix ([1m]) a hook
        // adds.
        if agent.model.is_none() {
            agent.model = model;
        }
        let mut out = vec![];
        self.publish_group(group, &mut out);
        out
    }

    /// Notes a sub-agent this reply does not hold, whose task a SendMessage call started again.
    pub(super) fn claude_resume(&mut self, task: String, call: &ToolActivity, v: &Value) {
        // Claude Code names a sub-agent started without a description "(resumed)".
        let name = field(v, "description")
            .filter(|name| name != "(resumed)")
            .or_else(|| call.detail.clone());
        self.resumed.insert(
            task,
            Resumed {
                name,
                task: call.detail.clone(),
            },
        );
    }

    /// Gives a sub-agent this reply resumed a record of its own once its first line arrives,
    /// under the call that started it, which its lines answer, so that its calls, messages and
    /// outcome show with this reply. Its lines name it; a CLI that leaves them unnamed can only
    /// mean the one sub-agent resumed.
    pub(super) fn claude_resumed_child(&mut self, v: &Value, out: &mut Vec<ToolActivity>) {
        if self.resumed.is_empty() {
            return;
        }
        let Some(parent) = identity(&v["parent_tool_use_id"]) else {
            return;
        };
        let mut group = self.group("claude");
        if group.agents.iter().any(|a| a.id == parent) {
            return;
        }
        let task = match identity(&v["agent_id"]) {
            Some(agent) => self.resumed.contains_key(agent).then(|| agent.to_owned()),
            None if self.resumed.len() == 1 => self.resumed.keys().next().cloned(),
            None => None,
        };
        let Some((task, resumed)) = task.and_then(|task| self.resumed.remove_entry(&task)) else {
            return;
        };
        if let Some(agent) = Self::agent(&mut group, parent) {
            agent.agent_id = Some(task.clone());
            if let Some(name) = resumed.name {
                agent.name = name;
            }
            agent.task = resumed.task;
            // Its call returned while it works on, as a launch in the background does.
            agent.background = true;
        }
        self.tasks.insert(task, clean(parent));
        self.publish_group(group, out);
    }

    pub(super) fn codex_subagent(
        &mut self,
        v: &Value,
        root: &str,
        out: &mut Vec<ToolActivity>,
    ) -> bool {
        let p = &v["params"];
        let thread = p["threadId"].as_str().unwrap_or_default();
        let method = v["method"].as_str().unwrap_or_default();
        let item = &p["item"];
        if matches!(method, "item/started" | "item/completed") && item["type"] == "subAgentActivity"
        {
            let Some(id) = identity(&item["agentThreadId"]) else {
                return true;
            };
            if id == thread || id == root {
                return true;
            }
            let Some(kind) = item["kind"]
                .as_str()
                .filter(|k| matches!(*k, "started" | "interacted" | "completed" | "interrupted"))
            else {
                return true;
            };
            // A lifecycle item is sent both on start and completion. Observe it
            // once; a late duplicate must not revive a finished child.
            let key = format!("{thread}:{}:{kind}", identity(&item["id"]).unwrap_or(id));
            if !self.agent_lifecycle.insert(key) {
                return true;
            }
            let mut group = self.group("codex");
            if let Some(agent) = Self::agent(&mut group, id) {
                if let Some(name) = field(item, "agentPath") {
                    agent.name = name;
                }
                // What it runs, as Codex resolved it creating the sub-agent.
                if let Some(model) = reported_model(&item["model"]) {
                    agent.model = Some(model);
                }
                if let Some(effort) = field(item, "reasoningEffort") {
                    agent.reasoning = Some(effort);
                }
                // Interactions can come from siblings; only creation establishes ancestry.
                let creates = kind == "started" || thread == root;
                if agent.parent_id.is_none() && creates {
                    agent.parent_id = Some(thread.into());
                }
                match kind {
                    "interacted" => agent.status = "running".into(),
                    "started" if agent.status == "running" => {}
                    "completed" if !matches!(agent.status.as_str(), "error" | "cancelled") => {
                        agent.status = "complete".into()
                    }
                    "interrupted" => agent.status = "cancelled".into(),
                    _ => {}
                }
            }
            self.publish_group(group, out);
            if kind == "interacted" {
                self.codex_letter((thread != root).then_some(thread), item, id, out);
            }
            return true;
        }
        if thread == root {
            return false;
        }
        if method == "turn/started" {
            if let Some(turn) = identity(&p["turn"]["id"]) {
                if !self.agent_lifecycle.insert(format!("turn:{thread}:{turn}")) {
                    return true;
                }
                self.child_turns.insert(thread.into(), turn.into());
                let mut group = self.group("codex");
                if let Some(agent) = Self::agent(&mut group, thread) {
                    agent.status = "running".into();
                }
                self.publish_group(group, out);
            }
            return true;
        }
        let reported_turn = if method == "turn/completed" {
            &p["turn"]["id"]
        } else {
            &p["turnId"]
        };
        if let Some(bound) = self.child_turns.get(thread) {
            if identity(reported_turn) != Some(bound.as_str()) {
                return true;
            }
        }
        if method == "item/agentMessage/delta"
            || method == "turn/completed"
            || (method == "item/completed"
                && matches!(item["type"].as_str(), Some("agentMessage" | "userMessage")))
        {
            let calls = self.child_calls(thread);
            let mut group = self.group("codex");
            if let Some(agent) = Self::agent(&mut group, thread) {
                match method {
                    "turn/completed" => {
                        agent.status =
                            status(p["turn"]["status"].as_str().unwrap_or_default()).into()
                    }
                    "item/agentMessage/delta" if agent.status == "running" => {
                        if let (Some(id), Some(text)) =
                            (identity(&p["itemId"]), p["delta"].as_str())
                        {
                            agent.message(id, text, true, false, calls);
                        }
                    }
                    "item/completed" if item["type"] == "agentMessage" => {
                        if let Some(text) = field(item, "text") {
                            if let Some(id) = identity(&item["id"]) {
                                if agent.messages.iter().any(|m| m.id == id && m.complete) {
                                    return true;
                                }
                                agent.message(id, &text, false, true, calls);
                            }
                            agent.result = Some(text);
                        }
                    }
                    "item/completed" => {
                        let task = text_content(&item["content"]);
                        if !task.is_empty() {
                            agent.task = Some(task);
                        }
                    }
                    _ => {}
                }
            }
            if method == "item/agentMessage/delta" {
                self.publish_streamed_group(group, out);
            } else {
                self.publish_group(group, out);
            }
            return true;
        }
        false
    }

    /// The record of what an agent of Codex's wrote to the sub-agent `to`, as that of Claude Code's SendMessage has it:
    /// whom it went to, as Codex names it, and none of the words. `by` is the sub-agent that wrote it, or none for
    /// the chat's own agent.
    fn codex_letter(
        &mut self,
        by: Option<&str>,
        item: &Value,
        to: &str,
        out: &mut Vec<ToolActivity>,
    ) {
        let Some(id) = identity(&item["id"]) else {
            return;
        };
        let id = format!("codex:message:{id}");
        let mut letter = self
            .existing(&id)
            .unwrap_or_else(|| fresh(id, "tool", letters::TO_AGENT));
        letter.operation = Some("sendMessage".into());
        letter.status = "complete".into();
        letter.parent_id = by.map(Into::into);
        letter.to_agent = Some(to.into());
        letter.facts.clear();
        let named = field(item, "agentPath").unwrap_or_else(|| to.into());
        fact(&mut letter, "Sub-agent", named);
        self.publish(letter, out);
    }

    pub(super) fn claude_team_tool(
        &self,
        tool: &mut ToolActivity,
        name: &str,
        input: &Value,
    ) -> bool {
        match name {
            "SendMessage" => {
                tool.name = letters::TO_AGENT.into();
                tool.operation = Some("sendMessage".into());
                if let Some(target) = field(input, "to").or_else(|| field(input, "recipient")) {
                    fact(tool, "Recipient", target);
                }
                if let Some(summary) = field(input, "summary") {
                    tool.detail = Some(summary);
                }
                if let Some(kind) = input["type"].as_str().filter(|s| {
                    matches!(
                        *s,
                        "message"
                            | "broadcast"
                            | "shutdown_request"
                            | "shutdown_response"
                            | "plan_approval_request"
                            | "plan_approval_response"
                    )
                }) {
                    fact(tool, "Message type", kind);
                }
                // Its words are recorded once its answer says that they went to another session, as
                // those of `chat_message` are. What an agent writes to its own sub-agents stays out.
                tool.letter = letters::Letter::of(input);
            }
            "ListAgents" => {
                tool.name = "List agents".into();
                tool.operation = Some("listAgents".into());
                tool.detail = Some("Agent directory reported by Claude. Listed agents may belong to other sessions.".into());
            }
            _ => return false,
        }
        true
    }

    pub(super) fn claude_agent_list(tool: &mut ToolActivity, result: &Value) {
        // A directory is not evidence of a child relationship. Do not grant listed
        // sessions ownership of text, usage or tools in this reply.
        if let Some(agents) = result["agents"].as_array() {
            fact(tool, "Agents listed", agents.len());
            let names = agents
                .iter()
                .filter_map(|a| {
                    let name = field(a, "name")?;
                    let state = a["status"].as_str().map(status).unwrap_or("unknown");
                    Some(format!("{name} — {state}"))
                })
                .collect::<Vec<_>>();
            if !names.is_empty() {
                fact(tool, "Agents", names.join("\n"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn spawn(d: &mut ToolDecoder) {
        d.decode("claude", &json!({"type":"assistant","message":{"content":[
            {"type":"tool_use","id":"child","name":"Agent","input":{"description":"Reader","prompt":"Read fixture"}}
        ]}}));
    }

    #[test]
    fn claude_forwarded_blocks_keep_identity_text_only_and_parent_ownership() {
        let mut d = ToolDecoder::default();
        spawn(&mut d);
        for (uuid, text) in [
            ("first", "Inspecting"),
            ("second", "Found it"),
            ("first", "Inspecting"),
        ] {
            d.decode("claude", &json!({"type":"assistant","uuid":uuid,"parent_tool_use_id":"child",
                "message":{"id":"same-api-message","content":[{"type":"text","text":text},
                {"type":"thinking","thinking":"PRIVATE_THOUGHT","signature":"PRIVATE_SIGNATURE"},
                {"type":"tool_use","id":"read","name":"Read","input":{"file_path":"fixture.txt","text":"PRIVATE_INPUT"}}]}}));
        }
        let group = d.group("claude");
        assert_eq!(group.agents[0].messages.len(), 2);
        assert_eq!(group.agents[0].messages[1].text, "Found it");
        // Each block keeps its place among the child's calls: the first line's text came
        // before its own read, the second after it.
        assert_eq!(group.agents[0].messages[0].after, 0);
        assert_eq!(group.agents[0].messages[1].after, 1);
        assert_eq!(group.agents[0].result.as_deref(), Some("Found it"));
        assert_eq!(group.agents[0].status, "running");
        let unrelated = d.decode(
            "claude",
            &json!({"type":"assistant","uuid":"foreign","parent_tool_use_id":"other",
            "message":{"content":[{"type":"text","text":"PRIVATE_FOREIGN"}]}}),
        );
        assert!(unrelated.is_empty());
        d.decode("claude", &json!({"type":"user","parent_tool_use_id":"other",
            "message":{"content":[{"type":"tool_result","tool_use_id":"child","content":"PRIVATE_RESULT"}]}}));
        assert_eq!(d.group("claude").agents[0].status, "running");
        assert!(!serde_json::to_string(&d.tools).unwrap().contains("PRIVATE"));
    }

    /// The SendMessage call of a reply that resumes a sub-agent an earlier reply started, and the
    /// start of its task, as Claude Code 2.1.301 reports them.
    fn resume(d: &mut ToolDecoder, description: &str) {
        d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"resume","name":"SendMessage",
            "input":{"to":"a1","summary":"Second pass","message":"PRIVATE_MESSAGE","type":"message"}}]}}));
        d.decode(
            "claude",
            &json!({"type":"system","subtype":"task_started","task_id":"a1","tool_use_id":"resume",
            "task_type":"local_agent","description":description,"prompt":"PRIVATE_MESSAGE"}),
        );
        d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"resume","content":"Resuming agent a1"}]},
            "tool_use_result":{"success":true,"message":"Resuming agent a1","resumedAgentId":"a1","revivedAgentId":"a1"}}));
    }

    #[test]
    fn a_sub_agent_a_later_reply_resumes_runs_again_with_that_reply() {
        // Its task starts and ends under the SendMessage call, while its lines, which name it,
        // answer the Agent call of the earlier reply, which this one never saw.
        let mut d = ToolDecoder::default();
        resume(&mut d, "Builder");
        assert!(d.group("claude").agents.is_empty());
        // The lines of a sub-agent nobody resumed here find no record.
        let foreign = json!({"type":"assistant","uuid":"foreign","parent_tool_use_id":"elsewhere","agent_id":"a9",
            "message":{"content":[{"type":"text","text":"PRIVATE_FOREIGN"}]}});
        assert!(d.decode("claude", &foreign).is_empty());
        let started = d.decode(
            "claude",
            &json!({"type":"assistant","uuid":"m1","parent_tool_use_id":"launch","agent_id":"a1",
            "message":{"content":[{"type":"text","text":"Starting the second pass"},
            {"type":"tool_use","id":"read","name":"Read","input":{"file_path":"notes.txt"}}]}}),
        );
        assert!(started
            .iter()
            .any(|tool| tool.id == "claude:read" && tool.parent_id.as_deref() == Some("launch")));
        let group = d.group("claude");
        let agent = &group.agents[0];
        assert_eq!(group.agents.len(), 1);
        assert_eq!(
            (
                agent.id.as_str(),
                agent.agent_id.as_deref(),
                agent.name.as_str()
            ),
            ("launch", Some("a1"), "Builder")
        );
        assert_eq!(agent.task.as_deref(), Some("Second pass"));
        assert_eq!(agent.status, "running");
        assert!(agent.background);
        assert_eq!(agent.messages[0].text, "Starting the second pass");
        // A reply that hands its process over keeps the sub-agent's lines.
        assert!(d.owns_claude_line(
            &json!({"type":"user","parent_tool_use_id":"launch","agent_id":"a1"})
        ));
        assert!(d.owns_claude_line(
            &json!({"type":"system","subtype":"task_notification","task_id":"a1"})
        ));
        d.decode("claude", &json!({"type":"system","subtype":"task_notification","task_id":"a1","tool_use_id":"resume",
            "status":"completed","summary":"Second pass done"}));
        let group = d.group("claude");
        assert_eq!(group.agents[0].status, "complete");
        assert_eq!(group.agents[0].result.as_deref(), Some("Second pass done"));
        assert_eq!(group.status, "complete");
        assert!(!serde_json::to_string(&d.tools).unwrap().contains("PRIVATE"));
        // Sent again, it runs again in the same record.
        d.decode(
            "claude",
            &json!({"type":"system","subtype":"task_started","task_id":"a1","tool_use_id":"again",
            "task_type":"local_agent","description":"Builder"}),
        );
        assert_eq!(d.group("claude").agents.len(), 1);
        assert_eq!(d.group("claude").agents[0].status, "running");
    }

    #[test]
    fn a_resumed_sub_agent_whose_lines_name_nobody_is_the_one_resumed() {
        let mut d = ToolDecoder::default();
        resume(&mut d, "(resumed)");
        d.decode(
            "claude",
            &json!({"type":"assistant","uuid":"m1","parent_tool_use_id":"launch",
            "message":{"content":[{"type":"text","text":"Working"}]}}),
        );
        let group = d.group("claude");
        assert_eq!(group.agents[0].id, "launch");
        // Without a description of its own, the summary of the message that resumed it names it.
        assert_eq!(group.agents[0].name, "Second pass");
    }

    #[test]
    fn codex_lifecycle_messages_nested_children_and_stale_events() {
        let mut d = ToolDecoder::default();
        let start = json!({"method":"item/started","params":{"threadId":"root","item":{
            "id":"spawn","type":"subAgentActivity","kind":"started","agentThreadId":"child","agentPath":"/root/reader"}}});
        d.codex_server(&start, "root");
        d.codex_server(
            &json!({"method":"turn/started","params":{"threadId":"child","turn":{"id":"turn"}}}),
            "root",
        );
        let delta = json!({"method":"item/agentMessage/delta","params":{"threadId":"child","turnId":"turn","itemId":"m","delta":"Partial"}});
        d.codex_server(&delta, "root");
        assert!(!d.group("codex").agents[0].messages[0].complete);
        d.codex_server(&json!({"method":"item/completed","params":{"threadId":"child","turnId":"turn","item":{"id":"m","type":"agentMessage","text":"Authoritative"}}}), "root");
        d.codex_server(&delta, "root");
        d.codex_server(&json!({"method":"turn/completed","params":{"threadId":"child","turn":{"id":"turn","status":"failed"}}}), "root");
        let mut duplicate = start.clone();
        duplicate["method"] = json!("item/completed");
        assert!(d.codex_server(&duplicate, "root").is_empty());
        assert_eq!(d.group("codex").agents[0].status, "error");
        assert!(d.codex_server(&json!({"method":"turn/started","params":{"threadId":"child","turn":{"id":"turn"}}}), "root").is_empty());
        assert_eq!(d.group("codex").agents[0].status, "error");
        assert_eq!(d.group("codex").agents[0].messages[0].text, "Authoritative");
        let mut stale = delta.clone();
        stale["params"]["turnId"] = json!("old");
        assert!(d.codex_server(&stale, "root").is_empty());
        stale["params"]["threadId"] = json!("foreign");
        assert!(d.codex_server(&stale, "root").is_empty());
        let mut nested = start;
        nested["params"]["threadId"] = json!("child");
        nested["params"]["item"]["id"] = json!("nested");
        nested["params"]["item"]["agentThreadId"] = json!("grandchild");
        nested["params"]["item"]["agentPath"] = json!("/root/reader/checker");
        d.codex_server(&nested, "root");
        assert_eq!(
            d.group("codex").agents[1].parent_id.as_deref(),
            Some("child")
        );
        // What one writes to another is a record of its own, of whom it went to and by whom.
        let writes = |by: &str, id: &str, kind: &str| {
            json!({"method":"item/started","params":{"threadId":by,"item":{
            "id":id,"type":"subAgentActivity","kind":kind,"agentThreadId":"grandchild","agentPath":"/root/reader/checker"}}})
        };
        for (by, id, of) in [("root", "asks", None), ("child", "asks-too", Some("child"))] {
            let told = d.codex_server(&writes(by, id, "interacted"), "root");
            let letter = told.last().unwrap();
            let named = letter.facts.iter().map(|f| (&*f.label, &*f.value));
            assert_eq!(
                named.collect::<Vec<_>>(),
                [("Sub-agent", "/root/reader/checker")]
            );
            let stands = (letter.operation.as_deref(), &*letter.status);
            assert_eq!(stands, (Some("sendMessage"), "complete"));
            assert_eq!(letter.parent_id.as_deref(), of);
            assert_eq!(letter.to_agent.as_deref(), Some("grandchild"));
            let mut again = writes(by, id, "interacted");
            again["method"] = json!("item/completed");
            assert!(d.codex_server(&again, "root").is_empty());
        }
        let ended = d.codex_server(&writes("root", "ends", "completed"), "root");
        assert!(ended.iter().all(|own| own.operation.is_none()));
    }

    /// One that a reply before started is heard of here as somebody writes to it. A sibling that does so did not
    /// start it, and the chat's own agent has it in any case.
    #[test]
    fn whoever_writes_to_a_codex_sub_agent_is_not_the_one_that_started_it() {
        let mut d = ToolDecoder::default();
        let mut tells = |by: &str, id: &str, kind: &str, of: &str| {
            let item = json!({"id":id,"type":"subAgentActivity","kind":kind,"agentThreadId":of,
                "agentPath":format!("/root/{of}")});
            let line = json!({"method":"item/started","params":{"threadId":by,"item":item}});
            d.codex_server(&line, "root");
            let agents = d.group("codex").agents;
            let own = agents.into_iter().find(|own| own.id == of);
            own.unwrap().parent_id
        };
        let woken = tells("root", "wakes", "interacted", "sibling");
        assert_eq!(woken.as_deref(), Some("root"));
        assert_eq!(tells("sibling", "asks", "interacted", "reader"), None);
        assert_eq!(
            tells("root", "asks-too", "interacted", "reader").as_deref(),
            Some("root")
        );
        assert_eq!(
            tells("sibling", "starts", "started", "checker").as_deref(),
            Some("sibling")
        );
    }

    #[test]
    fn codex_child_messages_keep_their_place_among_the_childs_calls() {
        let mut d = ToolDecoder::default();
        d.codex_server(&json!({"method":"item/started","params":{"threadId":"root","item":{
            "id":"spawn","type":"subAgentActivity","kind":"started","agentThreadId":"child","agentPath":"/root/reader"}}}), "root");
        d.codex_server(
            &json!({"method":"turn/started","params":{"threadId":"child","turn":{"id":"turn"}}}),
            "root",
        );
        let message = |id: &str| json!({"method":"item/agentMessage/delta","params":{"threadId":"child","turnId":"turn","itemId":id,"delta":"Text"}});
        d.codex_server(&message("before"), "root");
        let command = d.codex_server(
            &json!({"method":"item/started","params":{"threadId":"child","turnId":"turn","item":{
            "id":"list","type":"commandExecution","command":"ls","status":"inProgress"}}}),
            "root",
        );
        assert_eq!(command[0].parent_id.as_deref(), Some("child"));
        d.codex_server(&message("after"), "root");
        // The root thread's own calls never count for the child.
        d.codex_server(&json!({"method":"item/started","params":{"threadId":"root","turnId":"root-turn","item":{
            "id":"root-list","type":"commandExecution","command":"ls","status":"inProgress"}}}), "root");
        d.codex_server(&message("later"), "root");
        let group = d.group("codex");
        let places = group.agents[0]
            .messages
            .iter()
            .map(|m| (m.id.as_str(), m.after))
            .collect::<Vec<_>>();
        assert_eq!(places, [("before", 0), ("after", 1), ("later", 1)]);
    }

    #[test]
    fn child_messages_are_kept_whole_however_many_and_long() {
        let mut group = fresh("agents".into(), "agent", "Sub-agents");
        let agent = ToolDecoder::agent(&mut group, "child").unwrap();
        for i in 0..40 {
            agent.message(&i.to_string(), &"😀".repeat(5000), false, false, i);
        }
        assert_eq!(agent.messages.len(), 40);
        assert!(agent
            .messages
            .iter()
            .all(|m| m.text.chars().count() == 5000));
        // A streamed message grows by each delta, without control characters.
        for _ in 0..3 {
            agent.message("39", "more\u{7}", true, false, 99);
        }
        assert!(agent.messages[39].text.ends_with("moremoremore"));
        agent.message("0", "Final", false, true, 3);
        // A message keeps the place it began at, and a completed one no longer changes.
        assert_eq!(agent.messages[0].after, 0);
        assert_eq!(agent.messages[0].text, "Final");
        agent.message("0", "Late echo", false, false, 5);
        assert_eq!(agent.messages[0].text, "Final");
    }

    #[test]
    fn streamed_child_text_goes_out_a_few_times_a_second_and_nothing_is_lost() {
        let mut d = ToolDecoder::default();
        d.codex_server(&json!({"method":"item/started","params":{"threadId":"root","item":{
            "id":"spawn","type":"subAgentActivity","kind":"started","agentThreadId":"child","agentPath":"/root/reader"}}}), "root");
        d.codex_server(
            &json!({"method":"turn/started","params":{"threadId":"child","turn":{"id":"turn"}}}),
            "root",
        );
        let delta = |text: &str| json!({"method":"item/agentMessage/delta","params":{"threadId":"child","turnId":"turn","itemId":"m1","delta":text}});
        let text = |events: &[ToolActivity]| events[0].agents[0].messages[0].text.clone();
        // The first delta after the group last went out is sent; the next ones wait.
        d.group_sent.clear();
        assert_eq!(text(&d.codex_server(&delta("One "), "root")), "One ");
        for word in ["two ", "three "] {
            assert!(d.codex_server(&delta(word), "root").is_empty());
        }
        // The held text goes out with the next tick, or the next delta once it is due.
        let ticked = d.tick();
        assert_eq!(text(&ticked), "One two three ");
        assert!(d.tick().is_empty());
        assert!(d.codex_server(&delta("four"), "root").is_empty());
        d.group_sent
            .values_mut()
            .for_each(|at| *at -= STREAMED_TEXT_EVERY);
        assert_eq!(
            text(&d.codex_server(&delta(" five"), "root")),
            "One two three four five"
        );
        // Its completion goes out at once, whole.
        assert!(d.codex_server(&delta(" six"), "root").is_empty());
        let done = d.codex_server(&json!({"method":"item/completed","params":{"threadId":"child","turnId":"turn","item":{"id":"m1","type":"agentMessage","text":"One two three four five six"}}}), "root");
        assert_eq!(
            done[0].agents[0].messages[0].text,
            "One two three four five six"
        );
        assert!(done[0].agents[0].messages[0].complete);
        assert!(d.tick().is_empty());
    }

    #[test]
    fn claude_team_tools_expose_only_safe_metadata_and_never_adopt_directory_agents() {
        let mut d = ToolDecoder::default();
        for (id, name, input) in [
            (
                "send",
                "SendMessage",
                json!({"to":"reader","summary":"Review completed","message":"PRIVATE_BODY"}),
            ),
            ("list", "ListAgents", json!({})),
        ] {
            d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":id,"name":name,"input":input}]}}));
        }
        d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"list","content":"PRIVATE_RAW"}]},
            "tool_use_result":{"agents":[{"id":"foreign","name":"Reader","status":"running","prompt":"PRIVATE_PROMPT","path":"PRIVATE_PATH"}]}}));
        assert_eq!(d.tools[0].operation.as_deref(), Some("sendMessage"));
        assert_eq!(d.tools[0].detail.as_deref(), Some("Review completed"));
        assert!(d.tools[0]
            .facts
            .iter()
            .any(|f| f.label == "Recipient" && f.value == "reader"));
        assert!(d.tools[1]
            .facts
            .iter()
            .any(|f| f.label == "Agents listed" && f.value == "1"));
        assert!(d.group("claude").agents.is_empty());
        assert!(!serde_json::to_string(&d.tools).unwrap().contains("PRIVATE"));
    }

    /// A hook this app answers for a call, as Claude Code 2.1.348 asks it: a sub-agent's names
    /// the sub-agent by its task, with the effort and the model its turn runs at.
    fn hook(agent: Option<&str>, effort: Value, model: &str) -> Value {
        let mut input = json!({"hook_event_name":"PostToolUse","tool_name":"Bash","effort":effort,
            "model":model,"context_window":{"context_window_size":1000000}});
        if let Some(agent) = agent {
            input["agent_id"] = json!(agent);
            input["agent_type"] = json!("general-purpose");
        }
        json!({"type":"control_request","request_id":"hook-1","request":{"subtype":"hook_callback",
            "callback_id":"studio-pc-messages","input":input,"tool_use_id":"toolu_1"}})
    }

    fn runs(d: &ToolDecoder, provider: &str) -> (Option<String>, Option<String>) {
        let agent = d.group(provider).agents[0].clone();
        (agent.model, agent.reasoning)
    }

    #[test]
    fn a_claude_sub_agent_shows_the_model_it_runs_and_the_effort_its_calls_report() {
        let mut d = ToolDecoder::default();
        let call = json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"child","name":"Agent",
            "input":{"description":"Reader","prompt":"Read","model":"haiku","effort":"max"}}]}});
        d.decode("claude", &call);
        // Until it reports its own, the effort its call asked for stands, and no model ran yet.
        assert_eq!(runs(&d, "claude"), (None, Some("max".into())));
        d.decode(
            "claude",
            &json!({"type":"system","subtype":"task_started","task_id":"a1","tool_use_id":"child",
            "task_type":"local_agent","description":"Reader"}),
        );
        // Each of its messages names its model, but Claude Code's own messages ran none.
        d.decode(
            "claude",
            &json!({"type":"assistant","uuid":"m0","parent_tool_use_id":"child","agent_id":"a1",
            "message":{"model":"<synthetic>","content":[{"type":"text","text":"Limit"}]}}),
        );
        assert_eq!(runs(&d, "claude").0, None);
        d.decode("claude", &json!({"type":"assistant","uuid":"m1","parent_tool_use_id":"child","agent_id":"a1",
            "message":{"model":"claude-haiku-5-5","content":[{"type":"tool_use","id":"run","name":"Bash","input":{"command":"ls"}}]}}));
        assert_eq!(runs(&d, "claude").0.as_deref(), Some("claude-haiku-5-5"));
        // The hooks of its calls, which its task names, tell the effort it runs at.
        let told = d.claude_hook_input(&hook(
            Some("a1"),
            json!({"level":"high"}),
            "claude-haiku-5-5[1m]",
        ));
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].agents[0].reasoning.as_deref(), Some("high"));
        // Its messages named its model already, without the context suffix a hook adds.
        assert_eq!(told[0].agents[0].model.as_deref(), Some("claude-haiku-5-5"));
        // The same report changes nothing, nor does the call's request seen once more.
        assert!(d
            .claude_hook_input(&hook(
                Some("a1"),
                json!({"level":"high"}),
                "claude-haiku-5-5"
            ))
            .is_empty());
        d.decode("claude", &call);
        assert_eq!(
            runs(&d, "claude"),
            (Some("claude-haiku-5-5".into()), Some("high".into()))
        );
        // The chat's own agent, an agent this reply does not hold and other requests tell
        // nothing about it.
        for other in [
            hook(None, json!({"level":"low"}), "claude-opus-5-5"),
            hook(Some("elsewhere"), json!({"level":"low"}), "claude-opus-5-5"),
            json!({"type":"control_request","request_id":"tool-1","request":{"subtype":"can_use_tool",
                "input":{"agent_id":"a1","effort":{"level":"low"}}}}),
        ] {
            assert!(d.claude_hook_input(&other).is_empty());
        }
        assert_eq!(runs(&d, "claude").1.as_deref(), Some("high"));
    }

    #[test]
    fn a_claude_sub_agent_launched_in_the_background_names_its_model_as_it_launches() {
        let mut d = ToolDecoder::default();
        d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"launch","name":"Agent",
            "input":{"description":"Builder","prompt":"Build","run_in_background":true}}]}}));
        d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"launch","content":"Launched"}]},
            "tool_use_result":{"isAsync":true,"status":"async_launched","agentId":"a1","resolvedModel":"claude-sonnet-5-5"}}));
        assert_eq!(runs(&d, "claude"), (Some("claude-sonnet-5-5".into()), None));
        // Its launch named its task, which its hooks name: an effort of an older form is a word.
        let told = d.claude_hook_input(&hook(Some("a1"), json!("medium"), "claude-sonnet-5-5"));
        assert_eq!(told[0].agents[0].reasoning.as_deref(), Some("medium"));
        // A hook without either tells nothing.
        assert!(d
            .claude_hook_input(&hook(Some("a1"), Value::Null, ""))
            .is_empty());
    }

    #[test]
    fn a_codex_sub_agent_shows_the_model_and_effort_codex_resolved_for_it() {
        let mut d = ToolDecoder::default();
        let spawn = |method: &str, status: &str| {
            json!({"method":method,"params":{"threadId":"root","item":{
            "id":"spawn","type":"collabAgentToolCall","tool":"spawnAgent","status":status,"senderThreadId":"root",
            "receiverThreadIds":["child"],"prompt":"Read","model":"gpt-5.5","reasoningEffort":"low","agentsStates":{}}}})
        };
        d.codex_server(&spawn("item/started", "inProgress"), "root");
        // What the call asked for, until Codex reports what it resolved.
        assert_eq!(
            runs(&d, "codex"),
            (Some("gpt-5.5".into()), Some("low".into()))
        );
        let activity = |id: &str, kind: &str, model: Value, effort: Value| {
            json!({"method":"item/started","params":{"threadId":"root","item":{
            "id":id,"type":"subAgentActivity","kind":kind,"agentThreadId":"child","agentPath":"/root/reader","model":model,"reasoningEffort":effort}}})
        };
        d.codex_server(
            &activity("created", "started", json!("gpt-5.6-sol"), json!("medium")),
            "root",
        );
        let resolved = (Some("gpt-5.6-sol".into()), Some("medium".into()));
        assert_eq!(runs(&d, "codex"), resolved);
        // Neither the call's completion nor a lifecycle item without them takes them back.
        d.codex_server(&spawn("item/completed", "completed"), "root");
        d.codex_server(
            &activity("ended", "completed", Value::Null, Value::Null),
            "root",
        );
        assert_eq!(runs(&d, "codex"), resolved);
    }

    /// A sub-agent that the reply's sub-agent started, whose last message is `report`, and the
    /// result of its call as Claude Code 2.1.348 reports it: the calls a sub-agent makes carry
    /// no `tool_use_result`, so only what their model read, `read`.
    fn nested(d: &mut ToolDecoder, id: &str, report: &str, read: &str) -> AgentActivity {
        d.decode("claude", &json!({"type":"assistant","uuid":format!("{id}-call"),"parent_tool_use_id":"child",
            "message":{"content":[{"type":"tool_use","id":id,"name":"Agent","input":{"description":id,"prompt":"Look"}}]}}));
        d.decode(
            "claude",
            &json!({"type":"assistant","uuid":format!("{id}-report"),"parent_tool_use_id":id,
            "message":{"model":"claude-sonnet-5-5","content":[{"type":"text","text":report}]}}),
        );
        d.decode(
            "claude",
            &json!({"type":"user","parent_tool_use_id":"child","message":{"content":[
            {"type":"tool_result","tool_use_id":id,"content":[{"type":"text","text":read}]}]}}),
        );
        let agent = d.group("claude").agents.into_iter().find(|a| a.id == id);
        agent.unwrap()
    }

    #[test]
    fn a_sub_agent_another_started_shows_its_report_rather_than_what_its_parent_read() {
        let mut d = ToolDecoder::default();
        spawn(&mut d);
        // Notes for the model and a header, then each line of the report indented, an empty
        // one too, then the agent and its usage at column zero.
        let report = "## Found\n\n- one\n    - nested\n\n```\ncode\n```";
        let indented = report
            .lines()
            .enumerate()
            .map(|(n, line)| match n {
                1 => String::new(),
                _ => format!("  {line}"),
            })
            .collect::<Vec<_>>()
            .join("\n");
        let framed = format!(
            "  <tools-used-before-summary>Read</tools-used-before-summary>\n  \n[Subagent hand-back] The text below is the final report of a subagent this session delegated to. The report follows:\n{indented}\nagentId: a2 (use SendMessage with to: 'a2', summary: '<5-10 word recap>' to continue this agent)\n<usage>subagent_tokens: 100\ntool_uses: 1\nduration_ms: 900</usage>"
        );
        let framed = nested(&mut d, "framed", report, &framed);
        assert_eq!(framed.status, "complete");
        assert_eq!(framed.result.as_deref(), Some(report));
        // A report too large for that model is a file it reads, which its record does not
        // need: the report is its own last message.
        let large = "Every test vector, in full.";
        let placeholder = "<persisted-output>\nOutput too large (60.9KB). Full output saved to: C:\\profile\\tool-results\\toolu_large.json\n\nPreview (first 2KB):\n[\n  {\n    \"type\": \"text\",\n    \"text\": \"[Subagent hand-back] The text below is the final report of a subagent\n...\n</persisted-output>";
        let large_agent = nested(&mut d, "large", large, placeholder);
        assert_eq!(large_agent.result.as_deref(), Some(large));
        // Claude Code before the frame handed a report back as it was.
        let plain = nested(&mut d, "plain", "Done", "Done, in its own words.");
        assert_eq!(plain.result.as_deref(), Some("Done, in its own words."));
        // The reply's own sub-agent keeps its result as its call's structured result names it.
        d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"child",
            "content":[{"type":"text","text":"[Subagent hand-back] The report follows:\n  Read it"}]}]},
            "tool_use_result":{"status":"completed","content":[{"type":"text","text":"Read it"}]}}));
        let outer = d
            .group("claude")
            .agents
            .into_iter()
            .find(|a| a.id == "child");
        assert_eq!(outer.unwrap().result.as_deref(), Some("Read it"));
    }
}
