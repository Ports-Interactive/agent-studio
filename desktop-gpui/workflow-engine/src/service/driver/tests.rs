use super::*;
use studio_domain::{Account, Block, Connection, Environment};
use studio_relay::ConnectionStatus;
mod commands;
mod mission;
mod reviews;

const NOW: u64 = 1_800_000_000_000;

struct Scene {
    local: String,
    world: World,
    catalog: Catalogue,
    now: u64,
}
impl Scene {
    fn new() -> Self {
        let local = new_id();
        let mut meta = Meta::default();
        meta.fleet.environments.push(Environment {
            id: local.clone(),
            computer_id: new_id(),
            name: "Computer".into(),
            platform: "windows".into(),
            extra: Default::default(),
        });
        let status =
            json!({"environmentId":local,"online":true,"seenAt":NOW,"connections":[],"running":[]});
        Self {
            local,
            world: World {
                loaded: true,
                meta: Arc::new(meta),
                presence: vec![studio_domain::decode(status).unwrap()],
                ..Default::default()
            },
            catalog: Catalogue::default(),
            now: NOW,
        }
    }
    fn add(&mut self, name: &str, provider: Provider) -> String {
        let account = new_id();
        let connection = new_id();
        let fleet = &mut Arc::make_mut(&mut self.world.meta).fleet;
        fleet.accounts.push(Account {
            id: account.clone(),
            name: name.into(),
            provider,
            purpose: "general".into(),
            extra: Default::default(),
        });
        fleet.connections.push(Connection {
            id: connection.clone(),
            environment_id: self.local.clone(),
            account_id: account,
            profile: "default".into(),
            extra: Default::default(),
        });
        self.world.presence[0].connections.push(ConnectionStatus {
            connection_id: connection.clone(),
            installed: true,
            auth: "ready".into(),
            detail: String::new(),
            version: None,
        });
        connection
    }
    fn run(&self, steps: &[(&str, &str, Value)], edges: &[(&str, &str, &str)]) -> Driver {
        let user = json!({"kind":"user"});
        let graph = WorkflowGraph {
            nodes: steps
                .iter()
                .map(|(key, kind, config)| WorkflowNode {
                    id: (*key).into(),
                    key: (*key).into(),
                    kind: (*kind).into(),
                    title: (*key).into(),
                    config: config.clone(),
                    ..Default::default()
                })
                .collect(),
            edges: edges
                .iter()
                .enumerate()
                .map(|(i, (source, target, port))| WorkflowEdge {
                    id: i.to_string(),
                    source: (*source).into(),
                    source_port: (*port).into(),
                    target: (*target).into(),
                })
                .collect(),
        };
        let def = WorkflowDefinition {
            name: "Trial".into(),
            graph,
            created_at: iso(self.now),
            updated_at: iso(self.now),
            created_by: user.clone(),
            updated_by: user.clone(),
            ..Default::default()
        };
        let doc = WorkflowDoc {
            id: new_id(),
            kind: "definition".into(),
            body: json!(def),
            revision: 1,
            updated_at: Default::default(),
        };
        let run = static_run(
            &doc,
            BTreeMap::new(),
            RunDriverChoice {
                preferred: self.local.clone(),
                ..Default::default()
            },
            user,
            self.now,
            None,
        )
        .unwrap();
        Driver::new(new_id(), run, 1, self.now)
    }
    fn tick(&self, d: &mut Driver) {
        self.tick_wire(d);
        let copy: WorkflowRun = studio_domain::decode(json!(d.run)).unwrap();
        assert_eq!(copy, d.run);
    }
    // The store serializes typed runs directly. Exercise this route even
    // when a step result cannot be represented by the old Value fixture.
    fn tick_wire(&self, d: &mut Driver) {
        d.tick(&Host::new(
            &self.world,
            &self.local,
            &self.catalog,
            self.now,
        ));
        d.run.validate().unwrap();
        let text = serde_json::to_string(&d.run).unwrap();
        let copy: WorkflowRun = serde_json::from_str(&text).unwrap();
        assert_eq!(copy, d.run);
    }
    fn take(&self, d: &mut Driver, method: &str) -> (String, Value) {
        let i = d
            .effects
            .iter()
            .position(|e| matches!(e,Effect::Call{method:m,..} if *m==method))
            .unwrap_or_else(|| {
                panic!(
                    "missing {method} effect, status {:?}, detail {:?}",
                    d.run.status, d.run.detail
                )
            });
        let Effect::Call { id, args, .. } = d.effects.remove(i) else {
            unreachable!()
        };
        (id, args)
    }
    fn accepted(&mut self, d: &mut Driver, method: &str) -> Value {
        let (request, args) = self.take(d, method);
        let id = if method == "startChat" {
            let id = text(&args["id"]).to_owned();
            self.world.order.push(id.clone());
            let chat = Chat {
                id: id.clone(),
                settings: studio_domain::decode(args["settings"].clone()).unwrap(),
                location: studio_domain::decode(args["location"].clone()).unwrap(),
                title: text(&args["title"]).into(),
                created_at: iso(self.now),
                updated_at: iso(self.now),
                messages: vec![],
                extra: Default::default(),
            };
            assert!(
                self.world
                    .chats
                    .insert(id.clone(), Arc::new(chat))
                    .is_none()
            );
            id
        } else {
            text(&args["conversationId"]).to_owned()
        };
        let chat = Arc::make_mut(self.world.chats.get_mut(&id).unwrap());
        let reply = new_id();
        chat.messages.push(Arc::new(Message {
            id: reply.clone(),
            role: Role::Assistant,
            status: Status::Running,
            settings: Some(chat.settings.clone()),
            created_at: iso(self.now),
            blocks: vec![],
            run_id: Some(new_id()),
            extra: Default::default(),
        }));
        d.answer(&request, Ok(json!({"replyId":reply})));
        args
    }
    fn reply(&mut self, id: &str) -> &mut Message {
        let chat = Arc::make_mut(self.world.chats.get_mut(id).unwrap());
        Arc::make_mut(chat.messages.last_mut().unwrap())
    }
    fn finish(&mut self, id: &str, body: &str) {
        let reply = self.reply(id);
        reply.status = Status::Complete;
        reply.blocks.push(Arc::new(Block::Markdown {
            text: body.into(),
            extra: Default::default(),
        }));
    }
    fn command(&self, d: &mut Driver, kind: &str) {
        d.run.commands.push(RunCommand {
            id: new_id(),
            kind: kind.into(),
            at: iso(self.now),
            ..Default::default()
        });
        self.tick(d);
    }
}

