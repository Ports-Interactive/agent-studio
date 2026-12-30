//! The side panel over the open chat of the samples: its tabs, and on top of its work the tiles its reader has there.
use super::{
    Of,
    world::{BELOW, Model},
};
use crate::{
    kit::{El, Sign, Tone, el, ib, ib_of, icon, meter, nums},
    look::arranged::{Tab, Tile},
};

const PLAN: [(&str, &str); 5] = [
    ("done", "Read what the chart draws today"),
    ("done", "Draw the wind under the tide"),
    ("now", "Keep both charts in step"),
    ("next", "Mend the tests for the new height"),
    ("next", "Show it on one page"),
];

/// What is done, each with its model, its account and what it found: a sub-agent has that of its chat.
const ENDED: [(&str, Model, &str, &str); 4] = [
    (
        "Is the photo still needed?",
        Model::Neon,
        "blue",
        "Only the readme still shows it. The file can stay.",
    ),
    (
        "Round the heights to a tenth",
        Model::Sol,
        "teal",
        "Every height on the page has one digit after the point now.",
    ),
    (
        "Four ways to draw a curve",
        Model::Sonnet,
        "",
        "Half a cosine is as close as a spline and three times as short to write.",
    ),
    (
        "What screen readers say",
        Model::Sonnet,
        "",
        "The chart had no name. It says \u{201c}Tide of the day\u{201d} now.",
    ),
];

impl Of<'_> {
    fn tile(tile: Tile) -> El {
        let bar = |name: &'static str, used: f64| {
            el("span.tile-bar")
                .attr("data-tone", "warn")
                .child(el("small").child(name))
                .child(meter(used, None, Tone::Warn))
                .child(el("b").child(format!("{used}%")))
        };
        let own = el("button");
        match tile {
            Tile::Context => own
                .child(el("small").child("Context"))
                .child(el("b").child("36%"))
                .child(meter(36., None, Tone::Plain))
                .child(el("small").child("144K of 400K")),
            Tile::Limits => own
                .child(el("small").child("Limits"))
                .child(bar("Week", 63.))
                .child(bar("Fable", 88.)),
            Tile::Time => {
                let parts = [("t1", 57), ("t2", 33), ("t3", 6), ("t4", 4)];
                let parts = parts
                    .map(|(what, share)| el("i").class(what).style(format!("flex:{share} 1 0%")));
                own.child(el("small").child("Time"))
                    .child(el("b").child("9m"))
                    .child(el("div.split").children(parts))
                    .child(el("small").child("$9.61"))
            }
            Tile::Changes => {
                let files = [(3.1, 67), (7., 100), (3.1, 67)].map(|(long, added)| {
                    let own = el("i").style(format!("flex:{long} 1 0%"));
                    own.own("--in", format!("{added}%"))
                });
                own.child(el("small").child("Changes"))
                    .child(
                        el("b.tile-nums")
                            .child(el("span.add").child("+35"))
                            .child(el("span.del").child("\u{2212}2")),
                    )
                    .child(el("span.change-bar").children(files))
                    .child(el("small").child("3 files"))
            }
        }
    }

    /// Who works for the chat, or did: a line for each.
    fn crew(&self, name: &'static str, says: &'static str, print: El, end: Vec<El>) -> El {
        el("button.line.crew-line")
            .child(print)
            .child(
                el("span.name")
                    .child(el("span").child(name))
                    .child(el("small").child(says)),
            )
            .children(end)
    }

    fn work(&self) -> Vec<El> {
        let mut all = Vec::new();
        if !self.own.tiles.is_empty() {
            let tiles = self.own.tiles.iter().map(|tile| Self::tile(*tile));
            let count = self.own.tiles.len();
            all.push(el("div.tiles3").own("--n", count).children(tiles));
        }
        let merged = || icon("git-merge", 15.);
        all.push(
            el("div.pr-minis").child(
                el("button.pr-mini.merged")
                    .child(el("span.pr-icon.merged").child(merged()))
                    .child(el("span.name").child(el("span").child("Open the page with a chart")))
                    .child(nums(388, 61))
                    .child(el("small.pr-says").child("#209, Merged yesterday")),
            ),
        );
        let runs = |since: i64| self.took(since);
        all.push(
            el("div.now-line")
                .child(el("i.light.work"))
                .child(el("span.name").child(el("span").child("Thinking")))
                .child(runs(53)),
        );
        all.push(el("h4").child("Plan"));
        let steps = PLAN.map(|(how, name)| el("li").class(how).child(el("i")).child(name));
        all.push(el("ul.steps").children(steps));
        let counted = |name: &'static str, count: &'static str| {
            el("h4").child(name).child(el("small").child(count))
        };
        all.push(counted("At work", "3"));
        let at_work = BELOW.iter().map(|own| {
            // A sub-agent uses the account of its chat, which needs no frame of its own.
            let account = if own.is_chat { own.account } else { "" };
            let print = self.signed(own.model, 17., account, own.sign());
            let light = crate::sidebar::Light::works().draw();
            let end = [Some(runs(own.since)), light].into_iter().flatten();
            self.crew(own.name, own.does, print, end.collect())
                .class("on")
        });
        all.push(el("div.crew-rows").children(at_work));
        all.push(counted("Finished", "7"));
        let ended = ENDED.map(|(name, model, account, says)| {
            let sign = match account.is_empty() {
                true => Sign::Agent,
                false => Sign::Chat,
            };
            let print = self.signed(model, 17., account, sign);
            self.crew(name, says, print, vec![el("time").child("Yesterday")])
        });
        all.push(el("div.crew-rows").children(ended));
        all.push(el("button.quiet.crew-more").child("Show 3 more"));
        all.push(el("h4").child("In the background"));
        all.push(
            el("div.line")
                .child(icon("terminal", 16.))
                .child(el("span.name").child(el("code").child("npm run dev")))
                .child(runs(24))
                .child(ib_of("circle-stop", 14., "Stop it")),
        );
        all
    }

    /// The side panel on the first of its tabs. `ends`: it has the window's own buttons.
    pub(super) fn panel(&self) -> El {
        let tabs = self.own.tabs.iter().enumerate().map(|(at, tab)| {
            let (name, count) = match tab {
                Tab::Work => ("Work", None),
                Tab::Changes => ("Changes", Some("3")),
                Tab::Context => ("Context", None),
                Tab::Results => ("Results", Some("7")),
                Tab::Details => ("Details", None),
            };
            el("button")
                .role("tab")
                .selected(at == 0)
                .child(name)
                .children(count.map(|count| el("small").child(count)))
        });
        let head = el("header.head")
            .child(el("div.tabs").children(tabs))
            .child(el("span.gap"))
            .child(ib("x", "Close"));
        el("aside.panel")
            .child(head)
            .child(el("div.scroll.panel-in").children(self.work()))
    }
}
