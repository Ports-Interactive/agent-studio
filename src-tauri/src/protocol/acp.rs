//! A Gemini chat's session over Antigravity's Agent Client Protocol (`providers::gemini_acp`):
//! its `session/update` notifications and the usage its `session/prompt` response reports.
use super::*;

#[derive(Default)]
pub(super) struct Acp {
    /// The message the answer last took text from.
    message: Option<String>,
    /// The text a tool call took the answer's place from, which stands as the answer when the
    /// turn ends without writing more, as print mode answered with its last step's text.
    closing: String,
    revision: u64,
    window: Option<u64>,
}

impl Decoder {
    /// A `session/update` of the reply's own session. Every message streams as a progress comment,
    /// as Claude's and Codex's do, and the text written since the last tool call is the answer
    /// (`text`), which a new call starts again.
    pub fn decode_acp(&mut self, update: &Value) -> Vec<RunEvent> {
        let mut events = vec![];
        let kind = update["sessionUpdate"].as_str().unwrap_or_default();
        let message = || {
            update["messageId"]
                .as_str()
                .filter(|id| !id.is_empty())
                .unwrap_or("message")
                .to_string()
        };
        match kind {
            "agent_message_chunk" => {
                let Some(chunk) = update["content"]["text"].as_str() else {
                    return events;
                };
                let id = message();
                if self.acp.message.as_ref() != Some(&id) && !self.text.is_empty() {
                    self.text.push_str("\n\n");
                }
                self.text.push_str(chunk);
                self.acp.message = Some(id.clone());
                events.extend(self.progress_event(format!("gemini:{id}"), chunk.into(), true));
            }
            "agent_thought_chunk" => {
                if let Some(chunk) = update["content"]["text"].as_str() {
                    let id = format!("gemini-thought:{}", message());
                    events.extend(self.reasoning.text(&id, chunk, true));
                }
            }
            "tool_call" | "tool_call_update" => {
                if kind == "tool_call" {
                    if !self.text.trim().is_empty() {
                        self.acp.closing = std::mem::take(&mut self.text);
                    }
                    self.text.clear();
                    self.acp.message = None;
                }
                events.extend(
                    self.tools
                        .acp(update)
                        .into_iter()
                        .map(|tool| RunEvent::Tool {
                            tool: Box::new(tool),
                        }),
                );
                // The plan Antigravity writes for review, as the reply's proposed plan.
                if let Some(proposed_plan) = self.proposed_plans.acp(update) {
                    events.push(RunEvent::ProposedPlan { proposed_plan });
                }
            }
            "usage_update" => {
                self.context_input = update["used"].as_u64().or(self.context_input);
                self.acp.window = update["size"].as_u64().or(self.acp.window);
                events.push(self.acp_usage(TokenUsage::default()));
            }
            // The agent's plan of steps, which the reply's Plan toggle shows as it moves.
            "plan" => {
                if let Some(plan) = self.plan.acp(update) {
                    events.push(RunEvent::Plan { plan });
                }
            }
            _ => {}
        }
        events
    }
    /// A Gemini chat's request stopped at the account's quota: the reply shows Antigravity's line
    /// (`usage_limit::gemini`) as the limit that stopped it, as Claude's and Codex's do.
    pub fn acp_limit(&mut self, text: String) -> Option<RunEvent> {
        self.limit_reached(text)
    }
    /// The reply's usage as its `session/prompt` response reports it. Antigravity counts input
    /// without the cached part and output with its thinking, as its print mode did.
    pub fn acp_result(&mut self, result: &Value) -> RunEvent {
        self.completed = true;
        if self.text.trim().is_empty() {
            self.text = std::mem::take(&mut self.acp.closing);
        }
        let usage = &result["usage"];
        self.acp_usage(TokenUsage {
            input: usage["inputTokens"].as_u64(),
            output: usage["outputTokens"].as_u64(),
            cached_input: usage["cachedReadTokens"].as_u64(),
            reasoning_output: usage["thoughtTokens"].as_u64(),
            ..Default::default()
        })
    }
    fn acp_usage(&mut self, counts: TokenUsage) -> RunEvent {
        self.acp.revision += 1;
        RunEvent::Usage {
            usage: TokenUsage {
                context_input: self.context_input,
                context_window: self.acp.window,
                model: self.model.clone(),
                scope: Some("reply".into()),
                revision: Some(self.acp.revision),
                ..counts
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn decode(d: &mut Decoder, update: Value) -> Vec<RunEvent> {
        d.decode_acp(&update)
    }

    #[test]
    fn text_before_a_call_is_a_comment_and_text_after_the_last_one_the_answer() {
        let mut d = Decoder::default();
        d.reported_model(Some("gemini-4-neon"));
        let mut events = decode(
            &mut d,
            json!({"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"Plan "},"messageId":"step-1"}),
        );
        events.extend(decode(
            &mut d,
            json!({"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"it."},"messageId":"step-1"}),
        ));
        assert!(
            matches!(&events[1], RunEvent::Reasoning { id, text, revision: 2, .. } if id == "gemini-thought:step-1" && text == "Plan it.")
        );
        decode(
            &mut d,
            json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Looking."},"messageId":"step-2"}),
        );
        assert_eq!(d.text, "Looking.");
        decode(
            &mut d,
            json!({"sessionUpdate":"tool_call","toolCallId":"c","name":"run_command","args":{"CommandLine":"dir"},"status":"in_progress","kind":"execute"}),
        );
        assert_eq!(d.text, "");
        let events = [
            json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Done "},"messageId":"step-4"}),
            json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"here."},"messageId":"step-4"}),
        ]
        .into_iter()
        .flat_map(|update| decode(&mut d, update))
        .collect::<Vec<_>>();
        assert!(
            matches!(&events[1], RunEvent::Progress { id, text, revision: 2 } if id == "gemini:step-4" && text == "Done here.")
        );
        assert_eq!(d.text, "Done here.");
        // A message straight after another adds to the answer.
        decode(
            &mut d,
            json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"More."},"messageId":"step-5"}),
        );
        assert_eq!(d.text, "Done here.\n\nMore.");
    }

    #[test]
    fn a_plan_update_is_the_replys_plan() {
        let mut d = Decoder::default();
        let events = decode(
            &mut d,
            json!({"sessionUpdate":"plan","entries":[{"content":"Read","priority":"high","status":"in_progress"},{"content":"Write","priority":"low","status":"pending"}]}),
        );
        assert!(
            matches!(&events[..], [RunEvent::Plan { plan }] if plan.steps.len() == 2 && plan.steps[0].status == "running" && plan.steps[1].title == "Write")
        );
    }
    #[test]
    fn context_comes_from_each_usage_update_and_counts_from_the_response() {
        let mut d = Decoder::default();
        d.reported_model(Some("gemini-4-hydrogen"));
        let events = decode(
            &mut d,
            json!({"sessionUpdate":"usage_update","used":12050,"size":1048576}),
        );
        let RunEvent::Usage { usage } = &events[0] else {
            panic!("usage")
        };
        assert_eq!(
            (usage.context_input, usage.context_window, usage.revision),
            (Some(12050), Some(1048576), Some(1))
        );
        assert_eq!(usage.model.as_deref(), Some("gemini-4-hydrogen"));
        assert_eq!(usage.scope.as_deref(), Some("reply"));
        let RunEvent::Usage { usage } = d.acp_result(&json!({"stopReason":"end_turn","usage":{"inputTokens":16979,"outputTokens":824,"cachedReadTokens":18417,"cachedWriteTokens":0,"thoughtTokens":386,"totalTokens":36220}})) else {
            panic!("usage")
        };
        assert_eq!(usage.input, Some(16979));
        assert_eq!(usage.cached_input, Some(18417));
        assert_eq!(usage.output, Some(824));
        assert_eq!(usage.reasoning_output, Some(386));
        assert_eq!(usage.context_input, Some(12050));
        assert_eq!(usage.context_window, Some(1048576));
        assert_eq!(usage.revision, Some(2));
        assert!(usage.cost_usd.is_none());
        assert!(d.completed);
    }
}
