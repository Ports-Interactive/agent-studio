use super::*;
use crate::contexts::{Badge, Status, badge};
use studio_domain::{Location, Settings, new_id};

fn selected(p: Provider, id: &str) -> Selection {
    Selection {
        settings: Settings {
            provider: p,
            model: "selected".into(),
            connection_id: Some(id.into()),
            instructions: "Private instructions".into(),
            ..Default::default()
        },
        conversation_id: Some("conversation".into()),
        location: Some(Location {
            computer_id: "owner".into(),
            environment_id: "folder".into(),
            execution_environment_id: Some("execution".into()),
            path: "/work".into(),
            ..Default::default()
        }),
        ..Default::default()
    }
}
fn take(s: &mut Session) -> Vec<Request> {
    std::mem::take(&mut s.effects)
        .into_iter()
        .filter_map(|e| {
            if let Effect::Send(r) = e {
                Some(r)
            } else {
                None
            }
        })
        .collect()
}
fn single(s: &mut Session) -> Request {
    let mut jobs = take(s);
    assert_eq!(jobs.len(), 1);
    jobs.pop().unwrap()
}
fn inventory(p: Provider, n: u64) -> Result<Value, String> {
    Ok(
        json!({"provider":p,"model":"selected","checkedAt":n,"execution":"host","folder":"/work","profile":"selected",
        "instructionLimit":32768,"contextWindow":200_000,"entries":[
            {"name":"Large","path":"large","kind":"instructions","scope":"Global","status":"reported","bytes":40_001,"ignoredBody":"discarded"},
            {"name":"Cut","path":"cut","kind":"instructions","scope":"Project","status":"reported","bytes":40_002,"scoped":true},
            {"name":"Analyze","path":"/repo/SKILL.md","kind":"skills","scope":"Project","status":"reported"},
            {"name":"Docs","path":"","kind":"mcps","scope":"Project","status":"needsAuth"}
        ]}),
    )
}
fn showing(p: Provider) -> Session {
    let mut session = Session::default();
    session.set(selected(p, "one"), true, 0);
    let req = single(&mut session);
    assert_eq!(req.method, "read_context");
    session.accept(req.id, inventory(p, 10), 10);
    session
}
fn sign_in(s: &mut Session) -> Request {
    s.goto(Tab::Mcps);
    s.server(Mcp::Authenticate {
        name: "Docs".into(),
    });
    let req = single(s);
    assert_eq!(
        req.args["action"],
        json!({"kind":"authenticate","name":"Docs"})
    );
    req
}
fn pending(op: &str) -> Result<Value, String> {
    Ok(
        json!({"status":"pending","operationId":op,"authorizationUrl":"http://localhost:3481/authorize","message":"Waiting","callbackAllowed":true,"servers":[{"name":"Docs","status":"needsAuth"}]}),
    )
}
fn next_poll(s: &mut Session, delay: u64) -> u64 {
    let mut tokens = s.effects.iter().filter_map(|e| {
        if let Effect::Poll { token, ms } = e {
            assert_eq!(*ms, delay);
            Some(*token)
        } else {
            None
        }
    });
    let next = tokens.next().expect("missing poll");
    assert!(tokens.next().is_none());
    assert!(take(s).is_empty());
    next
}

