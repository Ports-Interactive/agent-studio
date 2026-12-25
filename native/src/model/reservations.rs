//! What this computer is held for, as the app tells it (src-tauri/core/src/reservations.rs): the chat
//! that measures on it and those in line, the builds and runs under way and those waiting for room,
//! the turns at a name such as a repository's landing, its merge trains, and the messages chats sent
//! each other. The app says each time it changes (`studio-pc`), so nothing asks over and over, and
//! nothing of it is kept.
use super::{
    clock::Clock,
    read::{each, json, maybe},
};
use crate::{client::Client, format::Millis};
use gpui_kit::{App, AppContext as _, Context, Entity, SharedString, Task};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::{collections::HashSet, rc::Rc, time::Duration};

/// How long a build or a run goes on before it shows, so that one that ends at once never flickers.
const SHOWN_AFTER: Millis = 2000;

/// What a measurement holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    /// GPU work alone, beside which other chats' builds and headless tests run.
    Gpu,
    #[default]
    #[serde(other)]
    Computer,
}

/// Where a reservation stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    /// Behind another.
    Queued,
    /// First in line, it waits for a moment when no other chat runs heavy work.
    Lull,
    /// It holds other chats' new work while what they run finishes.
    Draining,
    /// It measures.
    Open,
}

/// A chat that reserves the computer to measure on it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reservation {
    pub id: SharedString,
    pub conversation_id: SharedString,
    pub purpose: SharedString,
    #[serde(default)]
    pub scope: Scope,
    pub phase: Phase,
    pub asked_at: Millis,
    /// While it waits for a lull: when it holds other chats' new work if none comes.
    #[serde(default)]
    pub holds_at: Option<Millis>,
    #[serde(default)]
    pub opened_at: Option<Millis>,
    /// About how many minutes it takes.
    #[serde(default)]
    pub minutes: Option<f64>,
    #[serde(default, deserialize_with = "each")]
    pub waiting_for: Vec<Blocker>,
    /// How many chats wait for it to end.
    #[serde(default)]
    pub held: usize,
}

/// Work in progress that keeps a measurement from starting.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Blocker {
    pub conversation_id: SharedString,
    pub label: SharedString,
    /// Its chat was asked to hand over what it holds.
    #[serde(default)]
    pub hand_over: bool,
    #[serde(default)]
    pub since: Option<Millis>,
}

/// A chat's turn at a named reservation: the first of each name holds it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Turn {
    pub id: SharedString,
    pub name: SharedString,
    pub landing: bool,
    pub conversation_id: SharedString,
    pub purpose: SharedString,
    pub asked_at: Millis,
    #[serde(default)]
    pub granted_at: Option<Millis>,
    /// Since when the work its holder runs has used no CPU, once its holder heard it may have
    /// stalled.
    #[serde(default)]
    pub stalled_at: Option<Millis>,
    /// Its reply ended: when it ends unless a reply of its chat takes it on.
    #[serde(default)]
    pub kept_until: Option<Millis>,
}

impl Turn {
    /// Whether its holder's work may have stalled, which matters while a reply still holds it.
    pub fn is_stalled(&self) -> bool {
        self.stalled_at.is_some() && self.kept_until.is_none()
    }

    /// Whether `other` is at the same name.
    pub fn same_name(&self, other: &Self) -> bool {
        self.landing == other.landing
            && match self.landing {
                true => self.name == other.name,
                false => self.name.to_lowercase() == other.name.to_lowercase(),
            }
    }
}

/// What a command asks of the computer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Weight {
    /// A build of a few files.
    Light,
    /// A game, an editor or a test run.
    Run,
    #[default]
    #[serde(other)]
    Build,
}

/// Why a build or a run waits, as it was last refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    /// Builds came before it.
    Line,
    /// As many builds run as run at once here.
    Slots,
    /// Too little memory is free beside them.
    Memory,
    /// The last build is still taking its memory.
    Ramp,
    /// There is no room for two compilers.
    Compilers,
    /// What it needs is not free.
    Room,
}

