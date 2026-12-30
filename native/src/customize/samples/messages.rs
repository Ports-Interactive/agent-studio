//! Messages as a chat shows them, over what an invented agent did: read as it goes, summed up, every step or none of
//! it, by the look alone.
use super::{
    Of,
    world::{BELOW, Model},
};
use crate::{
    kit::{El, el, icon, nums, time},
    look::arranged::{Folds, Live, Marks, Mine, Thoughts, Work},
};

/// A part of a line of code: what it is, by the class of its color, and its text.
type Bit = (&'static str, &'static str);
/// A place words were found at: the file where that is another one than before, the line and what stands there.
type Place = (&'static str, u32, &'static [Bit]);
/// A line of a change, one that went or came by its sign.
type Changed = (u32, &'static str, &'static [Bit]);

/// Something an agent did. Each that takes time says how many seconds it took.
enum Did {
    Thought(&'static str, u32),
    Says(&'static str),
    Found(&'static str, &'static str, &'static [Place], u32),
    /// A file by its folder and its name, and the lines that were read.
    Read([&'static str; 3], u32),
    Edited([&'static str; 2], [usize; 2], &'static [Changed], u32),
    Ran(&'static str, &'static [&'static str], u32),
    /// How many tests there are and which of them failed. Without how long it took it still runs.
    Tested(usize, &'static [usize], Option<u32>),
    /// The sub-agents and the chat it started.
    Started,
    /// A step of its plan with what was done in it, in how many seconds. Without those it is the one it is at.
    Chapter(&'static str, &'static str, Option<u32>, &'static [Did]),
}

struct Ended {
    took: &'static str,
    cost: &'static str,
    files: &'static str,
    nums: [usize; 2],
}

/// A message of the user's and the reply to it.
pub(super) struct Turn {
    asked: &'static str,
    at: &'static str,
    did: &'static [Did],
    says: &'static str,
    /// Something it made, as a card: an icon, its name and what it is.
    made: Option<(&'static str, &'static str, &'static str)>,
    /// Nothing while it runs.
    ended: Option<Ended>,
}

const HEIGHT: &[Place] = &[
    (
        "TideChart.svelte",
        34,
        &[("", "<dd>{"), ("mark", "toFixed"), ("", "}</dd>")],
    ),
    ("", 60, &[("", "{#if "), ("mark", "toFixed"), ("", "}")]),
    (
        "Wind.svelte",
        60,
        &[
            ("", "let "),
            ("mark", "toFixed"),
            ("", " = $derived(toFixedOf(station));"),
        ],
    ),
    (
        "",
        104,
        &[("", "<dd>{"), ("mark", "toFixed"), ("", "}</dd>")],
    ),
    (
        "tide.ts",
        26,
        &[
            ("", "export const "),
            ("mark", "toFixed"),
            ("", "Of = (s: Station) => s.toFixed;"),
        ],
    ),
];

const ROUNDED: &[Changed] = &[
    (
        107,
        "",
        &[
            ("k", "export"),
            ("", " "),
            ("k", "const"),
            ("", " heightOf = (meters: number) =>"),
        ],
    ),
    (
        108,
        "\u{2212}",
        &[
            ("", "  meters."),
            ("f", "toFixed"),
            ("", "("),
            ("n", "2"),
            ("", ");"),
        ],
    ),
    (
        108,
        "+",
        &[
            ("", "  meters."),
            ("f", "toFixed"),
            ("", "("),
            ("n", "1"),
            ("", ");"),
        ],
    ),
];

/// A chat whose reply has ended.
pub(super) const ENDED: &[Turn] = &[Turn {
    asked: "Round every height the page shows to a tenth.",
    at: "11:42",
    did: &[
        Did::Thought(
            "Five places write a height. One function for all of them is shorter than five changes.",
            6,
        ),
        Did::Chapter(
            "Find where a height is written",
            "Read 1 file and searched",
            Some(26),
            &[
                Did::Found("toFixed", "5 places", HEIGHT, 3),
                Did::Read(["src/lib/", "tide.ts", "1\u{2013}95"], 3),
            ],
        ),
        Did::Chapter(
            "Write them all one way",
            "Edited 1 file and tested",
            Some(42),
            &[
                Did::Edited(["src/lib/", "tide.ts"], [5, 5], ROUNDED, 3),
                Did::Tested(44, &[], Some(9)),
            ],
        ),
    ],
    says: "Every height has one digit after the point now. The readings themselves keep all of theirs, so \
           nothing is lost.",
    made: None,
    ended: Some(Ended {
        took: "1m 36s",
        cost: "$0.21",
        files: "1 file",
        nums: [5, 5],
    }),
}];

/// A chat whose reply runs its tests.
pub(super) const GOES: &[Turn] = &[Turn {
    asked: "The export cuts the last line of a week.",
    at: "11:58",
    did: &[
        Did::Found(
            "pageHeight",
            "4 places",
            &[
                (
                    "pdf.ts",
                    28,
                    &[("", "const "), ("mark", "pageHeight"), ("", " = 842;")],
                ),
                (
                    "",
                    61,
                    &[
                        ("", "const room = "),
                        ("mark", "pageHeight"),
                        ("", " - margin;"),
                    ],
                ),
                (
                    "",
                    77,
                    &[
                        ("", "if (y > "),
                        ("mark", "pageHeight"),
                        ("", " - margin) nextPage();"),
                    ],
                ),
                (
                    "export.test.ts",
                    40,
                    &[
                        ("", "expect(last.y).toBeLessThan("),
                        ("mark", "pageHeight"),
                        ("", ");"),
                    ],
                ),
            ],
            1,
        ),
        Did::Read(["export/", "pdf.ts", "1\u{2013}68"], 1),
        Did::Thought("The height of the footer is never taken off.", 2),
        Did::Edited(
            ["export/", "pdf.ts"],
            [6, 2],
            &[
                (
                    20,
                    "",
                    &[
                        ("k", "const"),
                        ("", " lines = week."),
                        ("f", "flatMap"),
                        ("", "(linesOf);"),
                    ],
                ),
                (
                    21,
                    "\u{2212}",
                    &[("k", "const"), ("", " room = page.height - margin;")],
                ),
                (
                    21,
                    "+",
                    &[
                        ("k", "const"),
                        ("", " room = page.height - margin - footer.height;"),
                    ],
                ),
            ],
            3,
        ),
        Did::Tested(31, &[], None),
    ],
    says: "",
    made: None,
    ended: None,
}];

/// The chat that is open in the sample of the whole window: it goes through its plan.
pub(super) const OPEN: &[Turn] = &[
    Turn {
        asked: "Open the page of a harbour with a chart of the day\u{2019}s tide.",
        at: "Yesterday 18:20",
        did: &[],
        says: "The page opens with a chart. High and low water are marked on the curve, and the table stays \
               below it.",
        made: Some(("git-merge", "Open the page with a chart", "Merged")),
        ended: Some(Ended {
            took: "6m 20s",
            cost: "$4.20",
            files: "4 files",
            nums: [388, 61],
        }),
    },
    Turn {
        asked: "Write the release notes as a page I can send around.",
        at: "11:21",
        did: &[],
        says: "The page tells what is new in three short parts, and prints on one sheet.",
        made: Some(("app-window", "Release notes", "Page")),
        ended: Some(Ended {
            took: "2m 11s",
            cost: "$1.41",
            files: "1 file",
            nums: [142, 0],
        }),
    },
    Turn {
        asked: "Now show the wind under the tide, on the same hours.",
        at: "11:58",
        did: &[
            Did::Thought(
                "The wind comes hourly, the tide by its turns. One line of hours has to carry both.",
                5,
            ),
            Did::Says(
                "The wind comes hourly, the tide by its turns. I\u{2019}ll put both on one line of hours.",
            ),
            Did::Chapter(
                "Read what the chart draws today",
                "Read 2 files and searched",
                Some(9),
                &[
                    Did::Read(["src/lib/", "TideChart.svelte", "1\u{2013}140"], 2),
                    Did::Read(["src/lib/", "tide.ts", "1\u{2013}95"], 2),
                ],
            ),
            Did::Chapter(
                "Draw the wind under the tide",
                "Edited 2 files",
                Some(10),
                &[Did::Edited(
                    ["src/lib/", "Wind.svelte"],
                    [48, 0],
                    &[(
                        12,
                        "+",
                        &[
                            ("k", "const"),
                            ("", " hours = "),
                            ("f", "hoursOf"),
                            ("", "(day);"),
                        ],
                    )],
                    4,
                )],
            ),
            Did::Chapter("Keep both charts in step", "", None, &[]),
            Did::Started,
            Did::Ran(
                "npm run check",
                &["svelte-check found 0 errors", "and 0 warnings in 41 files"],
                4,
            ),
            Did::Says(
                "The hours line up. Two agents look at the harbours without wind and at the narrow page while I \
                 test.",
            ),
            Did::Tested(48, &[13, 26], Some(16)),
            Did::Thought("Two tests still expect the old height.", 4),
        ],
        says: "",
        made: None,
        ended: None,
    },
];

/// Two replies, of which one has ended and one goes through its plan: what is folded away, and when.
pub(super) const FOLDS: &[Turn] = &[
    Turn {
        asked: "Round every height to a tenth.",
        at: "11:42",
        did: &[
            Did::Read(["src/lib/", "tide.ts", "1\u{2013}95"], 3),
            Did::Tested(44, &[], Some(9)),
        ],
        says: "Every height has one digit after the point now.",
        made: None,
        ended: None,
    },
    Turn {
        asked: "Now show the wind too.",
        at: "11:58",
        did: &[
            Did::Chapter(
                "Read what the chart draws today",
                "Read 2 files",
                Some(9),
                &[
                    Did::Read(["src/lib/", "TideChart.svelte", "1\u{2013}140"], 2),
                    Did::Read(["src/lib/", "tide.ts", "1\u{2013}95"], 2),
                ],
            ),
            Did::Chapter("Draw the wind", "", None, &[]),
            Did::Edited(["src/lib/", "Wind.svelte"], [48, 0], &[], 4),
        ],
        says: "",
        made: None,
        ended: None,
    },
];

fn code(bits: &[Bit]) -> El {
    let bits = bits.iter().map(|(what, text)| match *what {
        "" => crate::kit::Child::from(*text),
        "mark" => el("mark").child(*text).into(),
        what => el("span").class(&format!("tk-{what}")).child(*text).into(),
    });
    el("code").children(bits)
}

fn took(seconds: u32) -> El {
    el("time").child(time(f64::from(seconds)))
}

/// What a step came to by its verb, its icon and what it was done to, for a line of its own.
struct Line {
    glyph: &'static str,
    verb: &'static str,
    of: String,
    nums: Option<[usize; 2]>,
    took: u32,
}

impl Did {
    fn line(&self) -> Option<Line> {
        let line = |glyph, verb, of: String, took| Line {
            glyph,
            verb,
            of,
            nums: None,
            took,
        };
        Some(match self {
            Self::Found(what, _, _, took) => line("search", "Searched", (*what).into(), *took),
            Self::Read([folder, name, _], took) => {
                line("file-text", "Read", format!("{folder}{name}"), *took)
            }
            Self::Edited([folder, name], nums, _, took) => Line {
                nums: Some(*nums),
                ..line("file-pen", "Edited", format!("{folder}{name}"), *took)
            },
            Self::Ran(command, _, took) => line("terminal", "Ran", (*command).into(), *took),
            Self::Tested(_, _, Some(took)) => {
                line("flask-conical", "Tested", "npm test".into(), *took)
            }
            _ => return None,
        })
    }
}

/// Several steps in one sentence, and the icon of what counts most of them.
fn summed(steps: &[&Did]) -> (&'static str, String) {
    let count = |of: fn(&Did) -> bool| steps.iter().filter(|own| of(own)).count();
    let files = |count: usize| format!("{count} file{}", if count == 1 { "" } else { "s" });
    let read = count(|own| matches!(own, Did::Read(..)));
    let found = count(|own| matches!(own, Did::Found(..)));
    let edited = count(|own| matches!(own, Did::Edited(..)));
    let ran = count(|own| matches!(own, Did::Ran(..)));
    let tested = count(|own| matches!(own, Did::Tested(..)));
    let all = [
        (read > 0).then(|| format!("read {}", files(read))),
        (found > 0).then(|| "searched".to_owned()),
        (edited > 0).then(|| format!("edited {}", files(edited))),
        (ran > 0).then(|| "ran a command".to_owned()),
        (tested > 0).then(|| "tested".to_owned()),
    ];
    let all: Vec<String> = all.into_iter().flatten().collect();
    let text = match all.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    };
    let mut letters = text.chars();
    let first = letters.next().map(|own| own.to_ascii_uppercase());
    let text = first.into_iter().chain(letters).collect();
    let glyph = match (edited, read, found, tested) {
        (1.., ..) => "file-pen",
        (_, 1.., ..) => "file-text",
        (_, _, 1.., _) => "search",
        (.., 1..) => "flask-conical",
        _ => "terminal",
    };
    (glyph, text)
}

/// A step of the story: its sign on the line at the left, and what it says.
fn entry(glyph: &str, kind: &str, says: El) -> El {
    let sign = el("i.sg-in").child(icon(glyph, 15.));
    let sign = el("span.sg").child(sign);
    let sign = if kind.is_empty() {
        sign
    } else {
        sign.class(kind)
    };
    el("section.en").child(sign).child(says)
}

/// The head of a step: what was done, to what, and how long that took.
fn step(what: Vec<El>, meta: Vec<El>) -> El {
    el("button.st-head")
        .child(el("span.st-what").children(what))
        .child(el("span.st-meta").children(meta))
}

fn squares(all: usize, failed: &[usize], done: bool) -> impl Iterator<Item = El> {
    (0..all).map(move |at| match (done, failed.contains(&at)) {
        (false, _) => el("i"),
        (true, false) => el("i.ok"),
        (true, true) => el("i.bad"),
    })
}

impl Of<'_> {
    fn thought(&self, text: &'static str, seconds: u32) -> Option<El> {
        match self.own.chat.thoughts {
            Thoughts::Hidden => None,
            Thoughts::Plain => Some(el("p.thought").child(text)),
            Thoughts::Grouped => {
                let head = step(vec![el("span").child("Thought")], vec![took(seconds)]);
                Some(el("div").child(head))
            }
        }
    }

    /// The steps of a reply as they are read, one below another.
    fn read(&self, did: &Did, runs: bool, all: &mut Vec<El>) {
        let path = |folder: &'static str, name: &'static str| {
            el("code.st-path").child(el("i").child(folder)).child(name)
        };
        let verb = |verb: &'static str| el("span").child(verb);
        let small = |text: &'static str| el("small").child(text);
        let own = match did {
            Did::Thought(text, seconds) => match self.thought(text, *seconds) {
                Some(says) => entry("brain", "faint", says),
                None => return,
            },
            Did::Says(text) => el("section.en.says-en")
                .child(el("span"))
                .child(el("p.prose").child(*text)),
            Did::Found(what, count, places, seconds) => {
                let head = step(
                    vec![
                        verb("Searched"),
                        el("code.st-path").child(*what),
                        small(count),
                    ],
                    vec![took(*seconds)],
                );
                let rows = places.iter().map(|(file, line, bits)| {
                    el("div")
                        .child(el("b").child(*file))
                        .child(el("i").child(line.to_string()))
                        .child(code(bits))
                });
                let found = el("div.printed.places-found").children(rows);
                entry("search", "", el("div").child(head).child(found))
            }
            Did::Read([folder, name, lines], seconds) => {
                let what = vec![verb("Read"), path(folder, name), small(lines)];
                let head = step(what, vec![took(*seconds)]);
                entry("file-text", "", el("div").child(head))
            }
            Did::Edited([folder, name], [added, removed], lines, seconds) => {
                let head = step(
                    vec![verb("Edited"), path(folder, name)],
                    vec![nums(*added, *removed), took(*seconds)],
                );
                let lines = lines.iter().map(|(line, sign, bits)| {
                    let kind = match *sign {
                        "" => "",
                        "+" => "add",
                        _ => "del",
                    };
                    el("div")
                        .class_if(!kind.is_empty(), kind)
                        .child(el("i").child(line.to_string()))
                        .child(el("b").child(*sign))
                        .child(code(bits))
                });
                let lines: Vec<El> = lines.collect();
                let shows = (!lines.is_empty()).then(|| el("div.dl").children(lines));
                entry("file-pen", "", el("div").child(head).children(shows))
            }
            Did::Ran(command, printed, seconds) => {
                let what = vec![verb("Ran"), el("code.st-path").child(*command)];
                let head = step(what, vec![took(*seconds)]);
                let printed = printed.iter().map(|line| el("div").child(*line));
                let says = el("div").child(head);
                entry(
                    "terminal",
                    "",
                    says.child(el("div.printed").children(printed)),
                )
            }
            Did::Tested(count, failed, seconds) => {
                let what = vec![el("b").child("Run the tests"), el("code").child("npm test")];
                let done = seconds.is_some();
                let head = step(what, vec![took(seconds.unwrap_or(6))]);
                let passed = if done { count - failed.len() } else { 0 };
                let score = el("p.score")
                    .child(el("b.add").child(format!("{passed} passed")))
                    .children(
                        (!failed.is_empty())
                            .then(|| el("b.del").child(format!("{} failed", failed.len()))),
                    )
                    .children((!done).then(|| el("span").child(format!("of {count}"))));
                let squares = squares(*count, failed, done);
                let says = el("div")
                    .child(head)
                    .child(el("div.sq").own("--q", "11px").children(squares))
                    .child(score);
                entry("flask-conical", if done { "" } else { "going" }, says)
            }
            Did::Started => {
                let agents = BELOW.iter().filter(|own| !own.is_chat).map(|own| {
                    let face = el("button")
                        .child(self.print(own.model, 14., ""))
                        .child(el("span.crew-name").child(own.name))
                        .child(el("small").child(own.does));
                    el("li").child(face)
                });
                let says = el("div")
                    .child(el("p.en-sum").child("Started 2 agents"))
                    .child(el("ul.looked").children(agents));
                all.push(entry("bot", "", says));
                let chats = BELOW.iter().filter(|own| own.is_chat).map(|own| {
                    el("button.card")
                        .child(self.print(own.model, 18., own.account))
                        .child(el("b").child(own.name))
                        .child(el("small").child(own.does))
                        .child(took(own.since as u32))
                        .children(crate::sidebar::Light::works().draw())
                });
                let cards = el("div").children(chats);
                el("section.en.card-en").child(el("span")).child(cards)
            }
            Did::Chapter(name, sum, None, steps) => {
                let head = el("h4.ch-head").child(el("b").child(*name));
                all.push(entry("flag", "", head).class("chapter"));
                debug_assert!(sum.is_empty() && steps.is_empty());
                return;
            }
            Did::Chapter(name, sum, Some(seconds), steps) => {
                // Those done fold as the reply goes on, or once all of it is done.
                let folded = runs && self.own.chat.folds == Folds::Steps;
                let turn = icon("chevron-right", 13.).class("turn");
                let head = el("button.ch-head")
                    .child(el("b").child(*name))
                    .children(folded.then(|| el("span").child(*sum)))
                    .child(turn.class_if(!folded, "down"))
                    .child(took(*seconds));
                let head = entry("check", "ok", head).class("chapter");
                all.push(head.class_if(folded, "folded"));
                if !folded {
                    steps.iter().for_each(|did| self.read(did, runs, all));
                }
                return;
            }
        };
        all.push(own);
    }

    /// The same as its look sums it up: a line for what was done between two things it said, with every step of
    /// that beneath it or without.
    fn sums(&self, did: &[Did], all: &mut Vec<El>) {
        fn flat<'d>(did: &'d [Did], into: &mut Vec<&'d Did>) {
            for own in did {
                match own {
                    Did::Chapter(.., steps) => flat(steps, into),
                    own => into.push(own),
                }
            }
        }
        let mut steps = Vec::new();
        flat(did, &mut steps);
        let how = self.own.chat.work;
        let says = |own: &Did| match own {
            Did::Thought(text, seconds) => match self.own.chat.thoughts {
                Thoughts::Plain => self.thought(text, *seconds),
                _ => None,
            },
            Did::Says(text) => Some(el("p.prose").child(*text)),
            _ => None,
        };
        for run in steps.chunk_by(|one, other| one.line().is_some() && other.line().is_some()) {
            if run[0].line().is_none() {
                all.extend(says(run[0]));
                continue;
            }
            if how == Work::Line {
                continue;
            }
            let (glyph, text) = summed(run);
            let open = how == Work::All;
            let head = el("button.work-sum")
                .child(icon(glyph, 15.))
                .child(el("span").child(text))
                .child(
                    icon("chevron-right", 13.)
                        .class("turn")
                        .class_if(open, "down"),
                );
            let lines = open.then(|| {
                let calls = run.iter().filter_map(|own| own.line()).map(|line| {
                    let face = el("button")
                        .child(icon(line.glyph, 14.))
                        .child(el("span").child(line.verb))
                        .child(el("code").child(line.of))
                        .children(line.nums.map(|[added, removed]| nums(added, removed)))
                        .child(took(line.took));
                    el("li.call").child(face)
                });
                el("ul").children(calls)
            });
            all.push(el("div.work").child(head).children(lines));
        }
    }

    /// What a running reply is on, where its work is not read as it goes: a look inside, or a line.
    fn live(&self) -> El {
        let line = self.own.chat.live == Live::Line;
        let step = el("div.step")
            .child(el("i.light.work"))
            .child(el("span.verb").child("Testing"))
            .child(el("code").child("npm test"))
            .child(el("span.nums").child("0 of 31"))
            .child(took(74));
        let tests = (0..31).map(|at| el("i").class_if(at == 0, "now"));
        let within = el("div.look-in").child(el("div.look-tests").children(tests));
        let inside = el("div.live-in").child(step);
        el("section.live")
            .class_if(line, "as-line")
            .child(inside.children((!line).then_some(within)))
    }

    fn turn(&self, turn: &Turn) -> [El; 2] {
        let chat = &self.own.chat;
        let mine = match chat.mine {
            Mine::Bubble => el("div.mine.bubble"),
            Mine::Plain => el("div.mine.plain"),
        };
        let mine = el("div.mine-row").child(mine.child(el("p").child(turn.asked)));
        let (model, runs) = (Model::Opus, turn.says.is_empty());
        let print = chat.marks == Marks::Print;
        let who = (chat.marks != Marks::None).then(|| {
            el("div.who")
                .children(print.then(|| self.print(model, 16., "")))
                .child(el("b").child(model.name()))
                .child(el("time").child(turn.at))
        });
        let reads = chat.work == Work::Read;
        let mut did = Vec::new();
        match reads {
            true => turn
                .did
                .iter()
                .for_each(|own| self.read(own, runs, &mut did)),
            false => self.sums(turn.did, &mut did),
        }
        let body = if reads { el("div.story") } else { el("div") };
        let body = body.children(who);
        let body = match runs {
            true if reads => body.child(el("div.trail").children(did)),
            true => body.children(did).child(self.live()),
            false => {
                let ended = turn.did.is_empty();
                let past = (chat.work != Work::Line).then(|| self.past(did, ended, reads));
                let says = el("p.prose").child(turn.says);
                let says = match reads {
                    true => el("section.en.says-en.free").child(el("span")).child(says),
                    false => says,
                };
                let made = turn.made.map(|(glyph, name, what)| {
                    let card = el("button.card")
                        .child(icon(glyph, 16.))
                        .child(el("b").child(name))
                        .child(el("small").child(what));
                    let card = match reads {
                        true => el("section.en.card-en.free")
                            .child(el("span"))
                            .child(el("div").child(card)),
                        false => card,
                    };
                    el("div").child(card)
                });
                let outs = el("div.outs")
                    .child(el("div").attr("data-answer", "").child(says))
                    .children(made);
                body.children(past)
                    .child(outs)
                    .children(turn.ended.as_ref().map(after))
            }
        };
        let reply = el("article.reply");
        let reply = match chat.marks {
            Marks::Tile => reply.class("tiled").child(
                el("span.tile")
                    .child(self.print(model, 28., ""))
                    .child(el("small").child(model.version())),
            ),
            _ => reply,
        };
        [mine, reply.child(body)]
    }

    /// What was done for a reply that ended, over its answer: open to show how it looks, but where only that is told
    /// apart by the look. One of which nothing is told stays folded.
    fn past(&self, did: Vec<El>, untold: bool, reads: bool) -> El {
        let folds = self.own.chat.folds;
        let open = !untold
            && match self.strictly {
                true => folds == Folds::Never,
                false => folds != Folds::End,
            };
        let turn = icon("chevron-right", 14.).class("turn");
        let head = el("button.past-head")
            .child(el("span.sg").child(turn.class_if(open, "down")))
            .child("Work history");
        let within = open.then(|| match reads {
            true => el("div.trail").children(did),
            false => el("div.past-in").children(did),
        });
        let end = open.then(|| {
            el("button.past-end")
                .child(el("span.sg").child(icon("chevron-up", 14.)))
                .child("Collapse")
                .child(el("i"))
        });
        el("div.past").child(head).children(within).children(end)
    }

    /// These messages one below another, as the column of a chat has them.
    pub(super) fn column(&self, turns: &[Turn]) -> El {
        let turns = turns.iter().flat_map(|turn| self.turn(turn));
        el("div.col").children(turns)
    }

    /// The same by itself, with the line that tells where its time went where its reader has that.
    pub(super) fn messages(&self, turns: &[Turn]) -> El {
        let strip = self.own.chat.strip.then(|| self.strip(turns));
        el("div.chat.s-chat").child(self.column(turns).children(strip))
    }

    /// Where the time of the last reply went.
    pub(super) fn strip(&self, turns: &[Turn]) -> El {
        let runs = turns.last().is_some_and(|turn| turn.ended.is_none());
        let (total, long): (_, &[_]) = match runs {
            true => (
                "53s",
                &[
                    ("t1", 0., 48.),
                    ("t2", 48., 6.6),
                    ("t1", 54.6, 2.4),
                    ("t2", 57., 27.),
                ],
            ),
            false => (
                "1m 36s",
                &[
                    ("t1", 0., 14.),
                    ("t2", 14., 22.),
                    ("t1", 36., 20.),
                    ("t2", 56., 24.),
                ],
            ),
        };
        let line = long.iter().map(|(what, from, wide)| {
            el("i")
                .class(what)
                .style(format!("left:{from}%;width:{wide}%"))
        });
        let marks = [11., 26., 43.].map(|at| el("u").style(format!("left:{at}%")));
        let bar = el("div.tb").child(el("span.tb-line").children(line));
        el("div.strip-time")
            .child(el("button.st-total").child(total))
            .child(bar.children(marks))
    }
}

/// What stands under a reply that ended: how long it took, what it cost and what it changed.
fn after(ended: &Ended) -> El {
    let [added, removed] = ended.nums;
    let changed = el("button")
        .child(ended.files)
        .child(el("b.add").child(format!("+{added}")))
        .children((removed > 0).then(|| el("b.del").child(format!("\u{2212}{removed}"))));
    el("div.after")
        .child(
            el("button")
                .child(ended.took)
                .child(el("span").child(ended.cost)),
        )
        .child(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_summed_up_as_a_chat_does() {
        let (read, tested) = (Did::Read(["", "", ""], 1), Did::Tested(3, &[], Some(1)));
        let edited = Did::Edited(["", ""], [1, 1], &[], 1);
        assert_eq!(
            summed(&[&read, &read]),
            ("file-text", "Read 2 files".into())
        );
        let all = summed(&[&read, &edited, &tested]);
        assert_eq!(
            all,
            ("file-pen", "Read 1 file, edited 1 file and tested".into())
        );
        assert_eq!(summed(&[&tested]), ("flask-conical", "Tested".into()));
    }
}
