//! Real Review requests graph, synthetic arrivals and in-memory chat receipts.
//! No command runner, account service or external delivery is involved here.
use super::*;

fn reviews(now: u64) -> WorkflowDoc {
    let definition =
        crate::preset_definition("reviews", json!({"kind":"user"}), now, "UTC").unwrap();
    WorkflowDoc {
        id: new_id(),
        revision: 1,
        kind: "definition".into(),
        body: json!(definition),
        updated_at: Default::default(),
    }
}

impl Scene {
    fn watched(&self, doc: &WorkflowDoc, number: u32, previous: &str) -> Driver {
        let node_id = text(&doc.body["graph"]["nodes"][0]["id"]).to_owned();
        let key = format!("example/pull/{number}");
        let item = json!({"repository":"org/repo","number":number,"url":key,"title":"Tidy","author":"Sam","reviewed":"initial","requested":true,"head":"change"});
        let run = static_run(
            doc,
            BTreeMap::new(),
            RunDriverChoice {
                preferred: self.local.clone(),
                ..Default::default()
            },
            json!({"kind":"trigger","nodeId":node_id,"trigger":"watch"}),
            self.now,
            Some(RunTrigger {
                node_id,
                kind: "watch".into(),
                text: item.to_string(),
                payload: Some(item.into()),
                key: Some(key),
                previous: Some(previous.into()),
                ..Default::default()
            }),
        )
        .unwrap();
        Driver::new(new_id(), run, 1, self.now)
    }

    fn kept(&mut self, doc: &WorkflowDoc) -> String {
        let mut first = self.watched(doc, 12, "");
        self.tick(&mut first);
        let start = self.accepted(&mut first, "startChat");
        let id = text(&start["id"]);
        self.finish(id, "Nothing to post.");
        self.tick(&mut first);
        assert_eq!(first.run.status, "completed");
        assert!(first.run.questions.is_empty());
        assert!(first.run.alerts.is_empty());
        assert!(!called(&first, "sendToChat"));
        self.now += 400_000;
        id.into()
    }

    fn consent(&self, d: &mut Driver, choice: &str) {
        assert_eq!(d.run.questions.len(), 1);
        let question = &mut d.run.questions[0];
        assert_eq!(question.status, "pending");
        assert_eq!(
            question.questions[0]["question"],
            "Post your review of org/repo #12?"
        );
        question.status = "answered".into();
        question.answers = Some(vec![json!({"id":"answer","values":[choice]})]);
        question.revision += 1;
        self.tick(d);
    }

    fn limit(&mut self, connection: &str) {
        let settings = Settings {
            provider: Provider::Claude,
            connection_id: Some(connection.into()),
            ..Default::default()
        };
        let snapshot=studio_domain::decode(json!({"provider":"claude","checkedAt":self.now/1000,"windows":[{"id":"5h","label":"5-hour","usedPercent":100,"resetsAt":self.now/1000+3600,"windowMinutes":300,"model":null,"bucket":"claude"}],"context":null,"detail":""})).unwrap();
        self.world.usage.insert(&settings, snapshot);
    }

    fn switched(&mut self, d: &mut Driver, chat: &str, next: &str) {
        let (key, args) = self.take(d, "switchAccount");
        let original = &self.world.chats[chat];
        assert_eq!(
            args,
            json!({"conversationId":chat,"connectionId":next,"from":original.settings.connection_id,"provider":"claude","after":original.messages.last().unwrap().id})
        );
        let settings = switched_settings(original, &args).unwrap();
        assert_eq!(settings.connection_id.as_deref(), Some(next));
        let mut other = (**original).clone();
        other.id = new_id();
        assert!(switched_settings(&other, &args).is_err());
        let mut moved = (**original).clone();
        moved.settings.connection_id = Some(new_id());
        assert!(switched_settings(&moved, &args).is_err());
        let mut later = (**original).clone();
        let last = Arc::make_mut(later.messages.last_mut().unwrap());
        last.status = Status::Running;
        assert!(switched_settings(&later, &args).is_err());
        let last = Arc::make_mut(later.messages.last_mut().unwrap());
        last.status = Status::Complete;
        last.id = new_id();
        assert!(switched_settings(&later, &args).is_err());
        assert!(!called(d, "sendToChat"));
        assert!(!d.events.iter().any(|e| e.kind == "account"));
        Arc::make_mut(self.world.chats.get_mut(chat).unwrap()).settings = settings;
        d.answer(&key, Ok(Value::Null));
        self.tick(d);
        let order = d
            .events
            .iter()
            .filter(|e| e.kind == "account")
            .map(|e| e.text.as_str())
            .collect::<Vec<_>>();
        assert_eq!(order, ["Review continues on Home"]);
        assert_eq!(d.run.agents.len(), 1);
        assert_eq!(d.run.agents[0].connection_id.as_deref(), Some(next));
    }
}

