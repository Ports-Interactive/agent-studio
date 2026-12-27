//! Everything there is to choose: the parts of the window with how each looks, what the window does, and
//! what goes for all of it. Each choice names where the look keeps it (`look::Arranged`, by the paths of
//! `look::set`), its values and what those are called. Widths are not here: they are dragged where they are.
use super::bars::Bar;
use crate::look::arranged::{Arranged, Work};
use serde_json::Value;

/// A value as the look keeps it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Val {
    Word(&'static str),
    Share(f64),
}

impl Val {
    pub fn value(self) -> Value {
        match self {
            Self::Word(word) => word.into(),
            Self::Share(share) if share.fract() == 0. => (share as i64).into(),
            Self::Share(share) => share.into(),
        }
    }

    pub fn is(self, now: &Value) -> bool {
        match self {
            Self::Word(word) => now.as_str() == Some(word),
            Self::Share(share) => now.as_f64() == Some(share),
        }
    }

    /// It as a name, for its picture and for tests.
    pub fn name(self) -> String {
        match self {
            Self::Word(word) => word.into(),
            Self::Share(share) => share.to_string(),
        }
    }
}

/// Whose letters are chosen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Letters {
    Window,
    Chat,
    /// Those of the chat, by a few alone, as the part of the messages has them.
    ChatInFew,
    Code,
}

/// What stands in an order of the reader's own, or not at all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ordered {
    Lists,
    Tabs,
    Tiles,
}

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    /// One of several, each with a picture of what it does, or by their names alone where they are `plain`.
    Pick {
        values: &'static [(Val, &'static str)],
        plain: bool,
    },
    Slide {
        range: [f64; 3],
        unit: &'static str,
    },
    Flag,
    /// The buttons of a bar that do not show in it.
    Pieces(Bar),
    Order(Ordered),
    Letters(Letters),
    Themes,
    Wells,
    Contrast,
    MoreColors,
    ThemeActs,
}

#[derive(Clone, Copy, Debug)]
pub struct Choice {
    pub name: &'static str,
    /// Where the look keeps it, or nothing for what is more than one value.
    pub path: &'static str,
    pub kind: Kind,
    /// Whether there is anything to choose as the window is arranged now.
    pub when: Option<fn(&Arranged) -> bool>,
}

impl Choice {
    const fn of(name: &'static str, path: &'static str, kind: Kind) -> Self {
        Self {
            name,
            path,
            kind,
            when: None,
        }
    }

    const fn when(self, when: fn(&Arranged) -> bool) -> Self {
        Self {
            when: Some(when),
            ..self
        }
    }

    pub fn shows(&self, own: &Arranged) -> bool {
        self.when.is_none_or(|when| when(own))
    }
}

const fn pick(
    name: &'static str,
    path: &'static str,
    values: &'static [(Val, &'static str)],
) -> Choice {
    Choice::of(
        name,
        path,
        Kind::Pick {
            values,
            plain: false,
        },
    )
}

const fn plain(
    name: &'static str,
    path: &'static str,
    values: &'static [(Val, &'static str)],
) -> Choice {
    Choice::of(
        name,
        path,
        Kind::Pick {
            values,
            plain: true,
        },
    )
}

const fn slide(
    name: &'static str,
    path: &'static str,
    range: [f64; 3],
    unit: &'static str,
) -> Choice {
    Choice::of(name, path, Kind::Slide { range, unit })
}

const fn flag(name: &'static str, path: &'static str) -> Choice {
    Choice::of(name, path, Kind::Flag)
}

const fn w(word: &'static str) -> Val {
    Val::Word(word)
}

// ---------- the parts ----------
/// A part of the window: how it looks, and what it does (`Act`).
pub struct Part {
    pub id: &'static str,
    pub name: &'static str,
    /// What it is called on the small drawing of the window.
    pub short: &'static str,
    pub options: &'static [Choice],
    pub does: &'static [&'static str],
}

