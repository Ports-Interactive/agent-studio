//! What is looked at again by itself, as 1.x's page did on its timers (src/routes/+page.svelte): the
//! limits of the account the next message goes to, as it changes and each minute, and as the window
//! comes back in front the relay and this computer's accounts too, which were used meanwhile, here or
//! elsewhere. A page that shows more looks after that itself, while it shows. What a reply's end says of
//! its account is taken in here too.
use super::{
    accounts::{Accounts, UsageKey},
    clis::Clis,
    link::Link,
    nav::Nav,
    next::Next,
    replies::{Replies, ReplyTold},
    sign_ins::SignIns,
    workspace::Workspace,
};
use crate::format::Millis;
use gpui_kit::{App, AppContext as _, Context, Entity, SharedString, Task};
use std::time::Duration;

const MINUTE: Duration = Duration::from_secs(60);
/// How long the window stays in front before the accounts are looked at: passing through it asks
/// nothing.
const SETTLED: Duration = Duration::from_millis(250);
/// What the window says while the models of the account shown could not be read.
const NO_MODELS: &str = "Could not refresh models.";

pub struct Rounds {
    workspace: Entity<Workspace>,
    replies: Entity<Replies>,
    accounts: Entity<Accounts>,
    clis: Entity<Clis>,
    sign_ins: Entity<SignIns>,
    link: Entity<Link>,
    nav: Entity<Nav>,
    next: Entity<Next>,
    /// The account whose limits were read last.
    read: Option<UsageKey>,
    /// The account shown whose models could not be read, and when that was.
    unlisted: Option<(UsageKey, Millis)>,
    /// Whether the window can be seen, as it last said.
    seen: bool,
    back: Option<Task<()>>,
    _minutes: Task<()>,
}

/// The parts of the model it looks after.
pub(super) struct Parts {
    pub workspace: Entity<Workspace>,
    pub replies: Entity<Replies>,
    pub accounts: Entity<Accounts>,
    pub clis: Entity<Clis>,
    pub sign_ins: Entity<SignIns>,
    pub link: Entity<Link>,
    pub nav: Entity<Nav>,
    pub next: Entity<Next>,
}

