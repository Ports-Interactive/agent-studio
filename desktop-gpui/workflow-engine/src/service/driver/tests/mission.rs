use super::*;

impl Scene {
    fn dynamic(&mut self) -> (Driver, String) {
        let connection = self.add("Main", Provider::Claude);
        let place = Location {
            computer_id: self.world.meta.fleet.environments[0].computer_id.clone(),
            environment_id: self.local.clone(),
            path: "C:\\game".into(),
            ..Default::default()
        };
        let run = new_mission(
            "Game assets",
            Mission {
                text: "Make every asset of the game, reviewed.".into(),
                location: Some(place),
                orchestrator: AgentChoice {
                    connection_id: connection,
                    reasoning: "high".into(),
                    ..Default::default()
                },
                workers: None,
            },
            RunDriverChoice {
                preferred: self.local.clone(),
                ..Default::default()
            },
            json!({"kind":"user"}),
            self.now,
            None,
        )
        .unwrap();
        let mut driver = Driver::new(new_id(), run, 1, self.now);
        self.tick(&mut driver);
        let spec = self.accepted(&mut driver, "startChat");
        assert_eq!(
            spec["mission"],
            json!({"runId":driver.id,"role":"orchestrator"})
        );
        assert_eq!(spec["location"]["path"], "C:\\game");
        assert!(
            text(&spec["settings"]["instructions"])
                .contains("orchestrator of an Agent Studio dynamic workflow")
        );
        assert!(text(&spec["text"]).contains("# Goal: Game assets"));
        assert!(text(&spec["text"]).contains("\"accounts\""));
        self.tick(&mut driver);
        (driver, text(&spec["id"]).into())
    }
    fn begin_tool(&self, d: &mut Driver, name: &str, input: Value) -> String {
        let call = new_id();
        d.mission_call(
            &Host::new(&self.world, &self.local, &self.catalog, self.now),
            &call,
            &format!("dynamic_{name}"),
            input,
            None,
        );
        d.run.validate().unwrap();
        call
    }
    fn result(&self, d: &mut Driver, id: &str) -> Result<String, String> {
        let index = d
            .tool_answers
            .iter()
            .position(|a| a.id == id)
            .expect("missing tool response");
        d.tool_answers.remove(index).result
    }
    fn tool(&self, d: &mut Driver, name: &str, input: Value) -> String {
        let id = self.begin_tool(d, name, input);
        self.result(d, &id).unwrap()
    }
    fn spawn(&mut self, d: &mut Driver, input: Value) -> Value {
        let call = self.begin_tool(d, "spawn", input);
        assert!(d.tool_answers.is_empty());
        let spec = self.accepted(d, "startChat");
        self.tick(d);
        let answer: Value = serde_json::from_str(&self.result(d, &call).unwrap()).unwrap();
        assert_eq!(answer["agent"], spec["id"]);
        assert_eq!(answer["status"], "running");
        spec
    }
}