#[test]
fn agent_answers_by_reference_and_releases_a_chat_in_two_phases() {
    let mut s = Scene::new();
    s.add("A", Provider::Claude);
    let mut d = s.run(
        &[
            (
                "start",
                "start",
                json!({"inputs":[{"name":"topic","default":"swords"}]}),
            ),
            (
                "research",
                "agent",
                json!({"prompt":"Research {{input.topic}}."}),
            ),
            ("end", "end", json!({"output":"Done: {{research.output}}"})),
        ],
        &[("start", "research", "out"), ("research", "end", "out")],
    );
    s.tick(&mut d);
    assert_eq!(d.run.detail, "research running");
    let args = s.accepted(&mut d, "startChat");
    assert_eq!(args["text"], "Research swords.");
    let id = text(&args["id"]);
    s.tick(&mut d);
    let pending =
        json!([{"status":"pending","id":"question","questions":[{"question":"Which kind?"}]}]);
    s.reply(id).extra.insert("questions".into(), pending);
    s.tick(&mut d);
    s.tick(&mut d);
    assert_eq!(d.run.agents[0].asking.as_deref(), Some("Which kind?"));
    assert_eq!(
        d.run.alerts.iter().filter(|a| a.kind == "question").count(),
        1
    );
    s.finish(id, "Swords are sharp.");
    s.tick(&mut d);
    assert_eq!(d.run.output.as_deref(), Some("Done: Swords are sharp."));
    assert_eq!(d.run.status, "completed");
    assert_eq!(d.run.agents[0].status, "done");
    assert!(
        d.run.activations[1]
            .output
            .as_ref()
            .unwrap()
            .reference
            .is_some()
    );
    assert_eq!(s.take(&mut d, "releaseChat").1["closed"], false);
    assert_eq!(s.take(&mut d, "releaseChat").1["closed"], true);
}

