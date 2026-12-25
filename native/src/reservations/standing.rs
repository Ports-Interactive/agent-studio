//! Where each chat stands with this computer, which its row in the sidebar marks (`pcMarks` in
//! src/lib/pc-reservations.ts), and what the gauge at the sidebar's foot says of all of them.
use super::{
    active::{self, active},
    hold::{self, hold},
    words::{described, named, plural},
};
use crate::model::reservations::{Phase, Reservation, Snapshot, Weight};
use gpui_kit::SharedString;

/// What a chat has under way on this computer or waits for, as its row marks it.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub kind: MarkKind,
    /// Its reservation's window opened.
    pub measuring: bool,
    /// What the row says of it.
    pub title: SharedString,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkKind {
    Reserving,
    Waiting,
    Build,
    Tests,
    Game,
    Train,
    Turn,
}

impl MarkKind {
    fn of(kind: active::Kind) -> Self {
        match kind {
            active::Kind::Measuring => Self::Reserving,
            active::Kind::Build => Self::Build,
            active::Kind::Tests => Self::Tests,
            active::Kind::Game => Self::Game,
            active::Kind::Train => Self::Train,
            active::Kind::Turn => Self::Turn,
        }
    }
}

/// The marks so far: what is said twice of one kind is said in one.
#[derive(Default)]
struct Marks(Vec<Mark>);

impl Marks {
    fn add(&mut self, kind: MarkKind, measuring: bool, title: String) {
        match self.0.iter_mut().find(|mark| mark.kind == kind) {
            Some(mark) => mark.title = format!("{} · {title}", mark.title).into(),
            None => self.0.push(Mark {
                kind,
                measuring,
                title: title.into(),
            }),
        }
    }
}

