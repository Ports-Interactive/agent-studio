//! What the computers of a sample world answer of their screens, by the `screens` of its workspace: each
//! as it is listed with its page, their groups, and the jobs of each with what they printed.
use agent_studio_native::model::staged::Staged;
use futures::{FutureExt, future::BoxFuture};
use serde_json::{Value, json};
use std::sync::Arc;

/// What the computer of the environment `on` answers.
fn answer(screens: &Value, on: &Value, request: &Value) -> Result<Value, String> {
    let its = |list: &Value| {
        let list = list.as_array().cloned().unwrap_or_default().into_iter();
        let own = list.filter(|own| own["environmentId"] == *on);
        own.collect::<Vec<_>>()
    };
    let (list, id) = (its(&screens["list"]), &request["id"]);
    let jobs = &screens["jobs"][id.as_str().unwrap_or_default()];
    Ok(match request["op"].as_str().unwrap_or_default() {
        "list" => json!({ "screens": list, "groups": its(&screens["groups"]) }),
        "read" => {
            let found = list.into_iter().find(|screen| screen["id"] == *id);
            found.ok_or("This screen is no longer on this computer.")?
        }
        "load" => json!({ "values": {} }),
        "jobs" => {
            let jobs = jobs.as_array().into_iter().flatten();
            let jobs: Vec<_> = jobs.map(|job| job["job"].clone()).collect();
            json!({ "jobs": jobs })
        }
        "output" => {
            let mut jobs = jobs.as_array().into_iter().flatten();
            let own = jobs.find(|own| own["job"]["id"] == request["job"]);
            let own = own.ok_or("This job is no longer kept on this computer.")?;
            let text = own["text"].as_str().unwrap_or_default();
            let chunks = match request["after"] == 0 {
                true => json!([{ "stream": "stdout", "text": text }]),
                false => json!([]),
            };
            json!({ "chunks": chunks, "next": text.len(), "job": own["job"] })
        }
        _ => return Err("The scene does not do that.".into()),
    })
}

/// The same as the core gives it: who waits for more of a job that runs has it as there is some, which
/// here is never.
fn in_time(screens: &Value, asked: &Value) -> BoxFuture<'static, Result<Value, String>> {
    let request = &asked["request"];
    let answer = answer(screens, &asked["environmentId"], request);
    let news = answer.as_ref().is_ok_and(|answer| {
        let nothing = answer["chunks"].as_array().is_some_and(Vec::is_empty);
        !nothing || answer["job"]["state"] != "running"
    });
    match request["wait"] == true && answer.is_ok() && !news {
        true => futures::future::pending().boxed(),
        false => futures::future::ready(answer).boxed(),
    }
}

pub fn answers(staged: &Staged, screens: Value) {
    let screens = Arc::new(screens);
    let others = screens.clone();
    staged.answers_in_time("manage_screen", move |asked| in_time(&screens, asked));
    staged.answers_in_time("ask_computer", move |asked| {
        match asked["method"] == "screens" {
            true => in_time(&others, &asked["args"]),
            false => futures::future::ready(Err("The scene does not do that.".into())).boxed(),
        }
    });
}