/// A chat's build waiting for a slot beside the builds running, or its game or test run for room.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Slot {
    /// Its place in line, of which each agent of a chat has its own.
    #[serde(default)]
    pub id: SharedString,
    pub conversation_id: SharedString,
    pub label: SharedString,
    #[serde(default)]
    pub weight: Weight,
    pub since: Millis,
    /// Room is kept for it until it starts.
    #[serde(default)]
    pub granted: bool,
    #[serde(default, deserialize_with = "maybe")]
    pub why: Option<Why>,
    /// The free memory it needs to start, where it waits for memory.
    #[serde(default)]
    pub need: Option<u64>,
}

/// Memory a chat's build or run was granted as it started, held until it ends.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Grant {
    pub conversation_id: SharedString,
    #[serde(default)]
    pub weight: Weight,
    pub bytes: u64,
    pub since: Millis,
    /// The work that took it: its description and its command in backticks.
    #[serde(default)]
    pub label: Option<SharedString>,
}

/// What a run is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Run {
    Tests,
    Game,
    Editor,
}

/// A build or a run under way, from its start to its end: a chat's, a workflow's command's or a
/// merge train's. Its grant says less: one outlives a short build, and a chat holds one, whatever it
/// runs side by side.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Work {
    pub conversation_id: SharedString,
    #[serde(default)]
    pub weight: Weight,
    #[serde(default, deserialize_with = "maybe")]
    pub run: Option<Run>,
    /// Its description and its command in backticks.
    pub label: SharedString,
    pub since: Millis,
    /// The memory set aside for it.
    #[serde(default)]
    pub bytes: Option<u64>,
    /// How long it waited for its slot or for room.
    #[serde(default)]
    pub waited_ms: Option<Millis>,
}

impl Work {
    /// When it shows: one that waited does as it starts, in the place of its wait.
    fn shows_at(&self) -> Millis {
        match self.waited_ms {
            Some(_) => self.since,
            None => self.since + SHOWN_AFTER,
        }
    }
}

/// A chat waiting for a reservation of the computer to end, and what it asked to run.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wait {
    pub conversation_id: SharedString,
    pub since: Millis,
    #[serde(default)]
    pub label: Option<SharedString>,
}

/// While builds or runs wait for room: the builds running now, how many run at once here and the
/// memory new work may start on.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Builds {
    #[serde(default, deserialize_with = "each")]
    pub running: Vec<Running>,
    pub slots: usize,
    #[serde(default)]
    pub available: Option<u64>,
}

/// A build running now: a chat's, or one outside Agent Studio that its label names.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Running {
    #[serde(default)]
    pub conversation_id: Option<SharedString>,
    pub label: SharedString,
}

/// A repository's merge train: the branches chats queued, landed together by the repository's own
/// script. Its id stands in for a chat's in turns, slots and grants.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Train {
    pub id: SharedString,
    pub repository: SharedString,
    /// When the one running now started.
    #[serde(default)]
    pub started_at: Option<Millis>,
    #[serde(default, deserialize_with = "each")]
    pub cars: Vec<Car>,
}

/// A chat's branch on a merge train.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Car {
    pub id: SharedString,
    pub conversation_id: SharedString,
    pub purpose: SharedString,
    pub branch: SharedString,
    pub queued_at: Millis,
    /// It is on the train running now, rather than waiting for the next.
    #[serde(default)]
    pub riding: bool,
}

/// A message another chat's agent sent a chat, whose own agent has not read it yet.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: u64,
    pub from: SharedString,
    pub to: SharedString,
    pub sent_at: Millis,
    /// It asks for what the reader holds.
    #[serde(default)]
    pub hand_over: bool,
}

