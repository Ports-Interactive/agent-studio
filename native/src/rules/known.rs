//! The faults these tests have found and nobody has mended yet: they wait for the owner's word on how, or for more work
//! than the change that brought the tests. None of them is an exception. A line has the place of the fault, the parts it
//! is of, and how bad it is: the same anywhere else, or worse, is another fault. It goes with the fault, which the tests
//! ask for as soon as that is seen no more. Never write one here to have a test pass: mend what your change breaks, or
//! write the exception where it is drawn.
use super::Breaks;
use agent_studio_markup::rules::Rule;
use std::sync::LazyLock;

/// How bad it is at the worst.
#[derive(Clone, Copy)]
pub enum Worst {
    /// Something goes this many pixels away, or lies so far on another.
    Most(f64),
    /// A text stands out by no less than this.
    Least(f64),
}
use Worst::{Least, Most};

#[derive(Clone, Copy)]
pub struct Known {
    pub rule: Rule,
    /// What the name of the place has, as a fault tells it. Empty where every place has it.
    pub at: &'static str,
    /// What the part is, or is in, there: its key, or the beginning of that.
    pub within: &'static str,
    /// What the tests know the fault by, or the beginning of that, unless it ends with `WHOLE`: `RULES_TOLD=1` tells all
    /// of these.
    pub alike: &'static str,
    pub worst: Worst,
    /// What one sees, and what would mend it.
    pub what: &'static str,
}

const WHOLE: char = '$';

impl Known {
    /// Whether this is the fault `own`, seen at `place` in `within`.
    pub fn is(&self, rule: Rule, place: &str, within: &[String], own: &Breaks) -> bool {
        let is_in = self.within.is_empty() || within.iter().any(|own| own.starts_with(self.within));
        let is_as_bad = match self.worst {
            Most(most) => own.by <= most + 0.05,
            Least(least) => own.by >= least - 0.005,
        };
        self.rule == rule
            && place.contains(self.at)
            && match self.alike.strip_suffix(WHOLE) {
                Some(alike) => own.alike == alike,
                None => own.alike.starts_with(self.alike),
            }
            && is_in
            && is_as_bad
    }
}

const fn known(
    rule: Rule,
    at: &'static str,
    within: &'static str,
    alike: &'static str,
    worst: Worst,
    what: &'static str,
) -> Known {
    Known {
        rule,
        at,
        within,
        alike,
        worst,
        what,
    }
}

const NOW: &str = "On Now a chat that ends, asks or gets another name takes its place among the others at once, and moves those below it. The owner is asked whether the page keeps still while somebody uses it, as the list of chats does.";
const WORK: &str = "In Work what goes on stands above what is over, so a row goes down as its work ends and the others move up. The owner is asked whether it keeps still while somebody uses it.";
const ENDS: &str = "As a reply ends whose reader went up in it, the line of its work history comes above what they read, and steps that were folded open: it goes down by 26 pixels. It could stay as it is until they are back at the end.";
const WEB: &str = "A page an agent made and a screen say that they load until they are there. How long that shows in a real window nobody has measured: here no page of the web is drawn.";
const LAMPS: &str = "The lamps beside Now stand in the order of what they tell, so they change places as a reply ends.";
const BRANCH: &str = "The branch in the head of a chat stands right behind the name, and moves as the name is another.";
const CHANNEL: &str = "The channel in About moves by 6 pixels as the button beside it gets another word. The button could have the room of its longest word.";
const BACK: &str = "The way back to the end of a chat stands over the line that tells how long its reply takes, and comes down by 27 pixels as that goes.";
const GIT: &str = "The branch, and the switch for a worktree, come once Git has answered. They could show what was known last at once.";
const PULLS: &str = "The pull requests of a chat come to Work once GitHub has answered, and move what the chat started, below them, down. They could show as they were known last, or stand below it.";
const EMPTY: &str = "The dialogs that bring chats in, look for a folder, undo edits and apply a run open empty and fill, two of them growing by it. They could open once the first answer is there, a quarter of a second at most, as a page does.";
const CARD: &str = "The card of the private workspaces comes to the page of data once the relay has answered. It is made only as the page is drawn; made with the page, it could be awaited as the rest of it is.";
const ALONE: &str = "A run of a comparison that was opened alone shows all of them side by side again once one was elsewhere.";
const SIZE: &str = "The field for another size a chat compacts at is closed again as one goes elsewhere, with what was written in it. What the panel shows of the chat could keep it.";
const BROUGHT: &str = "What a reply brought comes beside it once it is looked up, and takes room from the question. It could have its room from the first.";
const ROOM: &str = "What its reader closed near the end of a chat leaves its room there, which is gone as they come back: the chat stands lower by it.";
const TABS: &str = "How far a row of tabs that is too long for its panel was scrolled is forgotten as one goes elsewhere.";
const FREE: &str =
    "Whether two pictures of a comparison move together is forgotten as one goes elsewhere.";
