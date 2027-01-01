use serde::Serialize;
use serde_json::Value;
mod acp;
pub(crate) mod activity;
pub mod compact_window;
pub mod compaction;
pub mod file_changes;
pub(crate) mod hooks;
pub mod plan;
pub mod prompt_cache;
pub mod proposed_plan;
mod reasoning;
#[cfg(test)]
mod reasoning_tests;
pub mod time_spent;
pub mod usage_limit;
pub(crate) mod workflow;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsage {
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cached_input: Option<u64>,
    pub reasoning_output: Option<u64>,
    pub context_input: Option<u64>,
    pub context_window: Option<u64>,
    /// The window Claude Code counts this model's context against, lower than the model's own
    /// since Claude Code 2.1.334 (`compact_window`), and the context it compacts at by itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compact_window: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compact_at: Option<u64>,
    /// Claude: when the reply's latest request of its own began and how long the provider keeps
    /// the conversation's prompt cache from then (`prompt_cache`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache: Option<prompt_cache::PromptCache>,
    pub cost_usd: Option<f64>,
    /// Claude: the running total `cost_usd` was counted from, where it is known. Without it the
    /// cost may hold what the session had cost before this reply's CLI (`follow_cost`), which the
    /// window works out (src/lib/claude-costs.ts).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_from: Option<f64>,
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_credits: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_cost_usd: Option<f64>,
    /// Codex: what the reply itself used, where the counts above are its thread's running
    /// totals and `session_credits` the thread's credits so far (`providers::codex_usage`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub own: Option<OwnTokens>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_credits: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnTokens {
    pub input: u64,
    pub output: u64,
    pub cached_input: u64,
    pub reasoning_output: u64,
}
fn input_with_cache(v: &Value) -> Option<u64> {
    Some(
        v["input_tokens"].as_u64()?
            + v["cache_read_input_tokens"].as_u64().unwrap_or(0)
            + v["cache_creation_input_tokens"].as_u64().unwrap_or(0),
    )
}
/// A Claude result's running cost total.
fn cost_total(result: &Value) -> Option<f64> {
    result["total_cost_usd"]
        .as_f64()
        .filter(|cost| cost.is_finite() && *cost >= 0.0)
}
/// What a Claude CLI spent since its result before this one, or since it started. Older CLIs and
/// some failed results do not say.
fn cost_since_last_result(result: &Value) -> Option<f64> {
    result["model_usage_since_last_result"]
        .as_object()?
        .values()
        .map(|model| model["costUSD"].as_f64().filter(|cost| cost.is_finite()))
        .sum()
}
/// Follow a Claude CLI's running cost total through one of its results. The CLI saves its total
/// in the session's transcript as it exits, and the next one to resume or fork that session goes
/// on from there, so `last` is unknown in such a process until a result says how much of its
/// total is the CLI's own. That result's answer is what the total began at.
pub fn follow_cost(last: &mut Option<f64>, result: &Value) -> Option<f64> {
    let total = cost_total(result)?;
    let failed = result["is_error"] == true;
    let began = match *last {
        // A failed result can carry a zeroed total; it never lowers the last one.
        Some(last) if failed && total < last => return None,
        Some(_) => None,
        None => match cost_since_last_result(result) {
            Some(own) => Some((total - own).max(0.0)),
            None if failed => return None,
            None => None,
        },
    };
    *last = Some(total);
    began
}
/// The chats a reply waits for, by their ids: none once it waits for none. The later `revision` of it holds.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Awaits {
    pub revision: u64,
    pub chats: Vec<String>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum RunEvent {
    SkillsChanged,
    Compaction {
        compaction: compaction::Compaction,
    },
    Steering {
        steering: crate::providers::steering::Receipt,
        /// When this computer confirmed the input, which dates its place in the reply. Beside
        /// the receipt, whose shape earlier releases validate strictly.
        #[serde(skip_serializing_if = "Option::is_none")]
        at: Option<String>,
        /// The images the message carried, as the reply keeps them: references to the image store.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        images: Vec<crate::providers::ChatImage>,
        /// The sub-agent it is about, where its user wrote it on that one's page.
        #[serde(skip_serializing_if = "Option::is_none")]
        about: Option<crate::providers::about::About>,
    },
    AccountUsage {
        #[serde(rename = "accountUsage")]
        account_usage: crate::spend::Observation,
    },
    FileChanges {
        #[serde(rename = "fileChanges")]
        file_changes: file_changes::Snapshot,
    },
    Question {
        question: crate::providers::questions::Request,
        /// The call whose draft this recorded question replaces.
        #[serde(skip_serializing_if = "Option::is_none")]
        draft: Option<String>,
    },
    /// A question Claude is still writing, shown until its request is recorded.
    QuestionDraft {
        #[serde(rename = "questionDraft")]
        question_draft: crate::providers::questions::Draft,
    },
    Elicitation {
        elicitation: crate::providers::elicitation::Receipt,
    },
    Visualization {
        visualization: crate::providers::visualize::Visualization,
    },
    /// A page this reply showed with its show_artifact tool, at its latest revision.
    Artifact {
        artifact: crate::providers::artifact_tool::ArtifactRecord,
    },
    /// A claude.ai artifact this reply published, wrote to or opened, at its latest revision;
    /// `open` asks the window running the reply to show it, and `live` says that a page already
    /// shown follows the change by itself, so it need not load again.
    PublishedArtifact {
        #[serde(rename = "publishedArtifact")]
        published_artifact: crate::providers::published_artifacts::PublishedArtifact,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        open: bool,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        live: bool,
    },
    SentFiles {
        #[serde(rename = "sentFiles")]
        sent_files: crate::providers::sent_files::SentFiles,
    },
    /// A screen this reply saved, which its card opens.
    Screen {
        screen: crate::screens::Card,
    },
    Plan {
        plan: plan::Plan,
    },
    ProposedPlan {
        #[serde(rename = "proposedPlan")]
        proposed_plan: proposed_plan::ProposedPlan,
    },
    NativeWorkflow {
        #[serde(rename = "nativeWorkflows")]
        native_workflows: workflow::Snapshot,
    },
    Text {
        text: String,
    },
    Progress {
        id: String,
        revision: u64,
        text: String,
    },
    /// A message the agent sent the user while its reply goes on: Codex's
    /// `send_message_to_user_async`, as an answer or a finding a long reply does not hold back for
    /// its end. It is a comment of the reply's work with the time it was sent, so a release that
    /// does not know of these shows it as any other comment.
    #[serde(rename = "progress")]
    Interim {
        id: String,
        revision: u64,
        text: String,
        interim: String,
    },
    Reasoning {
        id: String,
        revision: u64,
        text: String,
        truncated: bool,
    },
    Activity {
        text: String,
    },
    /// Claude's turn ended while background work the reply waits for continues, so the CLI
    /// is idle until that work reports: `wait` numbers that idle stretch, in which the next
    /// message may take over the reply. `None` once a turn has started again.
    BackgroundWait {
        wait: Option<u64>,
    },
    /// For which chats this reply waits in chat_wait from now on: the computers that run those know by it that it does
    /// (`StartedChats::holds`).
    Awaits {
        awaits: Awaits,
    },
    /// This reply took over the process, and the wait, of the reply it continues.
    TakeOver,
    /// The account reached a usage limit, so the provider refused the reply's request.
    UsageLimit {
        #[serde(rename = "usageLimit")]
        usage_limit: usage_limit::UsageLimit,
    },
    Tool {
        tool: Box<activity::ToolActivity>,
    },
    /// The instructions and memories its model was given, and the memories its commands wrote.
    Memory {
        memory: crate::memories::Record,
    },
    /// Where the reply's time went so far, or once it ended.
    TimeSpent {
        #[serde(rename = "timeSpent")]
        time_spent: time_spent::TimeSpent,
    },
    Usage {
        #[serde(flatten)]
        usage: TokenUsage,
    },
    /// Another model answered the reply than the one it asked for (`Reroute`).
    Rerouted {
        rerouted: Reroute,
    },
    /// The chat's Codex goal as Codex last reported it (`providers::codex_goals`).
    Goal {
        goal: crate::providers::codex_goals::GoalSnapshot,
    },
}
impl RunEvent {
    /// The same with what its agent writes a few letters at a time, which comes as all of it so far, as `retold`
    /// has it.
    pub fn written(mut self, retold: impl FnOnce(String) -> String) -> Self {
        match &mut self {
            Self::Text { text }
            | Self::Progress { text, .. }
            | Self::Interim { text, .. }
            | Self::Reasoning { text, .. } => *text = retold(std::mem::take(text)),
            _ => {}
        }
        self
    }
}
/// Codex answered a request with another model than the one the turn named (`model/rerouted`),
/// as its own app tells it ("Your request was routed to {toModel}."): the reply names the model
/// that answered, and why, in Codex's words (`highRiskCyberActivity`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Reroute {
    pub from: String,
    pub to: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}
