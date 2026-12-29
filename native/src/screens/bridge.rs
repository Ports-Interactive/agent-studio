//! What a screen's page asks for with its `studio` object (src-tauri/core/src/screens/tools.rs,
//! `answer` in ScreenView.svelte). The computer that keeps the screen runs, reads and calls, and
//! checks every value against it; the window copies, opens links and begins chats.
use super::{
    calls::{self, Job, JobState},
    page::{Listing, ScreenPage, Values},
};
use crate::{
    composer,
    model::{HasModel, Location, Start},
    web::{PageEvent, WebPage},
};
use gpui_kit::{ClipboardItem, Context, Entity, SharedString, Task};
use serde::Deserialize;
use serde_json::{Value, json};

type Answer = Task<Result<Value, String>>;

/// What the page waits for, as its bar says, or nothing for what takes no notice.
type Waits = Option<SharedString>;

#[derive(Deserialize)]
struct Told {
    text: String,
}

/// `answer` as `T`.
fn read<T: for<'de> Deserialize<'de>>(answer: &Value) -> Result<T, String> {
    T::deserialize(answer).map_err(|error| error.to_string())
}

impl ScreenPage {
    /// Answers a call of its page, unless that is gone by then.
    pub(super) fn hear(&mut self, web: Entity<WebPage>, event: &PageEvent, cx: &mut Context<Self>) {
        let PageEvent::Screen(call) = event else {
            return;
        };
        let (id, web) = (call["id"].clone(), web.downgrade());
        let answer = self.answer(call, cx);
        cx.spawn(async move |_, cx| {
            let answer = answer.await;
            let _ = web.update(cx, |web, _| web.answer(&id, answer));
        })
        .detach();
    }

    /// What `call` asks its computer to do, by the names both know its parts by.
    fn request(&self, op: &str, call: &Value, parts: &[&str]) -> Value {
        let mut request = json!({ "op": op, "id": self.id });
        for part in parts {
            if let Some(value) = call.get(part).filter(|value| !value.is_null()) {
                request[*part] = value.clone();
            }
        }
        request
    }

    /// Has the computer do what `request` says, and takes from its answer what the page is told.
    fn asks(
        &mut self,
        request: Value,
        waits: Waits,
        cx: &mut Context<Self>,
        take: impl FnOnce(&mut Self, Value, &mut Context<Self>) -> Result<Value, String> + 'static,
    ) -> Answer {
        self.calls += 1;
        let number = self.calls;
        let says = waits.is_some();
        if let Some(name) = waits {
            self.waits.push((number, name));
            cx.notify();
        }
        let asked = calls::ask::<Value>(&self.environment, request, cx);
        cx.spawn(async move |page, cx| {
            let answer = asked.await;
            let taken = page.update(cx, |page, cx| {
                if says {
                    page.waits.retain(|(waiting, _)| *waiting != number);
                    cx.notify();
                }
                take(page, answer?, cx)
            });
            taken.unwrap_or_else(|_| Err("This screen has closed.".into()))
        })
    }

    /// The page is told of a job as its computer tells of it, and the bar counts it.
    fn take_job(&mut self, answer: Value, cx: &mut Context<Self>) -> Result<Value, String> {
        self.note_jobs(&[read::<Job>(&answer)?], false, cx);
        Ok(answer)
    }

