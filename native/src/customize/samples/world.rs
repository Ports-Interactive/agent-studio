//! What the samples of Customize are drawn with: chats, projects and accounts nobody has, the same as those of the
//! design's page (native/pictures/mock/page/world.js), so that a part shows all it can whatever its reader has, and
//! nothing of theirs is in it. Its reader can have one of the chats finish, or ask.
use crate::{
    kit::Sign,
    model::Provider,
    sidebar::{Light, LightState as State},
    ui::ModelMark,
};
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

pub struct Project {
    pub name: &'static str,
    pub icon: &'static str,
    /// The computer it is on, where that is another one.
    pub on: &'static str,
}

const fn project(name: &'static str, icon: &'static str, on: &'static str) -> Project {
    Project { name, icon, on }
}

/// Those with chats in use, in the order the list has them, and last where those without a folder stand.
pub const PROJECTS: [Project; 6] = [
    project("tidepool", "sailboat", ""),
    project("lantern", "lamp", ""),
    project("logbook", "book-open", ""),
    project("buoys", "anchor", "WSL \u{b7} Ubuntu"),
    project("harbour", "globe", "VPS"),
    project("No folder", "message-circle", ""),
];

pub fn project_of(chat: &Chat) -> &'static Project {
    let own = PROJECTS.iter().find(|own| own.name == chat.project);
    own.unwrap_or(&PROJECTS[5])
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Model {
    Opus,
    Sonnet,
    Haiku,
    Fable,
    Astra,
    Sol,
    Luna,
    Neon,
}

impl Model {
    pub fn name(self) -> &'static str {
        match self {
            Self::Opus => "Opus 5.6",
            Self::Sonnet => "Sonnet 5.6",
            Self::Haiku => "Haiku 5.5",
            Self::Fable => "Fable 5.5",
            Self::Astra => "Astra 6.3",
            Self::Sol => "Sol 6.2",
            Self::Luna => "Luna 6",
            Self::Neon => "Neon 4",
        }
    }

    pub fn version(self) -> &'static str {
        self.name().rsplit(' ').next().unwrap_or_default()
    }

    pub fn mark(self) -> ModelMark {
        let provider = match self {
            Self::Opus | Self::Sonnet | Self::Haiku | Self::Fable => Provider::Claude,
            Self::Astra | Self::Sol | Self::Luna => Provider::Codex,
            Self::Neon => Provider::Gemini,
        };
        ModelMark::of(provider, self.name())
    }
}

/// A chat of the samples.
#[derive(Clone, Debug, PartialEq)]
pub struct Chat {
    pub id: &'static str,
    pub title: &'static str,
    pub project: &'static str,
    pub model: Model,
    /// The color of the account it goes with.
    pub account: &'static str,
    pub state: Option<State>,
    /// What it does, asks or came to.
    pub says: &'static str,
    /// The step of its plan it is at, of how many.
    pub plan: Option<[usize; 2]>,
    /// For how many seconds it does what it does, or since when it is as it is.
    pub since: i64,
}

impl Chat {
    pub fn light(&self, rings: bool) -> Light {
        let plan = self.plan.filter(|_| {
            // Of one that ended the plan is told no more.
            matches!(self.state, Some(State::Works | State::Waits(_)))
        });
        Light::invented(self.state, plan, rings)
    }

    pub fn works(&self) -> bool {
        self.state == Some(State::Works)
    }
}

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// The chat that is open in the sample of the whole window.
pub const OPEN: &str = "tide";
/// The one that stands above all others.
pub const PINNED: &str = "week";