impl Reroute {
    fn codex(params: &Value) -> Option<Self> {
        let model = |key: &str| {
            params[key]
                .as_str()
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .map(String::from)
        };
        let (from, to) = (model("fromModel")?, model("toModel")?);
        (from != to).then(|| Self {
            from,
            to,
            reason: params["reason"].as_str().map(String::from),
        })
    }
}
/// What Codex says while it reviews a request more closely before answering
/// (`model/safetyBuffering/updated`), in the words of its own app.
const SAFETY_BUFFERING: &str = "Giving this request a little extra thought";
/// What Codex says once the account's conversations were flagged for possible cybersecurity risk
/// (`model/verification` with `trustedAccessForCyber`), so its answers take longer.
const CYBER_CHECKS: &str = "Extra cybersecurity checks are on, so responses may take longer";
#[derive(Default)]
pub struct Decoder {
    pub expect_structured_output: bool,
    pub compactions: compaction::Compactions,
    pub text: String,
    codex_final: bool,
    pub failure: Option<String>,
    pub completed: bool,
    items: Vec<(String, String)>,
    context_input: Option<u64>,
    /// The Claude usage this reply last reported. A result sets every count; each request in
    /// between changes only its context and model.
    reading: Option<TokenUsage>,
    /// Claude input, output, cached input and reasoning summed over this reply's results.
    turn_usage: [Option<u64>; 4],
    /// Claude's running cost total before this reply, which pays the change. Unknown on a CLI
    /// that resumed its session and has not said yet (`follow_cost`).
    pub cost_baseline: Option<f64>,
    model: Option<String>,
    /// How many goal reports this reply made, which numbers the next.
    goal_reports: u64,
    /// Where Claude Code compacts the conversation by itself, which the reply asks the CLI.
    compact_window: compact_window::Questions,
    /// The conversation's prompt cache after the reply's latest request of its own.
    prompt_cache: prompt_cache::Follow,
    tools: activity::ToolDecoder,
    file_changes: file_changes::FileChangeDecoder,
    plan: plan::PlanDecoder,
    pub proposed_plans: proposed_plan::ProposedPlans,
    workflows: workflow::WorkflowDecoder,
    progress: Vec<(String, String, u64)>,
    /// The reply sent the user a message while it went on (`RunEvent::Interim`).
    interim: bool,
    reasoning: reasoning::ReasoningDecoder,
    current_message: String,
    message_number: u64,
    /// A Claude turn of this reply ended with the answer the reply now shows, and no turn has
    /// begun since.
    answered: bool,
    /// The last answer a Claude turn of this reply gave, which stands when the turn that reads a
    /// report of background work has nothing to add.
    answer: String,
    /// The usage limit that stopped this reply, in the provider's words.
    pub usage_limit: Option<usage_limit::UsageLimit>,
    /// A Gemini chat's session over the Agent Client Protocol (`acp`).
    acp: acp::Acp,
}
fn string(value: &Value, pointer: &str) -> String {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}
/// Milliseconds since 1970 on this computer's clock.
pub(crate) fn now_ms() -> Option<u64> {
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    u64::try_from(since.as_millis()).ok()
}
/// A moment as the page writes its own times: `at`, in milliseconds since 1970, or else now.
pub(crate) fn moment(at: Option<i64>) -> Option<String> {
    let at = match at {
        Some(at) => at,
        None => i64::try_from(now_ms()?).ok()?,
    };
    chrono::DateTime::from_timestamp_millis(at)
        .map(|time| time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}
impl Decoder {
    fn progress_event(&mut self, id: String, text: String, append: bool) -> Option<RunEvent> {
        let index = if let Some(index) = self.progress.iter().position(|p| p.0 == id) {
            index
        } else {
            self.progress.push((id, String::new(), 0));
            self.progress.len() - 1
        };
        let item = &mut self.progress[index];
        let next = if append {
            format!("{}{text}", item.1)
        } else {
            text
        };
        if item.1 == next || next.is_empty() {
            return None;
        }
        item.1 = next;
        item.2 += 1;
        Some(RunEvent::Progress {
            id: item.0.clone(),
            revision: item.2,
            text: item.1.clone(),
        })
    }
    /// A message Codex sent the user while the turn goes on, which arrives whole.
    fn interim_event(&mut self, item: &Value) -> Option<RunEvent> {
        let sent = moment(item["completedAtMs"].as_i64());
        let event = self.progress_event(string(item, "/id"), string(item, "/text"), false)?;
        self.interim = true;
        Some(match (event, sent) {
            (RunEvent::Progress { id, revision, text }, Some(interim)) => RunEvent::Interim {
                id,
                revision,
                text,
                interim,
            },
            (event, _) => event,
        })
    }
    /// The plans the conversation's earlier replies made, one of which this reply may go on with.
    pub fn after_plans(&mut self, earlier: plan::Plans) {
        self.plan.after(earlier);
    }
    /// Those the conversation's next reply comes after.
    pub fn plans(&self) -> plan::Plans {
        self.plan.plans()
    }
    /// Whether the reply's own agent rests between two checks (`activity::REST`).
    pub fn resting(&self) -> bool {
        self.tools.resting
    }
    /// Whether the reply already told the user something while it went on, which a turn that ends
    /// without another word leaves as its response.
    pub fn sent_interim(&self) -> bool {
        self.interim
    }
    fn limit_reached(&mut self, text: String) -> Option<RunEvent> {
        if self
            .usage_limit
            .as_ref()
            .is_some_and(|limit| limit.text == text)
        {
            return None;
        }
        let revision = self
            .usage_limit
            .as_ref()
            .map_or(1, |limit| limit.revision + 1);
        let usage_limit = usage_limit::UsageLimit { revision, text };
        self.usage_limit = Some(usage_limit.clone());
        Some(RunEvent::UsageLimit { usage_limit })
    }
    pub fn reported_model(&mut self, model: Option<&str>) {
        self.model = model.map(String::from);
    }
    /// The chat's Codex goal as Codex reported it, `null` once it has none: in a notification,
    /// or in the answer to a request of the reply's (`thread/goal/get`, `thread/goal/set`).
    pub fn goal(&mut self, goal: &Value) -> Option<RunEvent> {
        let goal = crate::providers::codex_goals::GoalSnapshot::read(goal, self.goal_reports + 1)?;
        self.goal_reports += 1;
        Some(RunEvent::Goal { goal })
    }
    /// Claude began another turn of this reply: background work it waited for reported, or the
    /// user steered it while it waited. The turn before ended with its answer, which the
    /// reply's work also holds as the comment it was written as. That answer starts again here,
    /// so the comment shows in its place and what this turn does follows it instead of standing
    /// above it.
    pub fn turn_started(&mut self) -> Option<RunEvent> {
        std::mem::take(&mut self.answered).then(|| RunEvent::Text {
            text: String::new(),
        })
    }
    /// The reply's usage with the context of its latest Claude request, as soon as that request
    /// reports it. A turn reports its result only when it ends, which can be hundreds of calls
    /// later, and a reply stopped or cut off before then keeps this reading.
    fn context_reading(&mut self) -> Option<RunEvent> {
        let cache = self.prompt_cache.reading();
        let unchanged = match &self.reading {
            Some(reading) => {
                reading.context_input == self.context_input
                    && reading.model == self.model
                    && reading.cache == cache
            }
            None => self.context_input.is_none() && cache.is_none(),
        };
        if unchanged {
            return None;
        }
        let reading = self.reading.get_or_insert_with(|| TokenUsage {
            scope: Some("reply".into()),
            ..Default::default()
        });
        if reading.model != self.model {
            // A window reported for another model does not measure this one.
            reading.context_window = None;
        }
        reading.context_input = self.context_input;
        reading.model.clone_from(&self.model);
        reading.cache = cache;
        (reading.compact_window, reading.compact_at) =
            self.compact_window.of(self.model.as_deref());
        Some(RunEvent::Usage {
            usage: reading.clone(),
        })
    }
    /// The question to write to the CLI as this line begins a request of the reply's own, when
    /// one is due: where Claude Code compacts the conversation by itself (`compact_window`).
    pub fn compact_question(&mut self, value: &Value, turn: u64) -> Option<String> {
        self.compact_window.ask(value, turn)
    }
    /// The question to write once a /compact reply's compaction is confirmed: no request follows
    /// it, so the CLI's count of what the compacted context holds is the reply's reading.
    pub fn measure_compacted(&mut self, turn: u64) -> Option<String> {
        self.compact_window.measure(turn)
    }
    /// Whether that question still waits for its answer.
    pub fn measuring(&self) -> bool {
        self.compact_window.measuring()
    }
    /// The reply's reading again, once the CLI said where it compacts and that changed it.
    fn compact_reading(&mut self) -> Option<RunEvent> {
        let reading = self.reading.as_mut()?;
        let window = self.compact_window.of(reading.model.as_deref());
        if (reading.compact_window, reading.compact_at) == window {
            return None;
        }
        (reading.compact_window, reading.compact_at) = window;
        Some(RunEvent::Usage {
            usage: reading.clone(),
        })
    }
    pub fn decode_codex_server(&mut self, value: &Value, root: &str) -> Vec<RunEvent> {
        let mut events: Vec<_> = self
            .tools
            .codex_server(value, root)
            .into_iter()
            .map(|tool| RunEvent::Tool {
                tool: Box::new(tool),
            })
            .collect();
        let params = &value["params"];
        if self
            .tools
            .owns_codex_thread(params["threadId"].as_str().unwrap_or_default(), root)
        {
            if let Some(file_changes) = self.file_changes.codex_server(value) {
                events.push(RunEvent::FileChanges { file_changes });
            }
        }
        if params["threadId"] != root {
            return events;
        }
        if let Some(compaction) = self.compactions.codex(value) {
            events.push(RunEvent::Compaction { compaction });
        }
        events.extend(self.reasoning.codex_server(value));
        if let Some(proposed_plan) = self.proposed_plans.codex(value) {
            events.push(RunEvent::ProposedPlan { proposed_plan });
        }
        // A turn refused at the account's usage limit reports it as it fails, then with its end.
        let failure = match value["method"].as_str().unwrap_or_default() {
            "error" if params["willRetry"] != true => Some(&params["error"]),
            "turn/completed" if params["turn"]["status"] == "failed" => {
                Some(&params["turn"]["error"])
            }
            _ => None,
        };
        if let Some(text) = failure.and_then(usage_limit::codex) {
            events.extend(self.limit_reached(text));
        }
        match value["method"].as_str().unwrap_or_default() {
            "turn/plan/updated" => {
                if let Some(plan) = self.plan.codex(params) {
                    events.push(RunEvent::Plan { plan });
                }
            }
            "item/agentMessage/delta" => {
                let id = string(params, "/itemId");
                let delta = string(params, "/delta");
                if let Some(event) = self.progress_event(id.clone(), delta, true) {
                    events.push(event);
                }
                if let Some(item) = self.progress.iter().find(|p| p.0 == id) {
                    self.text = item.1.clone();
                }
            }
            // A message sent while the turn goes on answers nothing yet: the reply's answer is
            // still to come, whatever phase the message names.
            "item/completed"
                if params["item"]["type"] == "agentMessage"
                    && params["item"]["delivery"] == "async" =>
            {
                events.extend(self.interim_event(&params["item"]));
            }
            // Codex's own review (`review/start`): what it reviews, then its findings, rendered by
            // Codex, which are the reply's answer.
            "item/started" if params["item"]["type"] == "enteredReviewMode" => {
                let what = string(&params["item"], "/review");
                events.push(RunEvent::Activity {
                    text: if what.trim().is_empty() {
                        "Reviewing".into()
                    } else {
                        format!("Reviewing {}", what.trim())
                    },
                });
            }
            "item/completed" if params["item"]["type"] == "exitedReviewMode" => {
                let review = string(&params["item"], "/review");
                if !review.trim().is_empty() {
                    self.text = review;
                    self.codex_final = true;
                    events.push(RunEvent::Text {
                        text: self.text.clone(),
                    });
                }
            }
            "item/completed" if params["item"]["type"] == "agentMessage" => {
                let item = &params["item"];
                let text = string(item, "/text");
                if let Some(event) = self.progress_event(string(item, "/id"), text.clone(), false) {
                    events.push(event);
                }
                self.text = text;
                if item["phase"] == "final_answer" {
                    self.codex_final = true;
                    events.push(RunEvent::Text {
                        text: self.text.clone(),
                    });
                }
            }
            "turn/completed" if self.proposed_plans.completed() && !self.codex_final => {
                // A proposed plan is the response. Earlier commentary remains
                // in Work history rather than becoming a fabricated final answer.
                self.text.clear();
                events.push(RunEvent::Text {
                    text: String::new(),
                });
            }
            // Commentary before a usage limit stays in Work history rather than becoming the answer.
            "turn/completed" if !self.text.is_empty() && self.usage_limit.is_none() => {
                events.push(RunEvent::Text {
                    text: self.text.clone(),
                })
            }
            "thread/tokenUsage/updated" => {
                let usage = &params["tokenUsage"];
                events.push(RunEvent::Usage {
                    usage: TokenUsage {
                        input: usage["total"]["inputTokens"].as_u64(),
                        output: usage["total"]["outputTokens"].as_u64(),
                        cached_input: usage["total"]["cachedInputTokens"].as_u64(),
                        reasoning_output: usage["total"]["reasoningOutputTokens"].as_u64(),
                        context_input: usage["last"]["inputTokens"].as_u64(),
                        context_window: usage["modelContextWindow"].as_u64(),
                        cost_usd: None,
                        model: self.model.clone(),
                        // Agent Studio starts one app-server process per reply.
                        // Installed Codex resets these counters when resuming in
                        // that new process, unlike its native billing estimate.
                        scope: Some("reply".into()),
                        ..Default::default()
                    },
                });
            }
            "turn/started" => events.push(RunEvent::Activity {
                text: "Thinking through your request".into(),
            }),
            // The goal Codex pursues by itself, or its end.
            "thread/goal/updated" => events.extend(self.goal(&params["goal"])),
            "thread/goal/cleared" => events.extend(self.goal(&Value::Null)),
            // The model that answers from here on, which the reply's readings name too.
            "model/rerouted" => {
                if let Some(rerouted) = Reroute::codex(params) {
                    self.model = Some(rerouted.to.clone());
                    events.push(RunEvent::Rerouted { rerouted });
                }
            }
            "model/safetyBuffering/updated" if params["showBufferingUi"] == true => {
                events.push(RunEvent::Activity {
                    text: SAFETY_BUFFERING.into(),
                })
            }
            "model/verification"
                if params["verifications"]
                    .as_array()
                    .is_some_and(|all| all.iter().any(|v| v == "trustedAccessForCyber")) =>
            {
                events.push(RunEvent::Activity {
                    text: CYBER_CHECKS.into(),
                })
            }
            _ => {}
        }
        events
    }
    /// A Codex command left running in the background as its turn ended (`ToolDecoder::left_running`).
    pub fn left_running(&mut self, id: &str) -> Option<RunEvent> {
        self.tools.left_running(id).map(|tool| RunEvent::Tool {
            tool: Box::new(tool),
        })
    }
    /// Tool results decoded since the last call, for the executing computer's store.
    pub fn take_tool_outputs(&mut self) -> Vec<activity::CapturedOutput> {
        self.tools.take_outputs()
    }
    /// Commands whose output can be read while they run, told of since the last call.
    pub fn take_printing(&mut self) -> Vec<crate::live_output::Printing> {
        self.tools.take_printing()
    }
    /// Messages the reply's agent wrote to other sessions, told of since the last call, by the records
    /// of the calls that sent them, with the session each names (`activity::letters`).
    pub fn take_letters(&mut self) -> Vec<(String, String)> {
        self.tools.take_letters()
    }
    /// The message that the call of `record` sent went to `chat`, as tools name chats.
    pub fn went_to(&mut self, record: &str, chat: &str) -> Option<RunEvent> {
        self.tools.went_to(record, chat).map(|tool| RunEvent::Tool {
            tool: Box::new(tool),
        })
    }
    /// The reply began at `origin`: its calls and sub-agents record when each began from there.
    pub fn time_from(&mut self, origin: std::time::Instant) {
        self.tools.time_from(origin);
    }
    /// The records of this reply's calls and native workflows, for whatever follows its
    /// sub-agents and workflows once it handed its process to the next reply.
    pub fn hand_over(&mut self) -> (activity::ToolDecoder, workflow::WorkflowDecoder) {
        (
            std::mem::take(&mut self.tools),
            std::mem::take(&mut self.workflows),
        )
    }
    /// A line about an earlier reply's sub-agents. That reply keeps their calls, while file
    /// edits they make from now on are this reply's to show and undo.
    pub fn decode_file_changes(&mut self, provider: &str, value: &Value) -> Vec<RunEvent> {
        self.file_changes
            .decode(provider, value)
            .map(|file_changes| RunEvent::FileChanges { file_changes })
            .into_iter()
            .collect()
    }
    pub fn tool_tick(&mut self) -> Vec<RunEvent> {
        self.tools
            .tick()
            .into_iter()
            .map(|tool| RunEvent::Tool {
                tool: Box::new(tool),
            })
            .collect()
    }
    /// A hook Claude Code asks this app to answer, which tells the reasoning effort and the
    /// model a sub-agent of this reply runs at, for one of its calls.
    pub fn claude_hook(&mut self, value: &Value) -> Vec<RunEvent> {
        self.tools
            .claude_hook_input(value)
            .into_iter()
            .map(|tool| RunEvent::Tool {
                tool: Box::new(tool),
            })
            .collect()
    }
    /// The records of this reply's calls and sub-agents, for what changes them beside its CLI's lines
    /// (`background_work::tells`).
    pub fn calls(&mut self) -> &mut activity::ToolDecoder {
        &mut self.tools
    }
    /// Agent Studio's own gate holds the call its hook `request` asks about
    /// (`reservations::tools`): it waits to begin.
    pub fn gate_holds(&mut self, request: &Value) -> Vec<RunEvent> {
        self.tools
            .gate_holds(request)
            .into_iter()
            .map(|tool| RunEvent::Tool {
                tool: Box::new(tool),
            })
            .collect()
    }
    /// The gate answers a hook: a call it held begins, or its result says why it did not.
    pub fn gate_answers(&mut self, answer: &Value) -> Vec<RunEvent> {
        self.tools
            .gate_answers(answer)
            .into_iter()
            .map(|tool| RunEvent::Tool {
                tool: Box::new(tool),
            })
            .collect()
    }
    pub fn decode(&mut self, provider: &str, line: &str) -> Vec<RunEvent> {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return vec![];
        };
        self.decode_value(provider, &v)
    }
    /// A line already parsed, such as a record of a saved transcript.
    pub fn decode_value(&mut self, provider: &str, v: &Value) -> Vec<RunEvent> {
        let kind = string(v, "/type");
        let mut events: Vec<RunEvent> = self
            .tools
            .decode(provider, v)
            .into_iter()
            .map(|tool| RunEvent::Tool {
                tool: Box::new(tool),
            })
            .collect();
        if let Some(file_changes) = self.file_changes.decode(provider, v) {
            events.push(RunEvent::FileChanges { file_changes });
        }
        // Child-agent text and usage belong to its activity, never the main reply.
        if provider == "claude" && !v["parent_tool_use_id"].is_null() {
            return events;
        }
        // The first line of a turn after one that ended: the message that starts it, or what
        // the model then writes.
        if provider == "claude"
            && (matches!(kind.as_str(), "assistant" | "stream_event" | "user")
                || (kind == "system" && v["subtype"] == "init"))
        {
            if let Some(event) = self.turn_started() {
                events.insert(0, event);
            }
        }
        if provider == "claude" {
            if self.compact_window.answer(v, self.model.as_deref()) {
                events.extend(self.compact_reading());
            }
            // What the context a /compact reply compacted holds now, as the CLI counts it.
            if let Some((total, model)) = self.compact_window.measured() {
                self.context_input = Some(total);
                if self.model.is_none() {
                    self.model = model;
                }
                events.extend(self.context_reading());
            }
            if let Some(compaction) = self.compactions.claude(v) {
                if compaction.status == "complete" {
                    self.context_input = None;
                    // The page drops the reading it had, so the next request reports its own.
                    if let Some(reading) = &mut self.reading {
                        reading.context_input = None;
                        reading.cache = None;
                    }
                    self.compact_window.compacted();
                    self.prompt_cache.compacted();
                }
                events.push(RunEvent::Compaction { compaction });
            }
            events.extend(self.reasoning.claude(v, &self.current_message));
            if let Some(native_workflows) = self.workflows.decode(v) {
                events.push(RunEvent::NativeWorkflow { native_workflows });
            }
            if let Some(plan) = self.plan.claude(v) {
                events.push(RunEvent::Plan { plan });
            }
        }
        // Claude Code's own messages ran no request: the reply keeps the model and context of
        // its last one.
        if provider == "claude"
            && kind == "assistant"
            && v["message"]["model"] != usage_limit::SYNTHETIC_MODEL
        {
            self.context_input = input_with_cache(&v["message"]["usage"]);
            self.model = v["message"]["model"].as_str().map(String::from);
            self.prompt_cache.request(&v["message"], prompt_cache::now);
            events.extend(self.context_reading());
        }
        // A request's response starts with its input, before its first block, which a long
        // thinking block can hold back for minutes. One that reports none waits for its blocks.
        if provider == "claude"
            && kind == "stream_event"
            && string(v, "/event/type") == "message_start"
        {
            let message = &v["event"]["message"];
            if let Some(context) = input_with_cache(&message["usage"])
                .filter(|_| message["model"] != usage_limit::SYNTHETIC_MODEL)
            {
                self.context_input = Some(context);
                if let Some(model) = message["model"].as_str() {
                    self.model = Some(model.into());
                }
                self.prompt_cache.request(message, prompt_cache::now);
                events.extend(self.context_reading());
            }
        }
        if provider == "claude" && string(v, "/event/content_block/type") == "tool_use" {
            let name: String = string(v, "/event/content_block/name")
                .chars()
                .filter(|c| !c.is_control())
                .collect();
            events.push(RunEvent::Activity {
                text: format!("Using {name}"),
            });
        }
        match provider {
            "codex" => match kind.as_str() {
                "item.started" | "item.updated" | "item.completed"
                    if v["item"]["type"] == "reasoning" =>
                {
                    if let (Some(id), Some(text)) =
                        (v["item"]["id"].as_str(), v["item"]["text"].as_str())
                    {
                        events.extend(self.reasoning.text(id, text, false));
                    }
                }
                "item.started" => {
                    let activity = match string(v, "/item/type").as_str() {
                        "command_execution" => Some("Running command"),
                        "file_change" => Some("Editing files"),
                        "mcp_tool_call" => Some("Using connected tool"),
                        "web_search" => Some("Searching the web"),
                        _ => None,
                    };
                    if let Some(text) = activity {
                        events.push(RunEvent::Activity { text: text.into() });
                    }
                }
                "item.completed" | "item.updated" => {
                    if string(v, "/item/type") == "agent_message" {
                        let id = string(v, "/item/id");
                        let text = string(v, "/item/text");
                        if let Some(item) = self.items.iter_mut().find(|i| i.0 == id) {
                            item.1 = text;
                        } else {
                            self.items.push((id, text));
                        }
                        self.text = self
                            .items
                            .iter()
                            .map(|i| i.1.as_str())
                            .collect::<Vec<_>>()
                            .join("\n\n");
                        events.push(RunEvent::Text {
                            text: self.text.clone(),
                        });
                    }
                }
                "turn.started" => events.push(RunEvent::Activity {
                    text: "Thinking through your request".into(),
                }),
                "turn.completed" => events.push(RunEvent::Usage {
                    usage: TokenUsage {
                        input: v["usage"]["input_tokens"].as_u64(),
                        output: v["usage"]["output_tokens"].as_u64(),
                        cached_input: v["usage"]["cached_input_tokens"].as_u64(),
                        reasoning_output: v["usage"]["reasoning_output_tokens"].as_u64(),
                        context_input: None,
                        context_window: None,
                        cost_usd: None,
                        model: None,
                        ..Default::default()
                    },
                }),
                "turn.failed" => self.failure = Some(string(v, "/error/message")),
                "error" => events.push(RunEvent::Activity {
                    text: "Provider reported an issue; waiting for the final outcome".into(),
                }),
                _ => {}
            },
            "claude" => match kind.as_str() {
                "stream_event" if string(v, "/event/type") == "message_start" => {
                    self.message_number += 1;
                    self.current_message = v["event"]["message"]["id"]
                        .as_str()
                        .map(String::from)
                        .unwrap_or_else(|| format!("claude-message-{}", self.message_number));
                    self.text.clear();
                }
                "stream_event" if string(v, "/event/delta/type") == "text_delta" => {
                    self.text.push_str(&string(v, "/event/delta/text"));
                    if let Some(event) =
                        self.progress_event(self.current_message.clone(), self.text.clone(), false)
                    {
                        events.push(event);
                    }
                }
                "assistant" => {
                    if let Some(text) = usage_limit::claude(v) {
                        events.extend(self.limit_reached(text));
                    } else if let Some(blocks) = v["message"]["content"].as_array() {
                        let text = blocks
                            .iter()
                            .filter(|b| b["type"] == "text")
                            .filter_map(|b| b["text"].as_str())
                            .collect::<Vec<_>>()
                            .join("\n\n");
                        if !text.is_empty() {
                            self.text = text;
                            let id = v["message"]["id"]
                                .as_str()
                                .map(String::from)
                                .unwrap_or_else(|| self.current_message.clone());
                            if let Some(event) = self.progress_event(id, self.text.clone(), false) {
                                events.push(event);
                            }
                        }
                    }
                }
                "result" => {
                    let result = string(v, "/result");
                    // A turn refused at a usage limit ends with Claude Code's line as its result,
                    // which is never the reply's answer.
                    let limited = self.usage_limit.as_ref().is_some_and(|limit| {
                        usage_limit::line(&result).as_ref() == Some(&limit.text)
                    });
                    // Nor are Claude Code's words for a report of background work that never
                    // reached the model, and the model may have none for one that did.
                    let unanswered = crate::providers::background::unanswered(v);
                    let wordless = result.is_empty()
                        && v["origin"]["kind"] == "task-notification"
                        && !self.expect_structured_output;
                    if v["is_error"].as_bool().unwrap_or(false) || limited {
                        self.failure = Some(
                            v["errors"]
                                .as_array()
                                .map(|items| {
                                    items
                                        .iter()
                                        .filter_map(Value::as_str)
                                        .collect::<Vec<_>>()
                                        .join("\n")
                                })
                                .filter(|text| !text.is_empty())
                                .unwrap_or_else(|| {
                                    format!("{} {}", string(v, "/subtype"), string(v, "/result"))
                                }),
                        );
                    } else if unanswered || wordless {
                        if !unanswered {
                            self.failure = None;
                        }
                        // The reply's answer stands, unless the report goes on in the turn the CLI
                        // starts next.
                        let goes_on = unanswered && result.is_empty();
                        if !goes_on && !self.answer.is_empty() {
                            self.text = self.answer.clone();
                            self.answered = true;
                            events.push(RunEvent::Text {
                                text: self.text.clone(),
                            });
                        }
                    } else if self.expect_structured_output {
                        self.failure = None;
                        match crate::structured_output::result(&v["structured_output"]) {
                            Ok(text) => {
                                self.text = text;
                                self.answer = self.text.clone();
                                self.answered = true;
                                events.push(RunEvent::Text {
                                    text: self.text.clone(),
                                });
                            }
                            Err(error) => {
                                self.text.clear();
                                self.failure = Some(error);
                            }
                        }
                    } else {
                        // A turn that follows a failed one, as when background work reports,
                        // decides how the reply ended.
                        self.failure = None;
                        if !result.is_empty() {
                            self.text = result;
                            self.answer = self.text.clone();
                            self.answered = true;
                            events.push(RunEvent::Text {
                                text: self.text.clone(),
                            });
                        }
                    }
                    let model_usage = self.model.as_ref().and_then(|m| v["modelUsage"].get(m));
                    // A reply spans several CLI turns while it waits for background work,
                    // and each result reports token usage for its own turn only. modelUsage
                    // and total_cost_usd are running totals of the CLI and, when it resumed its
                    // session, of the CLIs before it.
                    let turn = [
                        input_with_cache(&v["usage"]),
                        v["usage"]["output_tokens"].as_u64(),
                        v["usage"]["cache_read_input_tokens"].as_u64(),
                        v["usage"]["output_tokens_details"]["thinking_tokens"].as_u64(),
                    ];
                    for (total, turn) in self.turn_usage.iter_mut().zip(turn) {
                        if let Some(turn) = turn {
                            *total = Some(total.unwrap_or(0) + turn);
                        }
                    }
                    let [input, output, cached_input, reasoning_output] = self.turn_usage;
                    // A lower total (a zeroed failure or a reset) leaves the cost unknown.
                    let before = self.cost_baseline.unwrap_or(0.0);
                    let cost_usd = cost_total(v)
                        .filter(|total| *total >= before)
                        .map(|total| total - before);
                    let (compact_window, compact_at) =
                        self.compact_window.of(self.model.as_deref());
                    let usage = TokenUsage {
                        input,
                        output,
                        cached_input,
                        reasoning_output,
                        context_input: self.context_input,
                        context_window: model_usage.and_then(|m| m["contextWindow"].as_u64()),
                        compact_window,
                        compact_at,
                        cache: self.prompt_cache.reading(),
                        cost_usd,
                        cost_from: cost_usd.and(self.cost_baseline),
                        model: self.model.clone(),
                        scope: Some("reply".into()),
                        ..Default::default()
                    };
                    // A later turn's requests, after background work reports, keep these counts.
                    self.reading = Some(usage.clone());
                    events.push(RunEvent::Usage { usage });
                }
                "system" if string(v, "/subtype") == "init" => events.push(RunEvent::Activity {
                    text: "Connected to Claude".into(),
                }),
                "system" if string(v, "/subtype") == "api_retry" => {
                    events.push(RunEvent::Activity {
                        text: "Claude is retrying the request".into(),
                    })
                }
                _ => {}
            },
            "gemini" => match string(v, "/event").as_str() {
                "step_update" if string(v, "/step_update/step_type") == "agent_response" => {
                    self.text.push_str(&string(v, "/step_update/text_delta"));
                    events.push(RunEvent::Text {
                        text: self.text.clone(),
                    });
                }
                "init" => events.push(RunEvent::Activity {
                    text: "Connected to Gemini through Antigravity".into(),
                }),
                "result" => {
                    self.completed = true;
                    if v["result"]["status"] != "SUCCESS" {
                        self.failure = Some(format!(
                            "{} {}",
                            string(v, "/result/status"),
                            string(v, "/result/error")
                        ));
                    } else {
                        self.text = string(v, "/result/response");
                        events.push(RunEvent::Text {
                            text: self.text.clone(),
                        });
                    }
                    events.push(RunEvent::Usage {
                        usage: TokenUsage {
                            input: v["result"]["usage"]["input_tokens"].as_u64(),
                            output: v["result"]["usage"]["output_tokens"].as_u64(),
                            cached_input: v["result"]["usage"]["cache_read_tokens"].as_u64(),
                            reasoning_output: v["result"]["usage"]["thinking_tokens"].as_u64(),
                            context_input: None,
                            context_window: None,
                            cost_usd: None,
                            model: None,
                            ..Default::default()
                        },
                    });
                }
                _ => {}
            },
            _ => {}
        }
        events
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn streamed_progress_stays_separate_from_the_final_answer() {
        let mut d = Decoder::default();
        let decode = |d: &mut Decoder, value: Value| d.decode("claude", &value.to_string());
        let mut events = vec![];
        for (id, text) in [("before", "Inspecting files."), ("after", "The answer.")] {
            events.extend(decode(&mut d, serde_json::json!({"type":"stream_event","event":{"type":"message_start","message":{"id":id}}})));
            events.extend(decode(&mut d, serde_json::json!({"type":"stream_event","event":{"delta":{"type":"text_delta","text":text}}})));
            events.extend(decode(&mut d, serde_json::json!({"type":"assistant","message":{"id":id,"content":[{"type":"text","text":text}]}})));
        }
        events.extend(decode(
            &mut d,
            serde_json::json!({"type":"result","result":"The answer."}),
        ));
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, RunEvent::Progress { .. }))
                .count(),
            2
        );
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, RunEvent::Text { .. }))
                .count(),
            1
        );
        assert_eq!(d.text, "The answer.");
        let mut d = Decoder::default();
        let commentary = d.decode_codex_server(&serde_json::json!({"method":"item/completed","params":{"threadId":"root","item":{"id":"before","type":"agentMessage","phase":"commentary","text":"Inspecting files."}}}), "root");
        assert!(commentary
            .iter()
            .all(|e| !matches!(e, RunEvent::Text { .. })));
        let final_events = d.decode_codex_server(&serde_json::json!({"method":"item/completed","params":{"threadId":"root","item":{"id":"final","type":"agentMessage","phase":"final_answer","text":"The answer."}}}), "root");
        assert!(final_events
            .iter()
            .any(|e| matches!(e, RunEvent::Text { text } if text == "The answer.")));
        assert_eq!(d.text, "The answer.");
    }
    #[test]
    fn a_turn_that_follows_another_starts_the_replys_answer_again() {
        let mut d = Decoder::default();
        let decode = |d: &mut Decoder, value: Value| d.decode("claude", &value.to_string());
        let answers = |events: &[RunEvent]| -> Vec<String> {
            events
                .iter()
                .filter_map(|e| match e {
                    RunEvent::Text { text } => Some(text.clone()),
                    _ => None,
                })
                .collect()
        };
        let turn = |d: &mut Decoder, id: &str, text: &str| {
            let mut events = decode(
                d,
                serde_json::json!({"type":"assistant","parent_tool_use_id":null,"message":{"id":id,"content":[{"type":"text","text":text}]}}),
            );
            events.extend(decode(
                d,
                serde_json::json!({"type":"result","is_error":false,"result":text}),
            ));
            events
        };
        // The reply's first turn ends while a background agent works on.
        let first = turn(&mut d, "waiting", "The agent is building the pine.");
        assert_eq!(answers(&first), ["The agent is building the pine."]);
        // What the agent does, and the notices about it, are no turn of the reply.
        for line in [
            serde_json::json!({"type":"assistant","parent_tool_use_id":"agent-call","message":{"id":"child","content":[{"type":"text","text":"Fitting the tiers."}]}}),
            serde_json::json!({"type":"user","parent_tool_use_id":"agent-call","message":{"content":[{"type":"tool_result","tool_use_id":"child-read","content":"ok"}]}}),
            serde_json::json!({"type":"system","subtype":"task_progress","task_id":"agent-task","tool_use_id":"agent-call","description":"Fitting"}),
            serde_json::json!({"type":"system","subtype":"status","status":null}),
            serde_json::json!({"type":"rate_limit_event","rate_limit_info":{"status":"allowed"}}),
        ] {
            assert!(answers(&decode(&mut d, line)).is_empty());
        }
        // The steer that starts the next turn empties that answer before anything else, once.
        let steer = decode(
            &mut d,
            serde_json::json!({"type":"user","parent_tool_use_id":null,"isReplay":true,"uuid":"steer","message":{"role":"user","content":[{"type":"text","text":"Stop for now"}]}}),
        );
        assert!(matches!(steer.as_slice(), [RunEvent::Text { text }] if text.is_empty()));
        let started = decode(
            &mut d,
            serde_json::json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_start","message":{"id":"stopping"}}}),
        );
        assert!(answers(&started).is_empty());
        let second = turn(&mut d, "stopping", "Stopped the agent.");
        assert!(
            matches!(second.first(), Some(RunEvent::Progress { text, .. }) if text == "Stopped the agent.")
        );
        assert_eq!(answers(&second), ["Stopped the agent."]);
        // A turn Claude starts by itself, as when background work reports, begins with init.
        let init = decode(
            &mut d,
            serde_json::json!({"type":"system","subtype":"init","session_id":"s","parent_tool_use_id":null}),
        );
        assert!(matches!(init.first(), Some(RunEvent::Text { text }) if text.is_empty()));
        assert_eq!(answers(&init).len(), 1);
        // A turn that ends without an answer leaves none to start again.
        let failed = decode(
            &mut d,
            serde_json::json!({"type":"result","is_error":true,"errors":["overloaded"]}),
        );
        assert!(answers(&failed).is_empty());
        assert!(d.turn_started().is_none());
        // Unless a later turn answers, as the one that reads a report does.
        assert!(d.failure.is_some());
        turn(&mut d, "recovered", "Back.");
        assert!(d.failure.is_none());
        // A report that goes on in the next turn answers nothing yet. One a hook of the user's
        // refused, or to which the model had nothing to add, leaves the reply the answer it had.
        let report = |turns: u64, text: &str| serde_json::json!({"type":"result","is_error":false,"num_turns":turns,"result":text,"origin":{"kind":"task-notification"}});
        for (turns, text) in [(0, "UserPromptSubmit operation blocked by hook"), (1, "")] {
            assert!(matches!(d.turn_started(), Some(RunEvent::Text { text }) if text.is_empty()));
            assert!(answers(&decode(&mut d, report(0, ""))).is_empty());
            // The request a silent turn made began a message of its own.
            decode(
                &mut d,
                serde_json::json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_start","message":{"id":"silent"}}}),
            );
            assert_eq!(answers(&decode(&mut d, report(turns, text))), ["Back."]);
            assert_eq!(d.text, "Back.");
        }
        // The runner asks first, so the answer is emptied ahead of the steer's receipt.
        turn(&mut d, "third", "Done.");
        assert!(matches!(d.turn_started(), Some(RunEvent::Text { text }) if text.is_empty()));
        let line = serde_json::json!({"type":"user","parent_tool_use_id":null,"message":{"role":"user","content":"<task-notification></task-notification>"}});
        assert!(answers(&decode(&mut d, line)).is_empty());
    }
    #[test]
    fn app_server_subagent_stream_preserves_child_results_and_main_usage() {
        let mut d = Decoder::default();
        let decode = |d: &mut Decoder, value: Value| d.decode_codex_server(&value, "root");
        d.reported_model(Some("fixture-model"));
        let started = decode(
            &mut d,
            serde_json::json!({"method":"item/completed","params":{"threadId":"root","item":{"id":"spawn","type":"subAgentActivity","kind":"started","agentThreadId":"child","agentPath":"/root/reader"}}}),
        );
        let first = serde_json::to_value(started).unwrap();
        assert_eq!(first[0]["tool"]["agents"][0]["status"], "running");
        decode(
            &mut d,
            serde_json::json!({"method":"item/agentMessage/delta","params":{"threadId":"root","itemId":"reply","delta":"Main"}}),
        );
        let child = decode(
            &mut d,
            serde_json::json!({"method":"item/completed","params":{"threadId":"child","item":{"id":"child-reply","type":"agentMessage","text":"Fixture result"}}}),
        );
        assert_eq!(
            serde_json::to_value(child).unwrap()[0]["tool"]["agents"][0]["result"],
            "Fixture result"
        );
        assert_eq!(d.text, "Main");
        assert!(decode(&mut d, serde_json::json!({"method":"thread/tokenUsage/updated","params":{"threadId":"child","tokenUsage":{"total":{"inputTokens":9999}}}})).is_empty());
        assert!(decode(&mut d, serde_json::json!({"method":"item/completed","params":{"threadId":"unrelated","item":{"id":"x","type":"agentMessage","text":"unrelated"}}})).is_empty());
        let usage = decode(
            &mut d,
            serde_json::json!({"method":"thread/tokenUsage/updated","params":{"threadId":"root","tokenUsage":{"total":{"inputTokens":1000,"outputTokens":20,"cachedInputTokens":500},"last":{"inputTokens":600},"modelContextWindow":10000}}}),
        );
        let usage = serde_json::to_value(usage).unwrap();
        assert_eq!(usage[0]["contextInput"], 600);
        assert_eq!(usage[0]["input"], 1000);
        assert_eq!(usage[0]["scope"], "reply");
        assert_eq!(usage[0]["model"], "fixture-model");
        let finished = decode(
            &mut d,
            serde_json::json!({"method":"turn/completed","params":{"threadId":"child","turn":{"status":"failed"}}}),
        );
        assert_eq!(
            serde_json::to_value(finished).unwrap()[0]["tool"]["agents"][0]["status"],
            "error"
        );
    }
    #[test]
    fn child_agent_text_and_usage_never_replace_the_main_reply() {
        let mut d = Decoder::default();
        d.decode("claude", r#"{"type":"assistant","message":{"model":"main","usage":{"input_tokens":100},"content":[{"type":"text","text":"Main reply"}]}}"#);
        let child = d.decode("claude", r#"{"type":"assistant","parent_tool_use_id":"child","message":{"model":"child","usage":{"input_tokens":9000},"content":[{"type":"text","text":"Private child reply"}]}}"#);
        assert!(child.is_empty());
        assert_eq!(d.text, "Main reply");
        assert_eq!(d.model.as_deref(), Some("main"));
        assert_eq!(d.context_input, Some(100));
        d.decode("claude", r#"{"type":"assistant","message":{"model":"main","usage":{"input_tokens":100},"content":[{"type":"tool_use","id":"child","name":"Agent","input":{"description":"Reader"}}]}}"#);
        let known = d.decode("claude", r#"{"type":"assistant","uuid":"child-message","parent_tool_use_id":"child","message":{"model":"child","usage":{"input_tokens":9000},"content":[{"type":"text","text":"Child detail"},{"type":"thinking","thinking":"Private child thought"}]}}"#);
        assert!(known.iter().all(|e| matches!(e, RunEvent::Tool { .. })));
        assert_eq!(d.text, "Main reply");
        assert_eq!(d.model.as_deref(), Some("main"));
        assert_eq!(d.context_input, Some(100));
        assert!(d.decode("claude", r#"{"type":"assistant","parent_tool_use_id":42,"message":{"content":[{"type":"text","text":"Malformed child"}]}}"#).is_empty());
    }
    #[test]
    fn tool_activity_does_not_render_arguments_or_command_output() {
        let mut d = Decoder::default();
        for (provider, line, expected) in [
            (
                "codex",
                r#"{"type":"item.started","item":{"type":"command_execution","command":"private command"}}"#,
                "Running command",
            ),
            (
                "codex",
                r#"{"type":"item.started","item":{"type":"mcp_tool_call","arguments":"private input"}}"#,
                "Using connected tool",
            ),
            (
                "claude",
                r#"{"type":"stream_event","event":{"content_block":{"type":"tool_use","name":"Read","input":{"file_path":"private file"}}}}"#,
                "Using Read",
            ),
        ] {
            let events = d.decode(provider, line);
            assert!(matches!(events.as_slice(), [RunEvent::Activity { text }] if text == expected));
            assert!(d.text.is_empty());
        }
    }
    #[test]
    fn claude_reports_reply_cost_once_and_keeps_missing_or_invalid_cost_unknown() {
        for (reported, expected) in [
            (serde_json::json!(0.012345), Some(0.012345)),
            (serde_json::json!(0), Some(0.0)),
            (serde_json::json!(-1), None),
            (serde_json::json!("0.12"), None),
            (Value::Null, None),
        ] {
            let mut d = Decoder::default();
            let child = d.decode(
                "claude",
                r#"{"type":"result","parent_tool_use_id":"child","total_cost_usd":9}"#,
            );
            assert!(!child.iter().any(|e| matches!(e, RunEvent::Usage { .. })));
            for is_error in [false, true] {
                let events = d.decode(
                    "claude",
                    &serde_json::json!({
                        "type": "result", "is_error": is_error, "total_cost_usd": reported,
                        "modelUsage": {"main": {"costUSD": 99}, "child": {"costUSD": 99}}
                    })
                    .to_string(),
                );
                let RunEvent::Usage { usage } = events.last().unwrap() else {
                    panic!("Missing usage")
                };
                assert_eq!(usage.cost_usd, expected);
                assert_eq!(
                    serde_json::to_value(usage).unwrap()["costUsd"],
                    serde_json::json!(expected)
                );
            }
        }
        let mut d = Decoder::default();
        for (provider, line) in [
            ("claude", r#"{"type":"result"}"#),
            ("codex", r#"{"type":"turn.completed"}"#),
            (
                "gemini",
                r#"{"event":"result","result":{"status":"SUCCESS"}}"#,
            ),
        ] {
            let events = d.decode(provider, line);
            let RunEvent::Usage { usage } = events.last().unwrap() else {
                panic!("Missing usage")
            };
            assert_eq!(usage.cost_usd, None);
        }
    }
    #[test]
    fn claude_context_uses_the_last_request_and_cache_is_not_lost() {
        let mut d = Decoder::default();
        d.decode("claude",r#"{"type":"assistant","message":{"model":"claude-fable-5-1","content":[],"usage":{"input_tokens":100,"cache_read_input_tokens":900,"cache_creation_input_tokens":200}}}"#);
        let events=d.decode("claude",r#"{"type":"result","usage":{"input_tokens":300,"cache_read_input_tokens":1900,"cache_creation_input_tokens":200,"output_tokens":50},"modelUsage":{"claude-fable-5-1":{"contextWindow":1000000,"thinkingTokens":10}}}"#);
        let RunEvent::Usage { usage } = events.last().unwrap() else {
            panic!("Missing usage")
        };
        assert_eq!(usage.input, Some(2400));
        assert_eq!(usage.context_input, Some(1200));
        assert_eq!(usage.cached_input, Some(1900));
        assert_eq!(usage.context_window, Some(1000000));
    }
    #[test]
    fn claude_reply_usage_covers_its_turns_and_subtracts_the_process_running_total() {
        // The process had already reported 0.005 before this reply started.
        let mut d = Decoder {
            cost_baseline: Some(0.005),
            ..Default::default()
        };
        d.decode("claude",r#"{"type":"assistant","message":{"model":"claude-fable-5-1","content":[],"usage":{"input_tokens":10,"cache_read_input_tokens":90}}}"#);
        d.decode("claude",r#"{"type":"result","usage":{"input_tokens":10,"cache_read_input_tokens":90,"output_tokens":5,"output_tokens_details":{"thinking_tokens":3}},"total_cost_usd":0.01,"modelUsage":{"claude-fable-5-1":{"thinkingTokens":900}}}"#);
        d.decode("claude",r#"{"type":"assistant","message":{"model":"claude-fable-5-1","content":[],"usage":{"input_tokens":20,"cache_read_input_tokens":180}}}"#);
        let events = d.decode("claude",r#"{"type":"result","usage":{"input_tokens":20,"cache_read_input_tokens":180,"output_tokens":7,"output_tokens_details":{"thinking_tokens":4}},"total_cost_usd":0.03,"modelUsage":{"claude-fable-5-1":{"thinkingTokens":907}}}"#);
        let RunEvent::Usage { usage } = events.last().unwrap() else {
            panic!("Missing usage")
        };
        assert_eq!(
            (usage.input, usage.output, usage.cached_input),
            (Some(300), Some(12), Some(270))
        );
        // Reasoning comes from each turn, not modelUsage's running total.
        assert_eq!(usage.reasoning_output, Some(7));
        assert_eq!(usage.context_input, Some(200));
        assert!((usage.cost_usd.unwrap() - 0.025).abs() < 1e-12);
        assert_eq!(usage.cost_from, Some(0.005));
        assert_eq!(usage.scope.as_deref(), Some("reply"));
        // A lower total, such as a zeroed failure result, leaves the cost unknown.
        let mut d = Decoder {
            cost_baseline: Some(0.005),
            ..Default::default()
        };
        let result = r#"{"type":"result","usage":{"output_tokens":1},"total_cost_usd":0.004}"#;
        let RunEvent::Usage { usage } = d.decode("claude", result).pop().unwrap() else {
            panic!("Missing usage")
        };
        assert_eq!((usage.cost_usd, usage.cost_from), (None, None));
        assert_eq!(usage.reasoning_output, None);
        // Where the total began is unknown, the reply keeps all of it and says so.
        let RunEvent::Usage { usage } = Decoder::default().decode("claude", result).pop().unwrap()
        else {
            panic!("Missing usage")
        };
        assert_eq!((usage.cost_usd, usage.cost_from), (Some(0.004), None));
        assert!(serde_json::to_value(&usage)
            .unwrap()
            .get("costFrom")
            .is_none());
    }
    #[test]
    fn a_resumed_claude_session_goes_on_from_the_total_its_last_cli_saved() {
        let result = |total: f64, own: Option<Value>, failed: bool| {
            let mut result =
                serde_json::json!({"type":"result","is_error":failed,"total_cost_usd":total});
            if let Some(own) = own {
                result["model_usage_since_last_result"] = own;
            }
            result
        };
        let spent = |costs: &[f64]| {
            let models = costs.iter().enumerate();
            Some(Value::Object(
                models
                    .map(|(n, cost)| (format!("model-{n}"), serde_json::json!({"costUSD":cost})))
                    .collect(),
            ))
        };
        // A new session's CLI counts from nothing, and from its last result after that.
        let mut last = Some(0.0);
        assert_eq!(
            follow_cost(&mut last, &result(0.25, spent(&[0.25]), false)),
            None
        );
        assert_eq!(last, Some(0.25));
        // A failed result can carry a zeroed total, which changes nothing.
        assert_eq!(follow_cost(&mut last, &result(0.0, None, true)), None);
        assert_eq!(last, Some(0.25));
        assert_eq!(follow_cost(&mut last, &result(0.5, None, true)), None);
        assert_eq!(last, Some(0.5));
        // A resumed session's first result holds what it cost before: the models' parts say how
        // much is this CLI's own.
        let mut last = None;
        assert_eq!(
            follow_cost(&mut last, &result(8.0, spent(&[0.5, 0.25]), false)),
            Some(7.25)
        );
        assert_eq!(last, Some(8.0));
        assert_eq!(
            follow_cost(&mut last, &result(9.0, spent(&[1.0]), false)),
            None
        );
        assert_eq!(last, Some(9.0));
        // A first request the account's limit refused cost nothing.
        let mut last = None;
        assert_eq!(
            follow_cost(&mut last, &result(8.0, spent(&[]), true)),
            Some(8.0)
        );
        // Rounding never takes the start below nothing.
        let mut last = None;
        assert_eq!(
            follow_cost(&mut last, &result(0.3, spent(&[0.1, 0.2]), false)),
            Some(0.0)
        );
        // A failed result that does not say leaves it to the next; an older CLI never says, and
        // its next reply still counts from the last total.
        let mut last = None;
        assert_eq!(follow_cost(&mut last, &result(0.0, None, true)), None);
        assert_eq!(last, None);
        assert_eq!(follow_cost(&mut last, &result(8.0, None, false)), None);
        assert_eq!(last, Some(8.0));
        // Unreadable totals and parts count as missing.
        let mut last = None;
        let odd = serde_json::json!({"a":{"costUSD":"0.5"}});
        assert_eq!(
            follow_cost(&mut last, &result(-1.0, spent(&[1.0]), false)),
            None
        );
        assert_eq!(last, None);
        assert_eq!(follow_cost(&mut last, &result(8.0, Some(odd), false)), None);
        assert_eq!(last, Some(8.0));
    }
    #[test]
    fn missing_last_claude_request_never_reuses_earlier_context_or_cumulative_totals() {
        let mut d = Decoder::default();
        d.decode("claude",r#"{"type":"assistant","message":{"model":"claude-haiku","usage":{"input_tokens":100}}}"#);
        d.decode(
            "claude",
            r#"{"type":"assistant","message":{"model":"claude-haiku"}}"#,
        );
        let events = d.decode(
            "claude",
            r#"{"type":"result","usage":{"input_tokens":5000,"output_tokens":20}}"#,
        );
        let RunEvent::Usage { usage } = events.last().unwrap() else {
            panic!("Missing usage")
        };
        assert_eq!(usage.input, Some(5000));
        assert_eq!(usage.context_input, None);
    }
    #[test]
    fn claude_readings_say_how_long_the_prompt_cache_lasts() {
        let readings = |events: Vec<RunEvent>| -> Vec<TokenUsage> {
            events
                .into_iter()
                .filter_map(|e| match e {
                    RunEvent::Usage { usage } => Some(usage),
                    _ => None,
                })
                .collect()
        };
        let start = |id: &str, hour: u64| {
            serde_json::json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_start","message":{"id":id,"model":"claude-opus-5-5","usage":{"input_tokens":2,"cache_read_input_tokens":9000,"cache_creation_input_tokens":hour,"cache_creation":{"ephemeral_1h_input_tokens":hour,"ephemeral_5m_input_tokens":0}}}}}).to_string()
        };
        let mut d = Decoder::default();
        // A reply before this change, and Codex, report no cache.
        assert_eq!(TokenUsage::default().cache, None);
        let first = readings(d.decode("claude", &start("m1", 905)));
        let cache = first[0].cache.clone().expect("The request's cache");
        assert_eq!(cache.ttl, prompt_cache::HOUR);
        let began = chrono::DateTime::parse_from_rfc3339(&cache.at).unwrap();
        let now = chrono::DateTime::parse_from_rfc3339(&prompt_cache::now().unwrap()).unwrap();
        assert!((now - began).num_seconds().abs() < 60);
        // Its blocks keep the time it began, and a sub-agent's requests keep their own cache.
        let block = r#"{"type":"assistant","message":{"id":"m1","model":"claude-opus-5-5","usage":{"input_tokens":2,"cache_read_input_tokens":9000,"cache_creation_input_tokens":905,"cache_creation":{"ephemeral_1h_input_tokens":905,"ephemeral_5m_input_tokens":0}},"content":[]}}"#;
        assert!(readings(d.decode("claude", block)).is_empty());
        let mut child: Value = serde_json::from_str(&start("c1", 50)).unwrap();
        child["parent_tool_use_id"] = serde_json::json!("call");
        assert!(readings(d.decode("claude", &child.to_string())).is_empty());
        // Claude Code's own messages ran no request.
        let own = r#"{"type":"assistant","message":{"id":"s","model":"<synthetic>","usage":{"input_tokens":0},"content":[]}}"#;
        assert!(readings(d.decode("claude", own)).is_empty());
        // The result keeps the cache of the reply's latest request.
        let result = readings(d.decode("claude", r#"{"type":"result","usage":{"input_tokens":2,"cache_read_input_tokens":9000,"output_tokens":4}}"#));
        assert_eq!(result[0].cache, Some(cache.clone()));
        assert_eq!(
            serde_json::to_value(&result[0]).unwrap()["cache"],
            serde_json::json!({"at": cache.at, "ttl": 3600})
        );
        // A compaction leaves nothing cached until the next request writes the summary.
        let compacted = readings(d.decode(
            "claude",
            r#"{"type":"system","subtype":"compact_boundary","uuid":"b","compact_metadata":{"trigger":"auto"}}"#,
        ));
        assert!(compacted.iter().all(|u| u.cache.is_none()));
        let result = readings(d.decode(
            "claude",
            r#"{"type":"result","usage":{"input_tokens":2,"output_tokens":4}}"#,
        ));
        assert_eq!(result[0].cache, None);
        let next = readings(d.decode("claude", &start("m2", 0)));
        assert_eq!(
            next[0].cache.as_ref().map(|c| c.ttl),
            Some(prompt_cache::HOUR)
        );
    }
    #[test]
    fn claude_reports_each_requests_context_while_its_turn_runs() {
        let readings = |events: Vec<RunEvent>| -> Vec<TokenUsage> {
            events
                .into_iter()
                .filter_map(|e| match e {
                    RunEvent::Usage { usage } => Some(usage),
                    _ => None,
                })
                .collect()
        };
        let start = |id: &str, usage: Value| {
            serde_json::json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_start","message":{"id":id,"model":"claude-opus-5-5","usage":usage}}}).to_string()
        };
        let mut d = Decoder::default();
        // The first request's input is known as its response starts, long before the result.
        let first = readings(d.decode("claude", &start("m1", serde_json::json!({"input_tokens":10,"cache_creation_input_tokens":5260,"cache_read_input_tokens":4286,"output_tokens":3}))));
        let [reading] = first.as_slice() else {
            panic!("Expected one reading: {first:?}")
        };
        assert_eq!(reading.context_input, Some(9556));
        assert_eq!(reading.model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(reading.scope.as_deref(), Some("reply"));
        // Counts, cost and window come only with a result.
        assert_eq!(
            (
                reading.input,
                reading.output,
                reading.cost_usd,
                reading.context_window
            ),
            (None, None, None, None)
        );
        // Its blocks repeat the same input, and a sub-agent's requests are its own.
        let block = r#"{"type":"assistant","message":{"id":"m1","model":"claude-opus-5-5","usage":{"input_tokens":10,"cache_creation_input_tokens":5260,"cache_read_input_tokens":4286},"content":[{"type":"thinking","thinking":""}]}}"#;
        assert!(readings(d.decode("claude", block)).is_empty());
        let mut child: Value =
            serde_json::from_str(&start("c1", serde_json::json!({"input_tokens":90000}))).unwrap();
        child["parent_tool_use_id"] = serde_json::json!("call");
        assert!(readings(d.decode("claude", &child.to_string())).is_empty());
        // A start without usage leaves the reading to its blocks.
        assert!(readings(d.decode("claude", &start("m2", Value::Null))).is_empty());
        let next = readings(d.decode("claude", r#"{"type":"assistant","message":{"id":"m2","model":"claude-opus-5-5","usage":{"input_tokens":20,"cache_read_input_tokens":9600},"content":[]}}"#));
        assert_eq!(
            next.iter().map(|u| u.context_input).collect::<Vec<_>>(),
            [Some(9620)]
        );
        // A turn after the result, once background work reports, keeps the reply's counts.
        d.decode("claude", r#"{"type":"result","usage":{"input_tokens":30,"cache_read_input_tokens":13886,"cache_creation_input_tokens":5260,"output_tokens":40},"total_cost_usd":0.02,"modelUsage":{"claude-opus-5-5":{"contextWindow":1000000}}}"#);
        let later = readings(d.decode(
            "claude",
            &start(
                "m3",
                serde_json::json!({"input_tokens":5,"cache_read_input_tokens":9700}),
            ),
        ));
        let [reading] = later.as_slice() else {
            panic!("Expected one reading: {later:?}")
        };
        assert_eq!(reading.context_input, Some(9705));
        assert_eq!(
            (
                reading.input,
                reading.output,
                reading.cost_usd,
                reading.context_window
            ),
            (Some(19176), Some(40), Some(0.02), Some(1000000))
        );
        // Claude Code's own messages ran no request.
        let own = r#"{"type":"assistant","message":{"id":"s","model":"<synthetic>","usage":{"input_tokens":0},"content":[{"type":"text","text":"No response requested."}]}}"#;
        assert!(readings(d.decode("claude", own)).is_empty());
        // A compaction drops the page's reading, so the next request reports one, however
        // close to the last it reads.
        d.decode(
            "claude",
            r#"{"type":"system","subtype":"compact_boundary","uuid":"b","compact_metadata":{"trigger":"auto"}}"#,
        );
        let again = readings(d.decode(
            "claude",
            &start(
                "m4",
                serde_json::json!({"input_tokens":5,"cache_read_input_tokens":9700}),
            ),
        ));
        assert_eq!(
            again.iter().map(|u| u.context_input).collect::<Vec<_>>(),
            [Some(9705)]
        );
        // A request another model answers, such as a fallback, is not measured by the first
        // model's window.
        let fallback = start(
            "m5",
            serde_json::json!({"input_tokens":5,"cache_read_input_tokens":9800}),
        )
        .replace("claude-opus-5-5", "claude-sonnet-5-5");
        let fallback = readings(d.decode("claude", &fallback));
        let [reading] = fallback.as_slice() else {
            panic!("Expected one reading: {fallback:?}")
        };
        assert_eq!(reading.model.as_deref(), Some("claude-sonnet-5-5"));
        assert_eq!(
            (reading.context_input, reading.context_window),
            (Some(9805), None)
        );
    }
    #[test]
    fn claude_readings_carry_the_window_claude_code_compacts_in() {
        let readings = |events: Vec<RunEvent>| -> Vec<TokenUsage> {
            events
                .into_iter()
                .filter_map(|e| match e {
                    RunEvent::Usage { usage } => Some(usage),
                    _ => None,
                })
                .collect()
        };
        let start = |model: &str| serde_json::json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_start","message":{"id":"m","model":model,"usage":{"input_tokens":5,"cache_read_input_tokens":9700}}}});
        let mut d = Decoder::default();
        // The runner writes the question as it reads the line that begins the request.
        let begins = start("claude-opus-5-5");
        let question = d.compact_question(&begins, 1).expect("the request asks");
        let first = readings(d.decode("claude", &begins.to_string()));
        assert_eq!(
            first
                .iter()
                .map(|u| (u.context_input, u.compact_window))
                .collect::<Vec<_>>(),
            [(Some(9705), None)]
        );
        let id = serde_json::from_str::<Value>(&question).unwrap()["request_id"].clone();
        let answer = serde_json::json!({"type":"control_response","response":{"subtype":"success","request_id":id,"response":{"model":"claude-opus-5-5","rawMaxTokens":400000,"maxTokens":400000,"autoCompactThreshold":367000,"isAutoCompactEnabled":true,"autocompactSource":"experiment"}}});
        let answered = readings(d.decode("claude", &answer.to_string()));
        assert_eq!(
            answered
                .iter()
                .map(|u| (u.context_input, u.compact_window, u.compact_at))
                .collect::<Vec<_>>(),
            [(Some(9705), Some(400000), Some(367000))]
        );
        // The same answer again changes nothing.
        assert!(readings(d.decode("claude", &answer.to_string())).is_empty());
        // The result keeps it beside the model's own window.
        let result = readings(d.decode("claude", r#"{"type":"result","usage":{"input_tokens":5,"cache_read_input_tokens":9700,"output_tokens":3},"modelUsage":{"claude-opus-5-5":{"contextWindow":1000000}}}"#));
        assert_eq!(
            result
                .iter()
                .map(|u| (u.context_window, u.compact_window, u.compact_at))
                .collect::<Vec<_>>(),
            [(Some(1000000), Some(400000), Some(367000))]
        );
        // A request another model answers is not measured by it, and asks again.
        let fallback = start("claude-sonnet-5-5");
        assert!(d.compact_question(&fallback, 1).is_some());
        let other = readings(d.decode("claude", &fallback.to_string()));
        assert_eq!(
            other
                .iter()
                .map(|u| (u.model.as_deref(), u.compact_window, u.compact_at))
                .collect::<Vec<_>>(),
            [(Some("claude-sonnet-5-5"), None, None)]
        );
    }
    #[test]
    fn missing_usage_is_unknown_and_cached_tokens_are_a_subset() {
        let mut d = Decoder::default();
        let events=d.decode("codex",r#"{"type":"turn.completed","usage":{"input_tokens":100,"cached_input_tokens":80,"output_tokens":20}}"#);
        let RunEvent::Usage { usage } = events.last().unwrap() else {
            panic!("Missing usage")
        };
        assert_eq!(usage.input, Some(100));
        assert_eq!(usage.cached_input, Some(80));
        let events = d.decode("codex", r#"{"type":"turn.completed"}"#);
        let RunEvent::Usage { usage } = events.last().unwrap() else {
            panic!("Missing usage")
        };
        assert_eq!(usage.input, None);
        assert_eq!(usage.output, None);
    }
    #[test]
    fn codex_updates_do_not_duplicate_text() {
        let mut d = Decoder::default();
        d.decode(
            "codex",
            r#"{"type":"item.updated","item":{"id":"a","type":"agent_message","text":"Hel"}}"#,
        );
        d.decode(
            "codex",
            r#"{"type":"item.completed","item":{"id":"a","type":"agent_message","text":"Hello"}}"#,
        );
        d.decode(
            "codex",
            r#"{"type":"item.completed","item":{"id":"b","type":"agent_message","text":"World"}}"#,
        );
        assert_eq!(d.text, "Hello\n\nWorld");
    }
    #[test]
    fn claude_deltas_and_final_are_reconciled() {
        let mut d = Decoder::default();
        d.decode(
            "claude",
            r#"{"type":"stream_event","event":{"delta":{"type":"text_delta","text":"Olá ✨"}}}"#,
        );
        d.decode(
            "claude",
            r#"{"type":"result","is_error":false,"result":"Olá ✨"}"#,
        );
        assert_eq!(d.text, "Olá ✨");
        assert!(d.failure.is_none());
    }
    #[test]
    fn gemini_only_renders_assistant_content() {
        let mut d = Decoder::default();
        d.decode(
            "gemini",
            r#"{"event":"step_update","step_update":{"step_type":"user_input","text_delta":"secret prompt"}}"#,
        );
        d.decode(
            "gemini",
            r#"{"event":"step_update","step_update":{"step_type":"agent_response","state":"ACTIVE","text_delta":"One "}}"#,
        );
        d.decode(
            "gemini",
            r#"{"event":"step_update","step_update":{"step_type":"agent_response","state":"DONE","text_delta":"two"}}"#,
        );
        assert_eq!(d.text, "One two");
        assert!(!d.completed);
        d.decode("gemini", r#"{"event":"result","result":{"status":"SUCCESS","response":"One two","usage":{"input_tokens":12,"output_tokens":3}}}"#);
        assert_eq!(d.text, "One two");
        assert!(d.completed);
        assert!(d.decode("gemini", "not JSON").is_empty());
    }
    #[test]
    fn provider_errors_are_not_successes() {
        for (p, line) in [
            (
                "codex",
                r#"{"type":"turn.failed","error":{"message":"quota"}}"#,
            ),
            (
                "claude",
                r#"{"type":"result","is_error":true,"errors":["quota"]}"#,
            ),
            (
                "gemini",
                r#"{"event":"result","result":{"status":"ERROR","error":"quota"}}"#,
            ),
        ] {
            let mut d = Decoder::default();
            d.decode(p, line);
            assert!(d.failure.as_deref().unwrap().contains("quota"));
        }
    }
    #[test]
    fn claude_usage_limits_stay_apart_from_the_reply_its_model_and_context() {
        let mut d = Decoder::default();
        d.decode("claude", r#"{"type":"assistant","message":{"id":"msg_1","model":"claude-opus-5-5","usage":{"input_tokens":100,"cache_read_input_tokens":900},"content":[{"type":"text","text":"Reading the generator."}]}}"#);
        let limit = r#"{"type":"assistant","parent_tool_use_id":null,"error":"rate_limit","is_api_error_message":true,"message":{"id":"b5b9d6d0","model":"<synthetic>","usage":{"input_tokens":0,"output_tokens":0},"content":[{"type":"text","text":"You've hit your session limit · resets 1:50pm (America/Sao_Paulo)"}]}}"#;
        let events = d.decode("claude", limit);
        let [RunEvent::UsageLimit { usage_limit }] = events.as_slice() else {
            panic!("Expected only the limit: {events:?}")
        };
        let line = "You've hit your session limit · resets 1:50pm (America/Sao_Paulo)";
        assert_eq!((usage_limit.revision, usage_limit.text.as_str()), (1, line));
        assert_eq!(
            serde_json::to_value(&events[0]).unwrap(),
            serde_json::json!({"kind":"usagelimit","usageLimit":{"revision":1,"text":line}})
        );
        // A later turn stopped by the same limit adds nothing.
        assert!(d.decode("claude", limit).is_empty());
        assert_eq!(d.text, "Reading the generator.");
        // Even a result that did not say it failed is not the answer.
        let events = d.decode("claude", &serde_json::json!({"type":"result","subtype":"success","is_error":false,"result":line,"usage":{"input_tokens":5}}).to_string());
        let Some(RunEvent::Usage { usage }) = events.last() else {
            panic!("Missing usage")
        };
        assert_eq!(usage.model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(usage.context_input, Some(1000));
        assert!(d.failure.is_some());
        assert!(!events.iter().any(|e| matches!(e, RunEvent::Text { .. })));
        let next = d.decode("claude", &limit.replace("session limit", "weekly limit"));
        let [RunEvent::UsageLimit { usage_limit }] = next.as_slice() else {
            panic!("A new limit follows")
        };
        assert_eq!(usage_limit.revision, 2);
        // Other messages Claude Code writes itself keep their text, but not the model.
        let mut d = Decoder::default();
        d.decode("claude", r#"{"type":"assistant","message":{"model":"claude-opus-5-5","usage":{"input_tokens":7},"content":[]}}"#);
        let events = d.decode("claude", r#"{"type":"assistant","message":{"id":"s","model":"<synthetic>","usage":{"input_tokens":0},"content":[{"type":"text","text":"No response requested."}]}}"#);
        assert!(matches!(events.as_slice(), [RunEvent::Progress { .. }]));
        assert_eq!(d.model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(d.context_input, Some(7));
        assert!(d.usage_limit.is_none());
    }
    #[test]
    fn codex_usage_limits_come_from_the_failed_turn_of_the_root_thread() {
        let line = "You’ve hit your usage limit. Try again at 3:05 PM.";
        let error = serde_json::json!({"message":line,"codexErrorInfo":"usageLimitExceeded","additionalDetails":null});
        let mut d = Decoder::default();
        let decode = |d: &mut Decoder, value: Value| d.decode_codex_server(&value, "root");
        let retrying = serde_json::json!({"method":"error","params":{"threadId":"root","turnId":"t","willRetry":true,"error":error}});
        assert!(decode(&mut d, retrying).is_empty());
        let child = serde_json::json!({"method":"error","params":{"threadId":"child","turnId":"c","willRetry":false,"error":error}});
        assert!(decode(&mut d, child).is_empty());
        let failed = serde_json::json!({"method":"error","params":{"threadId":"root","turnId":"t","willRetry":false,"error":error}});
        let events = decode(&mut d, failed);
        assert!(
            matches!(events.as_slice(), [RunEvent::UsageLimit { usage_limit }] if usage_limit.text == line)
        );
        decode(
            &mut d,
            serde_json::json!({"method":"item/agentMessage/delta","params":{"threadId":"root","itemId":"note","delta":"Widening the map next."}}),
        );
        let ended = serde_json::json!({"method":"turn/completed","params":{"threadId":"root","turn":{"id":"t","status":"failed","error":error}}});
        // The same limit is not reported twice, and commentary before it is not the answer.
        assert!(!decode(&mut d, ended)
            .iter()
            .any(|e| matches!(e, RunEvent::UsageLimit { .. } | RunEvent::Text { .. })));
        let mut d = Decoder::default();
        let other = serde_json::json!({"method":"turn/completed","params":{"threadId":"root","turn":{"id":"t","status":"failed","error":{"message":"Too many requests","codexErrorInfo":"rateLimitExceeded"}}}});
        assert!(decode(&mut d, other).is_empty());
        assert!(d.usage_limit.is_none());
    }
    #[test]
    fn a_codex_reroute_names_the_model_that_answered_the_root_thread() {
        let mut d = Decoder::default();
        let decode = |d: &mut Decoder, value: Value| d.decode_codex_server(&value, "root");
        d.reported_model(Some("gpt-6.3-astra"));
        let rerouted = |thread: &str| serde_json::json!({"method":"model/rerouted","params":{"threadId":thread,"turnId":"t","fromModel":"gpt-6.3-astra","toModel":"gpt-5.6-terra","reason":"highRiskCyberActivity"}});
        // A sub-agent's request answered by another model leaves the reply's model alone.
        assert!(decode(&mut d, rerouted("child")).is_empty());
        let events = decode(&mut d, rerouted("root"));
        assert_eq!(
            serde_json::to_value(&events).unwrap(),
            serde_json::json!([{"kind":"rerouted","rerouted":{"from":"gpt-6.3-astra","to":"gpt-5.6-terra","reason":"highRiskCyberActivity"}}])
        );
        let usage = decode(
            &mut d,
            serde_json::json!({"method":"thread/tokenUsage/updated","params":{"threadId":"root","tokenUsage":{"total":{"inputTokens":10},"last":{"inputTokens":10},"modelContextWindow":1000}}}),
        );
        assert_eq!(
            serde_json::to_value(usage).unwrap()[0]["model"],
            "gpt-5.6-terra"
        );
        // A reroute to the same model, or one naming no model, is nothing to tell.
        let same = serde_json::json!({"method":"model/rerouted","params":{"threadId":"root","turnId":"t","fromModel":"gpt-5.6-terra","toModel":"gpt-5.6-terra","reason":"highRiskCyberActivity"}});
        assert!(decode(&mut d, same).is_empty());
        let blank = serde_json::json!({"method":"model/rerouted","params":{"threadId":"root","turnId":"t","fromModel":"","toModel":"gpt-5.6-terra"}});
        assert!(decode(&mut d, blank).is_empty());
    }
    #[test]
    fn codex_safety_checks_are_notes_of_the_reply() {
        let mut d = Decoder::default();
        let decode = |d: &mut Decoder, value: Value| d.decode_codex_server(&value, "root");
        let note = |events: Vec<RunEvent>| match events.as_slice() {
            [RunEvent::Activity { text }] => Some(text.clone()),
            _ => None,
        };
        let buffering = |shown: bool| serde_json::json!({"method":"model/safetyBuffering/updated","params":{"threadId":"root","turnId":"t","model":"gpt-6.3-astra","useCases":[],"reasons":[],"showBufferingUi":shown,"fasterModel":null}});
        assert_eq!(note(decode(&mut d, buffering(false))), None);
        assert_eq!(
            note(decode(&mut d, buffering(true))).as_deref(),
            Some(SAFETY_BUFFERING)
        );
        let verified = |what: &str| serde_json::json!({"method":"model/verification","params":{"threadId":"root","turnId":"t","verifications":[what]}});
        assert_eq!(note(decode(&mut d, verified("somethingElse"))), None);
        assert_eq!(
            note(decode(&mut d, verified("trustedAccessForCyber"))).as_deref(),
            Some(CYBER_CHECKS)
        );
    }
    #[test]
    fn gemini_non_success_results_are_failures_even_with_partial_text() {
        for status in ["ERROR", "CANCELLED", "TIMEOUT", "UNKNOWN"] {
            let mut d = Decoder::default();
            d.decode("gemini", &serde_json::json!({"event":"result","result":{"status":status,"response":"partial"}}).to_string());
            assert!(d.failure.is_some());
            assert!(d.text.is_empty());
        }
    }
}
