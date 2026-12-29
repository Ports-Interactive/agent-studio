//! What this computer does that its chats need their user for, as the app tells it (the core's
//! computer.rs): that PowerShell does not start, with the chats a command of which waits for it, and a
//! restart on its way, with how far each chat is. The app says each time it changes (`studio-computer`),
//! and nothing of it is kept.
use super::read::json;
use crate::{client::Client, format::Millis};
use gpui_kit::{App, AppContext as _, Context, Entity, SharedString};
use serde::{Deserialize, Serialize};
use serde_json::{json as value, value::RawValue};
use std::{collections::BTreeMap, rc::Rc};

/// How far a chat is as the computer is to restart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Step {
    /// Its agent has yet to read that the computer restarts.
    Works,
    /// Its agent cannot be told, so its reply is waited for as it is.
    Deaf,
    Saves,
    Saved,
    /// Its reply ended by itself.
    Ended,
    /// How its reply ended could not be saved, which the app tries again.
    Unsaved,
    /// Its agent waits for its user's answer, which the chat still takes after the restart.
    Asks,
    /// Its command waits for PowerShell: it is cut off.
    Hangs,
    /// Its user does not wait for it: it is cut off.
    Skipped,
    /// What a later version of the app tells, which nothing waits for here.
    #[serde(other)]
    Other,
}

impl Step {
    pub fn is_ready(self) -> bool {
        !matches!(self, Self::Works | Self::Deaf | Self::Saves | Self::Unsaved)
    }

    /// Whether the restart cuts it off in the middle.
    pub fn is_cut(self) -> bool {
        matches!(self, Self::Hangs | Self::Skipped)
    }
}

/// A restart on its way.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Restart {
    /// Each chat that replied here as it began or since, those other chats' agents started among them.
    #[serde(default)]
    pub chats: BTreeMap<SharedString, Step>,
    /// The computer restarts: nothing calls it off any more.
    #[serde(default)]
    pub now: bool,
    /// Which restart it is: what its user says of one is said of no other.
    #[serde(default)]
    pub number: u64,
    /// The reply of each of these chats that is waited for, which another may follow.
    #[serde(default)]
    pub runs: BTreeMap<SharedString, SharedString>,
}

impl Restart {
    /// Whether nothing is left to wait for.
    pub fn is_ready(&self) -> bool {
        self.chats.values().all(|step| step.is_ready())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct PowerShell {
    /// None starts now. A command that waits may wait on once one does.
    #[serde(default)]
    pub hangs: bool,
    /// When that was found, which tells each time from the ones before it.
    #[serde(default)]
    pub since: Option<Millis>,
    /// The replying chats a command of which waits for it, each since when.
    #[serde(default)]
    pub chats: BTreeMap<SharedString, Millis>,
    /// Those of them whose command was left behind: Windows' own PowerShell and the newer one are told apart,
    /// and the one it runs starts again.
    #[serde(default)]
    pub left: Vec<SharedString>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Snapshot {
    #[serde(default)]
    pub powershell: PowerShell,
    #[serde(default)]
    pub restart: Option<Restart>,
}

pub struct Computer {
    now: Rc<Snapshot>,
    /// The app told of it since the window began, which is later than what it answers now.
    told: bool,
}

impl Computer {
    pub fn new(client: &Client, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            cx.subscribe(client.events(), |this, _, told, cx| {
                if &*told.event == "studio-computer"
                    && let Some(snapshot) = told.read()
                {
                    this.told = true;
                    this.take(snapshot, cx);
                }
            })
            .detach();
            let asked = client.call::<Box<RawValue>>("computer_state", value!({}));
            cx.spawn(async move |this, cx| {
                let snapshot = asked.await.ok().and_then(|state| json(state.get()));
                if let Some(snapshot) = snapshot {
                    let _ = this.update(cx, |this: &mut Self, cx| {
                        if !this.told {
                            this.take(snapshot, cx);
                        }
                    });
                }
            })
            .detach();
            Self {
                now: Rc::default(),
                told: false,
            }
        })
    }

    pub fn now(&self) -> &Rc<Snapshot> {
        &self.now
    }

    /// The restart on its way, if one is.
    pub fn restart(&self) -> Option<&Restart> {
        self.now.restart.as_ref()
    }

    /// Since when a command of the chat `id` waits for PowerShell.
    pub fn waits_since(&self, id: &str) -> Option<Millis> {
        self.now.powershell.chats.get(id).copied()
    }

    /// Whether the PowerShell that the command of the chat `id` waits for does not start: once it does, that
    /// command alone is left behind.
    pub fn hangs_for(&self, id: &str) -> bool {
        let powershell = &self.now.powershell;
        powershell.hangs && !powershell.left.iter().any(|left| left == id)
    }

    /// What of it the chat `id` shows: all of it below a command that waits for PowerShell, and elsewhere only
    /// that a restart is on its way.
    pub fn concerns(&self, id: &str) -> (bool, Option<Rc<Snapshot>>) {
        let waits = self.waits_since(id).is_some();
        (self.restart().is_some(), waits.then(|| self.now.clone()))
    }

    fn take(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        if *self.now != snapshot {
            self.now = Rc::new(snapshot);
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{HasModel as _, Model};
    use gpui_kit::TestAppContext;

    #[test]
    fn what_the_app_tells_is_read_whatever_a_later_one_adds() {
        let read = |told| serde_json::from_value::<Snapshot>(told).unwrap();
        assert_eq!(read(value!({})), Snapshot::default());
        let told = read(value!({
            "powershell": { "hangs": true, "chats": { "a": 5, "b": 6 }, "left": ["b"] },
            "restart": { "chats": { "a": "hangs", "b": "saves", "c": "later" }, "now": false },
        }));
        assert!(!Step::Unsaved.is_ready() && !Step::Unsaved.is_cut());
        assert!(told.powershell.hangs);
        assert_eq!(told.powershell.left, ["b"]);
        let restart = told.restart.unwrap();
        assert_eq!(restart.chats["c"], Step::Other);
        assert!(!restart.is_ready());
        assert!(restart.chats["a"].is_ready() && restart.chats["a"].is_cut());
        assert!(Restart::default().is_ready());
    }

    #[gpui_kit::test]
    fn it_is_followed_as_it_changes(cx: &mut TestAppContext) {
        let staged = cx.update(|cx| Model::stage(value!({ "conversations": [] }), 0, cx));
        cx.run_until_parked();
        assert_eq!(staged.asked("computer_state").len(), 1);
        let tells = |cx: &mut TestAppContext, told| {
            cx.update(|cx| cx.model().client.clone().tell("studio-computer", &told, cx));
            cx.run_until_parked();
        };
        let hangs = value!({ "powershell": { "hangs": true, "chats": { "one": 1_000 } } });
        tells(cx, hangs);
        let computer = cx.update(|cx| cx.model().computer.clone());
        let since = |cx: &mut TestAppContext, id: &str| {
            computer.read_with(cx, |computer, _| computer.waits_since(id))
        };
        assert_eq!(since(cx, "one"), Some(1_000));
        assert_eq!(since(cx, "two"), None);
        tells(
            cx,
            value!({ "powershell": { "hangs": false, "chats": {} } }),
        );
        assert_eq!(since(cx, "one"), None);
    }
}
