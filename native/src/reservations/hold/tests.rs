//! What a chat waits for, as 1.x's src/lib/pc-reservations.test.ts has it.
use super::*;
use serde_json::{Value, json};

const GB: u64 = 1 << 30;

fn read(value: Value) -> Snapshot {
    serde_json::from_value(value).unwrap()
}

fn title(id: &str) -> SharedString {
    match id {
        "bench" => "Chunk benchmark".into(),
        "lander" => "Square pin".into(),
        _ => "Another chat".into(),
    }
}

fn facts(hold: &Hold) -> Vec<(&str, &str)> {
    let facts = hold.facts.iter();
    facts
        .map(|fact| (fact.label, fact.value.as_ref()))
        .collect()
}

/// Requested 2026-11-28: "render a full card in warning, with the reason and what is waiting".
#[test]
fn a_chat_waits_for_the_computer_on_whose_work_and_to_run_what() {
    let mut now = read(json!({
        "reservations": [{
            "id": "pc-1", "conversationId": "bench", "purpose": "Benchmark of chunk meshing",
            "scope": "gpu", "phase": "draining", "askedAt": 1, "held": 2,
            "waitingFor": [
                { "conversationId": "stamina", "since": 40,
                    "label": "Rebuild the merged candidate `Build.ps1 -Candidate`" },
                { "conversationId": "editor", "label": "handing over", "handOver": true,
                    "since": 50 },
            ],
        }],
        "waiting": ["held", "other"],
        "waits": [
            { "conversationId": "held", "since": 60, "label": "Run the unit tests `npm test`" },
            { "conversationId": "other", "since": 70 },
        ],
    }));
    let held = hold(&now, "held", &title).unwrap();
    assert_eq!((held.kind, held.since), (Kind::Computer, Some(60)));
    assert_eq!(held.heading, "Waiting for the computer");
    assert_eq!(
        held.detail,
        "Chunk benchmark reserved it: Benchmark of chunk meshing"
    );
    let holder = held.holder.as_ref().unwrap();
    assert_eq!(
        (holder.chat.as_ref(), holder.does.as_ref()),
        ("bench", "reserved the GPU to measure")
    );
    assert_eq!(held.work_heading, Some("Its measurement waits for"));
    assert_eq!(
        facts(&held),
        [
            ("Waiting to run", "Run the unit tests `npm test`"),
            ("Also waiting", "1 chat")
        ]
    );
    // The chain: this chat waits for the reservation, which waits for another chat's build.
    let work: Vec<_> = held
        .work
        .iter()
        .map(|one| (one.since, one.hand_over))
        .collect();
    assert_eq!(work, [(Some(40), false), (Some(50), true)]);
    // The chat that reserved waits for its own window.
    let own = hold(&now, "bench", &title).unwrap();
    assert_eq!(own.kind, Kind::Window);
    assert_eq!(own.heading, "Waiting for other chats to finish");
    assert_eq!(own.work.len(), 2);
    assert_eq!(
        facts(&own),
        [
            ("To measure", "Benchmark of chunk meshing"),
            ("Holds", "GPU work only"),
            ("Chats waiting", "2")
        ]
    );
    now.reservations[0].phase = Phase::Lull;
    let own = hold(&now, "bench", &title).unwrap();
    assert_eq!(own.heading, "Waiting for a lull to measure");
    // Once it measures, nothing else holds the wait up.
    now.reservations[0].phase = Phase::Open;
    now.reservations[0].opened_at = Some(80);
    let held = hold(&now, "held", &title).unwrap();
    assert!(held.work.is_empty());
    assert_eq!(held.holder.unwrap().since, Some(80));
    assert_eq!(hold(&now, "bench", &title), None);
}

#[test]
fn a_chat_in_line_names_the_reservation_ahead_of_it() {
    let now = read(json!({ "reservations": [
        { "id": "pc-1", "conversationId": "bench", "purpose": "Benchmark of chunk meshing",
            "phase": "draining", "askedAt": 1 },
        { "id": "pc-2", "conversationId": "next", "purpose": "Profile the build",
            "phase": "queued", "askedAt": 5 },
    ] }));
    let next = hold(&now, "next", &title).unwrap();
    assert_eq!((next.kind, next.since), (Kind::Line, Some(5)));
    assert_eq!(
        next.detail,
        "Next, behind Chunk benchmark: Benchmark of chunk meshing"
    );
    assert_eq!(next.holder.as_ref().unwrap().chat, "bench");
    assert_eq!(
        facts(&next),
        [("Place", "Next"), ("To measure", "Profile the build")]
    );
}

