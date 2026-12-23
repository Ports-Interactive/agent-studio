//! This computer's connection to the user's relay, which joins it with their other devices: found
//! again at each start, kept, and polled for what changed there (`restoreRelayConnection` and
//! `syncNow` in src/routes/+page.svelte). The app syncs the chats itself (the core's relay_sync.rs);
//! the window asks for each poll, so it knows how the last one went.
use super::{
    HasModel,
    workspace::{Told, Workspace},
};
use crate::{
    client::{Client, Host},
    format::Millis,
};
use futures::{FutureExt as _, future::BoxFuture};
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, SharedString, Task};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;

/// How often the relay is asked what changed, and for again while it does not answer.
const EVERY: Duration = Duration::from_millis(2500);

/// How the connection stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Pairing {
    /// The one kept from before is being found again.
    #[default]
    Restoring,
    /// This computer has none.
    None,
    /// The relay at this address.
    Paired(SharedString),
}

/// A poll ended, or the pairing changed.
pub struct Polled;

impl EventEmitter<Polled> for Link {}

/// What a poll did (`relay_sync::Outcome`).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Outcome {
    #[serde(default)]
    left: usize,
    #[serde(default)]
    notice: SharedString,
    #[serde(default)]
    probe: Option<Value>,
}

/// What another device had this computer do (`DeviceWork`).
#[derive(Deserialize)]
struct Work {
    /// Leaving the relay would cut it short.
    #[serde(default)]
    holds: bool,
}

pub struct Link {
    client: Client,
    pairing: Pairing,
    /// Why the relay could not be reached, or refused this computer.
    pub error: Option<SharedString>,
    /// What the sync could not do while it synced everything else.
    pub notice: Option<SharedString>,
    /// How many chats are left for the next polls.
    pub left: usize,
    /// When it last synced.
    pub synced_at: Option<Millis>,
    /// The relay's answer of what it holds, which names the revisions of its stores of drafts and
    /// workflows.
    pub probe: Option<Value>,
    polls: Option<Task<()>>,
    /// Counts the connections, so that a poll of one that was left says nothing of the next.
    session: u64,
}

