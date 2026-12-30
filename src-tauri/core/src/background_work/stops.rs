//! Ending one task of a chat's Claude CLI alone, as its user asks: a background command, a Monitor or a
//! sub-agent, while the reply and everything else it started go on. The CLI takes the request from
//! whoever holds its input: the reply that runs, or this while the process is parked. It tells the end
//! as it does any other, which the list and the reply's record take from there.
use super::{Registry, Watch};
use crate::pool::Pool;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    time::Duration,
};
use tokio::sync::{oneshot, Notify};

/// What names these requests among the others the CLI answers.
pub(super) const PREFIX: &str = "studio-end-task-";
/// How long the CLI may take to answer: Claude Code 2.1.358 takes a few milliseconds, in a turn and
/// between turns (probed 2026-12-25).
const ANSWER_WAIT: Duration = Duration::from_secs(10);
/// How often a request no reply has taken is offered to the process, which may be parked by now.
const OFFERED_EVERY: Duration = Duration::from_millis(200);
const GONE: &str = "It no longer runs.";
const SILENT: &str = "Claude did not answer.";

type Answer = Result<(), String>;

/// The requests of one chat's CLI.
#[derive(Default)]
pub(super) struct Stops {
    /// Those nobody has written yet, by their ids.
    waiting: Mutex<VecDeque<(String, String)>>,
    added: Notify,
    answers: Mutex<HashMap<String, oneshot::Sender<Answer>>>,
    count: AtomicU64,
}

impl Stops {
    fn ask(&self, task: &str) -> (String, oneshot::Receiver<Answer>) {
        let id = format!("{PREFIX}{}", self.count.fetch_add(1, Ordering::Relaxed));
        let request = json!({"type":"control_request","request_id":id,"request":{"subtype":"stop_task","task_id":task}});
        let (answer, answered) = oneshot::channel();
        if let Ok(mut answers) = self.answers.lock() {
            answers.insert(id.clone(), answer);
        }
        self.put((id.clone(), request.to_string()));
        (id, answered)
    }

    fn put(&self, request: (String, String)) {
        if let Ok(mut waiting) = self.waiting.lock() {
            waiting.push_back(request);
        }
        self.added.notify_one();
    }

    /// The next one to write, or the one `id` alone.
    fn take(&self, id: Option<&str>) -> Option<(String, String)> {
        let mut waiting = self.waiting.lock().ok()?;
        let at = match id {
            Some(id) => waiting.iter().position(|(own, _)| own == id)?,
            None => 0,
        };
        waiting.remove(at)
    }

    fn forget(&self, id: &str) {
        drop(self.take(Some(id)));
        if let Ok(mut answers) = self.answers.lock() {
            answers.remove(id);
        }
    }

    /// The CLI's answer to one of them.
    pub(super) fn answered(&self, value: &Value) {
        let response = &value["response"];
        let Some(id) = response["request_id"].as_str() else {
            return;
        };
        let waits = self.answers.lock().ok().and_then(|mut all| all.remove(id));
        let Some(waits) = waits else {
            return;
        };
        let _ = waits.send(match response["subtype"] == "success" {
            true => Ok(()),
            // A task that ended meanwhile is no error the CLI words for its user.
            false => Err(GONE.into()),
        });
    }
}

impl Watch {
    /// The next request to write to the CLI, which the reply that runs waits for beside everything else.
    pub async fn asked(&self) -> String {
        loop {
            if let Some((_, line)) = self.stops.take(None) {
                return line;
            }
            self.stops.added.notified().await;
        }
    }

    /// The CLI's task behind the call `id`: of a background command, a Monitor or a sub-agent. A sub-agent
    /// that was woken up again is known by its task's own id, for that runs under another call by then.
    fn task_of(&self, id: &str) -> Option<String> {
        let call = id.strip_prefix("claude:").unwrap_or(id);
        let state = self.state.lock().ok()?;
        if state.tasks.contains_key(id) {
            return Some(id.to_owned());
        }
        let mut tasks = state.tasks.iter();
        tasks
            .find(|(_, own)| *own == call)
            .map(|(task, _)| task.clone())
    }