#[test]
fn a_build_or_a_run_waits_for_room_others_hold() {
    let mut now = read(json!({
        "slots": [
            { "conversationId": "builder", "label": "Rebuild `Build.ps1`", "since": 7,
                "why": "processor" },
            { "conversationId": "gamer", "label": "`Run-Game.ps1`", "weight": "run", "since": 8,
                "why": "room", "need": 8 * GB },
        ],
        "grants": [
            { "conversationId": "stamina", "weight": "build", "bytes": 12 * GB, "since": 3,
                "label": "Rebuild the candidate `Build.ps1 -Candidate`" },
            { "conversationId": "gamer", "weight": "light", "bytes": 2 * GB, "since": 5 },
        ],
        "builds": {
            "running": [
                { "conversationId": "stamina",
                    "label": "Rebuild the candidate `Build.ps1 -Candidate`" },
                { "label": "A build of yours: cl.exe with 20 compilers" },
            ],
            "available": 5 * GB,
        },
    }));
    let build = hold(&now, "builder", &title).unwrap();
    assert_eq!(build.kind, Kind::Slot);
    assert_eq!(build.heading, "Waiting for a build slot");
    assert_eq!(build.detail, "First in line · Rebuild Build.ps1");
    assert_eq!(
        build.reason.as_deref(),
        Some("The builds running keep the processor busy")
    );
    assert_eq!(build.work_heading, Some("Builds running"));
    assert_eq!(build.work[1].chat, None);
    assert_eq!(
        facts(&build),
        [
            ("Waiting to run", "Rebuild `Build.ps1`"),
            ("Place", "First")
        ]
    );
    let game = hold(&now, "gamer", &title).unwrap();
    assert_eq!(game.kind, Kind::Room);
    assert_eq!(game.heading, "Waiting for room for a game or test run");
    assert_eq!(
        game.reason.as_deref(),
        Some("It needs 8.0 GB of free memory to start")
    );
    assert_eq!(game.work_heading, Some("Memory held by"));
    // What another agent of its own chat runs holds memory too.
    let held: Vec<_> = game
        .work
        .iter()
        .map(|work| (work.chat.as_deref(), work.bytes))
        .collect();
    assert_eq!(
        held,
        [
            (Some("stamina"), Some(12 * GB)),
            (Some("gamer"), Some(2 * GB))
        ]
    );
    assert_eq!(
        facts(&game),
        [
            ("Waiting to run", "`Run-Game.ps1`"),
            ("Place", "1 ahead"),
            ("Free now", "5.0 GB")
        ]
    );
    let mut reason = |at: usize, why: Why| {
        now.slots[at].why = Some(why);
        slot_reason(&now.slots[at], &now).unwrap()
    };
    assert_eq!(reason(0, Why::Line), "1 build waits ahead of it");
    // The builds of a chat's sub-agents each have a place of their own.
    let places = read(json!({ "slots": [
        { "id": "slot-1", "conversationId": "builder", "label": "a", "since": 1, "why": "memory" },
        { "id": "slot-2", "conversationId": "builder", "label": "b", "since": 2, "why": "line" },
        { "id": "slot-3", "conversationId": "builder", "label": "c", "since": 3, "why": "line" },
    ] }));
    let ahead = |at: usize| slot_reason(&places.slots[at], &places).unwrap();
    assert_eq!(ahead(1), "1 build waits ahead of it");
    assert_eq!(ahead(2), "2 builds wait ahead of it");
    assert_eq!(
        reason(0, Why::Ramp),
        "The last build started is still taking its memory"
    );
    assert_eq!(
        reason(0, Why::Memory),
        "It may need more memory beside the builds running"
    );
    // A slot kept for it is ready, not a wait.
    now.slots[0].granted = true;
    let kept = hold(&now, "builder", &title).unwrap();
    assert_eq!((kept.ready, kept.work.len()), (true, 0));
    assert_eq!(kept.heading, "A build slot is free");
}