impl Link {
    pub fn new(client: &Client, workspace: &Entity<Workspace>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            cx.subscribe(workspace, |link, _, told, cx| {
                if *told == Told::Opened && link.pairing == Pairing::Restoring {
                    link.keep_polling(cx);
                }
            })
            .detach();
            Self {
                client: client.clone(),
                pairing: Pairing::default(),
                error: None,
                notice: None,
                left: 0,
                synced_at: None,
                probe: None,
                polls: None,
                session: 0,
            }
        })
    }

    pub fn pairing(&self) -> &Pairing {
        &self.pairing
    }

    pub fn is_paired(&self) -> bool {
        matches!(self.pairing, Pairing::Paired(_))
    }

    /// Counts the connections this window had, for whoever keeps something of one.
    pub fn session(&self) -> u64 {
        self.session
    }

    fn keep_polling(&mut self, cx: &mut Context<Self>) {
        self.polls = Some(cx.spawn(async move |link, cx| {
            let mut before = 0;
            loop {
                let Ok(poll) = link.update(cx, |link: &mut Self, cx| link.poll(false, cx)) else {
                    break;
                };
                poll.await;
                let Ok((goes_on, left)) =
                    link.update(cx, |link, _| (link.pairing != Pairing::None, link.left))
                else {
                    break;
                };
                if !goes_on {
                    break;
                }
                // What a poll left, as when a computer syncs for the first time, the next takes up
                // at once while there is less of it each time.
                let less = left > 0 && (before == 0 || left < before);
                before = left;
                if !less {
                    cx.background_executor().timer(EVERY).await;
                }
            }
        }));
    }

    /// Finds the kept pairing again, or asks the paired relay what changed. `urgent` sends what
    /// changed here without waiting for a chat's turn.
    pub fn poll(&mut self, urgent: bool, cx: &mut Context<Self>) -> Task<()> {
        let session = self.session;
        let restoring = !self.is_paired();
        let resumed = restoring.then(|| {
            self.client
                .call::<Option<SharedString>>("relay_resume", json!({}))
        });
        let client = self.client.clone();
        cx.spawn(async move |link, cx| {
            if let Some(resumed) = resumed {
                let resumed = resumed.await;
                let paired = link.update(cx, |link, cx| link.resumed(session, resumed, cx));
                if !paired.unwrap_or(false) {
                    return;
                }
            }
            let polled = client.call::<Outcome>("relay_sync", json!({ "urgent": urgent }));
            let polled = polled.await;
            let _ = link.update(cx, |link, cx| link.polled(session, polled, cx));
        })
    }

    /// Whether the relay is there to poll.
    fn resumed(
        &mut self,
        session: u64,
        resumed: Result<Option<SharedString>, String>,
        cx: &mut Context<Self>,
    ) -> bool {
        if session != self.session {
            return false;
        }
        match resumed {
            Ok(Some(url)) => {
                self.pairing = Pairing::Paired(url);
                self.error = None;
            }
            Ok(None) => {
                self.pairing = Pairing::None;
                self.error = None;
            }
            // Asked again until it answers.
            Err(error) => self.error = Some(error.into()),
        }
        cx.emit(Polled);
        cx.notify();
        self.is_paired()
    }

    fn polled(&mut self, session: u64, polled: Result<Outcome, String>, cx: &mut Context<Self>) {
        if session != self.session {
            return;
        }
        match polled {
            Ok(outcome) => {
                self.error = None;
                self.left = outcome.left;
                self.notice = Some(outcome.notice).filter(|notice| !notice.is_empty());
                self.synced_at = Some(cx.model().clock.read(cx).now());
                self.probe = outcome.probe.or(self.probe.take());
            }
            Err(error) => self.error = Some(error.into()),
        }
        cx.emit(Polled);
        cx.notify();
    }

    /// Whether something goes on through the relay that leaving it would cut short
    /// (`hasBlockingRemoteWork`): a reply another computer runs for this window, or what this one
    /// does for another.
    fn is_held(&self, cx: &App) -> BoxFuture<'static, Result<bool, String>> {
        let model = cx.model();
        let (workspace, replies) = (model.workspace.read(cx), model.replies.read(cx));
        let elsewhere = workspace.rows().any(|row| {
            let connection = row.settings.connection_id.as_deref();
            // It follows none of those: they come here as the relay syncs them.
            let run = row.running().and_then(|reply| reply.run_id.as_ref());
            run.is_some_and(|run| replies.was_sent_here(run))
                && workspace.host_of(connection) != Host::Here
        });
        let work = self.client.call::<Vec<Work>>("work_for_devices", json!({}));
        async move { Ok(elsewhere || work.await?.iter().any(|work| work.holds)) }.boxed()
    }

    /// Pairs with the relay at `url` by its workspace's key, in place of any other.
    pub fn connect(
        &mut self,
        url: &str,
        key: &str,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let (client, held) = (self.client.clone(), self.is_held(cx));
        let asked = json!({ "url": url, "token": key });
        cx.spawn(async move |link, cx| {
            if held.await? {
                return Err("Wait for remote requests to finish before changing relays.".into());
            }
            let connected = client.call::<Value>("relay_connect", asked);
            let connected = connected.await.map(|_| ());
            if connected.is_ok() {
                let _ = link.update(cx, |link, cx| {
                    link.session += 1;
                    link.pairing = Pairing::Restoring;
                    link.keep_polling(cx);
                    cx.notify();
                });
            }
            connected
        })
    }

    /// Lets go of the relay. The chats stay on this computer.
    pub fn disconnect(&mut self, cx: &mut Context<Self>) -> Task<Result<(), String>> {
        let (client, held) = (self.client.clone(), self.is_held(cx));
        cx.spawn(async move |link, cx| {
            if held.await? {
                return Err(
                    "Stop remote responses and wait for requests to finish before \
                            disconnecting."
                        .into(),
                );
            }
            let left = client.call::<Value>("relay_disconnect", json!({}));
            let left = left.await.map(|_| ());
            if left.is_ok() {
                let _ = link.update(cx, |link, cx| {
                    link.session += 1;
                    link.polls = None;
                    link.pairing = Pairing::None;
                    (link.error, link.notice, link.probe) = (None, None, None);
                    (link.left, link.synced_at) = (0, None);
                    cx.emit(Polled);
                    cx.notify();
                });
            }
            left
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{HasModel, Letter, Model, user_message};
    use gpui_kit::TestAppContext;

    /// Leaving the relay would cut a reply short that another computer runs for this window, which
    /// hears of it through the relay alone.
    #[gpui_kit::test]
    fn a_reply_another_computer_runs_for_this_window_keeps_the_relay(cx: &mut TestAppContext) {
        let place =
            |id: &str| json!({ "id": id, "computerId": id, "name": id, "platform": "windows" });
        let connection = |id: &str, place: &str| json!({ "id": id, "environmentId": place, "accountId": "a", "profile": "existing" });
        let chat = |id: &str, connection: &str| {
            json!({ "id": id, "title": id, "messages": [],
                "settings": { "provider": "claude", "connectionId": connection } })
        };
        let theirs = json!({ "id": "reply", "role": "assistant", "status": "running",
            "runId": "phone's", "blocks": [], "createdAt": "2026-12-22T10:00:00.000Z" });
        let mut busy = chat("busy", "far");
        busy["messages"] = json!([theirs]);
        let workspace = json!({
            "installation": { "id": "here", "computerId": "here", "name": "Desktop",
                "platform": "windows" },
            "fleet": {
                "computers": [{ "id": "here", "name": "Desktop" }, { "id": "vps", "name": "VPS" }],
                "environments": [place("here"), place("vps")],
                "accounts": [{ "id": "a", "name": "A", "provider": "claude", "purpose": "work" }],
                "connections": [connection("near", "here"), connection("far", "vps")],
            },
            "conversations": [chat("asked", "far"), busy],
        });
        let staged = cx.update(|cx| Model::stage(workspace, 0, cx));
        for left in ["relay_connect", "relay_disconnect"] {
            staged.answers(left, |_| Ok(json!({})));
        }
        let model = cx.update(|cx| cx.model().clone());
        cx.run_until_parked();
        let leave = |cx: &mut TestAppContext| {
            let left = model.link.update(cx, |link, cx| link.disconnect(cx));
            cx.run_until_parked();
            cx.foreground_executor().block_test(left)
        };
        // One a phone asked that computer for goes on without this one.
        assert_eq!(leave(cx), Ok(()));
        let letter = Letter {
            message: Some(Value::Object(user_message("Go on"))),
            ..Letter::default()
        };
        let sent = model
            .replies
            .update(cx, |replies, cx| replies.send(&"asked".into(), letter, cx));
        cx.run_until_parked();
        cx.foreground_executor().block_test(sent).unwrap();
        assert!(leave(cx).is_err());
        let another = model.link.update(cx, |link, cx| {
            link.connect("https://other.example", "key", cx)
        });
        cx.run_until_parked();
        assert!(cx.foreground_executor().block_test(another).is_err());
        assert_eq!(staged.asked("relay_connect").len(), 0);
        // It ended, as the sync brought it here.
        let run = staged.asked("send_message")[0]["ask"]["runId"].clone();
        staged.records(run.as_str().unwrap(), json!({ "status": "complete" }));
        let changed = json!({ "chats": ["asked"], "removed": [], "meta": false });
        cx.update(|cx| model.client.tell("studio-sync", &changed, cx));
        cx.run_until_parked();
        assert_eq!(leave(cx), Ok(()));
    }

    #[gpui_kit::test]
    fn the_kept_pairing_is_found_again_and_polled(cx: &mut TestAppContext) {
        let staged = cx.update(|cx| {
            // The workspace opens at once in a stage, before its app could answer.
            Model::stage(json!({}), 0, cx)
        });
        let link = cx.update(|cx| cx.model().link.clone());
        staged.answers("relay_resume", |_| Err("Server unavailable".into()));
        cx.run_until_parked();
        assert!(link.read_with(cx, |link, _| link.error.is_some()));
        staged.answers("relay_resume", |_| Ok(json!("https://relay.example")));
        staged.answers("relay_sync", |_| Ok(json!({ "left": 3, "notice": "" })));
        cx.executor().advance_clock(EVERY);
        cx.run_until_parked();
        link.read_with(cx, |link, _| {
            assert_eq!(
                link.pairing(),
                &Pairing::Paired("https://relay.example".into())
            );
            assert_eq!((link.left, &link.error, &link.notice), (3, &None, &None));
        });
        cx.executor().advance_clock(EVERY);
        cx.run_until_parked();
        // Three left were fewer than none known, so they were taken up at once.
        let polls = staged.asked("relay_sync").len();
        assert_eq!(polls, 3);
        staged.answers("relay_disconnect", |_| Ok(Value::Null));
        link.update(cx, |link, cx| link.disconnect(cx).detach());
        cx.run_until_parked();
        cx.executor().advance_clock(EVERY);
        cx.run_until_parked();
        assert_eq!(
            link.read_with(cx, |link, _| link.pairing().clone()),
            Pairing::None
        );
        assert_eq!(
            staged.asked("relay_sync").len(),
            polls,
            "nothing is asked of it any more"
        );
    }
}
