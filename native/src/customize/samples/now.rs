//! Now over the chats of the samples: a card for each, by what it does, with what stands around them.
use super::{
    Of,
    world::{Chat, Model, project_of},
};
use crate::{
    kit::{El, Tone, el, ib_of, icon, meter},
    look::arranged::NowKind,
    sidebar::{LightState as State, Standing, finished, waiting},
};

/// How full the week of each account is, by its agent.
const PURSES: [(&str, &[(Tone, u8)]); 3] = {
    use Tone::*;
    [
        (
            "Claude",
            &[
                (Warn, 88),
                (Good, 41),
                (Bad, 100),
                (Good, 12),
                (Warn, 51),
                (Good, 6),
                (Warn, 91),
                (Even, 55),
                (Even, 40),
                (Bad, 100),
                (Good, 19),
                (Good, 30),
                (Even, 48),
            ],
        ),
        (
            "Codex",
            &[(Good, 44), (Warn, 71), (Even, 18), (Good, 9), (Even, 6)],
        ),
        ("Gemini", &[(Good, 26), (Good, 6)]),
    ]
};

const HAPPENED: [(&str, &str, &str, &str); 3] = [
    (
        "circle-alert",
        "Move the site to the new server",
        "failed",
        "11:47",
    ),
    (
        "circle-check",
        "Read the forecast twice a day",
        "has finished",
        "11:44",
    ),
    (
        "mail",
        "Names of the islands in both languages",
        "wrote to \u{201c}What is left before tidepool 2.0?\u{201d}",
        "10:48",
    ),
];

impl Of<'_> {
    fn tile_head(&self, print: El, title: &'static str, place: String) -> El {
        el("button.tile-head").child(print).child(
            el("span.name")
                .child(el("span").child(title))
                .child(el("small").child(place)),
        )
    }

    /// The card of a chat, by what it does.
    fn tile_of(&self, chat: &Chat) -> El {
        let project = project_of(chat);
        let place = match project.on {
            "" => project.name.to_owned(),
            on => format!("{}, {on}", project.name),
        };
        let print = self.print(chat.model, 20., chat.account);
        let head = self.tile_head(print, chat.title, place);
        let tile = el("article.tile");
        let does = |light: Option<El>, says: &'static str| {
            el("p.does").children(light).child(el("span").child(says))
        };
        let segments = |[at, of]: [usize; 2]| {
            let steps = (1..=of).map(move |step| match step.cmp(&at) {
                std::cmp::Ordering::Less => el("i.done"),
                std::cmp::Ordering::Equal => el("i.now"),
                std::cmp::Ordering::Greater => el("i.next"),
            });
            el("button.segs").children(steps)
        };
        let light = chat.light(false).draw();
        match chat.state {
            // No chat of the sample's world is cut off, or hangs.
            Some(State::Asks | State::CutOff | State::Hangs) => {
                tile.class("is-needs").child(head).child(asked(chat))
            }
            Some(State::Failed) => {
                let acts = el("div.acts")
                    .child(el("button.go").child("Try again"))
                    .child(el("button.soft").child("Open"));
                let says = el("div.ask.bad")
                    .child(el("p").child(chat.says))
                    .child(acts);
                tile.class("is-needs")
                    .class("is-bad")
                    .child(head)
                    .child(says)
            }
            Some(State::Works) => {
                let took = self.took(chat.since);
                let far = match chat.plan {
                    Some(plan) => segments(plan),
                    None => meter(20. + (chat.since % 60) as f64, None, Tone::Plain),
                };
                let line = does(Some(el("i.light.work")), chat.says).child(took);
                tile.class("is-work").child(head).child(line).child(far)
            }
            Some(State::Waits(left)) => {
                let acts = match (left, chat.plan) {
                    (Some(_), _) => Some("Use another account"),
                    (None, Some(_)) => Some("Run it now"),
                    _ => None,
                };
                let acts = acts.map(|name| el("div.acts").child(el("button.soft").child(name)));
                tile.class("is-wait")
                    .child(head)
                    .child(does(light, chat.says))
                    .children(chat.plan.map(segments))
                    .children(acts)
            }
            Some(State::Done) => {
                let acts = el("div.acts")
                    .child(el("button.soft").child("Read"))
                    .child(el("button.soft").child("To history"));
                tile.class("is-done")
                    .child(head)
                    .child(el("p.does.says-short").child(chat.says))
                    .child(acts)
            }
            None => {
                tile.class("is-read")
                    .child(head)
                    .child(ib_of("archive", 15., "Move to history"))
            }
        }
    }

    fn instruments(&self) -> El {
        let busy = [("CPU", 61.), ("Memory", 72.), ("Graphics", 25.)];
        let busy = busy.map(|(name, share)| {
            el("span")
                .child(el("small").child(name))
                .child(meter(share, None, Tone::Plain))
        });
        let computer = self.own.now.computer.then(|| {
            let bars = el("span.trio").children(busy);
            el("button").child(icon("cpu", 16.)).child(bars)
        });
        let purses = self.own.now.accounts.then(|| {
            let purses = PURSES.iter().map(|(name, all)| {
                let bars = all.iter().map(|(tone, used)| {
                    let own = el("i").attr("data-tone", tone.word());
                    own.own("--v", format!("{used}%"))
                });
                el("span")
                    .child(el("small").child(*name))
                    .child(el("span.mini").children(bars))
            });
            el("button.purses").children(purses)
        });
        el("div.instruments").children(computer).children(purses)
    }

    /// The page itself, under its head.
    pub(super) fn now(&self) -> El {
        let chats = &self.world.chats;
        let of = |what: Option<Standing>| -> Vec<&Chat> {
            let own = chats.iter();
            own.filter(|own| own.state.map(Standing::of) == what)
                .collect()
        };
        let section = |light: Option<El>, name: &'static str, tiles: Vec<El>| {
            let head = el("h3")
                .children(light)
                .child(name)
                .child(el("small").child(tiles.len().to_string()));
            el("section").child(head).children(tiles)
        };
        let tiles =
            |what| -> Vec<El> { of(what).into_iter().map(|own| self.tile_of(own)).collect() };
        let mut needs = tiles(Some(Standing::Needs));
        let flow = self.tile_head(
            el("span.tile-icon").child(icon("workflow", 16.)),
            "Ship a change",
            "Workflow, started 11:00".into(),
        );
        let ask = el("div.ask")
            .child(
                el("p").child("Ship \u{201c}Names on the map of the harbours\u{201d} into main?"),
            )
            .child(
                el("div.acts")
                    .child(el("button.go").child("Ship it"))
                    .child(el("button.soft").child("Not now")),
            );
        needs.push(el("article.tile.is-needs").child(flow).child(ask));
        let ended = el("div.ended")
            .child(section(
                Some(finished()),
                "Finished",
                tiles(Some(Standing::Done)),
            ))
            .child(section(None, "Read", tiles(None)));
        let board = el("div.board")
            .class_if(self.own.now.kind == NowKind::List, "as-list")
            .child(section(
                Some(el("i.light.needs").child("?")),
                "Needs you",
                needs,
            ))
            .child(section(
                Some(el("i.light.work")),
                "Working",
                tiles(Some(Standing::Works)),
            ))
            .child(section(
                Some(waiting()),
                "Waiting",
                tiles(Some(Standing::Waits)),
            ))
            .child(ended);
        let feed = self.own.now.feed.then(|| {
            let lines = HAPPENED.iter().map(|(glyph, name, what, at)| {
                let name = el("span")
                    .child(*name)
                    .child(" ")
                    .child(el("small").child(*what));
                el("button.line")
                    .child(icon(glyph, 15.))
                    .child(el("span.name").child(name))
                    .child(el("time").child(*at))
            });
            let head = el("h3").child("What happened");
            el("section.feed").child(head).children(lines)
        });
        let switch = el("label.switch")
            .child(el("input").attr("type", "checkbox"))
            .child(el("span").child("Shut down when all finish"));
        let head = el("header.head")
            .child(
                el("div.title")
                    .child(icon("inbox", 15.))
                    .child(el("b.named").child("Now")),
            )
            .child(el("span.gap"))
            .child(switch);
        let page = el("div.page.now")
            .child(self.instruments())
            .child(board)
            .children(feed);
        el("main.main.s-now").child(head).child(page)
    }
}