pub const PARTS: [Part; 9] = [
    Part {
        id: "sidebar",
        name: "Sidebar",
        short: "Sidebar",
        options: &[
            Choice::of("Lists", "lists", Kind::Order(Ordered::Lists)),
            pick(
                "Shows",
                "side.kind",
                &[
                    (w("list"), "List"),
                    (w("rail"), "Rail"),
                    (w("hidden"), "Nothing"),
                ],
            ),
            pick(
                "Side",
                "side.at",
                &[(w("left"), "Left"), (w("right"), "Right")],
            ),
            pick(
                "Groups",
                "side.group",
                &[
                    (w("project"), "Projects"),
                    (w("state"), "State"),
                    (w("none"), "One list"),
                ],
            ),
            pick(
                "History",
                "side.past",
                &[
                    (w("both"), "Sessions, then folders"),
                    (w("session"), "Sessions"),
                    (w("folder"), "Folders"),
                ],
            ),
            pick(
                "Search",
                "side.find",
                &[(w("field"), "Field"), (w("icon"), "Icon")],
            ),
            flag("Now and its lights", "side.lights"),
        ],
        does: &["found", "plus"],
    },
    Part {
        id: "row",
        name: "Chat in the list",
        short: "A chat",
        options: &[
            pick(
                "Lines",
                "row.lines",
                &[
                    (Val::Share(1.), "Name"),
                    (Val::Share(2.), "Name and what it does"),
                ],
            ),
            pick(
                "Height",
                "density",
                &[
                    (w("compact"), "Low"),
                    (w("normal"), "Normal"),
                    (w("roomy"), "High"),
                ],
            ),
            flag("Model", "row.print"),
            flag("Color of the account", "row.account"),
            flag("Step of the plan", "row.plan"),
            flag("Running time", "row.time"),
            pick(
                "Grey at work",
                "row.fade",
                &[
                    (w("off"), "Off"),
                    (w("little"), "A little"),
                    (w("medium"), "Medium"),
                    (w("lot"), "A lot"),
                ],
            ),
            flag("Faded icons at work", "row.dim"),
            flag("Colored rows", "row.lit"),
            pick(
                "Below a chat",
                "row.subs",
                &[
                    (w("all"), "All"),
                    (w("chats"), "Chats"),
                    (w("off"), "Nothing"),
                ],
            ),
            flag("Messages between chats", "row.wire"),
        ],
        does: &["row", "opened", "peek", "ask"],
    },
    Part {
        id: "tabs",
        name: "Tabs above",
        short: "Tabs",
        options: &[flag("Tabs above", "top.tabs")],
        does: &["row"],
    },
    Part {
        id: "header",
        name: "Head of the chat",
        short: "Head",
        options: &[
            Choice::of("Buttons", "head", Kind::Pieces(Bar::Head)),
            flag("Name of the project", "headProject"),
        ],
        does: &["away"],
    },
    Part {
        id: "messages",
        name: "Messages",
        short: "Messages",
        options: &[
            pick(
                "Width",
                "chat.width",
                &[
                    (w("narrow"), "Narrow"),
                    (w("normal"), "Normal"),
                    (w("wide"), "Wide"),
                    (w("full"), "Full"),
                ],
            ),
            pick(
                "Your messages",
                "chat.mine",
                &[(w("bubble"), "Bubble"), (w("plain"), "Plain")],
            ),
            pick(
                "Who answers",
                "chat.marks",
                &[
                    (w("print"), "Print"),
                    (w("tile"), "Tile"),
                    (w("name"), "Name"),
                    (w("none"), "None"),
                ],
            ),
            pick(
                "Its work",
                "chat.work",
                &[
                    (w("read"), "To read"),
                    (w("steps"), "Summed up"),
                    (w("all"), "Every step"),
                    (w("line"), "Hidden"),
                ],
            ),
            pick(
                "It folds",
                "chat.folds",
                &[
                    (w("steps"), "Step by step"),
                    (w("end"), "Once it is done"),
                    (w("never"), "Never"),
                ],
            )
            .when(|own| own.chat.work != Work::Line),
            pick(
                "Its thoughts",
                "chat.thoughts",
                &[
                    (w("plain"), "In full"),
                    (w("grouped"), "Folded"),
                    (w("hidden"), "Hidden"),
                ],
            ),
            pick(
                "While it works",
                "chat.live",
                &[(w("card"), "A look inside"), (w("line"), "One line")],
            )
            .when(|own| own.chat.work != Work::Read),
            flag("Where its time went", "chat.strip"),
            slide("Size of the text", "chatText", CHAT_SIZES, " px"),
            Choice::of("Letters", "chatFont", Kind::Letters(Letters::ChatInFew)),
        ],
        does: &["follow", "pace", "answers", "digits"],
    },
    Part {
        id: "composer",
        name: "Message box",
        short: "Message box",
        options: &[
            pick(
                "Shape",
                "composer",
                &[
                    (w("card"), "Card"),
                    (w("line"), "Line"),
                    (w("tall"), "Tall"),
                ],
            ),
            Choice::of("Buttons", "tools", Kind::Pieces(Bar::Tools)),
            pick(
                "Model and reasoning",
                "engine",
                &[(w("one"), "Together"), (w("two"), "Apart")],
            ),
            pick(
                "Limits",
                "limits",
                &[
                    (w("line"), "Line"),
                    (w("bars"), "Bars"),
                    (w("ring"), "Ring"),
                    (w("off"), "Nothing"),
                ],
            ),
            plain(
                "Fable\u{2019}s own week",
                "fable",
                &[(w("always"), "Always"), (w("own"), "In Fable chats")],
            ),
        ],
        does: &["enter", "working", "anywhere"],
    },
    Part {
        id: "panel",
        name: "Side panel",
        short: "Side panel",
        options: &[
            flag("Open in new chats", "panel.open"),
            pick(
                "Place",
                "panel.at",
                &[(w("right"), "Right"), (w("bottom"), "Below")],
            ),
            Choice::of("Tabs", "tabs", Kind::Order(Ordered::Tabs)),
            Choice::of("On top of Work", "tiles", Kind::Order(Ordered::Tiles)),
        ],
        does: &["pages", "panel"],
    },
    Part {
        id: "now",
        name: "Now",
        short: "Now",
        options: &[
            pick(
                "Drawn as",
                "now.kind",
                &[(w("columns"), "Columns"), (w("list"), "List")],
            ),
            flag("The computer", "now.computer"),
            flag("Accounts", "now.accounts"),
            flag("What happened", "now.feed"),
        ],
        does: &[],
    },
    Part {
        id: "footer",
        name: "Foot of the sidebar",
        short: "Foot",
        options: &[
            Choice::of("Buttons", "foot", Kind::Pieces(Bar::Foot)),
            pick(
                "This computer",
                "meters",
                &[
                    (w("compact"), "Compact"),
                    (w("row"), "Same row"),
                    (w("bars"), "Full"),
                ],
            )
            .when(Arranged::has_meters),
        ],
        does: &[],
    },
];