#[test]
fn parallel_activations_keep_index_order_and_merge_once() {
    let mut s = Scene::new();
    s.add("A", Provider::Claude);
    s.add("B", Provider::Claude);
    let mut d = s.run(
        &[
            ("start", "start", json!({})),
            ("each", "loop", json!({"items":"a\nb\nc","parallel":true})),
            ("make", "agent", json!({"prompt":"Make {{item}}"})),
            ("other", "agent", json!({"prompt":"Other"})),
            ("join", "merge", json!({})),
            ("end", "end", json!({"output":"{{join.output}}"})),
        ],
        &[
            ("start", "each", "out"),
            ("start", "other", "out"),
            ("each", "make", "each"),
            ("each", "join", "done"),
            ("other", "join", "out"),
            ("join", "end", "out"),
        ],
    );
    s.tick(&mut d);
    let mut users = HashSet::new();
    let agents: Vec<_> = (0..4).map(|_| s.accepted(&mut d, "startChat")).collect();
    for agent in agents.iter().rev() {
        users.insert(text(&agent["settings"]["connectionId"]));
        s.finish(text(&agent["id"]), &text(&agent["text"]).to_uppercase());
        s.tick(&mut d);
    }
    assert_eq!(users.len(), 2);
    assert_eq!(d.run.status, "completed");
    let output = d.run.output.unwrap();
    assert!(output.contains("OTHER"));
    assert!(output.find("MAKE A").unwrap() < output.find("MAKE B").unwrap());
    assert!(output.find("MAKE B").unwrap() < output.find("MAKE C").unwrap());
    assert_eq!(
        d.run
            .activations
            .iter()
            .filter(|a| a.node_id == "join")
            .count(),
        1
    );
}

#[test]
fn matching_releases_the_driver_and_can_recover_without_restarting_the_step() {
    let s = Scene::new();
    let mut d = s.run(
        &[
            ("start", "start", json!({})),
            (
                "branch",
                "condition",
                json!({"left":"{{now}}", "op":"matches","right":r"(?<=T)\d+", "ignoreCase":true}),
            ),
            ("yes", "end", json!({"output":"yes"})),
            ("no", "end", json!({"output":"no"})),
        ],
        &[
            ("start", "branch", "out"),
            ("branch", "yes", "true"),
            ("branch", "no", "false"),
        ],
    );
    let take = |d: &mut Driver| {
        let Effect::Match {
            id,
            left,
            right,
            ignore_case,
        } = d.effects.pop().unwrap()
        else {
            panic!("missing condition")
        };
        assert_eq!(right, r"(?<=T)\d+");
        assert!(ignore_case);
        (id, left)
    };
    s.tick(&mut d);
    let (original, left) = take(&mut d);
    assert_eq!(left, iso(s.now));
    assert!(d.owns_request(&original));
    s.tick(&mut d);
    assert!(d.effects.is_empty());
    assert_eq!(d.run.activations[1].status, "running");

    let mut later = Scene::new();
    later.now = s.now + 120_000;
    let mut recovered = Driver::new(d.id.clone(), d.run.clone(), 2, later.now);
    later.tick(&mut recovered);
    let (fresh, replayed_left) = take(&mut recovered);
    assert_ne!(fresh, original);
    assert_eq!(replayed_left, left);
    assert_eq!(recovered.run.activations[1].attempts, 1);
    recovered.answer(&original, Ok(false.into()));
    later.tick(&mut recovered);
    assert_eq!(recovered.run.activations.len(), 2);
    later.command(&mut recovered, "pause");
    recovered.answer(&fresh, Ok(true.into()));
    later.tick(&mut recovered);
    assert_eq!(recovered.run.activations.len(), 2);
    later.command(&mut recovered, "resume");
    assert_eq!(recovered.run.output.as_deref(), Some("yes"));
    assert_eq!(recovered.run.activations.len(), 3);
    assert!(!recovered.owns_request(&fresh));

    s.command(&mut d, "stop");
    d.answer(&original, Ok(true.into()));
    s.tick(&mut d);
    assert_eq!(d.run.status, "stopped");
    assert_eq!(d.run.activations.len(), 2);
    assert!(d.effects.is_empty());
}