const BEGUN: &str = "What a tidy-up of the context proposes is told a moment after its chat is begun, here within the look.";
const TRACK: &str = "The first track of what a chat used lies 3 pixels over the button above it. The heading is as high as its text, not as that button.";
const TABLE: &str = "The table of accounts and computers has room for about eight computers: with more the names give way to nothing, and in a small window it leaves that. It could scroll sideways beside the names.";
const AT: &str =
    "Where a chat compacts stands 3 pixels off the line of the button beside it, and is 8 lower.";
const STEER: &str = "In the message box Steer is 30 pixels high beside a Send of 32.";
const HEADS: &str =
    "In the head of a page a button with a word is 28 pixels high, beside icons of 30.";
const STEP: &str = "The line of a step that holds nothing more, such as an edit whose lines show already, is a button like the others, and nothing opens. It could be plain text.";

const FAULTS: &[Known] = &[
    known(Rule::Stays, "", "now", "a reply ends #", Most(64.0), LAMPS),
    known(
        Rule::Stays,
        "",
        "now",
        "another reply fails #",
        Most(64.0),
        LAMPS,
    ),
    known(Rule::Stays, "now", "now/tile/#", "", Most(541.5), NOW),
    known(Rule::Stays, "now", "now", "", Most(196.8), NOW),
    known(
        Rule::Stays,
        "00000000-0000-4000-8000-000000000021",
        "panel/in",
        "",
        Most(131.4),
        WORK,
    ),
    known(
        Rule::Stays,
        "as another chat gets another name",
        "chat/head",
        "",
        Most(113.9),
        BRANCH,
    ),
    known(
        Rule::Found,
        "0005 > · > the other button",
        "chat/head",
        "",
        Most(238.7),
        BRANCH,
    ),
    known(
        Rule::Stays,
        "settings/about as an update is ready",
        "heading",
        "",
        Most(5.7),
        CHANNEL,
    ),
    known(
        Rule::Stays,
        "further up as a reply ends",
        "messages",
        "a reply ends an icon",
        Most(130.6),
        ENDS,
    ),
    known(
        Rule::Stays,
        "further up as a reply ends",
        "messages",
        "",
        Most(27.4),
        ENDS,
    ),
    known(
        Rule::Stays,
        "further up as a reply ends",
        "jump-to-latest",
        "",
        Most(27.0),
        BACK,
    ),
    known(
        Rule::Whole,
        "as it is gone to",
        "branch",
        "",
        Most(0.0),
        GIT,
    ),
    known(
        Rule::Whole,
        "new chat as it is gone to",
        "start/",
        "",
        Most(0.0),
        GIT,
    ),
    known(
        Rule::Whole,
        "as it is gone to",
        "panel/in",
        "light/",
        Most(84.2),
        PULLS,
    ),
    known(
        Rule::Whole,
        "as it is gone to",
        "panel/tabs",
        "",
        Most(0.0),
        PULLS,
    ),
    known(
        Rule::Whole,
        "as it is gone to",
        "panel/in",
        "",
        Most(42.5),
        PULLS,
    ),
    known(
        Rule::Whole,
        "> Undo edits",
        "undo-files",
        "",
        Most(40.1),
        EMPTY,
    ),
    known(Rule::Whole, "> Browse", "folders", "", Most(0.0), EMPTY),
    known(Rule::Whole, "> Change", "folders", "", Most(0.0), EMPTY),
    known(
        Rule::Whole,
        "runs > Apply to ·",
        "comparison-dialog",
        "",
        Most(10.0),
        EMPTY,
    ),
    known(
        Rule::Whole,
        "settings/data > Choose",
        "import-chats",
        "",
        Most(0.0),
        EMPTY,
    ),
    known(
        Rule::Whole,
        "settings/data as it is gone to",
        "administration",
        "",
        Most(0.0),
        CARD,
    ),
    known(
        Rule::Whole,
        "settings/data as it is gone to",
        "settings",
        "setting/data/page",
        Most(0.0),
        CARD,
    ),
    known(Rule::Whole, "result:", "result", "", Most(0.0), WEB),
    known(Rule::Whole, "screen:", "", "", Most(0.0), WEB),
    known(Rule::Found, "runs > Open chat", "", "", Most(1160.4), ALONE),
    known(
        Rule::Found,
        "> Another size…",
        "panel/in",
        "",
        Most(48.5),
        SIZE,
    ),
    known(
        Rule::Found,
        "holds > Agent and tools",
        "panel/in",
        "",
        Most(134.0),
        BROUGHT,
    ),
    known(
        Rule::Found,
        "holdsmaptracks > Agent and tools",
        "panel/in",
        "",
        Most(134.0),
        BROUGHT,
    ),
    known(
        Rule::Found,
        "holds > # memories read",
        "panel/in",
        "",
        Most(0.0),
        BROUGHT,
    ),
    known(
        Rule::Found,
        "> Checked Git and edited # file",
        "messages",
        "",
        Most(22.0),
        ROOM,
    ),
    known(
        Rule::Found,
        "other > #/#",
        "panel/tabs",
        "",
        Most(2.7),
        TABS,
    ),
    known(
        Rule::Found,
        "sides > Free",
        "comparison/",
        "",
        Most(1.0),
        FREE,
    ),
    known(
        Rule::Found,
        "contextmap > · that are gone",
        "context",
        "",
        Most(0.0),
        BEGUN,
    ),
    known(
        Rule::Clear,
        "",
        "div.ct-tracks",
        "on div.scroll.panel-in > div.ct > div.ct-tracks > button.ib",
        Most(3.0),
        TRACK,
    ),
    known(
        Rule::Clear,
        "settings/accounts with hundreds of all",
        "div.matrix",
        "",
        Most(8.0),
        TABLE,
    ),
    known(
        Rule::Fits,
        "settings/accounts with hundreds of all",
        "div.matrix",
        "",
        Most(12.0),
        TABLE,
    ),
    known(
        Rule::Lined,
        "",
        "div.ct-top",
        "row button.ct-at button.ib",
        Most(8.0),
        AT,
    ),
    known(
        Rule::Lined,
        "",
        "composer-row",
        "row button.steer button.send",
        Most(2.0),
        STEER,
    ),
    known(
        Rule::Lined,
        "",
        "head",
        "row button.go button.ib",
        Most(2.0),
        HEADS,
    ),
    known(
        Rule::Lined,
        "",
        "head",
        "row button.soft button.ib",
        Most(2.0),
        HEADS,
    ),
    known(
        Rule::Answers,
        "> ·ed · +# −# #s",
        "",
        "button.st-head<section.en<div.trail ·ed · +# −# #s",
        Most(8.0),
        STEP,
    ),
    known(
        Rule::Answers,
        "> Used skill ·",
        "",
        "button.st-head<section.en<div.trail Used skill ·",
        Most(8.0),
        STEP,
    ),
    known(
        Rule::Answers,
        "> ·ed · +# −#",
        "",
        "button.st-head<section.en<div.trail ·ed · +# −#",
        Most(8.0),
        STEP,
    ),
    known(
        Rule::Answers,
        "> ·ed …/memory/· +#",
        "",
        "button.st-head<section.en<div.trail ·ed …/memory/· +#",
        Most(8.0),
        STEP,
    ),
    known(
        Rule::Answers,
        "> ·ed …/memory/· +# −#",
        "",
        "button.st-head<section.en<div.trail ·ed …/memory/· +# −#",
        Most(8.0),
        STEP,
    ),
    known(
        Rule::Answers,
        "> Searched the web for open sea charts #s",
        "",
        "button.st-head<section.en<div.trail Searched the web for open sea charts #s",
        Most(8.0),
        STEP,
    ),
    known(
        Rule::Reads,
        "",
        "",
        "a color of its own in i.w-val, ",
        Least(3.60),
        "A value in the text of a step, on its colored ground in some looks.",
    ),
    known(
        Rule::Reads,
        "",
        "",
        "a color of its own in small, div.ct-map",
        Least(2.65),
        "The size on a lit tile of the map of the context.",
    ),
    known(
        Rule::Reads,
        "",
        "",
        "a color of its own in small, div.rows",
        Least(3.14),
        "The quiet words of a row of the chat list, which take the color of how the chat stands and are then drawn weaker.",
    ),
    known(
        Rule::Reads,
        "",
        "",
        "a color of its own in time, ",
        Least(4.24),
        "The quiet words of a row of the chat list, which take the color of how the chat stands and are then drawn weaker.",
    ),
    known(
        Rule::Reads,
        "",
        "",
        "drawn faint in button.ct-page, ",
        Least(1.98),
        "What a chat has no longer in its context.",
    ),
    known(
        Rule::Reads,
        "",
        "",
        "drawn faint in button.ct-track, ",
        Least(1.70),
        "What a chat has no longer in its context.",
    ),
    known(
        Rule::Reads,
        "",
        "",
        "drawn faint in div.knobs, ",
        Least(1.83),
        "The settings of a light of the rows that is off, though they can be read and changed.",
    ),
    known(
        Rule::Reads,
        "",
        "",
        "drawn faint in div.w-in, ",
        Least(1.82),
        "A step a run has yet to come to.",
    ),
    known(
        Rule::Reads,
        "",
        "",
        "drawn faint in i, ",
        Least(1.67),
        "The numbers of lines, the color of quiet text at three quarters.",
    ),
    known(
        Rule::Reads,
        "",
        "",
        "drawn faint in label.switch, ",
        Least(1.99),
        "A switch that cannot be used now, with the reason in its words.",
    ),
    known(
        Rule::Reads,
        "",
        "",
        "drawn faint in span.name, ",
        Least(2.38),
        "A trigger that is off, and a change to the context that is done.",
    ),
    known(
        Rule::Reads,
        "",
        "",
        "drawn faint in span.w-head, ",
        Least(2.18),
        "A step a run has yet to come to.",
    ),
    known(
        Rule::Reads,
        "",
        "",
        "drawn faint in span.w-way, ",
        Least(1.98),
        "The way a run did not take, or has yet to.",
    ),
];