/// The part `id` names, a smaller one of the window by the one it belongs to.
pub fn part(id: &str) -> &'static Part {
    let own = match id {
        "live" => "messages",
        "limits" => "composer",
        "lists" => "sidebar",
        own => own,
    };
    PARTS
        .iter()
        .find(|part| part.id == own)
        .unwrap_or(&PARTS[0])
}

// ---------- what the window does ----------
/// Something the window does: how it is called among the rest, and by itself beside a part.
pub struct Act {
    pub id: &'static str,
    pub choice: Choice,
    pub alone: Option<&'static str>,
}

const fn does(id: &'static str, choice: Choice) -> Act {
    Act {
        id,
        choice,
        alone: None,
    }
}

const fn writes(
    id: &'static str,
    path: &'static str,
    name: &'static str,
    alone: &'static str,
) -> Act {
    Act {
        id,
        choice: flag(name, path),
        alone: Some(alone),
    }
}

pub const ACTS: [Act; 19] = [
    writes(
        "found",
        "do.found",
        "After a search",
        "After a search, cursor in the message",
    ),
    writes("plus", "do.plus", "With +", "With +, cursor in the message"),
    writes(
        "opened",
        "do.opened",
        "After opening a chat",
        "Opened, cursor in the message",
    ),
    writes(
        "anywhere",
        "do.anywhere",
        "When typing anywhere",
        "Typing anywhere writes here",
    ),
    does(
        "enter",
        pick(
            "Enter",
            "do.enter",
            &[(w("send"), "Sends"), (w("line"), "New line")],
        ),
    ),
    does(
        "working",
        pick(
            "Enter while it works",
            "do.working",
            &[
                (w("after"), "Waits for the end"),
                (w("steer"), "Steers the reply"),
            ],
        ),
    ),
    does("digits", flag("Numbers choose an answer", "do.digits")),
    does(
        "answers",
        pick(
            "An answer goes out",
            "do.answers",
            &[(w("send"), "With Send"), (w("once"), "With the press")],
        ),
    ),
    does(
        "row",
        pick(
            "A press in the list",
            "do.row",
            &[
                (w("same"), "The same tab"),
                (w("passing"), "One passing tab"),
                (w("own"), "A tab each"),
            ],
        ),
    ),
    does(
        "away",
        pick(
            "After \u{201c}Move to history\u{201d}",
            "do.away",
            &[
                (w("next"), "Next chat"),
                (w("new"), "New chat"),
                (w("now"), "Now"),
            ],
        ),
    ),
    does(
        "start",
        pick(
            "The app opens on",
            "do.start",
            &[
                (w("last"), "Last chat"),
                (w("now"), "Now"),
                (w("new"), "New chat"),
            ],
        ),
    ),
    does("peek", flag("A look at a chat on hover", "do.peek")),
    does("ask", flag("Ask before deleting", "do.ask")),
    does(
        "follow",
        pick(
            "The chat moves on",
            "do.follow",
            &[
                (w("end"), "Slowly, with its end"),
                (w("page"), "Slowly, by the page"),
                (w("off"), "Not by itself"),
            ],
        ),
    ),
    does(
        "pace",
        pick(
            "New steps come",
            "do.pace",
            &[(w("calm"), "Calmly"), (w("live"), "As they happen")],
        ),
    ),
    does("pages", flag("New pages open by themselves", "do.pages")),
    does(
        "panel",
        pick(
            "The side panel",
            "do.panel",
            &[(w("each"), "Of each chat"), (w("all"), "The same for all")],
        ),
    ),
    does("alerts", flag("Tell me on this computer", "do.alerts")),
    does("chime", flag("Play the chime", "do.chime")),
];