#[test]
fn parallel_iterations_and_nested_control_flow_are_not_cut_off_by_tick_budget() {
    let s = Scene::new();
    let items = (0..1003)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    let mut d = s.run(
        &[
            ("start", "start", json!({})),
            ("each", "loop", json!({"items":items,"parallel":true})),
            (
                "branch",
                "condition",
                json!({"left":"{{index}}","op":"equals","right":"0"}),
            ),
            (
                "first",
                "set",
                json!({"values":[{"name":"first","value":"first"}]}),
            ),
            (
                "value",
                "set",
                json!({"values":[{"name":"id","value":"{{item}}"}]}),
            ),
            ("join", "merge", json!({})),
            ("end", "end", json!({"output":"{{each.output}}"})),
        ],
        &[
            ("start", "each", "out"),
            ("each", "branch", "each"),
            ("branch", "first", "true"),
            ("branch", "value", "false"),
            ("first", "join", "out"),
            ("value", "join", "out"),
            ("each", "end", "done"),
        ],
    );
    for _ in 0..15 {
        s.tick(&mut d);
        if !d.run.active() {
            break;
        }
    }
    assert_eq!(d.run.status, "completed");
    let list: Vec<String> = serde_json::from_str(d.run.output.as_ref().unwrap()).unwrap();
    assert_eq!(list.len(), 1003);
    assert!(list[0].contains("first"));
    assert!(list[1002].contains("1002"));
}

#[test]
fn retry_then_route_error_and_cancel_unfinished_siblings() {
    let mut s = Scene::new();
    s.add("A", Provider::Claude);
    let mut d = s.run(
        &[
            ("start", "start", json!({})),
            ("work", "agent", json!({"prompt":"Work."})),
            (
                "report",
                "notify",
                json!({"title":"Failed","text":"{{previous.output}}"}),
            ),
        ],
        &[("start", "work", "out"), ("work", "report", "error")],
    );
    d.run.graph.nodes[1].retries = 1;
    d.run.graph.nodes[1].retry_delay = 10.0;
    s.tick(&mut d);
    let chat = s.accepted(&mut d, "startChat");
    let id = text(&chat["id"]);
    s.reply(id).finish(Status::Error, Some("CLI crashed"), None);
    s.tick(&mut d);
    assert_eq!(d.run.activations[1].wait_for.as_deref(), Some("retry"));
    s.now += 10_001;
    s.tick(&mut d);
    let next = s.accepted(&mut d, "sendToChat");
    assert_eq!(next["conversationId"], id);
    s.reply(id)
        .finish(Status::Error, Some("CLI crashed again"), None);
    s.tick(&mut d);
    assert_eq!(d.run.status, "completed");
    assert_eq!(
        d.run
            .alerts
            .iter()
            .find(|a| a.kind == "notify")
            .unwrap()
            .text,
        "Failed: CLI crashed again"
    );
    let mut d = s.run(
        &[
            ("start", "start", json!({})),
            ("a", "agent", json!({"prompt":"A"})),
            ("b", "agent", json!({"prompt":"B"})),
        ],
        &[("start", "a", "out"), ("start", "b", "out")],
    );
    s.tick(&mut d);
    let a = s.accepted(&mut d, "startChat");
    let b = s.accepted(&mut d, "startChat");
    s.reply(text(&a["id"]))
        .finish(Status::Error, Some("Broken"), None);
    s.tick(&mut d);
    assert_eq!(d.run.status, "failed");
    assert_eq!(d.run.detail, "a failed: Broken");
    assert_eq!(s.take(&mut d, "stopChat").1["conversationId"], b["id"]);
}