/// A color, why it falls short, and on which grounds, with how little it reaches on each.
type Ink = (&'static str, &'static str, &'static [(&'static str, f64)]);

/// The colors a text is written in that fall short on some ground.
const INKS: &[Ink] = &[
    (
        "--accent",
        "The accent as the color of text, on a soft ground or in a line of a diff.",
        &[
            ("aside.panel", 4.47),
            ("b", 3.89),
            ("button", 4.38),
            ("button.chip", 4.38),
            ("button.key-cap", 4.38),
            ("button.restart", 4.12),
            ("div.dl", 3.74),
            ("div.printed", 4.21),
            ("div.sheet", 4.47),
            ("div.w-came", 4.47),
            ("div.whose", 4.38),
            ("section.cx-change", 4.47),
            ("span.pr-state", 3.96),
        ],
    ),
    (
        "--accent-fg",
        "What stands on a color: a number on a mark, a word on a button.",
        &[
            ("button.ct-tile", 3.65),
            ("button.go", 4.48),
            ("button.now", 3.65),
        ],
    ),
    (
        "--accent-text",
        "The accent as the color of text, on a soft ground.",
        &[
            ("b", 3.83),
            ("button", 4.20),
            ("button.chip", 4.20),
            ("button.key-cap", 4.20),
            ("button.restart", 3.92),
            ("div.whose", 4.20),
        ],
    ),
    (
        "--bg",
        "What stands on a color: a number on a mark, a word on a button.",
        &[
            ("button.ct-tile", 3.65),
            ("button.go", 4.48),
            ("button.now", 3.65),
        ],
    ),
    (
        "--danger",
        "Red as the color of text, on a soft ground and on the dark ground of a film.",
        &[
            ("aside.panel", 4.34),
            ("button", 4.14),
            ("button.item", 3.38),
            ("button.soft", 3.91),
            ("div.dl", 3.74),
            ("div.film", 2.26),
            ("div.menu", 4.02),
            ("div.printed", 4.01),
            ("div.sheet", 4.34),
            ("div.sheet-table", 4.14),
            ("div.w-came", 4.14),
            ("div.w-node", 4.14),
            ("div.waits", 3.91),
            ("section.dialog", 4.02),
        ],
    ),
    (
        "--info",
        "Blue as the color of text, on a soft ground.",
        &[
            ("div.dl", 3.55),
            ("div.printed", 4.04),
            ("span.pr-state", 3.81),
        ],
    ),
    (
        "--on-solid",
        "White on the red of a button that deletes. A slightly darker red would do.",
        &[("button.go", 4.20)],
    ),
    (
        "--success",
        "Green as the color of text, in light looks.",
        &[
            ("aside.panel", 4.23),
            ("button", 4.23),
            ("div.dl", 3.63),
            ("div.printed", 4.14),
            ("div.sheet", 4.23),
            ("div.w-came", 4.23),
            ("section.cx-change", 4.23),
            ("span.pr-state", 3.73),
        ],
    ),
    (
        "--surface-inverse",
        "What stands on a color: the name of a tile, the count on a button that is chosen.",
        &[("button", 3.99), ("button.ct-tile", 3.85)],
    ),
    (
        "--syntax-comment",
        "A color of code in a line of a diff or in what a command printed, in light looks.",
        &[("div.printed", 3.02)],
    ),
    (
        "--syntax-keyword",
        "A color of code in a line of a diff or in what a command printed, in light looks.",
        &[("div.dl", 4.12)],
    ),
    (
        "--syntax-number",
        "A color of code in a line of a diff or in what a command printed, in light looks.",
        &[("div.dl", 3.53), ("div.printed", 4.00)],
    ),
    (
        "--syntax-string",
        "A color of code in a line of a diff or in what a command printed, in light looks.",
        &[("div.dl", 3.90), ("div.printed", 4.41)],
    ),
    (
        "--syntax-title",
        "A color of code in a line of a diff or in what a command printed, in light looks.",
        &[("div.dl", 3.68), ("div.printed", 4.15)],
    ),
    (
        "--syntax-type",
        "A color of code in a line of a diff or in what a command printed, in light looks.",
        &[("div.dl", 3.99)],
    ),
    (
        "--text-faint",
        "The color of times, sizes, keys, hints and what a field asks for. The owner is asked how strong it is to be.",
        &[("", 2.12)],
    ),
    (
        "--text-muted",
        "Quiet text where it stands on something lit, and on the white page of an artifact.",
        &[
            ("article.tile", 3.68),
            ("button", 3.97),
            ("button.cx-row", 3.97),
            ("button.find", 4.21),
            ("button.item", 3.71),
            ("button.line", 4.22),
            ("button.w-task", 4.16),
            ("div.ask", 4.36),
            ("div.hold", 4.36),
            ("div.mail", 4.10),
            ("div.pv-in", 2.39),
            ("div.row", 4.05),
            ("div.strip", 3.68),
            ("div.whose", 4.10),
        ],
    ),
    (
        "--text-prose",
        "Text in a line of a diff, in some light looks.",
        &[("div.dl", 4.29)],
    ),
    (
        "--text-secondary",
        "Text beside the main one on what is lit, and on the lit parts of the maps.",
        &[
            ("article.tile", 3.90),
            ("button", 2.72),
            ("button.ct-tile", 2.62),
            ("button.cx-cells", 4.26),
            ("button.line", 4.12),
            ("button.soft", 4.26),
            ("div.as", 4.23),
            ("div.ask", 4.42),
            ("div.hold", 3.90),
            ("div.mail", 4.09),
            ("div.strip", 3.90),
            ("div.whose", 4.09),
            ("i", 4.18),
            ("section.group", 4.23),
            ("span.ct-sheet", 3.92),
            ("span.print", 3.85),
        ],
    ),
    (
        "--warning",
        "Orange as the color of text, in light looks.",
        &[
            ("aside.panel", 4.22),
            ("button", 4.22),
            ("button.item", 3.76),
            ("div.as", 3.83),
            ("div.dl", 3.58),
            ("div.file", 4.22),
            ("div.limit", 4.22),
            ("div.lt-acc", 4.22),
            ("div.menu", 4.22),
            ("div.printed", 4.06),
            ("div.sheet", 4.22),
            ("section.cx-change", 4.22),
            ("section.cx-find", 4.22),
        ],
    ),
];

