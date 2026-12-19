//! 1.x testHost-style job outcomes, using the same pending receipts
//! and command arguments as the native workflow supervisor.
use super::*;

fn command(s: &Scene, location: Value) -> Driver {
    let mut config = json!({
        "shell":"bash", "script":"echo \"$PARAM_NAME\" {{run.id}}",
        "params":{"name":"{{run.id}}"}, "timeout":60
    });
    if !location.is_null() {
        config["location"] = location;
    }
    s.run(
        &[
            ("start", "start", json!({})),
            ("step", "command", config),
            ("end", "end", json!({"output":"{{step.output}}"})),
        ],
        &[("start", "step", "out"), ("step", "end", "out")],
    )
}

fn started(s: &Scene, d: &mut Driver, env: &str) -> String {
    let (key, args) = s.take(d, "screens");
    assert_eq!(args["environmentId"], env);
    let request = &args["request"];
    assert_eq!(request["op"], "command");
    assert_eq!(request["id"], d.id);
    assert_eq!(request["environmentId"], env);
    assert_eq!(request["script"], "echo \"$PARAM_NAME\" {{run.id}}");
    assert_eq!(request["params"]["name"], d.id);
    assert_eq!(request["timeout"], 60);
    let job = new_id();
    d.answer(&key, Ok(json!({"id":job})));
    s.tick(d);
    assert_eq!(d.run.activations[1].job.as_ref().unwrap().id, job);
    job
}

fn poll(s: &mut Scene, d: &mut Driver, job: &str, answer: Result<Value, String>) {
    let (key, args) = s.take(d, "screens");
    assert_eq!(args["request"]["job"], job);
    assert_eq!(args["request"]["op"], "output");
    assert_eq!(args["request"]["peek"], true);
    s.now += 2_000;
    d.answer(&key, answer);
    s.tick(d);
}

#[test]
fn waits_for_the_remote_host_then_its_gate_before_stopping_the_same_job() {
    let mut s = Scene::new();
    let mut remote = s.world.meta.fleet.environments[0].clone();
    remote.id = new_id();
    remote.name = "Studio".into();
    remote.computer_id = new_id();
    Arc::make_mut(&mut s.world.meta)
        .fleet
        .environments
        .push(remote.clone());
    let mut presence = s.world.presence[0].clone();
    presence.environment_id = remote.id.clone();
    presence.online = false;
    s.world.presence.push(presence);
    let mut d = command(
        &s,
        json!({"environmentId":remote.id,"computerId":remote.computer_id,"path":"lab"}),
    );
    s.tick(&mut d);
    assert_eq!(d.run.activations[1].wait_for.as_deref(), Some("ready"));
    assert_eq!(d.run.detail, "step: Waiting for Studio");
    assert!(d.effects.is_empty());
    s.world.presence[1].online = true;
    s.now += 30_001;
    s.tick(&mut d);
    let job = started(&s, &mut d, &remote.id);
    for (hold, expected) in [
        ("computer", "Waiting for the computer"),
        ("build", "Waiting for a build slot"),
        ("room", "Waiting for room to run"),
    ] {
        poll(
            &mut s,
            &mut d,
            &job,
            Ok(json!({"job":{"state":"running","waiting":hold}})),
        );
        let step = &d.run.activations[1];
        assert_eq!(step.status, "running");
        assert_eq!(step.wait.as_deref(), Some(expected));
        assert_eq!(d.run.detail, format!("step: {expected}"));
        assert_eq!(step.attempts, 1);
    }
    poll(&mut s, &mut d, &job, Err("Response lost".into()));
    assert_eq!(d.run.activations[1].job.as_ref().unwrap().id, job);
    poll(&mut s, &mut d, &job, Ok(json!({"job":{"state":"running"}})));
    assert_eq!(d.run.detail, "step running");
    assert!(d.run.activations[1].wait.is_none());
    let (peek, _) = s.take(&mut d, "screens");
    s.command(&mut d, "stop");
    let (_, stop) = s.take(&mut d, "screens");
    assert_eq!(
        stop,
        json!({"environmentId":remote.id,"request":{"op":"stop","job":job,"id":d.id}})
    );
    d.answer(&peek, Ok(json!({"job":{"state":"complete","exitCode":0}})));
    s.tick(&mut d);
    assert!(d.effects.is_empty());
    assert_eq!(d.run.status, "stopped");
}

#[test]
fn a_discarded_or_interrupted_job_restarts_without_spending_an_attempt() {
    let mut s = Scene::new();
    let mut d = command(&s, Value::Null);
    s.tick(&mut d);
    let mut job = started(&s, &mut d, &s.local);
    for lost in [
        Err("This job is No Longer Kept.".into()),
        Ok(json!({"job":{"state":"interrupted"}})),
    ] {
        poll(&mut s, &mut d, &job, lost);
        let replacement = started(&s, &mut d, &s.local);
        assert_ne!(replacement, job);
        job = replacement;
        assert_eq!(d.run.activations[1].attempts, 1);
    }
    poll(
        &mut s,
        &mut d,
        &job,
        Ok(json!({"job":{"state":"complete","exitCode":0}})),
    );
    let (key, whole) = s.take(&mut d, "screens");
    assert_eq!(whole["request"]["peek"], false);
    d.answer(&key,Ok(json!({"job":{"state":"complete","exitCode":0},"chunks":[{"stream":"stdout","text":"ready"}]})));
    s.tick(&mut d);
    assert_eq!(d.run.output.as_deref(), Some("ready"));
    assert_eq!(d.run.status, "completed");
}

#[test]
fn command_errors_include_the_timeout_or_the_actual_error_stream() {
    let mut s = Scene::new();
    for (job, expected) in [
        (json!({"state":"complete","exitCode":4}), "Sign-in failed"),
        (
            json!({"state":"stopped","timedOut":true}),
            "Its command ran past its 60 seconds.",
        ),
        (json!({"state":"stopped"}), "Its command was stopped."),
        (
            json!({"state":"failed","error":"Shell missing."}),
            "Shell missing.",
        ),
    ] {
        let mut d = command(&s, Value::Null);
        s.tick(&mut d);
        let id = started(&s, &mut d, &s.local);
        poll(&mut s, &mut d, &id, Ok(json!({"job":job})));
        let (key, whole) = s.take(&mut d, "screens");
        assert_eq!(whole["request"]["peek"], false);
        d.answer(&key,Ok(json!({"job":job,"chunks":[{"stream":"stderr","text":"Sign-in "},{"stream":"stdout","text":"Ignore"},{"stream":"stderr","text":"failed\n"}]})));
        s.tick(&mut d);
        assert_eq!(d.run.status, "failed");
        assert_eq!(d.run.detail, format!("step failed: {expected}"));
    }
}

#[test]
fn a_start_receipt_at_the_same_tick_as_stop_can_only_cancel_that_job_once() {
    let s = Scene::new();
    let mut d = command(&s, Value::Null);
    s.tick(&mut d);
    let (key, _) = s.take(&mut d, "screens");
    let job = new_id();
    d.answer(&key, Ok(json!({"id":job})));
    s.command(&mut d, "stop");
    let (_, stop) = s.take(&mut d, "screens");
    assert_eq!(
        stop,
        json!({"environmentId":s.local,"request":{"op":"stop","job":job,"id":d.id}})
    );
    d.answer(&key, Ok(json!({"id":new_id()})));
    s.tick(&mut d);
    assert!(d.effects.is_empty());
    assert_eq!(d.run.status, "stopped");
}