    /// Ends the task behind the call `id`.
    pub(crate) async fn end(&self, id: &str, pool: &Pool) -> Answer {
        let task = self.task_of(id).ok_or(GONE)?;
        let (id, mut answered) = self.stops.ask(&task);
        let late = tokio::time::sleep(ANSWER_WAIT);
        tokio::pin!(late);
        loop {
            // A reply that runs takes it by itself: only a parked process has nobody else to write to it.
            if pool.holds(&self.conversation) {
                if let Some(own) = self.stops.take(Some(&id)) {
                    if !pool.tell(&self.conversation, &format!("{}\n", own.1)).await {
                        self.stops.put(own);
                    }
                }
            }
            tokio::select! {
                answer = &mut answered => return answer.unwrap_or_else(|_| Err(SILENT.into())),
                _ = &mut late => {
                    self.stops.forget(&id);
                    return Err(SILENT.into());
                }
                _ = tokio::time::sleep(OFFERED_EVERY) => {}
            }
        }
    }
}

/// Ends the task that the call `id` of the chat `conversation` started.
pub async fn stop(app: &crate::App, conversation: &str, id: &str) -> Answer {
    let watches = app.try_state::<Registry>();
    let watch = watches.and_then(|watches| watches.of(conversation));
    watch.ok_or(GONE)?.end(id, &app.state::<Pool>()).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::background_work::Watch;
    use std::sync::Arc;

    fn watched() -> Arc<Watch> {
        let watch = Watch::new("conversation", Box::new(|_| {}));
        for (task, call) in [("b1", "tests"), ("a1", "reviewer")] {
            let line = json!({"type":"system","subtype":"task_started","task_id":task,"tool_use_id":call,"task_type":"local_bash"});
            watch.observe(&line.to_string());
        }
        watch
    }

    fn answer(line: &str, subtype: &str) -> String {
        let asked: Value = serde_json::from_str(line).unwrap();
        json!({"type":"control_response","response":{"subtype":subtype,"request_id":asked["request_id"],"response":{}}})
            .to_string()
    }

    #[tokio::test]
    async fn a_running_reply_writes_what_ends_a_task_and_the_answer_settles_it() {
        let watch = watched();
        let pool = Pool::default();
        let reply = async {
            let line = watch.asked().await;
            let asked: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(
                asked["request"],
                json!({"subtype":"stop_task","task_id":"b1"})
            );
            watch.observe(&answer(&line, "success"));
        };
        let (ended, ()) = tokio::join!(watch.end("claude:tests", &pool), reply);
        assert_eq!(ended, Ok(()));
        // A sub-agent is named by its call alone, and one that ended just now cannot be stopped.
        let reply = async {
            let line = watch.asked().await;
            assert!(line.contains("\"a1\""), "{line}");
            watch.observe(&answer(&line, "error"));
        };
        let (ended, ()) = tokio::join!(watch.end("reviewer", &pool), reply);
        assert_eq!(ended, Err(GONE.into()));
        assert_eq!(watch.end("claude:other", &pool).await, Err(GONE.into()));
        // Woken up again it runs under another call, and its own id still names it.
        let line = json!({"type":"system","subtype":"task_started","task_id":"a1","tool_use_id":"message","task_type":"local_agent"});
        watch.observe(&line.to_string());
        let reply = async {
            let line = watch.asked().await;
            assert!(line.contains("\"a1\""), "{line}");
            watch.observe(&answer(&line, "success"));
        };
        let (ended, ()) = tokio::join!(watch.end("a1", &pool), reply);
        assert_eq!(ended, Ok(()));
        assert_eq!(watch.end("reviewer", &pool).await, Err(GONE.into()));
    }

    #[tokio::test(start_paused = true)]
    async fn a_request_nobody_answers_is_given_up_and_never_written_later() {
        let watch = watched();
        assert_eq!(
            watch.end("tests", &Pool::default()).await,
            Err(SILENT.into())
        );
        let later = tokio::time::timeout(Duration::from_secs(60), watch.asked()).await;
        assert!(later.is_err(), "{later:?}");
    }
}