#[test]
fn owner_mismatch_blocks_execution_and_login_wait_resolves_after_reconnect() {
    let mut s = Scene::new();
    let other = s.add("Other", Provider::Codex);
    let mut d = s.run(
        &[
            ("start", "start", json!({})),
            (
                "work",
                "agent",
                json!({"provider":"claude","connectionId":other,"prompt":"Hello"}),
            ),
        ],
        &[("start", "work", "out")],
    );
    s.tick(&mut d);
    assert_eq!(d.run.activations[1].wait_for.as_deref(), Some("ready"));
    assert!(!d.effects.iter().any(|e| matches!(
        e,
        Effect::Call {
            method: "startChat",
            ..
        }
    )));
    let id = s.add("Primary", Provider::Claude);
    d.run.graph.nodes[1].config["connectionId"] = json!(id);
    s.world.presence[0].connections[1].auth = "login".into();
    s.now += 30_001;
    s.tick(&mut d);
    assert!(d.run.detail.contains("sign-in"));
    s.world.presence[0].connections[1].auth = "ready".into();
    s.now += 30_001;
    s.tick(&mut d);
    assert_eq!(
        s.accepted(&mut d, "startChat")["settings"]["connectionId"],
        id
    );
}

#[test]
fn explicit_worker_owner_remains_scoped_to_the_wsl_execution_environment() {
    let mut s = Scene::new();
    let guest = new_id();
    let chosen = s.add("Linux", Provider::Codex);
    let _other = s.add("Desktop", Provider::Codex);
    let fleet = &mut Arc::make_mut(&mut s.world.meta).fleet;
    let mut environment = fleet.environments[0].clone();
    environment.id = guest.clone();
    environment.platform = "wsl".into();
    environment.name = "Distribution".into();
    environment
        .extra
        .insert("discoveredOn".into(), json!(s.local));
    fleet.environments.push(environment);
    fleet.connections[0].environment_id = guest.clone();
    let host = Host::new(&s.world, &s.local, &s.catalog, s.now);
    let mut location = host.local_location();
    let settings = Settings {
        provider: Provider::Codex,
        connection_id: Some(chosen.clone()),
        ..Default::default()
    };
    assert!(host.readiness(&settings, Some(&location)).is_err());
    location.execution_environment_id = Some(guest.clone());
    assert_eq!(host.owner(&guest), s.local);
    assert!(host.readiness(&settings, Some(&location)).is_ok());
    assert_eq!(
        host.least_used(&settings, Some(&location), &[])
            .0
            .as_deref(),
        Some(chosen.as_str())
    );
    // A stale, separately advertised guest cannot answer for its host.
    let mut impostor = s.world.presence[0].clone();
    impostor.environment_id = guest;
    s.world.presence[0].connections.remove(0);
    s.world.presence.push(impostor);
    let host = Host::new(&s.world, &s.local, &s.catalog, s.now);
    assert!(host.readiness(&settings, Some(&location)).is_err());
}

#[test]
fn approve_pause_and_resume_select_one_branch_once() {
    let mut s = Scene::new();
    let mut d = s.run(
        &[
            ("start", "start", json!({})),
            ("confirm", "confirm", json!({"question":"Go ahead?"})),
            (
                "yes",
                "wait",
                json!({"amount":1,"unit":"seconds","mode":"for"}),
            ),
            ("no", "end", json!({"output":"Denied"})),
            ("done", "end", json!({"output":"Yes"})),
        ],
        &[
            ("start", "confirm", "out"),
            ("confirm", "yes", "approved"),
            ("confirm", "no", "rejected"),
            ("yes", "done", "out"),
        ],
    );
    s.tick(&mut d);
    assert_eq!(d.run.questions.len(), 1);
    s.command(&mut d, "pause");
    let question = &mut d.run.questions[0];
    question.status = "answered".into();
    question.answers = Some(vec![json!({"id":"answer","values":["Approve"]})]);
    s.tick(&mut d);
    assert_eq!(d.run.status, "paused");
    s.command(&mut d, "resume");
    assert_eq!(d.run.activations[2].wait_for.as_deref(), Some("time"));
    s.now += 1001;
    s.tick(&mut d);
    assert_eq!(d.run.output.as_deref(), Some("Yes"));
    assert_eq!(d.run.status, "completed");
    assert_eq!(d.run.handled.len(), 2);
}