fn called(d: &Driver, method: &str) -> bool {
    d.effects
        .iter()
        .any(|e| matches!(e,Effect::Call{method:m,..} if *m == method))
}

#[test]
fn review_reuses_only_its_item_and_step_and_post_requires_an_explicit_choice() {
    let mut s = Scene::new();
    s.add("Work", Provider::Claude);
    let doc = reviews(s.now);
    let id = s.kept(&doc);
    let node = text(&doc.body["graph"]["nodes"][1]["id"]);
    assert_eq!(id, keyed_chat_id(&doc.id, node, "example/pull/12"));
    assert_eq!(s.world.chats[&id].title, "Review requests · #12 Tidy");

    for choice in ["Skip", "Post"] {
        let mut d = s.watched(&doc, 12, "previous");
        s.tick(&mut d);
        let resumed = s.accepted(&mut d, "sendToChat");
        assert_eq!(resumed["conversationId"], id);
        assert!(text(&resumed["text"]).contains("org/repo #12 by Sam: Tidy"));
        assert!(!called(&d, "startChat"));
        s.finish(&id, "Draft");
        s.tick(&mut d);
        assert_eq!(d.run.agents.len(), 1);
        assert!(d.run.owns(&d.run.agents[0]));
        assert_eq!(d.run.alerts.len(), 1);
        assert_eq!(d.run.alerts[0].kind, "question");
        assert_eq!(
            d.run.activations[1]
                .output
                .as_ref()
                .unwrap()
                .reference
                .as_ref()
                .unwrap()
                .conversation_id,
            id
        );
        s.tick(&mut d);
        assert!(!called(&d, "sendToChat"));
        s.consent(&mut d, choice);
        if choice == "Post" {
            let post = s.accepted(&mut d, "sendToChat");
            assert_eq!(post["conversationId"], id);
            assert!(text(&post["text"]).starts_with("Approved."));
            assert_eq!(d.run.status, "running");
            s.finish(&id, "Synthetic acknowledgement");
            s.tick(&mut d);
        }
        assert_eq!(d.run.status, "completed");
        assert!(!called(&d, "sendToChat"));
        s.now += 400_000;
    }
    assert_eq!(s.world.chats.len(), 1);
    let mut changed = doc.clone();
    let next = "new-review";
    changed.body["graph"]["nodes"][1]["id"] = json!(next);
    changed.body["graph"]["edges"][0]["target"] = json!(next);
    changed.body["graph"]["edges"][1]["source"] = json!(next);
    let mut copy = doc.clone();
    copy.id = new_id();
    for (definition, number) in [(&doc, 13), (&copy, 12), (&changed, 12)] {
        let mut other = s.watched(definition, number, "");
        s.tick(&mut other);
        assert_ne!(s.accepted(&mut other, "startChat")["id"], id);
    }
    assert_eq!(s.world.chats.len(), 4);
}

#[test]
fn a_busy_key_waits_and_uses_its_actual_previous_value_on_resumption() {
    let mut s = Scene::new();
    s.add("Work", Provider::Claude);
    let mut doc = reviews(s.now);
    doc.body["graph"]["nodes"][1]["config"]["prompt"] =
        json!("Review {{trigger.id}}, before: {{trigger.previous}}.");
    let mut a = s.watched(&doc, 12, "");
    s.tick(&mut a);
    let chat = s.accepted(&mut a, "startChat");
    let id = text(&chat["id"]);
    let mut b = s.watched(&doc, 12, "last seen");
    s.tick(&mut b);
    assert_eq!(b.run.activations[1].wait_for.as_deref(), Some("chat"));
    assert!(!called(&b, "sendToChat"));
    assert!(!called(&b, "startChat"));
    s.finish(id, "Nothing to post");
    s.tick(&mut a);
    s.now += 5_001;
    s.tick(&mut b);
    assert_eq!(
        s.accepted(&mut b, "sendToChat"),
        json!({"conversationId":id,"text":"Review example/pull/12, before: last seen."})
    );
    assert_eq!(b.run.activations[1].attempts, 1);
}

#[test]
fn kept_chat_rechecks_capacity_and_auth_then_yields_once_without_spending_a_retry() {
    for signed_out in [true, false] {
        let mut s = Scene::new();
        let first = s.add("Work", Provider::Claude);
        let doc = reviews(s.now);
        let id = s.kept(&doc);
        let next = s.add("Home", Provider::Claude);
        if signed_out {
            s.world.presence[0].connections[0].auth = "login".into();
        } else {
            s.limit(&first);
        }
        s.limit(&next);
        let mut d = s.watched(&doc, 12, "previous");
        s.tick(&mut d);
        let wait = &d.run.activations[1];
        assert_eq!(
            wait.wait_for.as_deref(),
            Some(if signed_out { "ready" } else { "usage" })
        );
        let delay = if signed_out { 30_000 } else { 300_000 };
        assert_eq!(wait.wait_until, Some(iso(s.now + delay)));
        assert!(!called(&d, "switchAccount"));
        s.world.usage.clear();
        if !signed_out {
            s.limit(&first);
        }
        s.now += delay + 1;
        s.tick(&mut d);
        s.switched(&mut d, &id, &next);
        let resumed = s.accepted(&mut d, "sendToChat");
        assert_eq!(resumed["conversationId"], id);
        assert!(!text(&resumed["text"]).starts_with("Your previous reply"));
        assert_eq!(d.run.activations[1].attempts, 1);
    }
}