pub fn act(id: &str) -> Option<&'static Act> {
    ACTS.iter().find(|act| act.id == id)
}

/// What the window does, under what it is about.
pub const BEHAVES: [(&str, &[&str]); 6] = [
    (
        "The cursor goes into the message",
        &["found", "plus", "opened", "anywhere"],
    ),
    ("Sending", &["enter", "working"]),
    ("Questions", &["answers", "digits"]),
    ("Chats", &["row", "away", "start", "peek", "ask"]),
    ("While it answers", &["follow", "pace", "pages", "panel"]),
    ("Alerts", &["alerts", "chime"]),
];

// ---------- what goes for all of it ----------
const CHAT_SIZES: [f64; 3] = [12., 20., 0.5];

pub const COLORS: [Choice; 6] = [
    plain(
        "Mode",
        "mode",
        &[
            (w("dark"), "Dark"),
            (w("light"), "Light"),
            (w("system"), "System"),
        ],
    ),
    Choice::of("Theme", "", Kind::Themes),
    Choice::of("Colors", "", Kind::Wells),
    Choice::of("Contrast", "", Kind::Contrast),
    Choice::of("More colors", "", Kind::MoreColors),
    Choice::of("Theme", "", Kind::ThemeActs),
];

pub const LETTERS: [Choice; 8] = [
    Choice::of("Window", "font", Kind::Letters(Letters::Window)),
    slide("Size", "text", [11., 17., 0.5], " px"),
    Choice::of("Chat", "chatFont", Kind::Letters(Letters::Chat)),
    slide("Size in the chat", "chatText", CHAT_SIZES, " px"),
    slide("Between the lines", "leading", [1.2, 2.4, 0.05], ""),
    Choice::of("Code", "codeFont", Kind::Letters(Letters::Code)),
    slide("Size of code", "codeText", [9., 16., 0.5], " px"),
    flag("Ligatures in code", "ligatures"),
];