fn all() -> Vec<Chat> {
    use Model::*;
    const WORKS: Option<State> = Some(State::Works);
    let of = |id, title, project, (model, account), state, says, plan, since| Chat {
        id,
        title,
        project,
        model,
        account,
        state,
        says,
        plan,
        since,
    };
    vec![
        of(
            PINNED,
            "The week on one sheet",
            "logbook",
            (Fable, "green"),
            None,
            "It fits on one sheet now, with a small curve of the tide beside each day.",
            None,
            2 * DAY,
        ),
        of(
            OPEN,
            "Show the wind under the tide",
            "tidepool",
            (Opus, "yellow"),
            WORKS,
            "Thinking",
            Some([3, 5]),
            53,
        ),
        of(
            "map",
            "Which map should the harbours use",
            "tidepool",
            (Fable, "orange"),
            Some(State::Asks),
            "Which map should the harbours use?",
            None,
            2 * MINUTE,
        ),
        of(
            "forecast",
            "Read the forecast twice a day",
            "tidepool",
            (Sonnet, "orange"),
            Some(State::Done),
            "It reads at 6:00 and at 18:00 now, and says so when the service does not answer.",
            None,
            14 * MINUTE,
        ),
        of(
            "phone",
            "Larger hours on a phone",
            "tidepool",
            (Sonnet, "green"),
            WORKS,
            "Running npm run pictures",
            Some([3, 4]),
            23 * MINUTE + 28,
        ),
        of(
            "sort",
            "Sort the stations from north to south",
            "tidepool",
            (Haiku, "orange"),
            None,
            "They go from north to south now, in the list and on the map.",
            None,
            3 * HOUR,
        ),
        of(
            "offline",
            "Plan the offline mode",
            "lantern",
            (Opus, "red"),
            Some(State::Asks),
            "A plan to approve",
            None,
            26 * MINUTE,
        ),
        of(
            "icon",
            "An icon for the lantern",
            "lantern",
            (Neon, "blue"),
            WORKS,
            "Thinking",
            None,
            4,
        ),
        of(
            "last",
            "Keep the last station on the phone",
            "lantern",
            (Fable, "violet"),
            Some(State::Waits(Some(0.72))),
            "Fable weekly limit, back Thu 14:00",
            None,
            40 * MINUTE,
        ),
        of(
            "flicker",
            "The lamp flickers at dawn",
            "lantern",
            (Astra, "teal"),
            WORKS,
            "Running cargo test dawn",
            None,
            11 * MINUTE + 2,
        ),
        of(
            "export",
            "The export cuts the last line of a week",
            "logbook",
            (Sonnet, "green"),
            WORKS,
            "Testing npm test",
            None,
            26,
        ),
        of(
            "words",
            "Find words in old entries",
            "logbook",
            (Opus, "violet"),
            WORKS,
            "Running npm run index",
            Some([3, 5]),
            HOUR + 24 * MINUTE,
        ),
        of(
            "dates",
            "Dates in two languages",
            "logbook",
            (Opus, "yellow"),
            Some(State::Done),
            "Every date stands in both languages now, the one of the reader first.",
            None,
            HOUR,
        ),
        of(
            "readings",
            "Bring the readings of the buoys in",
            "buoys",
            (Sol, "violet"),
            Some(State::Waits(None)),
            "Waits for a build slot",
            Some([2, 4]),
            6 * MINUTE,
        ),
        of(
            "radio",
            "Listen to the buoys over the radio",
            "buoys",
            (Fable, "green"),
            Some(State::Waits(None)),
            "Listens to the radio",
            None,
            50 * MINUTE,
        ),
        of(
            "server",
            "Move the site to the new server",
            "harbour",
            (Opus, "brown"),
            Some(State::Failed),
            "The server refused the key. Nothing was changed on it.",
            None,
            6 * MINUTE,
        ),
        of(
            "photos",
            "Take the photos out of git",
            "harbour",
            (Opus, "green"),
            WORKS,
            "Thinking",
            None,
            9,
        ),
        of(
            "certs",
            "Certificates of the harbour server",
            "harbour",
            (Sol, "red"),
            None,
            "In 61 days. They renew by themselves a month before.",
            None,
            DAY,
        ),
        of(
            "neap",
            "What is a neap tide?",
            "",
            (Opus, "red"),
            None,
            "Next Wednesday the moon is in its last quarter, day 22.",
            None,
            2 * HOUR,
        ),
        of(
            "names",
            "Names of the islands in both languages",
            "",
            (Haiku, "red"),
            None,
            "Fourteen names, each found in at least two sources.",
            None,
            HOUR,
        ),
        of(
            "left",
            "What is left before tidepool 2.0?",
            "",
            (Opus, "yellow"),
            None,
            "Three things: the map, reading the forecast twice a day, and a page that works on a phone.",
            None,
            15 * HOUR,
        ),
    ]
}

/// Something that works for the open chat, under its row.
pub struct Below {
    pub name: &'static str,
    pub does: &'static str,
    pub model: Model,
    pub account: &'static str,
    pub since: i64,
    /// A chat of its own, rather than a sub-agent.
    pub is_chat: bool,
}

impl Below {
    /// What tells on its print that it works for another.
    pub fn sign(&self) -> Sign {
        match self.is_chat {
            true => Sign::Chat,
            false => Sign::Agent,
        }
    }
}