/// What a chat asks, with what one can answer.
fn asked(chat: &Chat) -> El {
    let choice = |name: &'static str| {
        el("button")
            .role("radio")
            .child(el("i.tick"))
            .child(el("span").child(name))
    };
    let question = |asks: &'static str, all: &[&'static str]| {
        el("div.asked")
            .child(el("p").child(asks))
            .child(el("div.opts").children(all.iter().map(|own| choice(own))))
    };
    if chat.model == Model::Opus && chat.id == "offline" {
        let steps = [
            "Keep the last readings on the phone",
            "Say how old they are",
            "Send what was changed once online",
        ];
        let acts = el("div.acts")
            .child(el("button.go").child("Approve"))
            .child(el("button.soft").child("Change it"));
        return el("div.ask")
            .child(el("b").child("Working without a network"))
            .child(el("ol").children(steps.map(|step| el("li").child(step))))
            .child(acts);
    }
    let acts = |said: &'static str| {
        let sends = el("span.sends")
            .child(el("small").child(said))
            .child(el("button.go").child("Send").disabled(true));
        el("div.acts").child(sends)
    };
    if chat.id == "map" {
        let first = question(chat.says, &["Sea charts", "Satellite", "Drawn by us"]);
        return el("div.ask.several")
            .child(first.attr("data-now", ""))
            .child(question(
                "What does it show at first?",
                &["All harbours", "The last one opened"],
            ))
            .child(acts("0 of 2 answered"));
    }
    el("div.ask")
        .child(question(chat.says, &["The short way", "The thorough way"]))
        .child(acts("0 of 1 answered"))
}