    fn answer(&mut self, call: &Value, cx: &mut Context<Self>) -> Answer {
        let part = |name: &str| call[name].as_str().unwrap_or_default();
        match part("method") {
            "start" => {
                let request = self.request("start", call, &["action", "command", "params", "keep"]);
                self.asks(request, None, cx, Self::take_job)
            }
            "stop" => {
                let request = self.request("stop", call, &["job"]);
                self.asks(request, None, cx, Self::take_job)
            }
            "jobs" => {
                let request = self.request("jobs", call, &[]);
                self.asks(request, None, cx, |page, mut answer, cx| {
                    page.note_jobs(&read::<Listing>(&answer)?.jobs, true, cx);
                    Ok(answer["jobs"].take())
                })
            }
            "output" => {
                let request = self.request("output", call, &["job", "after", "wait"]);
                self.asks(request, None, cx, |page, answer, cx| {
                    let job: Job = read(&answer["job"])?;
                    let whole = answer["next"].as_u64().unwrap_or_default() >= job.bytes;
                    // The computer lets go of one that is not kept once its page has its end.
                    match job.state != JobState::Running && !job.keep && whole {
                        true => page.forget_job(&job.id, cx),
                        false => page.note_jobs(&[job], false, cx),
                    }
                    Ok(answer)
                })
            }
            "forget" => {
                let job = part("job").to_owned();
                let request = self.request("forget", call, &["job"]);
                self.asks(request, None, cx, move |page, _, cx| {
                    page.forget_job(&job, cx);
                    Ok(Value::Null)
                })
            }
            "mcp" => {
                let parts = ["server", "tool", "arguments", "where", "account"];
                let request = self.request("mcp", call, &parts);
                let tool = SharedString::from(part("tool").to_owned());
                self.asks(request, Some(tool), cx, |_, answer, _| Ok(answer))
            }
            "servers" => {
                let request = self.request("tools", call, &["where", "account"]);
                self.asks(request, Some("MCP servers".into()), cx, |_, answer, _| {
                    Ok(answer)
                })
            }
            "ask" => {
                let request = self.request("ask", call, &["prompt", "model", "system"]);
                self.asks(request, Some("a model".into()), cx, |_, answer, _| {
                    Ok(read::<Told>(&answer)?.text.into())
                })
            }
            "load" => {
                let key = part("key").to_owned();
                let request = self.request("load", call, &[]);
                self.asks(request, None, cx, move |_, answer, _| {
                    let mut kept = read::<Values>(&answer)?.values;
                    Ok(kept.remove(&key).unwrap_or_default())
                })
            }
            "save" => {
                let (key, value) = (part("key").to_owned(), call["value"].clone());
                let mut request = self.request("save", call, &["key"]);
                // Nothing in its place takes a value away.
                request["value"] = value.clone();
                self.asks(request, None, cx, move |page, _, cx| {
                    page.keep(&key, value, cx);
                    Ok(Value::Null)
                })
            }
            "copy" => {
                cx.write_to_clipboard(ClipboardItem::new_string(part("text").to_owned()));
                Task::ready(Ok(Value::Null))
            }
            "open" => {
                cx.open_url(part("url"));
                Task::ready(Ok(Value::Null))
            }
            "chat" => {
                let sends = call["send"] == true;
                Task::ready(self.begin_chat(part("text"), sends, cx))
            }
            method => Task::ready(Err(format!("studio.{method} is not known here."))),
        }
    }

    /// Begins a chat in the screen's folder with `text` in its composer, sent at once if the page
    /// says so.
    fn begin_chat(&self, text: &str, sends: bool, cx: &mut Context<Self>) -> Result<Value, String> {
        // A page out of sight begins none.
        let Some(detail) = self.detail.as_ref().filter(|_| self.is_shown(cx)) else {
            return Err("studio.chat works while the screen is shown.".into());
        };
        let model = cx.model().clone();
        let workspace = model.workspace.read(cx);
        let fleet = &workspace.settings().fleet;
        let Some(place) = fleet.environment(&detail.listed.environment_id) else {
            let gone = "This screen’s computer is no longer in Connections.";
            model.nav.update(cx, |nav, cx| nav.tell(gone, cx));
            return Ok(Value::Null);
        };
        let location = Location {
            path: detail.listed.project.clone(),
            ..Location::standalone(place)
        };
        let start = Start {
            location: Some(location),
            ..Start::default()
        };
        let text = text.to_owned();
        // The page this answers goes out of sight with it.
        cx.defer(move |cx| {
            composer::new_chat(start, cx);
            composer::insert(&text, cx);
            if sends {
                composer::send(cx);
            }
        });
        Ok(Value::Null)
    }
}