#[test]
fn live_limit_and_pending_message_can_both_move_to_a_ready_account() {
    for on_reply in [true, false] {
        let mut s = Scene::new();
        s.add("Work", Provider::Claude);
        let doc = reviews(s.now);
        let mut d = s.watched(&doc, 12, "");
        s.tick(&mut d);
        let chat = s.accepted(&mut d, "startChat");
        let id = text(&chat["id"]);
        let next = s.add("Home", Provider::Claude);
        if on_reply {
            s.reply(id)
                .finish(Status::Error, Some("You've hit your session limit"), None);
            s.tick(&mut d);
        } else {
            s.finish(id, "Draft");
            s.tick(&mut d);
            s.world.presence[0].connections[0].auth = "login".into();
            s.consent(&mut d, "Post");
        }
        s.switched(&mut d, id, &next);
        let resumed = s.accepted(&mut d, "sendToChat");
        assert_eq!(resumed["conversationId"], id);
        assert!(text(&resumed["text"]).starts_with(if on_reply {
            "Your previous reply"
        } else {
            "Approved."
        }));
        assert_eq!(d.run.activations.last().unwrap().attempts, 1);
    }
}

#[test]
fn explicit_account_and_failed_switch_never_retarget_or_send_by_accident() {
    for (named, stale) in [(true, false), (false, false), (false, true)] {
        let mut s = Scene::new();
        let own = s.add("Work", Provider::Claude);
        let mut doc = reviews(s.now);
        if named {
            doc.body["graph"]["nodes"][1]["config"]["connectionId"] = json!(own);
        }
        let id = s.kept(&doc);
        s.add("Home", Provider::Claude);
        s.world.presence[0].connections[0].auth = "login".into();
        let mut d = s.watched(&doc, 12, "previous");
        s.tick(&mut d);
        if named {
            assert_eq!(d.run.activations[1].wait_for.as_deref(), Some("ready"));
            assert!(!called(&d, "switchAccount"));
        } else {
            let (key, _) = s.take(&mut d, "switchAccount");
            d.answer(
                &key,
                if stale {
                    Ok(Value::Null)
                } else {
                    Err("Saving failed.".into())
                },
            );
            s.tick(&mut d);
            assert_eq!(d.run.status, "failed");
            assert!(d.run.detail.contains(if stale {
                "account changed"
            } else {
                "Saving failed."
            }));
            assert!(!d.events.iter().any(|e| e.kind == "account"));
        }
        assert_eq!(s.world.chats[&id].settings.connection_id, Some(own));
        assert!(!called(&d, "sendToChat"));
    }
}

#[test]
fn excluded_accounts_wait_for_sign_in_and_quota_in_the_configured_pool() {
    let trial = |s: &Scene| {
        s.run(
            &[
                ("begin", "start", json!({})),
                (
                    "review",
                    "agent",
                    json!({"provider":"claude","prompt":"Review."}),
                ),
            ],
            &[("begin", "review", "out")],
        )
    };
    let mut s = Scene::new();
    let excluded = s.add("Spare", Provider::Claude);
    let selected = s.add("Reviewer", Provider::Claude);
    Arc::make_mut(&mut s.world.meta).preferences = json!({
        "balanceAccounts":true, "balanceExcludedConnections":[excluded],
    });
    s.world.presence[0].connections[1].auth = "login".into();
    let mut d = trial(&s);
    s.tick(&mut d);
    assert!(!called(&d, "startChat"));
    assert!(d.run.detail.contains("Reviewer needs sign-in"));
    s.world.presence[0].connections[1].auth = "ready".into();
    s.now += 30_001;
    s.tick(&mut d);
    assert_eq!(
        s.accepted(&mut d, "startChat")["settings"]["connectionId"],
        selected
    );

    s.limit(&selected);
    let mut blocked = trial(&s);
    s.tick(&mut blocked);
    assert_eq!(
        blocked.run.activations[1].wait_for.as_deref(),
        Some("usage")
    );
    assert!(!called(&blocked, "startChat"));
    // The stage waits for the kept connection. If all accounts here are
    // excluded, 1.x allows any ready account of this provider here.
    Arc::make_mut(&mut s.world.meta).preferences["balanceExcludedConnections"] =
        json!([excluded, selected]);
    let mut all = trial(&s);
    s.tick(&mut all);
    assert_eq!(
        s.accepted(&mut all, "startChat")["settings"]["connectionId"],
        excluded
    );
}
