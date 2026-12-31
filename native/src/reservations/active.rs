//! What a chat has under way on this computer (`pcActive` in src/lib/pc-reservations.ts), each with
//! an icon of its own: its measurement, builds, test runs, a game or an editor, its branch on a merge
//! train, or a turn it holds. What it still waits for is in hold.rs.
use super::hold::{lands_on, turn_name};
use crate::{
    format::{self, Millis},
    model::reservations::{Phase, Run, Scope, Snapshot, Turn, Weight, Why, Work},
};
use gpui_kit::SharedString;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Measuring,
    Build,
    Tests,
    Game,
    Train,
    Turn,
}

/// What a fact of it says: words, a command or a branch among them in backticks, or chats.
#[derive(Clone, Debug, PartialEq)]
pub enum Says {
    Words(SharedString),
    Chats(Vec<SharedString>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Active {
    /// Tells it from the others its chat has.
    pub id: SharedString,
    pub kind: Kind,
    pub heading: SharedString,
    /// What a measurement, a turn or a branch is for.
    pub purpose: Option<SharedString>,
    pub since: Option<Millis>,
    /// The builds and runs it is.
    pub works: Vec<Work>,
    /// The turn it holds, whose note says when it may end.
    pub turn: Option<Turn>,
    pub facts: Vec<(&'static str, Says)>,
}

/// The facts there are: one that names no chats says nothing.
#[derive(Default)]
struct Facts(Vec<(&'static str, Says)>);

impl Facts {
    fn says(&mut self, label: &'static str, words: Option<impl Into<SharedString>>) {
        self.0
            .extend(words.map(|words| (label, Says::Words(words.into()))));
    }

    /// The chats `ids` names but `chat`, each once.
    fn names<'a>(
        &mut self,
        label: &'static str,
        ids: impl Iterator<Item = &'a SharedString>,
        chat: &str,
    ) {
        let mut chats: Vec<SharedString> = Vec::new();
        for id in ids.filter(|id| *id != chat) {
            if !chats.contains(id) {
                chats.push(id.clone());
            }
        }
        if !chats.is_empty() {
            self.0.push((label, Says::Chats(chats)));
        }
    }
}

/// The icon of a build or a run: a hammer, a flask for tests, or a gamepad.
pub fn work_kind(work: &Work) -> Kind {
    match (work.weight, work.run) {
        (Weight::Run, Some(Run::Tests)) => Kind::Tests,
        (Weight::Run, _) => Kind::Game,
        _ => Kind::Build,
    }
}

fn heading(kind: Kind, works: &[Work]) -> &'static str {
    let all = |is: fn(&Work) -> bool| works.iter().all(is);
    match kind {
        Kind::Build if all(|work| work.weight == Weight::Light) => "Building a few files",
        Kind::Build => "Building",
        Kind::Tests => "Running tests",
        _ if all(|work| work.run == Some(Run::Editor)) => "Running an editor",
        _ => "Running a game",
    }
}

fn set_aside(size: Option<u64>) -> Option<String> {
    size.map(|size| format!("{} set aside", format::bytes(size)))
}

/// What `chat` has under way here now, with who waits for it. What it runs while it measures is its
/// measurement.
pub fn active(now: &Snapshot, chat: &str) -> Vec<Active> {
    let mut active = Vec::new();
    match measuring(now, chat) {
        Some(measuring) => active.push(measuring),
        None => active.extend(running(now, chat)),
    }
    active.extend(riding(now, chat));
    active.extend(holding(now, chat));
    active
}

fn of_chat(now: &Snapshot, chat: &str) -> impl Iterator<Item = Work> {
    let works = now
        .works
        .iter()
        .filter(move |work| work.conversation_id == chat);
    works.cloned().collect::<Vec<_>>().into_iter()
}

fn measuring(now: &Snapshot, chat: &str) -> Option<Active> {
    let first = now.reservations.first()?;
    if first.conversation_id != chat || first.phase != Phase::Open {
        return None;
    }
    let mut facts = Facts::default();
    let minutes = first.minutes.filter(|minutes| *minutes > 0.);
    let minutes = minutes.map(|minutes| format!("{} min", minutes.round()));
    facts.says("Takes about", minutes);
    let gpu = (first.scope == Scope::Gpu).then_some("GPU work only");
    facts.says("Holds", gpu);
    facts.names("Waiting for it", now.waiting.iter(), chat);
    let queued = now.reservations.iter().skip(1);
    let queued = queued.map(|reservation| &reservation.conversation_id);
    facts.names("In line after it", queued, chat);
    Some(Active {
        id: first.id.clone(),
        kind: Kind::Measuring,
        heading: "Measuring".into(),
        purpose: Some(first.purpose.clone()),
        since: first.opened_at.or(Some(first.asked_at)),
        works: of_chat(now, chat).collect(),
        turn: None,
        facts: facts.0,
    })
}

fn running(now: &Snapshot, chat: &str) -> impl Iterator<Item = Active> {
    let kinds = [
        ("build", Kind::Build),
        ("tests", Kind::Tests),
        ("game", Kind::Game),
    ];
    kinds.into_iter().filter_map(move |(id, kind)| {
        let works: Vec<Work> = of_chat(now, chat)
            .filter(|work| work_kind(work) == kind)
            .collect();
        let since = works.iter().map(|work| work.since).min()?;
        Some(Active {
            id: id.into(),
            kind,
            heading: heading(kind, &works).into(),
            purpose: None,
            since: Some(since),
            facts: facts_of(now, chat, &works),
            works,
            turn: None,
        })
    })
}

fn facts_of(now: &Snapshot, chat: &str, works: &[Work]) -> Vec<(&'static str, Says)> {
    let only = match works {
        [only] => Some(only),
        _ => None,
    };
    // The builds beside it count, which a build of a few files and a run start beside.
    let takes_slot = |work: &Work| work.weight == Weight::Build;
    let slotted = works.iter().any(takes_slot);
    let outside = now.builds.iter().flat_map(|builds| &builds.running);
    let outside = outside.filter(|build| build.conversation_id.is_none());
    let building = now.works.iter().filter(|work| takes_slot(work)).count() + outside.count();
    let mut facts = Facts::default();
    facts.says("Memory", set_aside(only.and_then(|work| work.bytes)));
    let beside = (slotted && building > 1).then(|| building.to_string());
    facts.says("Builds running", beside);
    let waited = only.and_then(|work| work.waited_ms).map(format::elapsed);
    facts.says("Waited", waited);
    // For the memory it holds, or the place.
    let for_room = |why: Option<Why>| {
        let memory = matches!(why, Some(Why::Memory | Why::Compilers | Why::Room));
        memory || matches!(why, Some(Why::Busy | Why::Free))
    };
    let waiting = now
        .slots
        .iter()
        .filter(|slot| !slot.granted && (slotted || for_room(slot.why)));
    let waiting = waiting.map(|slot| &slot.conversation_id);
    facts.names("Waiting for room", waiting, chat);
    facts.0
}

fn riding(now: &Snapshot, chat: &str) -> impl Iterator<Item = Active> {
    now.trains.iter().filter_map(move |train| {
        let mut cars = train.cars.iter();
        let car = cars.find(|car| car.riding && car.conversation_id == chat)?;
        let building = now
            .works
            .iter()
            .find(|work| work.conversation_id == train.id);
        let on_it = |riding: bool| {
            let cars = train.cars.iter().filter(move |car| car.riding == riding);
            cars.map(|car| &car.conversation_id)
        };
        let mut facts = Facts::default();
        facts.says("Branch", Some(format!("`{}`", car.branch)));
        facts.says("Lands on", Some(train.repository.clone()));
        facts.says("Memory", set_aside(building.and_then(|work| work.bytes)));
        facts.names("On the train with it", on_it(true), chat);
        facts.names("Waiting for the next", on_it(false), chat);
        Some(Active {
            id: train.id.clone(),
            kind: Kind::Train,
            heading: "Landing on the merge train".into(),
            purpose: Some(car.purpose.clone()),
            since: train.started_at.or(Some(car.queued_at)),
            works: Vec::new(),
            turn: None,
            facts: facts.0,
        })
    })
}

fn holding(now: &Snapshot, chat: &str) -> impl Iterator<Item = Active> {
    let held = now
        .turns
        .iter()
        .filter(move |turn| turn.conversation_id == chat && turn.granted_at.is_some());
    held.map(move |turn| {
        let mut facts = Facts::default();
        facts.says("Lands on", turn.landing.then(|| lands_on(&turn.name)));
        let waiting = now
            .turns
            .iter()
            .filter(|other| other.granted_at.is_none() && other.same_name(turn));
        let waiting = waiting.map(|other| &other.conversation_id);
        facts.names("Waiting for it", waiting, chat);
        Active {
            id: turn.id.clone(),
            kind: Kind::Turn,
            heading: format!("Holding {}", turn_name(turn)).into(),
            purpose: Some(turn.purpose.clone()),
            since: turn.granted_at,
            works: Vec::new(),
            turn: Some(turn.clone()),
            facts: facts.0,
        }
    })
}

/// What a held turn adds: its reply ended and it waits for its chat's next one, or the work its
/// holder runs has used no CPU and may have stalled.
pub fn turn_note(turn: &Turn, now: Millis) -> Option<String> {
    let minutes = |ms: Millis| format!("{} min", (ms as f64 / 60_000.).round().max(1.));
    if let Some(until) = turn.kept_until {
        let left = minutes(until - now);
        return Some(format!(
            "its reply ended: kept for its next reply, {left} left"
        ));
    }
    let since = turn.stalled_at?;
    Some(format!("its work used no CPU for {}", minutes(now - since)))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use serde_json::{Value, json};

    const GB: u64 = 1 << 30;

    fn read(value: Value) -> Snapshot {
        serde_json::from_value(value).unwrap()
    }

    /// What several chats run and hold side by side.
    pub(in crate::reservations) fn side_by_side() -> Value {
        let turn = |id: &str, chat: &str, granted: Option<Millis>| {
            json!({ "id": id, "name": "the landing of github.com/simpx-tech/bluevox",
                "landing": true, "conversationId": chat, "purpose": "Final check and push",
                "askedAt": 1, "grantedAt": granted })
        };
        json!({
            "works": [
                { "conversationId": "builder", "weight": "build", "since": 100, "bytes": 9 * GB,
                    "waitedMs": 21_400,
                    "label": "Build the merged candidate `Tools/Build.ps1 -Candidate`" },
                { "conversationId": "several", "weight": "build", "since": 200, "waitedMs": 0,
                    "label": "`cd \"C:\\My games\\next\" && cargo check`" },
                { "conversationId": "several", "weight": "light", "since": 150, "waitedMs": 0,
                    "label": "`Tools/Build.ps1 -Check`" },
                { "conversationId": "several", "weight": "run", "run": "tests", "since": 300,
                    "bytes": 8 * GB, "label": "Run the suite `Tools/Run-Tests.ps1`" },
                { "conversationId": "player", "weight": "run", "run": "game", "since": 400,
                    "label": "`Run-Game.ps1`" },
                { "conversationId": "maker", "weight": "run", "run": "editor", "since": 500,
                    "label": "`Run-Editor.ps1`" },
            ],
            "slots": [
                { "conversationId": "next", "label": "b", "since": 1, "why": "processor" },
                { "conversationId": "short", "label": "r", "weight": "run", "since": 1,
                    "why": "room" },
                { "conversationId": "ready", "label": "k", "since": 1, "granted": true },
            ],
            "turns": [turn("t1", "builder", Some(50)), turn("t2", "next", None)],
        })
    }

    fn facts(active: &Active) -> Vec<(&'static str, String)> {
        let facts = active.facts.iter();
        let said = facts.map(|(label, says)| {
            let said = match says {
                Says::Words(words) => words.to_string(),
                Says::Chats(chats) => chats.join(" + "),
            };
            (*label, said)
        });
        said.collect()
    }

    #[test]
    fn a_build_says_what_it_takes_and_who_waits() {
        let now = read(side_by_side());
        let active = active(&now, "builder");
        let [build, turn] = active.as_slice() else {
            panic!("{active:?}");
        };
        assert_eq!(
            (build.kind, build.heading.as_ref()),
            (Kind::Build, "Building")
        );
        // A slot kept for a chat is no wait any more.
        assert_eq!(
            facts(build),
            [
                ("Memory", "9.0 GB set aside".into()),
                ("Builds running", "2".into()),
                ("Waited", "21s".into()),
                ("Waiting for room", "next + short".into())
            ]
        );
        // Under the landing turn it holds, which another chat waits for.
        assert_eq!(turn.heading, "Holding the landing turn");
        assert_eq!((turn.since, turn.kind), (Some(50), Kind::Turn));
        assert_eq!(
            facts(turn),
            [
                ("Lands on", "github.com/simpx-tech/bluevox".into()),
                ("Waiting for it", "next".into())
            ]
        );
    }

    #[test]
    fn what_runs_side_by_side_is_gathered_by_what_it_is() {
        let mut now = read(side_by_side());
        let several = active(&now, "several");
        let [builds, tests] = several.as_slice() else {
            panic!("{several:?}");
        };
        assert_eq!((builds.since, builds.works.len()), (Some(150), 2));
        // Each of several says its own memory beside it, rather than one of them for all.
        let names: Vec<_> = builds.facts.iter().map(|(name, _)| *name).collect();
        assert_eq!(names, ["Builds running", "Waiting for room"]);
        assert_eq!(tests.heading, "Running tests");
        // Only what waits for memory waits on a run, which takes no slot.
        assert_eq!(
            facts(tests),
            [
                ("Memory", "8.0 GB set aside".into()),
                ("Waiting for room", "short".into())
            ]
        );
        let first = |chat: &str| active(&now, chat)[0].heading.clone();
        assert_eq!(first("player"), "Running a game");
        assert_eq!(first("maker"), "Running an editor");
        assert_eq!(active(&now, "idle"), []);
        now.works.retain(|work| work.weight == Weight::Light);
        assert_eq!(active(&now, "several")[0].heading, "Building a few files");
    }

    #[test]
    fn builds_outside_agent_studio_count_beside_one_and_one_alone_says_nothing_of_it() {
        let beside = |running: Value| {
            let mut state = side_by_side();
            state["builds"] = json!({ "running": running });
            let build = active(&read(state), "builder").remove(0);
            facts(&build)[1].clone()
        };
        let outside = json!({ "label": "A build of yours: cl.exe with 6 compilers" });
        let own = json!({ "conversationId": "builder", "label": "x" });
        assert_eq!(
            beside(json!([own, outside])),
            ("Builds running", "3".into())
        );
        assert_eq!(
            beside(json!([outside, outside, outside])),
            ("Builds running", "5".into())
        );
        let mut now = read(side_by_side());
        now.works.retain(|work| work.conversation_id == "builder");
        let build = active(&now, "builder").remove(0);
        let names: Vec<_> = build.facts.iter().map(|(name, _)| *name).collect();
        assert_eq!(names, ["Memory", "Waited", "Waiting for room"]);
    }

    #[test]
    fn what_a_chat_runs_while_it_measures_is_its_measurement() {
        let mut state = side_by_side();
        state["reservations"] = json!([
            { "id": "pc-1", "conversationId": "several", "purpose": "Benchmark of chunk meshing",
                "scope": "gpu", "phase": "open", "askedAt": 1, "openedAt": 90, "minutes": 5 },
            { "id": "pc-2", "conversationId": "next", "purpose": "p", "phase": "queued",
                "askedAt": 2 },
        ]);
        state["waiting"] = json!(["held"]);
        let active = active(&read(state), "several");
        let [measuring] = active.as_slice() else {
            panic!("{active:?}");
        };
        assert_eq!(
            (measuring.kind, measuring.since),
            (Kind::Measuring, Some(90))
        );
        assert_eq!(measuring.works.len(), 3);
        assert_eq!(
            facts(measuring),
            [
                ("Takes about", "5 min".into()),
                ("Holds", "GPU work only".into()),
                ("Waiting for it", "held".into()),
                ("In line after it", "next".into())
            ]
        );
    }

    #[test]
    fn a_branch_rides_with_others() {
        let train = "train:github.com/simpx-tech/bluevox";
        let car = |chat: &str, riding: bool| {
            json!({ "id": format!("car-{chat}"), "conversationId": chat, "queuedAt": 5,
                "purpose": format!("Work of {chat}"), "branch": format!("worktree-{chat}"),
                "sha": "a", "riding": riding })
        };
        let now = read(json!({
            "trains": [{ "id": train, "repository": "github.com/simpx-tech/bluevox",
                "startedAt": 10, "cars": [car("rivers", true), car("ui", false), car("art", false)] }],
            "works": [{ "conversationId": train, "weight": "build", "label": "x", "since": 10,
                "bytes": 28 * GB, "waitedMs": 0 }],
        }));
        let rides = active(&now, "rivers").remove(0);
        assert_eq!((rides.kind, rides.since), (Kind::Train, Some(10)));
        assert_eq!(rides.purpose.as_deref(), Some("Work of rivers"));
        assert_eq!(
            facts(&rides),
            [
                ("Branch", "`worktree-rivers`".into()),
                ("Lands on", "github.com/simpx-tech/bluevox".into()),
                ("Memory", "28 GB set aside".into()),
                ("Waiting for the next", "ui + art".into())
            ]
        );
        assert_eq!(active(&now, "ui"), []);
    }

    #[test]
    fn a_held_turn_says_when_it_may_end() {
        let now = 10 * 60_000;
        let mut turn = read(side_by_side()).turns.remove(0);
        assert_eq!(turn_note(&turn, now), None);
        turn.stalled_at = Some(now - 12 * 60_000);
        assert_eq!(
            turn_note(&turn, now).as_deref(),
            Some("its work used no CPU for 12 min")
        );
        turn.kept_until = Some(now + 4 * 60_000);
        assert_eq!(
            turn_note(&turn, now).as_deref(),
            Some("its reply ended: kept for its next reply, 4 min left")
        );
    }
}