#[test]
fn usage_quota_wait_interruption_resume_and_exhaustion_follow_the_original_chat() {
    let mut s = Scene::new();
    let account = s.add("A", Provider::Claude);
    let mut d = s.run(
        &[
            ("start", "start", json!({})),
            (
                "work",
                "agent",
                json!({"prompt":"Work.","connectionId":account}),
            ),
        ],
        &[("start", "work", "out")],
    );
    let settings = Settings {
        provider: Provider::Claude,
        connection_id: Some(account),
        ..Default::default()
    };
    let snapshot=studio_domain::decode(json!({"provider":"claude","checkedAt":s.now/1000,"windows":[{"id":"5h","label":"5-hour","usedPercent":100,"resetsAt":s.now/1000+3600,"windowMinutes":300,"model":null,"bucket":"claude"}],"context":null,"detail":""})).unwrap();
    s.world.usage.insert(&settings, snapshot);
    s.tick(&mut d);
    assert_eq!(d.run.activations[1].wait_for.as_deref(), Some("usage"));
    s.world.usage.clear();
    s.now += 3_600_001;
    s.tick(&mut d);
    let chat = s.accepted(&mut d, "startChat");
    let id = text(&chat["id"]);
    s.reply(id)
        .finish(Status::Cancelled, Some(studio_domain::INTERRUPTED), None);
    s.tick(&mut d);
    let resume = s.accepted(&mut d, "sendToChat");
    assert_eq!(resume["conversationId"], id);
    assert!(text(&resume["text"]).starts_with("Your previous reply was interrupted"));
    assert_eq!(d.run.activations[1].attempts, 1);
    s.reply(id)
        .finish(Status::Error, Some("You've hit your usage limit"), None);
    s.tick(&mut d);
    assert_eq!(d.run.agents[0].status, "waiting");
    s.now += 900_001;
    s.tick(&mut d);
    assert_eq!(s.accepted(&mut d, "sendToChat")["conversationId"], id);
    s.finish(id, "Worked.");
    s.tick(&mut d);
    assert_eq!(d.run.status, "completed");
}

#[test]
fn persistent_codex_steers_the_original_running_reply_and_stops_it() {
    let mut s = Scene::new();
    s.add("A", Provider::Claude);
    s.add("B", Provider::Codex);
    let mut d=s.run(&[
        ("start","start",json!({})),("watch","agent",json!({"prompt":"Keep it healthy.","provider":"codex","persistent":true,"reasoning":"high"})),
        ("review","agent",json!({"prompt":"Review it.","provider":"claude","persistent":true})),
        ("tell","message",json!({"target":"step","step":"watch","text":"Watch errors too."})),
    ],&[("start","watch","out"),("start","review","out"),("review","tell","out")]);
    s.tick(&mut d);
    let watch = s.accepted(&mut d, "startChat");
    let review = s.accepted(&mut d, "startChat");
    assert_eq!(watch["settings"]["persistent"], true);
    assert!(review["settings"].get("persistent").is_none());
    s.finish(text(&review["id"]), "Fine.");
    s.tick(&mut d);
    let (token, steer) = s.take(&mut d, "steerChat");
    assert_eq!(
        steer,
        json!({"conversationId":watch["id"],"text":"Watch errors too."})
    );
    d.answer(&token, Ok(Value::Null));
    s.tick(&mut d);
    assert_eq!(d.run.activations[1].reply_id, d.run.activations[3].reply_id);
    s.command(&mut d, "stop");
    assert_eq!(s.take(&mut d, "stopChat").1["conversationId"], watch["id"]);
}

