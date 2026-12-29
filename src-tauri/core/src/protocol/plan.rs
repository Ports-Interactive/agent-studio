//! A reply's plan, as its own agent reports it through a tool, never as its text has it. Claude Code
//! has its task tools off for current models, so each chat turns them on for its own process alone
//! (`CLAUDE_CODE_ENABLE_TODO_TOOLS`), and Codex offers its own planner with some models only, so a
//! chat brings one along (`studio_update_plan`, providers/codex_chat.rs).
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub id: String,
    pub title: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_form: Option<String>,
}
/// The plans the replies of a conversation made, the newest last, each with its steps as its reply left them. No two
/// have a task in common.
pub type Plans = Vec<Arc<[Step]>>;
/// Lets go of the plans that have one of the tasks a later reply tells of: it went on with theirs, or its session
/// began anew, and numbers its own from the first again.
pub fn replace(plans: &mut Plans, steps: &[Step]) {
    let is_told = |step: &Step| steps.iter().any(|told| told.id == step.id);
    plans.retain(|earlier| !earlier.iter().any(is_told));
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Plan {
    pub revision: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explanation: Option<String>,
    pub steps: Vec<Step>,
}
fn text(v: &Value, key: &str) -> Option<String> {
    v[key]
        .as_str()
        .map(|s| s.chars().filter(|c| !c.is_control()).collect::<String>())
        .filter(|s| !s.trim().is_empty())
}
fn status(v: &Value) -> Option<String> {
    Some(
        match v.as_str()? {
            "pending" => "pending",
            "in_progress" | "inProgress" | "running" => "running",
            "completed" | "complete" => "complete",
            _ => return None,
        }
        .into(),
    )
}
fn step(v: &Value, id: String, title_key: &str) -> Option<Step> {
    Some(Step {
        id,
        title: text(v, title_key)?,
        status: status(&v["status"])?,
        active_form: text(v, "activeForm"),
    })
}
#[derive(Default)]
pub struct PlanDecoder {
    current: Plan,
    pending: HashMap<String, (String, Value)>,
    /// The plans made before this reply, whose tasks Claude Code keeps for the whole session, but for the one
    /// this reply goes on with.
    earlier: Plans,
}
impl PlanDecoder {
    /// The reply goes on in a session whose earlier replies made these plans.
    pub fn after(&mut self, earlier: Plans) {
        self.earlier = earlier;
    }
    /// The plans as this reply leaves them, for the one after it.
    pub fn plans(&self) -> Plans {
        let own = (!self.current.steps.is_empty()).then(|| self.current.steps.as_slice().into());
        self.earlier.iter().cloned().chain(own).collect()
    }
    /// Has `plan` go on with the earlier one that holds the task `id`, once its agent takes that up again: a call
    /// names only the task it is about. Answers whether there was one.
    fn take_up(&mut self, plan: &mut Plan, id: &str) -> bool {
        let holds = |steps: &[Step]| steps.iter().any(|step| step.id == id);
        if holds(&plan.steps) {
            return false;
        }
        let Some(at) = self.earlier.iter().position(|steps| holds(steps)) else {
            return false;
        };
        let taken = self.earlier.remove(at);
        plan.steps.splice(..0, taken.iter().cloned());
        // Claude Code numbers the tasks of a session as they are made.
        plan.steps
            .sort_by_key(|step| step.id.parse().unwrap_or(u64::MAX));
        true
    }
    /// Tells of `next` where it says something new. A plan that is `whole` does so as a reply's first word also
    /// where it has no steps: an earlier reply left some.
    fn publish(&mut self, mut next: Plan, whole: bool) -> Option<Plan> {
        let is_first = whole && self.current.revision == 0;
        next.revision = self.current.revision;
        if next == self.current && !is_first {
            return None;
        }
        next.revision += 1;
        replace(&mut self.earlier, &next.steps);
        self.current = next.clone();
        Some(next)
    }
    pub fn codex(&mut self, params: &Value) -> Option<Plan> {
        let rows = params["plan"].as_array()?;
        let steps = rows
            .iter()
            .enumerate()
            .map(|(i, row)| step(row, i.to_string(), "step"))
            .collect::<Option<Vec<_>>>()?;
        let plan = Plan {
            revision: 0,
            steps,
            explanation: text(params, "explanation"),
        };
        self.publish(plan, true)
    }
    /// An Agent Client Protocol `plan` update (Antigravity's `agy acp`), which replaces the whole
    /// plan each time: its `entries`, each with `content` and `status`, as the ACP specification
    /// names them.
    pub fn acp(&mut self, update: &Value) -> Option<Plan> {
        let rows = update["entries"].as_array()?;
        let steps = rows
            .iter()
            .enumerate()
            .map(|(i, row)| step(row, i.to_string(), "content"))
            .collect::<Option<Vec<_>>>()?;
        let plan = Plan {
            revision: 0,
            steps,
            explanation: None,
        };
        self.publish(plan, true)
    }
    pub fn claude(&mut self, v: &Value) -> Option<Plan> {
        if v["parent_tool_use_id"].as_str().is_some() {
            return None;
        }
        let mut changed = None;
        for block in v["message"]["content"].as_array().into_iter().flatten() {
            if block["type"] == "tool_use" {
                let name = block["name"].as_str().unwrap_or_default();
                if matches!(
                    name,
                    "TodoWrite" | "TaskCreate" | "TaskUpdate" | "TaskList" | "TaskGet"
                ) {
                    if let Some(id) = text(block, "id") {
                        self.pending
                            .insert(id, (name.into(), block["input"].clone()));
                    }
                }
            } else if block["type"] == "tool_result" {
                let Some(id) = text(block, "tool_use_id") else {
                    continue;
                };
                let Some((name, input)) = self.pending.remove(&id) else {
                    continue;
                };
                if block["is_error"] == true {
                    continue;
                }
                let mut result = v["tool_use_result"].clone();
                if !result.is_object() && !result.is_array() {
                    let raw = block["content"]
                        .as_str()
                        .map(String::from)
                        .unwrap_or_else(|| {
                            block["content"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|b| b["text"].as_str())
                                .collect::<Vec<_>>()
                                .join("\n")
                        });
                    result = serde_json::from_str(&raw).unwrap_or(Value::Null);
                }
                let mut next = self.current.clone();
                // Whether it tells of all that is left of the plan.
                let mut whole = matches!(&*name, "TodoWrite" | "TaskList");
                if result["success"] == false {
                    continue;
                }
                match name.as_str() {
                    "TodoWrite" => {
                        let Some(rows) = input["todos"].as_array() else {
                            continue;
                        };
                        let Some(steps) = rows
                            .iter()
                            .enumerate()
                            .map(|(i, row)| step(row, i.to_string(), "content"))
                            .collect::<Option<Vec<_>>>()
                        else {
                            continue;
                        };
                        next.steps = steps;
                    }
                    "TaskCreate" => {
                        let task = &result["task"];
                        let Some(task_id) = text(task, "id").or_else(|| text(&result, "taskId"))
                        else {
                            continue;
                        };
                        let Some(title) = text(&input, "subject") else {
                            continue;
                        };
                        if !next.steps.iter().any(|s| s.id == task_id) {
                            next.steps.push(Step {
                                id: task_id,
                                title,
                                status: "pending".into(),
                                active_form: text(&input, "activeForm"),
                            });
                        }
                    }
                    "TaskUpdate" => {
                        let Some(task_id) = text(&input, "taskId") else {
                            continue;
                        };
                        whole = self.take_up(&mut next, &task_id);
                        if input["status"] == "deleted" {
                            next.steps.retain(|s| s.id != task_id);
                        } else if let Some(item) = next.steps.iter_mut().find(|s| s.id == task_id) {
                            if let Some(value) = status(&input["status"]) {
                                item.status = value;
                            }
                            if let Some(value) = text(&input, "subject") {
                                item.title = value;
                            }
                            if let Some(value) = text(&input, "activeForm") {
                                item.active_form = Some(value);
                            }
                        }
                    }
                    "TaskList" => {
                        let Some(rows) = result.as_array().or_else(|| result["tasks"].as_array())
                        else {
                            continue;
                        };
                        let Some(steps) = rows
                            .iter()
                            .map(|row| step(row, text(row, "id")?, "subject"))
                            .collect::<Option<Vec<_>>>()
                        else {
                            continue;
                        };
                        next.steps = steps;
                    }
                    "TaskGet" => {
                        let task = if result["task"].is_object() {
                            &result["task"]
                        } else {
                            &result
                        };
                        let Some(item) = text(task, "id").and_then(|id| step(task, id, "subject"))
                        else {
                            continue;
                        };
                        whole = self.take_up(&mut next, &item.id);
                        if let Some(existing) = next.steps.iter_mut().find(|s| s.id == item.id) {
                            *existing = item;
                        } else {
                            next.steps.push(item);
                        }
                    }
                    _ => {}
                }
                if let Some(plan) = self.publish(next, whole) {
                    changed = Some(plan);
                }
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn call(
        decoder: &mut PlanDecoder,
        id: &str,
        name: &str,
        input: Value,
        result: Value,
        failed: bool,
    ) -> Option<Plan> {
        assert!(decoder.claude(&json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":id,"name":name,"input":input}]}})).is_none());
        decoder.claude(&json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":id,"is_error":failed}]},"tool_use_result":result}))
    }
    #[test]
    fn tasks_wait_for_success_keep_assigned_ids_and_ignore_children() {
        let mut d = PlanDecoder::default();
        assert!(call(
            &mut d,
            "bad",
            "TaskCreate",
            json!({"subject":"Failed"}),
            json!({"task":{"id":"1"}}),
            true
        )
        .is_none());
        let p = call(
            &mut d,
            "a",
            "TaskCreate",
            json!({"subject":"Inspect","description":"PRIVATE_DESCRIPTION"}),
            json!({"task":{"id":"7"}}),
            false,
        )
        .unwrap();
        assert_eq!(p.steps[0].id, "7");
        assert!(!serde_json::to_string(&p)
            .unwrap()
            .contains("PRIVATE_DESCRIPTION"));
        assert!(d.claude(&json!({"parent_tool_use_id":"child","message":{"content":[{"type":"tool_use","id":"c","name":"TaskUpdate","input":{"taskId":"7","status":"completed"}}]}})).is_none());
        assert!(call(
            &mut d,
            "b",
            "TaskUpdate",
            json!({"taskId":"7","status":"completed"}),
            json!({}),
            true
        )
        .is_none());
        assert!(call(
            &mut d,
            "unsuccessful",
            "TaskUpdate",
            json!({"taskId":"7","status":"completed"}),
            json!({"success":false}),
            false
        )
        .is_none());
        let p = call(
            &mut d,
            "c",
            "TaskUpdate",
            json!({"taskId":"7","status":"completed"}),
            json!({}),
            false,
        )
        .unwrap();
        assert_eq!(p.steps[0].status, "complete");
        assert_eq!(p.revision, 2);
    }
    #[test]
    fn a_reply_goes_on_with_the_plan_whose_task_it_takes_up() {
        let makes = |d: &mut PlanDecoder, id: &str, title: &str| {
            let (input, made) = (json!({"subject":title}), json!({"task":{"id":id}}));
            call(d, &format!("make-{id}"), "TaskCreate", input, made, false).unwrap()
        };
        let sets = |d: &mut PlanDecoder, id: &str, status: &str| {
            let input = json!({"taskId":id,"status":status});
            let told = json!({"success":true,"taskId":id});
            call(
                d,
                &format!("{id}-{status}"),
                "TaskUpdate",
                input,
                told,
                false,
            )
        };
        let told = |plan: &Plan| -> Vec<String> {
            let steps = plan.steps.iter();
            steps.map(|s| format!("{} {}", s.id, s.status)).collect()
        };
        let mut first = PlanDecoder::default();
        for (id, title) in [("1", "Read"), ("2", "Write"), ("3", "Test")] {
            makes(&mut first, id, title);
        }
        sets(&mut first, "1", "completed");
        sets(&mut first, "2", "in_progress");
        let [first] = &first.plans()[..] else {
            panic!("it leaves one plan");
        };

        // The next reply ends the step under way, and has the whole plan from then on.
        let mut next = PlanDecoder::default();
        next.after(vec![first.clone()]);
        assert_eq!(next.plans().first(), Some(first));
        let plan = sets(&mut next, "2", "completed").unwrap();
        assert_eq!(told(&plan), ["1 complete", "2 complete", "3 pending"]);
        assert_eq!((plan.revision, plan.steps[2].title.as_str()), (1, "Test"));
        let plan = sets(&mut next, "3", "in_progress").unwrap();
        assert_eq!(told(&plan), ["1 complete", "2 complete", "3 running"]);
        assert_eq!(next.plans(), [plan.steps.into()], "it stands for the first");

        // One with a plan of its own has that alone, whatever was left before, until it goes back to that.
        let step = |id: &str| Step {
            id: id.into(),
            title: id.into(),
            status: "pending".into(),
            active_form: None,
        };
        let mut own = PlanDecoder::default();
        own.after(vec![first.clone(), [step("9"), step("10")].into()]);
        assert_eq!(told(&makes(&mut own, "11", "Publish")), ["11 pending"]);
        assert!(
            sets(&mut own, "12", "completed").is_none(),
            "nobody told of it"
        );
        let plan = sets(&mut own, "3", "deleted").unwrap();
        assert_eq!(told(&plan), ["1 complete", "2 running", "11 pending"]);
        let plan = sets(&mut own, "10", "in_progress").unwrap();
        assert_eq!(
            told(&plan),
            [
                "1 complete",
                "2 running",
                "9 pending",
                "10 running",
                "11 pending"
            ]
        );
        // A session that began anew numbers its tasks from the first again, and has none of those of before.
        let mut anew = PlanDecoder::default();
        anew.after(vec![first.clone(), [step("9")].into()]);
        assert_eq!(told(&makes(&mut anew, "1", "Plan")), ["1 pending"]);
        assert!(sets(&mut anew, "2", "completed").is_none());
        let plan = sets(&mut anew, "1", "completed").unwrap();
        assert_eq!(told(&plan), ["1 complete"]);
        assert_eq!(anew.plans(), [[step("9")].into(), plan.steps.into()]);
        // One looked up comes with the others.
        let mut looks = PlanDecoder::default();
        looks.after(vec![[step("1"), step("2")].into()]);
        let task = json!({"task":{"id":"2","subject":"Named otherwise","status":"completed"}});
        let input = json!({"taskId":"2"});
        let plan = call(&mut looks, "get", "TaskGet", input, task, false).unwrap();
        assert_eq!(told(&plan), ["1 pending", "2 complete"]);
        assert_eq!(plan.steps[1].title, "Named otherwise");
    }
    #[test]
    fn a_task_deleted_from_an_earlier_plan_stays_gone() {
        let deletes = |d: &mut PlanDecoder, id: &str| {
            let input = json!({"taskId":id,"status":"deleted"});
            let told = json!({"success":true});
            call(d, id, "TaskUpdate", input, told, false)
        };
        let step = |id: &str| Step {
            id: id.into(),
            title: id.into(),
            status: "pending".into(),
            active_form: None,
        };
        let mut d = PlanDecoder::default();
        d.after(vec![[step("1"), step("2")].into()]);
        assert_eq!(deletes(&mut d, "2").unwrap().steps, [step("1")]);
        assert_eq!(d.plans(), [[step("1")].into()]);
        // With its last task gone a plan is told of as empty: the reply that made it still says otherwise.
        let mut d = PlanDecoder::default();
        d.after(vec![[step("1")].into()]);
        let plan = deletes(&mut d, "1").unwrap();
        assert_eq!((plan.steps.len(), plan.revision), (0, 1));
        assert_eq!(d.plans(), Plans::new());
        assert!(deletes(&mut d, "1").is_none());
    }
    #[test]
    fn a_reply_s_first_word_counts_though_it_is_that_there_is_no_plan() {
        let none = |plan: Option<Plan>| plan.is_some_and(|plan| plan.steps.is_empty());
        let mut codex = PlanDecoder::default();
        assert!(none(codex.codex(&json!({"plan":[]}))));
        assert!(codex.codex(&json!({"plan":[]})).is_none(), "said once");
        assert!(none(PlanDecoder::default().acp(&json!({"entries":[]}))));
        for (name, input, told) in [
            ("TodoWrite", json!({"todos":[]}), json!({})),
            ("TaskList", json!({}), json!({"tasks":[]})),
        ] {
            let mut d = PlanDecoder::default();
            assert!(none(call(&mut d, "a", name, input, told, false)), "{name}");
        }
        // One that names a task nobody told of says nothing of a plan.
        let (input, told) = (
            json!({"taskId":"7","status":"completed"}),
            json!({"success":true}),
        );
        let mut d = PlanDecoder::default();
        assert!(call(&mut d, "a", "TaskUpdate", input, told, false).is_none());
    }
    #[test]
    fn todo_and_codex_snapshots_replace_without_duplicate_revisions() {
        let mut d = PlanDecoder::default();
        let p = call(
            &mut d,
            "a",
            "TodoWrite",
            json!({"todos":[{"content":"Read","status":"in_progress","activeForm":"Reading"}]}),
            json!({}),
            false,
        )
        .unwrap();
        assert_eq!(p.steps[0].status, "running");
        let params = json!({"plan":[{"step":"Check","status":"inProgress"}]});
        assert_eq!(d.codex(&params).unwrap().steps[0].title, "Check");
        assert!(d.codex(&params).is_none());
        assert!(d
            .codex(&json!({"plan":[{"step":"bad","status":"invented"}]}))
            .is_none());
        assert!(d.codex(&json!({"plan":[]})).unwrap().steps.is_empty());
    }
    #[test]
    fn acp_plan_updates_replace_the_plan_by_their_entries() {
        let mut d = PlanDecoder::default();
        let update = json!({"sessionUpdate":"plan","entries":[
            {"content":"Read the module","priority":"high","status":"completed"},
            {"content":"Change the decoder","priority":"medium","status":"in_progress"},
            {"content":"Run the tests","priority":"low","status":"pending"}
        ]});
        let plan = d.acp(&update).unwrap();
        let steps: Vec<_> = plan
            .steps
            .iter()
            .map(|s| (s.title.as_str(), s.status.as_str()))
            .collect();
        assert_eq!(
            steps,
            [
                ("Read the module", "complete"),
                ("Change the decoder", "running"),
                ("Run the tests", "pending")
            ]
        );
        assert_eq!(plan.revision, 1);
        // The same plan again changes nothing; an entry of no known status is refused whole.
        assert!(d.acp(&update).is_none());
        assert!(d
            .acp(&json!({"entries":[{"content":"x","status":"invented"}]}))
            .is_none());
        assert!(d.acp(&json!({"sessionUpdate":"plan"})).is_none());
    }
    #[test]
    fn plans_keep_every_step_whole() {
        // Past the 64 steps of 1,000 characters earlier releases kept.
        let long = "Step ".repeat(400);
        let mut d = PlanDecoder::default();
        let rows: Vec<_> = (0..100)
            .map(|i| json!({"content":format!("{long}{i}"),"status":"pending"}))
            .collect();
        let p = call(
            &mut d,
            "a",
            "TodoWrite",
            json!({"todos":rows}),
            json!({}),
            false,
        )
        .unwrap();
        assert_eq!(p.steps.len(), 100);
        assert_eq!(p.steps[99].title, format!("{long}99"));
        for i in 0..70 {
            call(
                &mut d,
                &format!("create{i}"),
                "TaskCreate",
                json!({"subject":format!("Task {i}")}),
                json!({"task":{"id":format!("t{i}")}}),
                false,
            )
            .unwrap();
        }
        assert_eq!(d.current.steps.len(), 170);
        let rows: Vec<_> = (0..65)
            .map(|i| json!({"step":format!("Check {i}"),"status":"pending"}))
            .collect();
        assert_eq!(d.codex(&json!({"plan":rows})).unwrap().steps.len(), 65);
    }
}