/// All of them.
pub static KNOWN: LazyLock<Vec<Known>> = LazyLock::new(|| {
    let inks = INKS.iter().flat_map(|(ink, what, grounds)| {
        grounds.iter().map(move |(ground, least)| {
            // One without a ground is of every ground there is.
            let alike = match ground.is_empty() {
                true => format!("written in {ink} on "),
                false => format!("written in {ink} on {ground}{WHOLE}"),
            };
            known(Rule::Reads, "", "", alike.leak(), Least(*least), what)
        })
    });
    FAULTS.iter().copied().chain(inks).collect()
});

/// What is known hides nothing else: not the same elsewhere, not one that is worse, not another part, and not another
/// rule.
#[test]
fn what_is_known_is_one_fault_and_no_other() {
    let known = Known {
        rule: Rule::Stays,
        at: "now",
        within: "now/tile",
        alike: "tile",
        worst: Most(6.),
        what: "The tiles close up.",
    };
    let is = |rule, place: &str, within: &str, alike: &str, by| {
        let own = Breaks {
            alike: alike.into(),
            what: String::new(),
            by,
        };
        known.is(rule, place, &[within.to_owned(), "div.view".into()], &own)
    };
    assert!(is(Rule::Stays, "now", "now/tile", "tile", 6.));
    assert!(!is(Rule::Stays, "now", "now/tile", "tile", 100.));
    assert!(!is(Rule::Stays, "usage/costs", "now/tile", "tile", 6.));
    assert!(!is(Rule::Stays, "now", "now/row", "tile", 6.));
    assert!(!is(Rule::Stays, "now", "now/tile", "a word", 6.));
    assert!(!is(Rule::Whole, "now", "now/tile", "tile", 6.));
    let faint = Known {
        rule: Rule::Reads,
        worst: Least(3.7),
        ..known
    };
    let reads = |by| {
        let own = Breaks {
            alike: "tile".into(),
            what: String::new(),
            by,
        };
        faint.is(Rule::Reads, "now", &["now/tile".into()], &own)
    };
    assert!(reads(3.7) && reads(4.2) && !reads(2.07));
}