#[test]
fn child_mission_correlates_wait_output_and_ancestor() {
    let mut s = Scene::new();
    let mut d = s.run(
        &[
            ("start", "start", json!({})),
            (
                "research",
                "workflow",
                json!({"kind":"dynamic","goal":"Research swords."}),
            ),
            (
                "end",
                "end",
                json!({"output":"{{research.json.verdict}} from {{research.run}}"}),
            ),
        ],
        &[("start", "research", "out"), ("research", "end", "out")],
    );
    s.tick(&mut d);
    let Effect::Create {
        id,
        child_id,
        mut run,
    } = d.effects.pop().unwrap()
    else {
        panic!("expected child run");
    };
    assert_eq!(run.mode, "dynamic");
    assert_eq!(run.title, "Research swords.");
    assert_eq!(run.parent.as_ref().unwrap().run_id, d.id);
    d.answer(&id, Ok(Value::Null));
    s.tick(&mut d);
    assert_eq!(d.run.activations[1].wait_for.as_deref(), Some("child"));
    run.status = "completed".into();
    run.output = Some(json!({"verdict":"Sharp"}).to_string());
    s.catalog.runs.insert(child_id.clone(), (2, *run));
    s.tick(&mut d);
    assert_eq!(d.run.output.unwrap(), format!("Sharp from {child_id}"));
}

#[test]
fn indexed_serial_loops_share_no_step_outputs_between_iterations() {
    let mut s = Scene::new();
    s.add("A", Provider::Claude);
    let mut d = s.run(
        &[
            ("start", "start", json!({})),
            ("each", "loop", json!({"items":"sword\nshield"})),
            (
                "make",
                "agent",
                json!({"prompt":"Make {{item}} ({{index}})","chat":"new"}),
            ),
            ("end", "end", json!({"output":"{{each.output}}"})),
        ],
        &[
            ("start", "each", "out"),
            ("each", "make", "each"),
            ("each", "end", "done"),
        ],
    );
    s.tick(&mut d);
    let a = s.accepted(&mut d, "startChat");
    assert_eq!(a["text"], "Make sword (0)");
    s.finish(text(&a["id"]), "Sword made");
    s.tick(&mut d);
    let b = s.accepted(&mut d, "startChat");
    assert_eq!(b["text"], "Make shield (1)");
    s.finish(text(&b["id"]), "Shield made");
    s.tick(&mut d);
    assert_ne!(a["id"], b["id"]);
    assert_eq!(
        serde_json::from_str::<Value>(&d.run.output.unwrap()).unwrap(),
        json!(["Sword made", "Shield made"])
    );
}

