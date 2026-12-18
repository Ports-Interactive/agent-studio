//! Only loaded from the isolated loopback test relay in browser-check.mjs.
#![cfg(target_family = "wasm")]
use serde_json::{Value, json};
use studio_relay::Relay;
use studio_screens::{Computer, Edit, Effect, JobState, Library, Stream};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = globalThis, js_name = screenDelay)]
    async fn delay();
}

async fn remote(relay: &Relay, environment: &str, request: Value) -> Result<Value, String> {
    let id = uuid::Uuid::new_v4().to_string();
    let mut job = relay
        .submit(
            &id,
            environment,
            "screens",
            &json!({"environmentId":environment,"request":request}),
        )
        .await
        .map_err(|_| "Unable to submit screen job")?;
    while !job.status.terminal() {
        delay().await;
        job = relay
            .job(&id)
            .await
            .map_err(|_| "Unable to poll screen job")?;
    }
    if let Some(error) = job.error {
        return Err(error);
    }
    job.result.ok_or_else(|| "Missing result".into())
}

async fn drain(app: &mut Library, relay: &Relay, cancel: bool) -> Result<Vec<Effect>, JsValue> {
    let mut events = Vec::new();
    loop {
        let mut effects = app.effects();
        if effects.is_empty() {
            break;
        }
        effects.sort_by_key(
            |effect| !matches!(effect,Effect::Request{request,..} if request["op"]=="stop"),
        );
        for effect in effects {
            match effect {
                Effect::Request {
                    ticket,
                    environment,
                    request,
                } => {
                    let result = remote(relay, &environment, request).await;
                    app.complete(ticket, result, js_sys::Date::now() as u64);
                }
                Effect::Error { message, .. } => return Err(message.into()),
                Effect::Wake { .. } => {}
                event => events.push(event),
            }
        }
        if let Some(jobs) = app.jobs() {
            if let Some(err) = jobs.list_error.as_ref().or(jobs.output_error.as_ref()) {
                return Err(err.clone().into());
            }
            if cancel && !jobs.busy && jobs.running() > 0 && jobs.output.text().contains("started")
            {
                let id = jobs.shown().ok_or("No selected job")?.id.clone();
                app.stop(&id)?;
            }
        }
    }
    Ok(events)
}

#[wasm_bindgen]
pub async fn exercise(key: &str, environment: &str, screen: &str) -> Result<(), JsValue> {
    let actor = Relay::environment_id().map_err(|_| "Temporary environment failed")?;
    let relay = Relay::pair("", &actor, key, None)
        .await
        .map_err(|_| "Temporary pairing failed")?;
    let mut app = Library::default();
    let computer = "Remote";
    app.set_computers(vec![Computer::new(computer, computer, environment)])?;
    app.refresh();
    drain(&mut app, &relay, false).await?;
    app.change(computer, Edit::group_with("Checks", screen))?;
    drain(&mut app, &relay, false).await?;
    app.refresh();
    drain(&mut app, &relay, false).await?;
    let shelf = app.shelf(computer).ok_or("Missing shelf")?;
    let group = shelf
        .screen(screen)
        .and_then(|entry| entry.group.clone())
        .ok_or("Screen not grouped")?;
    app.change(
        computer,
        Edit::Rename {
            group: group.clone(),
            name: "Reports".into(),
        },
    )?;
    drain(&mut app, &relay, false).await?;
    app.open(computer, screen)?;
    if !matches!(drain(&mut app,&relay,false).await?.as_slice(),[Effect::Open{detail,values,..}] if detail["html"]=="<div>Saved screen</div>" && values["sample"]=="Remote")
    {
        return Err("Opening the remote screen did not restore its saved values".into());
    }
    app.show_jobs(computer, screen)?;
    drain(&mut app, &relay, false).await?;
    app.start_action("report", Default::default(), true)?;
    drain(&mut app, &relay, false).await?;
    let panel = app.jobs().ok_or("Missing remote jobs")?;
    let report = panel.shown().ok_or("Missing remote job")?;
    if report.outcome() != "Exit 3"
        || !panel.output.text().contains("second")
        || !panel
            .output
            .chunks()
            .any(|chunk| chunk.stream == Stream::Stderr && chunk.text.contains("warned"))
    {
        return Err("Remote process output or exit status differed".into());
    }
    let report = report.id.clone();
    app.start_action("slow", Default::default(), true)?;
    drain(&mut app, &relay, true).await?;
    let panel = app.jobs().ok_or("Missing remote jobs")?;
    let stopped = panel.shown().ok_or("Missing stopped job")?;
    if stopped.state != JobState::Stopped || !panel.output.text().contains("started") {
        return Err("Cancellation did not stop the remote job".into());
    }
    for id in [stopped.id.clone(), report] {
        app.forget(&id)?;
        drain(&mut app, &relay, false).await?;
    }
    if !app.jobs().ok_or("Missing remote jobs")?.jobs.is_empty() {
        return Err("Remote job records were not removed".into());
    }
    app.close_jobs();
    app.change(computer, Edit::Ungroup { group })?;
    drain(&mut app, &relay, false).await?;
    app.refresh();
    drain(&mut app, &relay, false).await?;
    let screen = app
        .shelf(computer)
        .and_then(|s| s.screen(screen))
        .ok_or("Remote screen lost")?;
    if screen.group.is_some() {
        return Err("Ungroup did not persist".into());
    }
    Ok(())
}