/// The marks of a row that stands for `chats`: one chat, or every run of a comparison. What runs
/// comes first, what began first ahead, then what is waited for, then the turns held.
pub fn marks(now: &Snapshot, chats: &[&str], title: &dyn Fn(&str) -> SharedString) -> Vec<Mark> {
    let mut marks = Marks::default();
    let under_way: Vec<_> = chats.iter().flat_map(|chat| active(now, chat)).collect();
    let is_turn = |item: &&active::Active| item.kind == active::Kind::Turn;
    let mut running: Vec<_> = under_way.iter().filter(|item| !is_turn(item)).collect();
    running.sort_by_key(|item| item.since.unwrap_or(0));
    for item in running {
        let purpose = item.purpose.as_deref();
        if item.kind == active::Kind::Measuring {
            let title = format!("Measuring: {}", purpose.unwrap_or_default());
            marks.add(MarkKind::Reserving, true, title);
            continue;
        }
        let first = item.works.first().map(|work| described(&work.label));
        let about = purpose.map(str::to_owned).or(first).unwrap_or_default();
        let more = item.works.len().saturating_sub(1);
        let more = (more > 0).then(|| format!("{more} more"));
        let about = Some(about).filter(|about| !about.is_empty());
        let what: Vec<String> = [about, more].into_iter().flatten().collect();
        let title = match what.is_empty() {
            true => item.heading.to_string(),
            false => format!("{}: {}", item.heading, what.join(", ")),
        };
        marks.add(MarkKind::of(item.kind), false, title);
    }
    if let Some(first) = now.reservations.first()
        && first.phase != Phase::Open
        && chats.iter().any(|chat| first.conversation_id == *chat)
    {
        let title = format!("Reserving the computer: {}", first.purpose);
        marks.add(MarkKind::Reserving, false, title);
    }
    for chat in chats {
        // A chat whose own reservation waits for its window reserves rather than waits.
        let wait = hold(now, chat, title).filter(|hold| hold.kind != hold::Kind::Window);
        if let Some(wait) = wait {
            let title = format!("{}: {}", wait.heading, wait.detail);
            marks.add(MarkKind::Waiting, false, title);
        }
    }
    for item in under_way.iter().filter(is_turn) {
        let turn = item.turn.as_ref();
        let kept = turn.is_some_and(|turn| turn.kept_until.is_some());
        let stalled = turn.is_some_and(|turn| turn.stalled_at.is_some());
        let title = match (kept, stalled) {
            (true, _) => format!(
                "{}: its reply ended, and it waits a few minutes for the next",
                item.heading
            ),
            (_, true) => format!(
                "{}: the work it runs uses no CPU and may have stalled",
                item.heading
            ),
            _ => item.heading.to_string(),
        };
        marks.add(MarkKind::Turn, false, title);
    }
    marks.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reservations::active::tests::side_by_side;
    use serde_json::{Value, json};

    const LANDING: &str = "the landing of github.com/simpx-tech/bluevox";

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

    fn of(now: &Snapshot, chats: &[&str]) -> Vec<(MarkKind, String)> {
        let marks = marks(now, chats, &title).into_iter();
        marks
            .map(|mark| (mark.kind, mark.title.to_string()))
            .collect()
    }

    fn mark(kind: MarkKind, title: &str) -> (MarkKind, String) {
        (kind, title.to_owned())
    }

    fn standing() -> Snapshot {
        let reservation = |id: &str, chat: &str, purpose: &str| {
            json!({ "id": id, "conversationId": chat, "purpose": purpose, "phase": "draining",
                "askedAt": 1, "held": 1 })
        };
        read(json!({
            "reservations": [
                reservation("pc-1", "bench", "Benchmark of chunk meshing"),
                reservation("pc-2", "next", "Profile the build"),
            ],
            "turns": [
                { "id": "t1", "name": LANDING, "landing": true, "conversationId": "lander",
                    "purpose": "Final pipeline and push", "askedAt": 1, "grantedAt": 2 },
                { "id": "t2", "name": LANDING, "landing": true, "conversationId": "queued",
                    "purpose": "Final pipeline and push", "askedAt": 3 },
            ],
            "slots": [
                { "conversationId": "builder", "label": "`Tools\\Build.ps1 -Candidate`",
                    "since": 7 },
                { "conversationId": "gamer", "label": "`Run-Game.ps1`", "weight": "run",
                    "since": 8 },
            ],
            "waiting": ["held"],
        }))
    }

    #[test]
    fn a_row_marks_who_reserves_who_waits_and_who_holds_a_turn() {
        use MarkKind::*;
        let mut now = standing();
        let reserving = "Reserving the computer: Benchmark of chunk meshing";
        assert_eq!(of(&now, &["bench"]), [mark(Reserving, reserving)]);
        let waits = "Waiting for the computer: Chunk benchmark reserved it: \
                     Benchmark of chunk meshing";
        assert_eq!(of(&now, &["held"]), [mark(Waiting, waits)]);
        assert_eq!(of(&now, &["next"])[0].0, Waiting);
        let slot = "Waiting for a build slot: First in line · Tools\\Build.ps1 -Candidate";
        assert_eq!(of(&now, &["builder"]), [mark(Waiting, slot)]);
        let room = "Waiting for room for a game or test run: 1 ahead in line · Run-Game.ps1";
        assert_eq!(of(&now, &["gamer"]), [mark(Waiting, room)]);
        let turn = "Waiting for its turn: Square pin holds the landing turn: \
                    Final pipeline and push";
        assert_eq!(of(&now, &["queued"]), [mark(Waiting, turn)]);
        assert_eq!(
            of(&now, &["lander"]),
            [mark(Turn, "Holding the landing turn")]
        );
        assert_eq!(of(&now, &["idle"]), []);
        now.turns[0].stalled_at = Some(1);
        let stalled = "Holding the landing turn: the work it runs uses no CPU and may have stalled";
        assert_eq!(of(&now, &["lander"]), [mark(Turn, stalled)]);
        now.turns[0].kept_until = Some(1);
        let kept =
            "Holding the landing turn: its reply ended, and it waits a few minutes for the next";
        assert_eq!(of(&now, &["lander"]), [mark(Turn, kept)]);
        now.reservations[0].phase = Phase::Open;
        let marks = marks(&now, &["bench"], &title);
        assert!(marks[0].measuring);
        assert_eq!(marks[0].title, "Measuring: Benchmark of chunk meshing");
    }

    #[test]
    fn what_runs_comes_before_what_is_waited_for_and_what_is_held() {
        use MarkKind::*;
        let now = read(side_by_side());
        assert_eq!(
            of(&now, &["builder", "next", "player"]),
            [
                mark(Build, "Building: Build the merged candidate"),
                mark(Game, "Running a game: Run-Game.ps1"),
                mark(Waiting, "Waiting for a build slot: First in line · b"),
                mark(Turn, "Holding the landing turn"),
            ]
        );
        assert_eq!(
            of(&now, &["several"]),
            [
                mark(Build, "Building: cargo check, 1 more"),
                mark(Tests, "Running tests: Run the suite"),
            ]
        );
        // Of several things that run, what began first leads, whichever chat runs it.
        let kinds = of(&now, &["maker", "several"])
            .into_iter()
            .map(|mark| mark.0);
        assert_eq!(kinds.collect::<Vec<_>>(), [Build, Tests, Game]);
        let games = "Running a game: Run-Game.ps1 · Running an editor: Run-Editor.ps1";
        assert_eq!(of(&now, &["player", "maker"]), [mark(Game, games)]);
    }

    #[test]
    fn a_chat_may_build_what_it_is_about_to_measure() {
        let mut state = side_by_side();
        state["reservations"] = json!([{ "id": "pc-1", "conversationId": "several",
            "purpose": "p", "phase": "lull", "askedAt": 1 }]);
        let kinds: Vec<_> = of(&read(state), &["several"])
            .into_iter()
            .map(|mark| mark.0)
            .collect();
        assert_eq!(
            kinds,
            [MarkKind::Build, MarkKind::Tests, MarkKind::Reserving]
        );
    }
}