#[test]
fn worker_brief_and_timeline_are_durable_until_the_orchestrator_acknowledges_delivery() {
    let mut s = Scene::new();
    let (mut d, orchestrator) = s.dynamic();
    s.tool(
        &mut d,
        "note",
        json!({"title":"Style","text":"Low poly, flat colors."}),
    );
    s.tool(&mut d,"plan",json!({"tasks":[{"id":"sword","title":"Sword model"},{"id":"textures","dependsOn":["sword"]}]}));
    let worker = s.spawn(
        &mut d,
        json!({"title":"Sword","task":"Model the sword.","taskId":"sword"}),
    );
    let id = text(&worker["id"]);
    let body = text(&worker["text"]);
    assert!(
        body.contains("## Goal")
            && body.contains("Low poly, flat colors.")
            && body.contains("Model the sword.")
    );
    assert_eq!(d.run.tasks[0].status, "running");
    s.finish(&orchestrator, "Started the sword.");
    s.tick(&mut d);
    s.finish(id, "The sword is in C:\\game\\sword.glb.");
    s.tick(&mut d);
    assert_eq!(d.run.inbox.len(), 1);
    assert!(!d.effects.iter().any(|e| matches!(
        e,
        Effect::Call {
            method: "sendToChat",
            ..
        }
    )));
    s.now += 3_000;
    s.tick(&mut d);
    let (request, message) = s.take(&mut d, "sendToChat");
    let text = text(&message["text"]);
    assert!(text.starts_with("[Workflow update]\n- "));
    assert!(
        text.contains("Reply of \"Sword\"")
            && text.contains("The sword is in C:\\game\\sword.glb.")
    );
    assert_eq!(message["conversationId"], orchestrator);
    d.answer(&request, Err("Offline".into()));
    s.tick(&mut d);
    assert_eq!(d.run.inbox.len(), 1);
    s.now += 60_001;
    s.tick(&mut d);
    s.accepted(&mut d, "sendToChat");
    d.inbox("command", "Another update");
    s.tick(&mut d);
    assert_eq!(d.run.inbox.len(), 1);
    assert_eq!(d.run.inbox[0].text, "Another update");
    let state: Value =
        serde_json::from_str(&s.tool(&mut d, "state", json!({"include":["plan","agents"]})))
            .unwrap();
    assert!(state.get("accounts").is_none());
    assert_eq!(state["agents"][0]["status"], "done");
    let output = s.tool(&mut d, "read", json!({"chat":id}));
    assert!(output.contains("sword.glb"));
    let list: Value =
        serde_json::from_str(&s.tool(&mut d, "chats", json!({"query":"Sword"}))).unwrap();
    assert_eq!(list[0]["workflow"], true);
    s.tool(
        &mut d,
        "complete",
        json!({"summary":"Finished.\nFiles ready."}),
    );
    assert_eq!(d.run.tasks[0].status, "done");
    assert_eq!(d.run.tasks[1].status, "planned");
    assert_eq!(d.run.status, "completed");
    assert_eq!(d.run.agents[0].status, "done");
    assert_eq!(d.run.alerts.last().unwrap().text, "Finished.");
    assert!(d.run.sessions.iter().all(|s| s.ended_at.is_some()));
}

#[test]
fn waiting_agent_chooses_a_ready_account_after_login() {
    let mut s = Scene::new();
    let (mut d, _) = s.dynamic();
    s.world.presence[0].connections[0].auth = "login".into();
    let waiting: Value = serde_json::from_str(&s.tool(
        &mut d,
        "spawn",
        json!({"title":"Review","task":"Check changes."}),
    ))
    .unwrap();
    assert_eq!(waiting["waits"], "Main needs sign-in");
    assert_eq!(waiting["status"], "waiting");
    assert!(d.run.agents[1].connection_id.is_none());
    s.world.presence[0].connections[0].auth = "ready".into();
    s.now += 30_001;
    s.tick(&mut d);
    let agent = s.accepted(&mut d, "startChat");
    assert_eq!(agent["id"], waiting["agent"]);
    s.tick(&mut d);
    assert_eq!(d.run.agents[1].status, "running");
}