pub const SHAPE: [Choice; 7] = [
    pick(
        "Drawn",
        "game",
        &[(Val::Share(0.), "Smooth"), (Val::Share(1.), "In pixels")],
    ),
    pick(
        "Corners",
        "corners",
        &[
            (w("square"), "Square"),
            (w("subtle"), "Subtle"),
            (w("round"), "Round"),
            (w("soft"), "Soft"),
        ],
    )
    .when(|own| !own.is_pixels()),
    pick(
        "Lines",
        "lines",
        &[
            (w("none"), "None"),
            (w("soft"), "Soft"),
            (w("strong"), "Strong"),
        ],
    ),
    pick(
        "Room",
        "density",
        &[
            (w("compact"), "Compact"),
            (w("normal"), "Normal"),
            (w("roomy"), "Roomy"),
        ],
    ),
    pick(
        "Frame",
        "frame",
        &[(w("inset"), "Inset"), (w("full"), "To the edge")],
    ),
    plain(
        "Zoom",
        "zoom",
        &[
            (Val::Share(0.8), "80%"),
            (Val::Share(0.9), "90%"),
            (Val::Share(1.), "100%"),
            (Val::Share(1.1), "110%"),
            (Val::Share(1.25), "125%"),
        ],
    ),
    pick(
        "Motion",
        "motion",
        &[(w("off"), "Still"), (w("calm"), "Calm")],
    ),
];

/// The colors of a theme by the names it keeps them by, those most look for first.
pub const WELLS: [(&str, &str); 4] = [
    ("accent", "Accent"),
    ("background", "Background"),
    ("sidebar", "Sidebar"),
    ("text", "Text"),
];

pub const MORE_WELLS: [(&str, &[(&str, &str)]); 4] = [
    (
        "Surfaces",
        &[
            ("surface", "Cards"),
            ("border", "Lines"),
            ("bubble", "Your messages"),
            ("code", "Code"),
        ],
    ),
    ("Text", &[("secondary", "Secondary"), ("muted", "Muted")]),
    (
        "Status",
        &[
            ("success", "Success"),
            ("warning", "Warning"),
            ("danger", "Error"),
            ("info", "Info"),
        ],
    ),
    (
        "Code",
        &[
            ("keyword", "Keywords"),
            ("string", "Strings"),
            ("number", "Numbers"),
            ("title", "Functions"),
            ("type", "Types"),
            ("comment", "Comments"),
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{
        arranged::at,
        themes::{MAIN, OTHERS},
    };

    fn all() -> Vec<Choice> {
        let parts = PARTS.iter().flat_map(|part| part.options);
        let acts = ACTS.iter().map(|act| &act.choice);
        let whole = COLORS.iter().chain(&LETTERS).chain(&SHAPE);
        parts.chain(acts).chain(whole).copied().collect()
    }

    /// Every value of every choice is one the look keeps where the choice says, and none else.
    #[test]
    fn a_choice_sets_what_the_look_keeps() {
        let first = Arranged::default();
        for choice in all().into_iter().filter(|choice| !choice.path.is_empty()) {
            let now = first.value();
            let now = at(&now, choice.path).unwrap_or_else(|| panic!("nothing at {}", choice.path));
            let Kind::Pick { values, .. } = choice.kind else {
                assert_eq!(
                    now.is_boolean(),
                    matches!(choice.kind, Kind::Flag),
                    "{}",
                    choice.path
                );
                continue;
            };
            let chosen = values.iter().filter(|(value, _)| value.is(now));
            assert_eq!(chosen.count(), 1, "{} is {now}", choice.path);
            for (value, _) in values {
                let own = first.with(choice.path, value.value()).value();
                assert!(
                    value.is(at(&own, choice.path).unwrap()),
                    "{} {value:?}",
                    choice.path
                );
            }
        }
    }

    #[test]
    fn every_act_and_every_color_has_its_place() {
        let mut listed: Vec<&str> = BEHAVES
            .iter()
            .flat_map(|(_, acts)| acts.iter().copied())
            .collect();
        for id in PARTS.iter().flat_map(|part| part.does).chain(&listed) {
            assert!(act(id).is_some(), "{id}");
        }
        listed.sort_unstable();
        let mut acts: Vec<&str> = ACTS.iter().map(|act| act.id).collect();
        acts.sort_unstable();
        assert_eq!(listed, acts);
        let more = MORE_WELLS.iter().flat_map(|(_, wells)| wells.iter());
        let mut wells: Vec<&str> = WELLS.iter().chain(more).map(|(id, _)| *id).collect();
        wells.sort_unstable();
        let mut colors: Vec<&str> = MAIN.into_iter().chain(OTHERS).collect();
        colors.sort_unstable();
        assert_eq!(wells, colors);
    }
}