impl Rounds {
    pub(super) fn new(parts: Parts, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            // Another account chosen, another chat opened, or the chosen one signed in.
            cx.observe(&parts.next, |rounds, _, cx| rounds.follow(cx))
                .detach();
            cx.observe(&parts.nav, |rounds, _, cx| rounds.follow(cx))
                .detach();
            cx.observe(&parts.accounts, |rounds, _, cx| rounds.follow(cx))
                .detach();
            cx.subscribe(&parts.replies, |rounds, _, told, cx| {
                if let ReplyTold::Ended { chat, run, .. } = told {
                    rounds.replied(chat, run, cx);
                }
            })
            .detach();
            let minutes = cx.spawn(async move |rounds, cx| {
                loop {
                    cx.background_executor().timer(MINUTE).await;
                    let looked = rounds.update(cx, |rounds: &mut Self, cx| {
                        if rounds.seen {
                            rounds.read_limits(cx);
                        }
                    });
                    if looked.is_err() {
                        break;
                    }
                }
            });
            Self {
                workspace: parts.workspace,
                replies: parts.replies,
                accounts: parts.accounts,
                clis: parts.clis,
                sign_ins: parts.sign_ins,
                link: parts.link,
                nav: parts.nav,
                next: parts.next,
                read: None,
                unlisted: None,
                seen: true,
                back: None,
                _minutes: minutes,
            }
        })
    }

    /// The account the next message goes to, while a chat shows.
    fn shown(&self, cx: &App) -> Option<UsageKey> {
        let shows_chat = self.nav.read(cx).shows_chat();
        let ready = self.workspace.read(cx).is_ready();
        (shows_chat && ready).then(|| UsageKey::of(&self.next.read(cx).settings(cx)))
    }

    /// Reads the limits of the account shown, once it is another and can answer.
    fn follow(&mut self, cx: &mut Context<Self>) {
        self.tell_unlisted(cx);
        let shown = self.shown(cx);
        if shown.is_none() || shown == self.read {
            return;
        }
        self.read_limits(cx);
    }

    /// Says once that the models of the account shown could not be read, until they are or another
    /// account shows.
    fn tell_unlisted(&mut self, cx: &mut Context<Self>) {
        let failed = self.shown(cx).and_then(|key| {
            let at = self.accounts.read(cx).models_failed(&key, cx)?;
            Some((key, at))
        });
        if failed == self.unlisted {
            return;
        }
        self.unlisted = failed;
        self.nav.update(cx, |nav, cx| {
            if self.unlisted.is_some() {
                nav.tell(NO_MODELS, cx);
            } else if nav.notice().is_some_and(|notice| notice == NO_MODELS) {
                nav.dismiss(cx);
            }
        });
    }

    /// Takes what the end of a reply says of the account it ran on.
    fn replied(&mut self, chat: &str, run: &SharedString, cx: &mut Context<Self>) {
        let Some(chat) = self.workspace.read(cx).held(chat) else {
            return;
        };
        let mut messages = chat.read(cx).messages.iter().rev();
        let reply = messages.find(|reply| reply.is_reply() && reply.run_id.as_ref() == Some(run));
        let Some(settings) = reply.and_then(|reply| reply.settings.clone()) else {
            return;
        };
        let (status, error) = reply
            .map(|reply| (reply.status, reply.error.clone()))
            .unwrap_or_default();
        self.accounts.update(cx, |accounts, cx| {
            accounts.replied(&settings, status, error.as_deref(), cx);
        });
    }

    fn read_limits(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.shown(cx) else {
            return;
        };
        let connection = key.connection.as_deref();
        if !self.accounts.read(cx).can_ask(key.provider, connection, cx) {
            return;
        }
        self.read = Some(key.clone());
        self.accounts
            .update(cx, |accounts, cx| accounts.read_usage(&key, false, cx));
    }

    /// The window came to the front, or left it.
    pub fn activated(&mut self, active: bool, cx: &mut Context<Self>) {
        if !active || !self.workspace.read(cx).is_ready() {
            self.back = None;
            return;
        }
        self.link.update(cx, |link, cx| {
            if link.is_paired() {
                link.poll(false, cx).detach();
            }
        });
        self.back = Some(cx.spawn(async move |rounds, cx| {
            cx.background_executor().timer(SETTLED).await;
            let _ = rounds.update(cx, |rounds, cx| {
                // Checking each CLI would slow the replies that run on this computer, but an account
                // being signed in to is looked at all the same.
                if rounds.replies.read(cx).count() == 0 {
                    rounds.clis.update(cx, |clis, cx| clis.refresh(cx));
                } else {
                    rounds.sign_ins.update(cx, |sign_ins, cx| sign_ins.look(cx));
                }
                rounds.read_limits(cx);
            });
        }));
    }

    /// Whether the window can be seen: a hidden or minimized one asks for nothing by itself.
    pub fn sees(&mut self, seen: bool) {
        self.seen = seen;
    }

    pub fn is_seen(&self) -> bool {
        self.seen
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{HasModel, Model, Provider};
    use gpui_kit::TestAppContext;
    use serde_json::{Value, json};

    fn staged() -> Value {
        json!({
            "fleet": {
                "environments": [{ "id": "here", "name": "PC", "kind": "native" }],
                "accounts": [
                    { "id": "a", "provider": "claude", "name": "Work", "purpose": "work" },
                    { "id": "b", "provider": "codex", "name": "Home", "purpose": "personal" },
                ],
                "connections": [
                    { "id": "a-1", "accountId": "a", "environmentId": "here", "profile": "existing" },
                    { "id": "b-1", "accountId": "b", "environmentId": "here", "profile": "existing" },
                ],
            },
            "preferences": {
                "lastProvider": "claude",
                "connectionByProvider": { "claude": "a-1", "codex": "b-1" },
            },
            "installation": { "id": "here", "name": "PC" },
            "accounts": { "statuses": {
                "a-1": { "id": "claude", "installed": true, "auth": "ready" },
                "b-1": { "id": "codex", "installed": true, "auth": "ready" },
            } },
        })
    }

    #[gpui_kit::test]
    fn the_limits_shown_are_read_as_the_account_changes_and_each_minute(cx: &mut TestAppContext) {
        let staged = cx.update(|cx| Model::stage(staged(), 0, cx));
        cx.run_until_parked();
        let asked = |staged: &crate::model::staged::Staged| {
            let asked = staged.asked("read_usage").into_iter();
            let of = asked.map(|asked| asked["connectionId"].as_str().unwrap_or("").to_owned());
            of.collect::<Vec<_>>()
        };
        assert_eq!(asked(&staged), ["a-1"], "once for the account shown");
        cx.executor().advance_clock(MINUTE);
        cx.run_until_parked();
        assert_eq!(asked(&staged), ["a-1", "a-1"]);
        let rounds = cx.update(|cx| cx.model().rounds.clone());
        rounds.update(cx, |rounds, _| rounds.sees(false));
        cx.executor().advance_clock(MINUTE);
        cx.run_until_parked();
        assert_eq!(asked(&staged).len(), 2, "a hidden window asks for nothing");
        rounds.update(cx, |rounds, cx| rounds.activated(true, cx));
        cx.executor().advance_clock(SETTLED);
        cx.run_until_parked();
        assert_eq!(asked(&staged).len(), 3);
        assert_eq!(staged.asked("detect_connection").len(), 2);
    }

    #[gpui_kit::test]
    fn models_that_cannot_be_read_are_told_of_until_they_are(cx: &mut TestAppContext) {
        let staged = cx.update(|cx| Model::stage(staged(), 0, cx));
        staged.answers("list_models", |_| Err("The CLI did not answer.".into()));
        let model = cx.update(|cx| cx.model().clone());
        cx.run_until_parked();
        let says = |cx: &mut TestAppContext| {
            let notice = model.nav.read_with(cx, |nav, _| nav.notice().cloned());
            notice.unwrap_or_default().to_string()
        };
        let ask = |cx: &mut TestAppContext| {
            model.accounts.update(cx, |accounts, cx| {
                accounts.ask_models(Provider::Claude, Some("a-1".into()), cx);
            });
            cx.run_until_parked();
        };
        assert_eq!(says(cx), "");
        ask(cx);
        assert_eq!(says(cx), NO_MODELS);
        // Put away, it is not said again until they fail again.
        model.nav.update(cx, |nav, cx| nav.dismiss(cx));
        model.accounts.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert_eq!(says(cx), "");
        // Each failure is known by when it was.
        std::thread::sleep(Duration::from_millis(2));
        ask(cx);
        assert_eq!(says(cx), NO_MODELS);
        staged.answers("list_models", |_| {
            Ok(json!([{ "id": "opus", "name": "Opus" }]))
        });
        ask(cx);
        assert_eq!(says(cx), "");
    }

    #[gpui_kit::test]
    fn the_end_of_a_reply_tells_how_its_account_stands(cx: &mut TestAppContext) {
        let reply = |run: &str| {
            json!({ "id": format!("reply-{run}"), "role": "assistant", "status": "running",
                "runId": run, "createdAt": "2026-12-22T10:00:00.000Z", "blocks": [],
                "settings": { "provider": "claude", "connectionId": "a-1" } })
        };
        let chat = |id: &str| {
            json!({ "id": id, "title": id, "createdAt": "2026-12-22T10:00:00.000Z",
                "updatedAt": "2026-12-22T10:00:00.000Z",
                "settings": { "provider": "claude", "connectionId": "a-1" },
                "messages": [reply(id)] })
        };
        let mut workspace = staged();
        workspace["conversations"] = json!([chat("one"), chat("two")]);
        workspace["accounts"]["statuses"]["a-1"]["auth"] = json!("unknown");
        let live = |run: &str| json!({ "runId": run, "conversationId": run, "ended": false });
        workspace["answers"] = json!({ "live_runs": [live("one"), live("two")] });
        let staged = cx.update(|cx| Model::stage(workspace, 0, cx));
        cx.run_until_parked();
        let stands = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let accounts = cx.model().accounts.read(cx);
                let status = accounts.status("a-1", cx).unwrap();
                (status.auth.to_string(), status.detail.to_string())
            })
        };
        staged.ends("one", "complete");
        cx.run_until_parked();
        let verified = "Connection verified by a completed response.";
        assert_eq!(stands(cx), ("ready".into(), verified.into()));
        staged.fails(
            "two",
            "Your CLI login needs attention. Open Connections, sign in, and try again.",
        );
        cx.run_until_parked();
        let asks = "Sign in through the CLI, then send another message.";
        assert_eq!(stands(cx), ("login".into(), asks.into()));
    }
}