/// All of it at one moment.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// Counts the states in the order they came to be: of two, the newer one stands.
    #[serde(default)]
    pub revision: u64,
    /// The chat that holds the computer, then those in line.
    #[serde(default, deserialize_with = "each")]
    pub reservations: Vec<Reservation>,
    /// Each name's holder before those waiting for it.
    #[serde(default, deserialize_with = "each")]
    pub turns: Vec<Turn>,
    /// First come first served.
    #[serde(default, deserialize_with = "each")]
    pub slots: Vec<Slot>,
    /// The chats waiting for a reservation of the computer to end.
    #[serde(default, deserialize_with = "each")]
    pub waiting: Vec<SharedString>,
    /// The same waits, with what each chat asked to run.
    #[serde(default, deserialize_with = "each")]
    pub waits: Vec<Wait>,
    #[serde(default, deserialize_with = "each")]
    pub grants: Vec<Grant>,
    /// The builds and runs under way, earliest first.
    #[serde(default, deserialize_with = "each")]
    pub works: Vec<Work>,
    /// How many builds run at once here.
    #[serde(default, deserialize_with = "maybe")]
    pub build_slots: Option<usize>,
    #[serde(default, deserialize_with = "each")]
    pub trains: Vec<Train>,
    #[serde(default, deserialize_with = "maybe")]
    pub builds: Option<Builds>,
    /// Oldest first.
    #[serde(default, deserialize_with = "each")]
    pub messages: Vec<Message>,
}

impl Snapshot {
    /// The chats it says anything of, and what else goes by an id of its own.
    fn named(&self) -> HashSet<SharedString> {
        let mut named = HashSet::new();
        named.extend(self.waiting.iter().cloned());
        named.extend(self.waits.iter().map(|wait| wait.conversation_id.clone()));
        named.extend(self.works.iter().map(|work| work.conversation_id.clone()));
        named.extend(self.slots.iter().map(|slot| slot.conversation_id.clone()));
        named.extend(self.turns.iter().map(|turn| turn.conversation_id.clone()));
        let reserving = self.reservations.iter();
        named.extend(reserving.map(|reservation| reservation.conversation_id.clone()));
        let cars = self.trains.iter().flat_map(|train| &train.cars);
        named.extend(cars.map(|car| car.conversation_id.clone()));
        named
    }
}

pub struct Reservations {
    clock: Entity<Clock>,
    /// As the app told it last.
    told: Rc<Snapshot>,
    /// What shows of it: a build that only just began does not yet.
    shown: Rc<Snapshot>,
    named: HashSet<SharedString>,
    /// Shows what was held back once its time comes.
    held_back: Option<Task<()>>,
}