pub const BELOW: [Below; 3] = [
    Below {
        name: "Gaps in the wind",
        does: "Compares day and night",
        model: Model::Haiku,
        account: "yellow",
        since: 27,
        is_chat: false,
    },
    Below {
        name: "The page at 390 pixels",
        does: "Takes 6 pictures",
        model: Model::Sonnet,
        account: "yellow",
        since: 27,
        is_chat: false,
    },
    Below {
        name: "Review the chart\u{2019}s code",
        does: "Thinking",
        model: Model::Astra,
        account: "teal",
        since: 12,
        is_chat: true,
    },
];

/// A message that was begun and never sent, and the project it is for.
pub const DRAFT: (&str, &str) = (
    "logbook",
    "Find words in old entries, also in the photos of pages",
);

/// Of History: when a session began, and its chats, each with its project, model and account.
pub struct Session {
    pub began: &'static str,
    /// How many chats it has, where those are folded away.
    pub count: usize,
    pub chats: &'static [(&'static str, &'static str, Model, &'static str)],
}

pub const PAST: [Session; 8] = {
    use Model::*;
    const fn folded(began: &'static str, count: usize) -> Session {
        Session {
            began,
            count,
            chats: &[],
        }
    }
    [
        Session {
            began: "Today, 9:41",
            count: 6,
            chats: &[
                ("Round the heights to a tenth", "tidepool", Fable, "yellow"),
                (
                    "Sort the stations from north to south",
                    "tidepool",
                    Sonnet,
                    "blue",
                ),
                ("Light theme for the lantern", "lantern", Sol, "teal"),
                ("Print the week on one sheet", "lantern", Sonnet, "green"),
                ("Write the entries as a table", "logbook", Opus, "brown"),
                ("Dates in two languages", "logbook", Luna, "brown"),
            ],
        },
        Session {
            began: "Yesterday, 18:20",
            count: 7,
            chats: &[
                ("Find words in old entries", "logbook", Sonnet, "orange"),
                (
                    "Take the drafts out of the backup",
                    "logbook",
                    Haiku,
                    "violet",
                ),
                ("Read the buoys over the radio", "buoys", Opus, "pink"),
                ("Drop the old API", "buoys", Fable, "gray"),
                (
                    "Certificates of the harbour server",
                    "harbour",
                    Sonnet,
                    "green",
                ),
                ("Smaller photos for the site", "harbour", Sonnet, "orange"),
                ("A shorter name for the app", "", Luna, "pink"),
            ],
        },
        folded("Yesterday, 9:02", 5),
        folded("Tuesday, 14:35", 8),
        folded("Monday, 20:10", 4),
        folded("Monday, 9:15", 6),
        folded("Dec 20, 17:42", 7),
        folded("Dec 19, 11:59", 5),
    ]
};

/// How long what comes to a row grows in there.
const COMES: Duration = Duration::from_millis(900);

/// The chats as they stand by now.
pub struct World {
    pub chats: Vec<Chat>,
    /// The one that came to what it is last, and when.
    came: Option<(&'static str, Instant)>,
    turn: usize,
    /// Another number for each change.
    pub revision: u64,
    /// For how many seconds they go on until what was drawn of them last tells another time, if any of it tells one.
    turns: Cell<Option<i64>>,
}

impl Default for World {
    fn default() -> Self {
        Self {
            chats: all(),
            came: None,
            turn: 0,
            revision: 0,
            turns: Cell::default(),
        }
    }
}

impl World {
    pub fn chat(&self, id: &str) -> &Chat {
        let own = self.chats.iter().find(|own| own.id == id);
        own.unwrap_or(&self.chats[0])
    }

    /// Whether it came to what it is a moment ago.
    pub fn just(&self, id: &str, now: Instant) -> bool {
        let came = self.came.filter(|(of, _)| *of == id);
        came.is_some_and(|(_, at)| now.saturating_duration_since(at) < COMES)
    }

    /// They are drawn anew, and what is drawn says which times it tells.
    pub fn begins(&self) {
        self.turns.set(None);
    }

    /// What `words` say of something that is so for `since` seconds as they begin and goes on with them, for `passed`
    /// seconds by now. They are drawn again as those are others.
    pub fn told<Words: PartialEq>(
        &self,
        since: i64,
        passed: i64,
        words: impl Fn(i64) -> Words,
    ) -> Words {
        /// A second, a minute, an hour and a day, one of which each of them goes by.
        const STEPS: [i64; 4] = [1, 60, 3600, 86_400];
        let now = since + passed;
        let says = words(now);
        let mut ends = STEPS.iter().map(|step| step - now.rem_euclid(*step));
        if let Some(left) = ends.find(|left| words(now + left) != says) {
            let at = passed + left;
            let first = self.turns.get().map_or(at, |had| had.min(at));
            self.turns.set(Some(first));
        }
        says
    }