#[test]
fn persistent_worker_steers_then_stops_and_a_failed_mission_cancels_open_items() {
    let mut s = Scene::new();
    let (mut d, _) = s.dynamic();
    s.add("Secondary", Provider::Codex);
    s.tool(&mut d,"plan",json!({"tasks":[{"id":"review","status":"blocked"},{"id":"later"},{"id":"unused","status":"skipped"}]}));
    let spec=s.spawn(&mut d,json!({"title":"Maintenance","task":"Check this.","taskId":"review","agent":{"provider":"codex","persistent":true},"includeContext":false}));
    assert_eq!(spec["settings"]["persistent"], true);
    assert_eq!(spec["text"], "Check this.");
    let call = s.begin_tool(
        &mut d,
        "message",
        json!({"chat":spec["id"],"text":"Test too."}),
    );
    let (request, args) = s.take(&mut d, "steerChat");
    assert_eq!(args["text"], "Test too.");
    d.answer(&request, Ok(Value::Null));
    s.tick(&mut d);
    assert!(s.result(&mut d, &call).unwrap().contains("Steered"));
    let call = s.begin_tool(&mut d, "stop", json!({"chat":spec["id"]}));
    let (request, args) = s.take(&mut d, "stopChat");
    assert_eq!(args["conversationId"], spec["id"]);
    d.answer(&request, Ok(Value::Null));
    s.tick(&mut d);
    assert_eq!(s.result(&mut d, &call).unwrap(), "Stopped.");
    s.tool(
        &mut d,
        "ask",
        json!({"questions":[{"id":"pick","question":"Go?"}]}),
    );
    s.tool(&mut d, "wait", json!({"seconds":120}));
    s.tool(
        &mut d,
        "complete",
        json!({"summary":"Could not finish.","status":"failed"}),
    );
    assert_eq!(d.run.tasks[0].status, "cancelled");
    assert_eq!(d.run.tasks[1].status, "planned");
    assert_eq!(d.run.tasks[2].status, "skipped");
    assert_eq!(d.run.questions[0].status, "cancelled");
    assert_eq!(d.run.timers[0].status, "cancelled");
}
#[test]
fn timers_answers_and_child_workflow_gather_without_blocking_other_work() {
    let mut s = Scene::new();
    let (mut d, me) = s.dynamic();
    s.tool(
        &mut d,
        "ask",
        json!({"questions":[{"id":"pick","question":"Go?","options":[{"label":"Yes"}]}]}),
    );
    s.tool(&mut d, "wait", json!({"seconds":2,"reason":"Refresh"}));
    let call = s.begin_tool(&mut d, "run_workflow", json!({"goal":"Secondary task"}));
    let Effect::Create {
        id,
        child_id,
        mut run,
    } = d.effects.pop().unwrap()
    else {
        panic!("missing child");
    };
    assert_eq!(run.parent.as_ref().unwrap().run_id, d.id);
    d.answer(&id, Ok(Value::Null));
    s.tick(&mut d);
    assert!(s.result(&mut d, &call).unwrap().contains(&child_id));
    run.status = "completed".into();
    run.output = Some("Child result".into());
    s.catalog.runs.insert(child_id, (2, *run));
    let q = &mut d.run.questions[0];
    q.status = "answered".into();
    q.answers = Some(vec![json!({"id":"pick","values":["Yes"]})]);
    q.revision += 1;
    s.now += 2001;
    s.finish(&me, "Working");
    s.tick(&mut d);
    assert_eq!(d.run.inbox.len(), 3);
    s.now += 3_000;
    s.tick(&mut d);
    let spec = s.accepted(&mut d, "sendToChat");
    let update = text(&spec["text"]);
    assert!(
        update.contains("Refresh") && update.contains("Yes") && update.contains("Child result")
    );
    s.tick(&mut d);
    assert!(d.run.inbox.is_empty());
}
#[test]
fn an_inflight_switch_cannot_start_a_new_turn_on_a_paused_stopped_or_moved_mission() {
    for mode in ["pause", "stop", "stale"] {
        let mut s = Scene::new();
        let (mut d, me) = s.dynamic();
        let before = s.world.chats[&me].settings.connection_id.clone();
        let alternate = s.add("Backup", Provider::Claude);
        s.reply(&me)
            .finish(Status::Error, Some("You've hit your usage limit."), None);
        s.tick(&mut d);
        let (request, _) = s.take(&mut d, "switchAccount");
        if mode != "stale" {
            s.command(&mut d, mode);
            Arc::make_mut(s.world.chats.get_mut(&me).unwrap())
                .settings
                .connection_id = Some(alternate.clone());
        }
        d.answer(&request, Ok(Value::Null));
        s.tick(&mut d);
        assert!(!d.effects.iter().any(|e| matches!(
            e,
            Effect::Call {
                method: "sendToChat" | "switchAccount",
                ..
            }
        )));
        if mode == "pause" {
            assert_eq!(d.run.sessions[0].connection_id, Some(alternate));
            // Pause is durable. A new lease holder must not move the same
            // conversation back to the account that hit its limit.
            let mut restored = Driver::new(d.id.clone(), d.run, 2, s.now);
            s.command(&mut restored, "resume");
            assert_eq!(
                s.accepted(&mut restored, "sendToChat")["conversationId"],
                me
            );
            s.tick(&mut restored);
            assert!(!restored.effects.iter().any(|e| matches!(
                e,
                Effect::Call {
                    method: "sendToChat" | "switchAccount",
                    ..
                }
            )));
        } else {
            assert_eq!(d.run.sessions[0].connection_id, before);
        }
    }
}