#[test]
fn viewer_never_probes_in_the_background_and_badge_dismissals_are_device_scoped() {
    let mut s = Session::default();
    let mut selection = selected(Provider::Claude, "pc");
    s.set(selection.clone(), false, 0);
    assert!(take(&mut s).is_empty());
    selection.local = true;
    s.set(selection.clone(), false, 0);
    let first = single(&mut s);
    assert_eq!(first.method, "read_instruction_files");
    s.accept(first.id, inventory(Provider::Claude, 100), 100);
    assert!(s.peek().is_none());
    assert_eq!(badge(&s.warnings), Some(Badge::Cut));
    assert_eq!(s.warnings.len(), 2);
    s.dismiss();
    let Effect::Dismissed(value) = s.effects.pop().unwrap() else {
        panic!()
    };
    assert_eq!(value, json!([r#"["execution","large","large"]"#]));
    assert_eq!(s.warnings.len(), 1);
    s.dismissals(json!([
        false,
        s.warnings[0].key,
        "[\"execution\",\"large\",\"large\"]"
    ]));
    assert_eq!(badge(&s.warnings), Some(Badge::Cut));
    s.set(selected(Provider::Codex, "elsewhere"), false, 105);
    s.set(selection.clone(), false, 108);
    assert!(take(&mut s).is_empty());
    s.set(selection.clone(), true, 110);
    let read = single(&mut s);
    assert_eq!(read.method, "read_context");
    s.accept(read.id, inventory(Provider::Claude, 120), 120);
    assert_eq!(s.warnings.len(), 1);
    selection
        .location
        .as_mut()
        .unwrap()
        .execution_environment_id = Some("other".into());
    s.set(selection, true, 130);
    let changed = single(&mut s);
    assert_eq!(changed.args["location"]["executionEnvironmentId"], "other");
    s.accept(changed.id, inventory(Provider::Claude, 140), 140);
    assert_eq!(s.warnings.len(), 2);
}
#[test]
fn native_prompt_is_read_only_on_demand_and_cleared_on_failure_account_change_and_close() {
    let mut s = showing(Provider::Codex);
    assert!(s.native.prompt.is_none());
    s.goto(Tab::Native);
    let first = single(&mut s);
    assert_eq!(first.method, "read_native_instructions");
    assert_eq!(
        first.args,
        json!({"provider":"codex","conversationId":"conversation","connectionId":"one"})
    );
    let read = || {
        Ok(
            json!({"provider":"codex","checkedAt":1,"blocks":[{"text":"synthetic","label":"Prompt"}],"notice":"","studioGuidance":"Current"}),
        )
    };
    s.accept(first.id, read(), 15);
    assert_eq!(
        s.native.prompt.as_ref().unwrap().blocks[0].text.as_ref(),
        "synthetic"
    );
    s.native.expanded.insert(0);
    s.read_prompt();
    let updated = single(&mut s);
    let first_generation = s.source_key();
    s.accept(updated.id, read(), 15);
    assert_ne!(first_generation, s.source_key());
    assert!(s.native.expanded.is_empty());
    s.read_prompt();
    let retry = single(&mut s);
    s.accept(retry.id, Err("Unavailable".into()), 16);
    assert!(s.native.prompt.is_none());
    assert!(s.native.error.contains("Unavailable"));
    s.read_prompt();
    let old = single(&mut s);
    s.set(selected(Provider::Codex, "second"), true, 20);
    let jobs = take(&mut s);
    assert_eq!(jobs.len(), 2);
    let next = jobs
        .iter()
        .find(|r| r.method == "read_native_instructions")
        .unwrap();
    assert_eq!(next.connection_id.as_deref(), Some("second"));
    assert!(!s.accept(old.id, read(), 21));
    assert!(s.native.prompt.is_none());
    s.accept(next.id, read(), 22);
    assert!(s.native.prompt.is_some());
    s.close();
    assert!(s.native.prompt.is_none());
    let mut draft = selected(Provider::Codex, "draft");
    draft.conversation_id = None;
    s.set(draft, true, 25);
    take(&mut s);
    s.goto(Tab::Native);
    assert!(take(&mut s).is_empty());
}
#[test]
fn failed_refresh_leaves_cached_data_and_timestamp_on_reopen() {
    let mut s = showing(Provider::Claude);
    s.close();
    s.set(selected(Provider::Claude, "one"), true, 50);
    s.refresh(50);
    let req = single(&mut s);
    assert!(s.busy() && s.peek().unwrap().checked_at == 10);
    s.accept(req.id, Err("Offline".into()), 55);
    assert!(!s.busy());
    assert_eq!(s.error, "Offline");
    assert_eq!(s.peek().unwrap().checked_at, 10);
    s.refresh(56);
    let old = single(&mut s);
    s.invalidate(60);
    let active = single(&mut s);
    s.accept(old.id, inventory(Provider::Claude, 65), 65);
    assert!(s.busy() && s.peek().is_none());
    s.accept(active.id, inventory(Provider::Claude, 70), 70);
    assert_eq!(s.peek().unwrap().checked_at, 70);
}
#[test]
fn obsolete_selection_actions_cannot_apply_to_reordered_inventory() {
    let mut state = showing(Provider::Codex);
    state.goto(Tab::Skills);
    let original = state.source_key();
    state.refresh(11);
    let load = single(&mut state);
    let mut new = inventory(Provider::Codex, 10).unwrap();
    new["entries"].as_array_mut().unwrap().reverse();
    assert!(state.accept(load.id, Ok(new), 12));
    assert_ne!(
        state.source_key(),
        original,
        "Old click targets must expire even with the same timestamp"
    );
    state.goto(Tab::Mcps);
    state.server(Mcp::Reload {});
    let mutation = single(&mut state);
    state.set(selected(Provider::Codex, "secondary"), true, 13);
    let active = single(&mut state);
    assert!(state.accept(active.id, inventory(Provider::Codex, 14), 14));
    assert!(state.accept(mutation.id, Ok(json!({"message":"stale"})), 15));
    assert!(state.servers.result.is_none());
    assert!(
        state.peek().is_none(),
        "A late mutation invalidates cached metadata"
    );
    assert_eq!(
        single(&mut state).connection_id.as_deref(),
        Some("secondary")
    );
}

#[test]
fn a_late_oauth_handle_is_cancelled_only_on_its_original_connection() {
    let mut s = showing(Provider::Codex);
    let request = sign_in(&mut s);
    let mut other = selected(Provider::Codex, "two");
    other.location.as_mut().unwrap().path = "/other".into();
    s.set(other, true, 120);
    let changed = single(&mut s);
    assert_eq!(changed.connection_id.as_deref(), Some("two"));
    let op = new_id();
    s.accept(request.id, pending(&op), 125);
    let cancel = single(&mut s);
    assert_eq!(cancel.connection_id.as_deref(), Some("one"));
    assert_eq!(cancel.args["location"]["path"], "/work");
    assert_eq!(
        cancel.args["action"],
        json!({"kind":"cancel","operationId":op})
    );
    assert!(s.servers.result.is_none());
    assert!(s.servers.url().is_none());
}
#[test]
fn codex_never_uses_a_callback_and_closing_cancels_only_once() {
    let mut s = showing(Provider::Codex);
    let request = sign_in(&mut s);
    let op = new_id();
    s.accept(request.id, pending(&op), 30);
    assert!(s.servers.url().is_some());
    assert!(!s.servers.result.as_ref().unwrap().callback_allowed);
    let timer = next_poll(&mut s, 2000);
    s.server(Mcp::Callback {
        operation_id: op.clone(),
        callback_url: "http://localhost/".into(),
    });
    assert!(take(&mut s).is_empty());
    s.close();
    let cancel = single(&mut s);
    assert_eq!(cancel.args["action"]["operationId"], op);
    assert_eq!(cancel.args["action"]["kind"], "cancel");
    assert!(!s.poll(timer));
    s.close();
    assert!(take(&mut s).is_empty());
}
#[test]
fn claude_only_completes_on_host_confirmation_and_can_correct_a_rejected_callback() {
    let mut s = showing(Provider::Claude);
    let req = sign_in(&mut s);
    let op = new_id();
    s.accept(req.id, pending(&op), 30);
    let first_timer = next_poll(&mut s, 2000);
    assert_eq!(
        s.servers.status("Docs", Status::Configured),
        Status::NeedsAuth
    );
    s.server(Mcp::Callback {
        operation_id: new_id(),
        callback_url: "http://localhost/".into(),
    });
    assert!(take(&mut s).is_empty());
    s.server(Mcp::Callback {
        operation_id: op.clone(),
        callback_url: "http://localhost/callback".into(),
    });
    assert!(!s.poll(first_timer));
    assert!(
        s.effects
            .iter()
            .any(|e| matches!(e, Effect::ForgetCallback))
    );
    let req = single(&mut s);
    assert_eq!(
        req.args["action"]["callbackUrl"],
        "http://localhost/callback"
    );
    s.accept(req.id, Err("State did not match".into()), 42);
    let retry = next_poll(&mut s, 3000);
    assert!(s.servers.error.contains("did not match") && s.servers.url().is_some());
    assert!(s.poll(retry) && !s.poll(retry));
    let req = single(&mut s);
    let mut complete = pending(&op).unwrap();
    complete["status"] = json!("complete");
    complete["servers"][0]["status"] = json!("connected");
    s.accept(req.id, Ok(complete), 55);
    assert_eq!(
        s.servers.status("Docs", Status::Configured),
        Status::Connected
    );
    assert!(s.servers.url().is_none() && s.servers.pending().is_none());
    assert!(
        s.effects
            .iter()
            .any(|e| matches!(e, Effect::SourcesChanged))
    );
    let refresh = single(&mut s);
    assert_eq!(refresh.method, "read_context");
    s.close();
    assert!(take(&mut s).is_empty());
}
#[test]
fn input_arriving_during_an_automatic_poll_waits_for_the_same_operation_only() {
    for finish in ["pending", "complete", "failed", "closed", "cancel"] {
        let mut s = showing(Provider::Claude);
        let request = sign_in(&mut s);
        let op = new_id();
        s.accept(request.id, pending(&op), 30);
        let timer = next_poll(&mut s, 2000);
        assert!(s.poll(timer));
        let poll = single(&mut s);
        assert!(s.servers.accepts_input());
        s.server(if finish == "cancel" {
            Mcp::Cancel {
                operation_id: op.clone(),
            }
        } else {
            Mcp::Callback {
                operation_id: op.clone(),
                callback_url: "http://localhost/callback".into(),
            }
        });
        assert!(take(&mut s).is_empty() && !s.servers.accepts_input());
        if finish == "closed" {
            s.close();
            assert_eq!(single(&mut s).args["action"]["kind"], "cancel");
        }
        let mut result = pending(&op).unwrap();
        if matches!(finish, "complete" | "failed") {
            result["status"] = json!(finish)
        }
        s.accept(poll.id, Ok(result), 31);
        assert!(s.servers.deferred.is_none());
        match finish {
            "pending" | "cancel" => {
                let actual = single(&mut s);
                assert_eq!(actual.args["action"]["operationId"], op);
                assert_eq!(
                    actual.args["action"]["kind"],
                    if finish == "cancel" {
                        "cancel"
                    } else {
                        "callback"
                    }
                );
                assert!(!s.servers.accepts_input());
            }
            "complete" => assert_eq!(single(&mut s).method, "read_context"),
            _ => assert!(take(&mut s).is_empty()),
        }
    }
}

#[test]
fn poll_error_and_mismatched_handle_discard_sensitive_state_and_cancel_original_operation() {
    for mismatched in [true, false] {
        let mut s = showing(Provider::Claude);
        let req = sign_in(&mut s);
        let op = new_id();
        s.accept(req.id, pending(&op), 30);
        let timer = next_poll(&mut s, 2000);
        s.poll(timer);
        let poll = single(&mut s);
        assert_eq!(poll.args["action"]["kind"], "poll");
        s.accept(
            poll.id,
            if mismatched {
                pending(&new_id())
            } else {
                Err("offline".into())
            },
            50,
        );
        let cancel = single(&mut s);
        assert_eq!(
            cancel.args["action"],
            json!({"kind":"cancel","operationId":op})
        );
        assert!(s.servers.result.is_none() && !s.servers.error.is_empty());
    }
}
#[test]
fn failed_skill_write_invalidates_inventory_and_refreshes_correct_selection() {
    let mut s = showing(Provider::Codex);
    s.goto(Tab::Skills);
    s.plugin(Plugin::Skill {
        path: "/unknown.md".into(),
        enabled: true,
    });
    assert!(take(&mut s).is_empty());
    s.plugin(Plugin::Skill {
        path: "/repo/SKILL.md".into(),
        enabled: false,
    });
    let write = single(&mut s);
    s.accept(write.id, Err("Save failed".into()), 20);
    let read = single(&mut s);
    assert_eq!(read.method, "read_context");
    assert_eq!(s.plugins.error, "Save failed");
    assert!(s.busy() && s.peek().is_none());
    s.accept(read.id, inventory(Provider::Codex, 21), 21);
    s.selection.running = true;
    s.plugin(Plugin::Skill {
        path: "/repo/SKILL.md".into(),
        enabled: false,
    });
    assert!(take(&mut s).is_empty());
}
#[test]
fn evaluation_trust_and_cancel_ownership_do_not_leak_between_accounts() {
    let mut s = showing(Provider::Claude);
    s.goto(Tab::Plugins);
    let list = single(&mut s);
    s.accept(list.id,Ok(json!({"plugins":[{"id":"x@local","name":"X","scope":"user","version":"1","enabled":true}]})),14);
    take(&mut s);
    let id = new_id();
    let eval = |trusted| Plugin::Eval {
        id: "x@local".into(),
        operation_id: id.clone(),
        max_cost_usd: 0.01,
        trusted,
    };
    s.plugin(eval(false));
    assert!(take(&mut s).is_empty());
    s.plugin(eval(true));
    let evaluation = single(&mut s);
    s.cancel_evaluation(false);
    let cancel = single(&mut s);
    assert_eq!(cancel.args["action"]["operationId"], id);
    s.accept(cancel.id, Err("Offline".into()), 20);
    assert!(s.plugins.error.contains("not confirmed") && s.plugins.busy);
    s.set(selected(Provider::Codex, "two"), true, 30);
    let jobs = take(&mut s);
    let cleanup = jobs
        .iter()
        .find(|r| r.args["action"]["kind"] == "cancel")
        .unwrap();
    assert_eq!(cleanup.connection_id.as_deref(), Some("one"));
    assert_eq!(cleanup.args["action"]["operationId"], id);
    assert!(s.plugins.evaluation.is_none() && s.plugins.error.is_empty());
    assert!(!s.accept(evaluation.id, Ok(json!({"message":"old result"})), 40));
    assert!(s.plugins.notice.is_empty());
}