    /// Whether what was drawn of them last would tell another time by now, as they went on for `passed` seconds.
    pub fn is_past(&self, passed: i64) -> bool {
        self.turns.get().is_some_and(|at| at <= passed)
    }

    /// Has the next of those at work come to `state`, but for the open one, once the samples went on for `passed`
    /// seconds. With none left to do so all begin anew.
    fn next(&mut self, state: State, says: &'static str, (passed, now): (i64, Instant)) {
        self.revision += 1;
        let turn = self.turn;
        self.turn += 1;
        let mut works: Vec<&mut Chat> = (self.chats.iter_mut())
            .filter(|own| own.works() && own.id != OPEN)
            .collect();
        if works.is_empty() {
            self.chats = all();
            self.came = None;
            return;
        }
        let at = turn % works.len();
        let own = &mut works[at];
        (own.state, own.says, own.since) = (Some(state), says, -passed);
        self.came = Some((own.id, now));
    }

    pub fn one_ends(&mut self, now: (i64, Instant)) {
        self.next(State::Done, "Done. Everything passes.", now);
    }

    pub fn one_asks(&mut self, now: (i64, Instant)) {
        const ASKS: [&str; 3] = [
            "Which way should it go?",
            "May I clear the old builds?",
            "How narrow may it get?",
        ];
        self.next(State::Asks, ASKS[self.turn % ASKS.len()], now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_chats_finish_and_ask_in_turn_and_then_begin_anew() {
        let (mut world, now) = (World::default(), Instant::now());
        let works = |world: &World| world.chats.iter().filter(|own| own.works()).count();
        let first = works(&world);
        world.one_ends((40, now));
        let ended = world.chats.iter().find(|own| world.just(own.id, now));
        let ended = ended.unwrap();
        assert_eq!((ended.state, ended.since), (Some(State::Done), -40));
        world.one_asks((40, now));
        assert_eq!(works(&world), first - 2);
        for _ in 0..first {
            world.one_ends((40, now));
        }
        // The open one goes on, and all of them once nothing else is left to come to an end.
        assert!(world.chat(OPEN).works());
        assert!(works(&world) > 1, "they began anew");
        assert!(world.revision > 2);
    }

    /// They are drawn again in the very second in which one of the times that show says something else.
    #[test]
    fn what_tells_a_time_turns_as_that_is_another() {
        use crate::{kit::time, sidebar::ago};
        let words = |now: i64| (time(now as f64), ago(now * 1000).to_string());
        for (since, in_words) in [
            (57, "57s"),
            (3595, "59m 55s"),
            (5030, "1h 23m"),
            (86_390, "23h 59m"),
        ] {
            assert_eq!(words(since).0, in_words);
            for of in [0, 1] {
                let world = World::default();
                let says = |passed: i64| {
                    let (one, other) = words(since + passed);
                    if of == 0 { one } else { other }
                };
                let (mut drawn, mut shows) = (0, says(0));
                world.told(since, 0, |now| says(now - since));
                for passed in 1..200 {
                    let is_another = says(passed) != shows;
                    assert_eq!(world.is_past(passed), is_another, "{since} at {passed}");
                    if is_another {
                        world.begins();
                        shows = world.told(since, passed, |now| says(now - since));
                        drawn += 1;
                    }
                }
                assert!(drawn > 0 || of == 1, "{in_words} went on");
            }
        }
        let world = World::default();
        assert!(!world.is_past(100), "nothing tells one");
        // The first of several has them drawn.
        for since in [10, 59, 30] {
            world.told(since, 0, |now| now / 60);
        }
        assert_eq!((world.is_past(0), world.is_past(1)), (false, true));
    }

    #[test]
    fn everything_in_it_is_of_a_project_and_a_model_the_app_knows() {
        for chat in World::default().chats {
            assert_eq!(
                project_of(&chat).name == "No folder",
                chat.project.is_empty()
            );
            assert!(chat.model.mark().line.is_some(), "{}", chat.title);
        }
        for session in PAST.iter().filter(|own| !own.chats.is_empty()) {
            assert_eq!(session.chats.len(), session.count, "{}", session.began);
        }
    }
}