#[test]
fn account_exhaustion_then_three_turn_errors_rotate_session_on_same_driver() {
    let mut s = Scene::new();
    let (mut d, me) = s.dynamic();
    let alternate = s.add("Backup", Provider::Claude);
    s.reply(&me)
        .finish(Status::Error, Some("You've hit your usage limit."), None);
    s.tick(&mut d);
    let (request, args) = s.take(&mut d, "switchAccount");
    assert_eq!(args["connectionId"], alternate);
    Arc::make_mut(s.world.chats.get_mut(&me).unwrap())
        .settings
        .connection_id = Some(alternate);
    d.answer(&request, Ok(Value::Null));
    s.tick(&mut d);
    let resumed = s.accepted(&mut d, "sendToChat");
    assert!(text(&resumed["text"]).contains("interrupted"));
    for wait in [30_000, 120_000] {
        s.reply(&me)
            .finish(Status::Error, Some("CLI failed."), None);
        s.tick(&mut d);
        s.now += wait;
        s.tick(&mut d);
        let next = s.accepted(&mut d, "sendToChat");
        assert!(text(&next["text"]).contains("CLI failed."));
    }
    s.reply(&me)
        .finish(Status::Error, Some("CLI failed."), None);
    s.tick(&mut d);
    s.tick(&mut d);
    let new = s.accepted(&mut d, "startChat");
    assert_ne!(new["id"], me);
    assert_eq!(d.run.sessions[1].reason, "failure");
    assert_eq!(d.run.agents[0].status, "failed");
}
#[test]
fn different_driver_briefs_new_session_and_keeps_the_shared_plan() {
    let mut a = Scene::new();
    let (mut first, _) = a.dynamic();
    a.tool(
        &mut first,
        "plan",
        json!({"tasks":[{"id":"a","title":"Assets list"}]}),
    );
    let mut b = Scene::new();
    b.add("Second", Provider::Claude);
    b.world.chats.clone_from(&a.world.chats);
    let mut d = Driver::new(first.id, first.run, 2, NOW);
    b.tick(&mut d);
    let next = b.accepted(&mut d, "startChat");
    assert_eq!(d.run.sessions[1].reason, "driver");
    assert!(d.run.sessions[0].ended_at.is_some());
    assert_eq!(next["location"]["environmentId"], b.local);
    assert_eq!(next["location"]["path"], "");
    assert!(text(&next["text"]).contains("Assets list"));
}
#[test]
fn idle_reminder_schedule_grows_and_stays_active_until_explicit_completion() {
    let mut s = Scene::new();
    let (mut d, me) = s.dynamic();
    s.finish(&me, "No work now.");
    s.tick(&mut d);
    for minute in [1, 5, 15, 30, 60, 60] {
        s.now += minute * 60_000;
        s.tick(&mut d);
        let turn = s.accepted(&mut d, "sendToChat");
        assert!(text(&turn["text"]).contains("Nothing is running"));
        s.finish(&me, "No work now.");
        s.tick(&mut d);
    }
    assert_eq!(
        d.run.alerts.iter().filter(|a| a.kind == "notify").count(),
        1
    );
    assert!(d.run.active());
}
#[test]
fn malformed_calls_and_unknown_locations_do_not_start_work() {
    let mut s = Scene::new();
    let (mut d, me) = s.dynamic();
    for (tool, input, why) in [
        ("spawn", json!({"title":"Missing task"}), "task"),
        (
            "spawn",
            json!({"title":"Missing computer","task":"Try","computer":"Portable"}),
            "No computer",
        ),
        (
            "spawn",
            json!({"title":"Missing account","task":"Try","agent":{"account":"Other"}}),
            "No claude account",
        ),
        ("message", json!({"text":"Try","chat":me}), "your own chat"),
        (
            "plan",
            json!({"tasks":[{"id":"a"},{"id":"invalid","status":"weird"}]}),
            "status",
        ),
        (
            "ask",
            json!({"questions":[{"id":"same","question":"One?"},{"id":"same","question":"Two?"}]}),
            "own id",
        ),
        ("complete", json!({"summary":" "}), "summary"),
        (
            "screen",
            json!({"op":"run","screen":"side","computer":"Missing","action":"go"}),
            "No computer",
        ),
    ] {
        let call = s.begin_tool(&mut d, tool, input);
        assert!(s.result(&mut d, &call).unwrap_err().contains(why));
    }
    assert!(d.run.tasks.is_empty() && d.run.questions.is_empty());
    assert!(d.run.active());
    assert!(!d.effects.iter().any(|e| matches!(
        e,
        Effect::Call {
            method: "startChat" | "screens",
            ..
        }
    )));
    let call = s.begin_tool(&mut d, "screen", json!({"op":"load","screen":"side"}));
    let (request, args) = s.take(&mut d, "screens");
    assert_eq!(args["environmentId"], s.local);
    assert_eq!(args["request"]["id"], "side");
    d.answer(&request, Ok(json!({"values":{"key":"value"}})));
    s.tick(&mut d);
    assert!(s.result(&mut d, &call).unwrap().contains("value"));
}