impl Reservations {
    pub fn new(client: &Client, clock: &Entity<Clock>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            cx.subscribe(client.events(), |this, _, told, cx| {
                if &*told.event == "studio-pc"
                    && let Some(snapshot) = told.read()
                {
                    this.take(snapshot, cx);
                }
            })
            .detach();
            let asked = client.call::<Box<RawValue>>("pc_state", serde_json::json!({}));
            cx.spawn(async move |this, cx| {
                // An app without reservations has none to tell of.
                let snapshot = asked.await.ok().and_then(|state| json(state.get()));
                if let Some(snapshot) = snapshot {
                    let _ = this.update(cx, |this: &mut Self, cx| this.take(snapshot, cx));
                }
            })
            .detach();
            Self {
                clock: clock.clone(),
                told: Rc::default(),
                shown: Rc::default(),
                named: HashSet::new(),
                held_back: None,
            }
        })
    }

    /// What this computer is held for now.
    pub fn now(&self) -> &Rc<Snapshot> {
        &self.shown
    }

    /// Whether anything of it is of the chat `id`: most chats have nothing to do with it.
    pub fn names(&self, id: &str) -> bool {
        self.named.contains(id)
    }

    /// The state asked for as the window starts can come after a newer one it was told meanwhile.
    fn take(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        if snapshot.revision < self.told.revision {
            return;
        }
        self.told = Rc::new(snapshot);
        self.show(cx);
    }

    fn show(&mut self, cx: &mut Context<Self>) {
        let now = self.clock.read(cx).now();
        let young = self.told.works.iter().map(Work::shows_at);
        let next = young.filter(|at| *at > now).min();
        self.held_back = next.map(|at| {
            let wait = Duration::from_millis((at - now).max(1) as u64);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |this: &mut Self, cx| this.show(cx));
            })
        });
        let shown = match next {
            None => self.told.clone(),
            Some(_) => {
                let mut shown = (*self.told).clone();
                shown.works.retain(|work| work.shows_at() <= now);
                Rc::new(shown)
            }
        };
        if shown != self.shown {
            self.named = shown.named();
            self.shown = shown;
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{HasModel, Model};
    use gpui_kit::TestAppContext;
    use serde_json::{Value, json};

    fn read(value: Value) -> Snapshot {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn what_an_app_does_not_say_is_none_of_it() {
        assert_eq!(read(json!({ "reservations": [] })), Snapshot::default());
        let old = read(json!({
            "reservations": [{
                "id": "pc-1", "conversationId": "bench", "purpose": "Profile", "phase": "open",
                "askedAt": 1, "openedAt": 2, "waitingFor": [], "held": 2,
            }],
            "slots": [{ "conversationId": "x", "label": "l", "since": 1 }],
        }));
        assert_eq!(old.reservations[0].phase, Phase::Open);
        assert_eq!(old.reservations[0].scope, Scope::Computer);
        assert_eq!(old.slots[0].weight, Weight::Build);
        assert_eq!((old.build_slots, old.slots[0].why), (None, None));
        // One in a state nobody knows is none, and leaves the rest.
        let odd = read(json!({
            "reservations": [{
                "id": "pc-1", "conversationId": "a", "purpose": "p", "phase": "gone",
                "askedAt": 1, "waitingFor": [], "held": 0,
            }],
            "slots": [{ "conversationId": "x", "label": "l", "since": 1, "why": "later" }],
        }));
        assert_eq!((odd.reservations.len(), odd.slots.len()), (0, 1));
    }

    #[test]
    fn turns_at_a_name_are_told_however_it_is_written() {
        let turn = |name: &str, landing: bool| Turn {
            id: "t".into(),
            name: name.to_owned().into(),
            landing,
            conversation_id: "a".into(),
            purpose: "p".into(),
            asked_at: 1,
            granted_at: None,
            stalled_at: None,
            kept_until: None,
        };
        assert!(turn("The Editor", false).same_name(&turn("the editor", false)));
        assert!(!turn("the editor", false).same_name(&turn("the editor", true)));
    }

    const NOW: Millis = 1_800_000_000_000;

    fn standing(cx: &mut TestAppContext) -> Entity<Reservations> {
        cx.update(|cx| {
            Model::stage(json!({ "conversations": [] }), NOW, cx);
            cx.model().reservations.clone()
        })
    }

    fn tell(state: Value, cx: &mut TestAppContext) {
        cx.update(|cx| cx.model().client.clone().tell("studio-pc", &state, cx));
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn of_two_states_the_newer_stands(cx: &mut TestAppContext) {
        let standing = standing(cx);
        let waiting = |cx: &mut TestAppContext| {
            standing.read_with(cx, |standing, _| standing.now().waiting.len())
        };
        tell(json!({ "revision": 5, "waiting": ["a", "b"] }), cx);
        assert_eq!(waiting(cx), 2);
        tell(json!({ "revision": 4, "waiting": [] }), cx);
        assert_eq!(waiting(cx), 2);
        standing.read_with(cx, |standing, _| {
            assert!(standing.names("a") && !standing.names("c"));
        });
        tell(json!({ "revision": 6, "waiting": [] }), cx);
        assert_eq!(waiting(cx), 0);
    }

    #[gpui_kit::test]
    fn a_build_shows_once_it_has_run_a_moment_or_at_once_when_it_waited(cx: &mut TestAppContext) {
        let standing = standing(cx);
        let work = |chat: &str, waited: Option<Millis>| {
            json!({ "conversationId": chat, "weight": "build", "label": "`make`", "since": NOW,
                "waitedMs": waited })
        };
        let works = |cx: &mut TestAppContext| {
            standing.read_with(cx, |standing, _| {
                let works = standing.now().works.iter();
                let chats = works.map(|work| work.conversation_id.to_string());
                chats.collect::<Vec<_>>()
            })
        };
        let state = json!({ "works": [work("young", None), work("waited", Some(900))] });
        tell(state, cx);
        assert_eq!(works(cx), ["waited"]);
        let clock = cx.update(|cx| cx.model().clock.clone());
        clock.update(cx, |clock, cx| clock.put(NOW + 1999, cx));
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        assert_eq!(works(cx), ["waited"], "not a moment before");
        clock.update(cx, |clock, cx| clock.put(NOW + 2000, cx));
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        assert_eq!(works(cx), ["young", "waited"]);
    }
}