/// Heavy work waits for a place, whatever started it, and says where it stands in line.
#[test]
fn heavy_work_waits_for_its_turn() {
    let mut now = read(json!({
        "heavy": { "most": 8, "running": [] },
        "slots": [
            { "id": "heavy-7", "conversationId": "tests", "weight": "heavy", "since": 9, "why": "busy",
                "label": "Run the browser tests `npx playwright test`" },
        ],
    }));
    let tests = hold(&now, "tests", &title).unwrap();
    assert_eq!((tests.kind, tests.since), (Kind::Room, Some(9)));
    assert_eq!(tests.heading, "Waiting for its turn");
    assert_eq!(
        tests.reason.as_deref(),
        Some("No more than 8 builds and tests run at once")
    );
    assert_eq!((tests.work.len(), tests.work_heading), (0, None));
    assert_eq!(
        facts(&tests),
        [
            (
                "Waiting to run",
                "Run the browser tests `npx playwright test`"
            ),
            ("Place", "First")
        ]
    );
    now.heavy.as_mut().unwrap().most = 1;
    let says = |now: &Snapshot| {
        let hold = hold(now, "tests", &title).unwrap();
        (hold.heading.to_string(), hold.reason.unwrap().to_string())
    };
    let turn = "One build or test runs at a time";
    assert_eq!(says(&now), ("Waiting for its turn".into(), turn.into()));
    // A build and a run wait in the same line, for the same reasons.
    for weight in [Weight::Heavy, Weight::Build, Weight::Run] {
        now.slots[0].weight = weight;
        now.slots[0].why = Some(Why::Free);
        now.slots[0].need = Some(8 * GB);
        let kept = "Less than 8.0 GB of memory would stay free for you";
        assert_eq!(says(&now), ("Waiting for free memory".into(), kept.into()));
        assert!(hold(&now, "tests", &title).unwrap().work.is_empty());
        now.slots[0].why = Some(Why::Computer);
        now.slots[0].need = None;
        let measured = "Another chat measures this computer";
        assert_eq!(
            says(&now),
            ("Waiting for the computer".into(), measured.into())
        );
    }
}

#[test]
fn a_chat_waits_for_its_turn_and_its_train() {
    let landing = "the landing of github.com/simpx-tech/bluevox";
    let mut now = read(json!({ "turns": [
        { "id": "t1", "name": landing, "landing": true, "conversationId": "lander",
            "purpose": "Final pipeline and push", "askedAt": 1, "grantedAt": 2 },
        { "id": "t2", "name": landing, "landing": true, "conversationId": "queued",
            "purpose": "Final pipeline and push", "askedAt": 3 },
    ] }));
    let queued = hold(&now, "queued", &title).unwrap();
    assert_eq!(
        queued.detail,
        "Square pin holds the landing turn: Final pipeline and push"
    );
    assert_eq!(
        queued.holder.as_ref().unwrap().does,
        "holds the landing turn"
    );
    assert_eq!(queued.turn.as_ref().unwrap().id, "t1");
    assert_eq!(
        facts(&queued),
        [
            ("Lands on", "github.com/simpx-tech/bluevox"),
            ("Place", "Next"),
            ("For", "Final pipeline and push")
        ]
    );
    assert_eq!(hold(&now, "lander", &title), None);

    let train = "train:github.com/simpx-tech/bluevox";
    now.turns[0].conversation_id = train.into();
    now.turns[0].purpose = "merge train of 1 branch".into();
    assert_eq!(
        hold(&now, "queued", &title).unwrap().detail,
        "Merge train of github.com/simpx-tech/bluevox holds the landing turn: \
         merge train of 1 branch"
    );
    let car = |chat: &str, riding: bool| {
        json!({ "id": format!("car-{chat}"), "conversationId": chat, "queuedAt": 5,
            "purpose": format!("Work of {chat}"), "branch": format!("worktree-{chat}"),
            "sha": "a", "riding": riding })
    };
    let now = read(json!({ "trains": [{
        "id": train, "repository": "github.com/simpx-tech/bluevox", "startedAt": 10,
        "cars": [car("rivers", true), car("ui", false), car("art", false)],
    }] }));
    assert_eq!(hold(&now, "rivers", &title), None);
    let ui = hold(&now, "ui", &title).unwrap();
    assert_eq!(
        ui.detail,
        "Next, after the train running now · worktree-ui · github.com/simpx-tech/bluevox"
    );
    assert_eq!(ui.work[0].label, "`worktree-rivers` · Work of rivers");
    let art = hold(&now, "art", &title).unwrap();
    assert!(art.detail.starts_with("1 ahead in line"), "{}", art.detail);
}

/// One a place is kept for already is ahead of nobody, as `pc_status` tells it.
#[test]
fn what_has_its_place_already_stands_ahead_of_nobody() {
    let slot = |chat: &str, weight: &str, granted: bool| {
        json!({ "conversationId": chat, "weight": weight, "label": "`make`", "since": 5,
            "granted": granted, "why": "busy" })
    };
    let now = read(json!({ "slots": [
        slot("art", "heavy", true), slot("ui", "build", false), slot("sea", "heavy", false),
    ] }));
    let detail = |chat: &str| hold(&now, chat, &title).unwrap().detail;
    assert!(
        detail("ui").starts_with("First in line"),
        "{}",
        detail("ui")
    );
    assert!(
        detail("sea").starts_with("1 ahead in line"),
        "{}",
        detail("sea")
    );
}