#[test]
fn nested_screen_data_is_saved_and_loaded_without_recursing_the_host_pipe() {
    let s = Scene::new();
    let screen = new_id();
    let nested = format!("{}42{}", "[".repeat(512), "]".repeat(512));
    let raw = format!(r#"{{"nested":{nested},"name":"real"}}"#);
    let mut d=s.run(&[
        ("start","start",json!({})),
        ("write","screenData",json!({"op":"save","environmentId":s.local,"screenId":screen,"key":"stored","json":true,"value":raw})),
        ("read","screenData",json!({"op":"load","environmentId":s.local,"screenId":screen,"key":"stored"})),
        ("end","end",json!({"output":"{{read.json.name}}"})),
    ],&[("start","write","out"),("write","read","out"),("read","end","out")]);
    s.tick_wire(&mut d);
    let (id, save) = s.take(&mut d, "screens");
    assert_eq!(save["request"]["encoded"], true);
    let saved = save["request"]["value"].as_str().unwrap();
    assert!(saved.contains(&nested));
    d.answer(&id, Ok(json!({})));
    s.tick_wire(&mut d);
    let (id, read) = s.take(&mut d, "screens");
    assert_eq!(read["request"]["op"], "load");
    let values = format!(r#"{{"stored":{saved}}}"#);
    d.answer(&id, Ok(json!({"values":values})));
    s.tick_wire(&mut d);
    assert_eq!(d.run.output.as_deref(), Some("real"));
    assert_eq!(
        d.run.activations[2]
            .output
            .as_ref()
            .unwrap()
            .json
            .as_ref()
            .unwrap()
            .compact(),
        saved
    );
    assert!(
        screens::load(json!({"values":values}), "absent")
            .unwrap()
            .is_none()
    );
    assert!(screens::load(json!({"values":values.replace("42]", "42,]")}), "stored").is_err());
    assert!(screens::load(json!({"values":"[]"}), "stored").is_err());
    assert!(screens::load(json!(null), "stored").is_err());
}

#[test]
fn command_peeks_then_streams_all_chunks_into_screen_data_and_action() {
    let mut s = Scene::new();
    let screen = new_id();
    let mut d=s.run(&[
        ("start","start",json!({})),("cmd","command",json!({"shell":"bash","script":"printf test","params":{"name":"sample"}})),
        ("write","screenData",json!({"op":"save","environmentId":s.local,"screenId":screen,"key":"stored","json":true,"value":"{{cmd.output}}"})),
        ("read","screenData",json!({"op":"load","environmentId":s.local,"screenId":screen,"key":"stored"})),
        ("act","screenAction",json!({"environmentId":s.local,"screenId":screen,"action":"go","params":{"name":"{{read.json.name}}"}})),
        ("end","end",json!({"output":"{{act.output}}"})),
    ],&[("start","cmd","out"),("cmd","write","out"),("write","read","out"),("read","act","out"),("act","end","out")]);
    s.tick(&mut d);
    let (id, cmd) = s.take(&mut d, "screens");
    let job = new_id();
    assert_eq!(cmd["request"]["op"], "command");
    assert_eq!(cmd["request"]["id"], d.id);
    d.answer(&id, Ok(json!({"id":job})));
    s.tick(&mut d);
    let (id, peek) = s.take(&mut d, "screens");
    assert_eq!(peek["request"]["job"], job);
    assert_eq!(peek["request"]["after"], 9007199254740991u64);
    d.answer(
        &id,
        Ok(json!({"job":{"state":"running","waiting":"build"}})),
    );
    s.tick(&mut d);
    assert!(d.effects.is_empty());
    assert_eq!(
        d.run.activations[1].wait.as_deref(),
        Some("Waiting for a build slot")
    );
    s.now += 2_000;
    s.tick(&mut d);
    let (id, _) = s.take(&mut d, "screens");
    d.answer(&id, Ok(json!({"job":{"state":"complete","exitCode":0}})));
    s.tick(&mut d);
    let (id, all) = s.take(&mut d, "screens");
    assert_eq!(all["request"]["after"], 0);
    assert_eq!(all["request"]["peek"], false);
    let chunks = json!([{"stream":"stdout","text":"{\"name\":"},{"stream":"stderr","text":"note"},{"stream":"stdout","text":"\"hello\"}"}]);
    d.answer(
        &id,
        Ok(json!({"job":{"state":"complete","exitCode":0},"chunks":chunks})),
    );
    s.tick(&mut d);
    let (id, save) = s.take(&mut d, "screens");
    assert_eq!(save["request"]["value"]["name"], "hello");
    d.answer(&id, Ok(json!({})));
    s.tick(&mut d);
    let (id, read) = s.take(&mut d, "screens");
    assert_eq!(read["request"]["op"], "load");
    d.answer(&id, Ok(json!({"values":{"stored":{"name":"actual"}}})));
    s.tick(&mut d);
    let (id, act) = s.take(&mut d, "screens");
    assert_eq!(act["request"]["params"]["name"], "actual");
    d.answer(&id, Ok(json!({"exitCode":0,"stdout":"done"})));
    s.tick(&mut d);
    assert_eq!(d.run.output.as_deref(), Some("done"));
}
