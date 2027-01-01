//! The owner's rules of a good interface, as far as a program can tell them without taste, held over every place and
//! screen of the window: `cargo test --lib rules::`.
//!
//! One tour (`tour.rs`) goes to every place the app names and every place the pictures have, over the design's sample
//! world, and presses each control it finds there once: what that opens is a place too, and what is in it is pressed
//! next. So a new screen, dialog or menu comes under the rules as soon as something leads to it, and
//! `everything_the_app_opens_is_reached` fails for one nothing does: give the sample world what it needs.
//!
//! All of it takes some 12 to 17 minutes beside other chats that build, on 16 threads, which `RULES_THREADS` changes, so it
//! runs before a beta and not before a push. There set `RULES_AT` to the names of the places your change touches, or to the
//! beginnings of some: `RULES_AT=settings,now` goes to those alone and two openings deep from them, within one to three
//! minutes. What takes a third opening is pressed by the whole tour alone.
//! The sidebar is pressed with `RULES_AT="new chat"`. `RULES_TOLD=1` tells what each fault is known by, and those that are
//! known, too.
//!
//! **A test failed.** Each fault says its rule, the place, the part and by how much. Mend it. Where it has to be so, write
//! the exception on the element itself, with its reason, name it at the end of your reply, and hold the change until the
//! owner has seen it:
//!
//! ```ignore
//! el("div.start").key("welcome").may_move("It rises into its place, as in 1.x")
//! ```
//!
//! It holds for the element and all that is drawn in it, and for its own rule alone: never for what only lies there. Two are
//! narrower: `may_stand_out` is about where the element itself stands among those beside it, and `may_cover` counts for
//! what its own element lies on, and for what is in that on what else is in the box around: never for two that are both in
//! it. Each has to be needed: one without which the rule would
//! hold as well fails, and so does one on something nobody comes to. `node scripts/native-exceptions.mjs` lists them
//! all, and with `--since origin/2.0` those a branch brings. What a test leaves out for its own sake, as a clock that
//! runs, is none: it stands in the test with why. Nor is a fault one that nobody has mended yet: `known.rs` has those
//! that wait for the owner's word, each with its place, its parts and how bad it is, and one that is mended goes from
//! there.
//!
//! **A test never passes on something it did not look at.** What could not be gone to or pressed stands in `lost.rs` with
//! why: one more fails, and so does one that is come to by now.
//!
//! **What holds which rule:**
//!
//! | Rule | Exception | Held by |
//! | --- | --- | --- |
//! | Everything else stays where it is | `may_move` | `stays.rs`, and `../shell_tests/swaps.rs` from place to place |
//! | Open whole | `may_come_later` | `films.rs`, `../shell_tests/swaps.rs` |
//! | Found as it was left | `may_be_forgotten` | `films.rs`; where a chat stands, `../chat/tests/returns.rs` |
//! | Nothing covers or spills | `may_cover` | `clear.rs`, with names of one letter and of many words |
//! | Fits every size and number | `may_need_room` | `clear.rs` in the smallest and the largest window |
//! | Icons that explain themselves | `may_be_nameless` | `named.rs`; the way of the keyboard, `../shell_tests/keyboard.rs` |
//! | Full speed | none: no test measures it | `scripts/native-speed.mjs` and `native-web-smoke.mjs pace`, by hand |
//! | Easy to read | `may_be_faint` | `readable.rs`, in every theme |
//! | Always a way out | `may_stay_open` | `films.rs` |
//! | Lined up | `may_stand_out` | `lined.rs` |
//! | Every press answers at once | `may_answer_later` | `films.rs`, in frames |
//!
//! No window shows, and the app behind it is played. Letters have their real sizes, but nobody sees their shapes: look
//! at a new screen in the window itself as well.
mod clear;
mod films;
mod known;
mod lined;
mod lost;
mod named;
mod reached;
mod readable;
pub mod seen;
mod stand;
mod stays;
mod tour;
mod worlds;

/// How the pictures stand a sample world up.
mod scenes {
    #[path = "../../../pictures/native/scenes/screens.rs"]
    pub mod screens;
    #[path = "../../../pictures/native/scenes/workflows.rs"]
    pub mod workflows;
    #[path = "../../../pictures/native/scenes/world.rs"]
    pub mod world;
}

use agent_studio_markup::rules::{Part, Rule};
use films::Moved;
use known::KNOWN;
use seen::{Drawn, Look};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

/// Something that breaks a rule, before it is known whether it is an exception.
pub struct Breaks {
    /// The same for the same fault elsewhere, so that it is told of once.
    pub alike: String,
    pub what: String,
    /// How bad it is: how far something went or how much of it is covered, in pixels, or how little a text stands out.
    pub by: f64,
}

/// A fault as it is told of: where it was seen first, and at how many places.
#[derive(Clone, Debug)]
pub struct Fault {
    pub place: String,
    pub what: String,
    pub times: usize,
    /// What it is in there, from the inside out.
    pub within: Vec<String>,
    /// How bad it is at the worst of them.
    pub by: f64,
}

impl Fault {
    /// Takes in `other` of the same kind: it is told of where it is worst, and of those that are as bad at the first.
    fn joins(&mut self, rule: Rule, other: Self) {
        self.times += other.times;
        let worse = match rule {
            Rule::Reads => other.by < self.by,
            _ => other.by > self.by,
        };
        if worse || other.by == self.by && other.place < self.place {
            let times = self.times;
            *self = Self { times, ..other };
        }
    }
}

/// What the rules came to over some places.
#[derive(Clone, Default)]
pub struct Tally {
    pub faults: BTreeMap<(Rule, String), Fault>,
    /// Those that `known.rs` has, by their place there.
    pub known: BTreeMap<usize, Fault>,
    /// The exceptions that were seen, and those that were needed, by where they are written.
    pub drawn: BTreeSet<(Rule, String)>,
    pub needed: BTreeSet<(Rule, String)>,
    /// How often each rule was held to something.
    pub held: BTreeMap<Rule, usize>,
}

impl Tally {
    /// Something breaks `rule` at `place`, where it is `within` these, from the inside out, and is an exception where
    /// `may` is written. Each is held against that and against what is known by itself.
    fn finds(
        &mut self,
        rule: Rule,
        place: &str,
        own: Breaks,
        may: Option<String>,
        within: Vec<String>,
    ) {
        if let Some(may) = may {
            self.needed.insert((rule, may));
            return;
        }
        let known = KNOWN
            .iter()
            .position(|known| known.is(rule, place, &within, &own));
        let alike = own.alike;
        let fault = Fault {
            place: place.to_owned(),
            what: own.what,
            times: 1,
            within,
            by: own.by,
        };
        match known {
            Some(at) => joins(self.known.entry(at), rule, fault),
            None => joins(self.faults.entry((rule, alike)), rule, fault),
        }
    }

    pub fn add(&mut self, rule: Rule, place: &str, own: Breaks) {
        self.finds(rule, place, own, None, Vec::new());
    }

    /// Notes that `look` is held to `rule`, and which exceptions to that it has.
    fn counts(&mut self, rule: Rule, look: &Look) {
        *self.held.entry(rule).or_default() += 1;
        for part in &look.parts {
            for own in part.may.iter().filter(|own| own.rule == rule) {
                self.drawn.insert((rule, own.at()));
            }
        }
    }

    /// Holds `look` to `rule`, which `breaks` finds the parts that break it by.
    pub fn holds<'a>(
        &mut self,
        rule: Rule,
        place: &str,
        look: &'a Look,
        breaks: impl IntoIterator<Item = (&'a Part, Breaks)>,
    ) {
        self.counts(rule, look);
        for (part, own) in breaks {
            let may = match rule {
                // How it stands among those beside it is about itself, and what is in it stands as it should.
                Rule::Lined => part.may.iter().find(|own| own.rule == rule).copied(),
                rule => look.excepted(rule, part),
            };
            let may = may.map(|may| may.at());
            self.finds(rule, place, own, may, look.within(part));
        }
    }

    /// The same of what lies on something else. An exception counts for what its own element lies on, and for what is in that
    /// element on what else is in the box around: two that are both in it lie on one another as any others do.
    pub fn holds_apart<'a>(
        &mut self,
        place: &str,
        look: &'a Look,
        covers: impl IntoIterator<Item = clear::Covers<'a>>,
    ) {
        self.counts(Rule::Clear, look);
        for own in covers {
            let is_in = |part: &Part, path: u64| look.stands(part).any(|own| own.path == path);
            let may = look.stands(own.over).find_map(|part| {
                let may = part.may.iter().find(|own| own.rule == Rule::Clear)?;
                let covers = match own.under {
                    Some(under) => {
                        let beside = part.around.is_none_or(|around| is_in(under, around));
                        !is_in(under, part.path) && (part.path == own.over.path || beside)
                    }
                    None => part.path == own.over.path,
                };
                covers.then(|| may.at())
            });
            self.finds(Rule::Clear, place, own.breaks, may, look.within(own.over));
        }
    }

    /// The same of what a film shows, between two `frames` of it.
    pub fn holds_frames(
        &mut self,
        rule: Rule,
        place: &str,
        frames: [&Drawn; 2],
        moved: Vec<Moved>,
    ) {
        *self.held.entry(rule).or_default() += 1;
        for frame in frames {
            let may = frame.things.iter().flat_map(|own| &own.may);
            self.drawn
                .extend(may.filter(|(own, _)| *own == rule).cloned());
        }
        for own in moved {
            let may = own.may.iter().find(|(own, _)| *own == rule);
            let may = may.map(|(_, at)| at.clone());
            self.finds(rule, place, own.breaks, may, own.within);
        }
    }

    pub fn joins(&mut self, other: Self) {
        for (of, own) in other.faults {
            let rule = of.0;
            joins(self.faults.entry(of), rule, own);
        }
        for (at, own) in other.known {
            joins(self.known.entry(at), KNOWN[at].rule, own);
        }
        self.drawn.extend(other.drawn);
        self.needed.extend(other.needed);
        for (rule, times) in other.held {
            *self.held.entry(rule).or_default() += times;
        }
    }

    /// The faults of `rule`, as the one who made them reads it: those of one place together, the worst of them first.
    fn told(&self, rule: Rule) -> Option<String> {
        let own = self.faults.iter().filter(|((of, _), _)| *of == rule);
        let mut places: BTreeMap<&str, Vec<(&str, &Fault)>> = BTreeMap::new();
        for ((_, alike), fault) in own {
            places.entry(&fault.place).or_default().push((alike, fault));
        }
        let tells = std::env::var_os("RULES_TOLD").is_some();
        let known = self.known.iter().filter(|(at, _)| KNOWN[**at].rule == rule);
        for (
            at,
            Fault {
                place,
                what,
                times,
                by,
                ..
            },
        ) in known.filter(|_| tells)
        {
            let why = KNOWN[*at].what;
            eprintln!(
                "known {at}, {times} times, at the worst {by:.2} at {place}: {what}\n  {why}"
            );
        }
        if places.is_empty() {
            return None;
        }
        let count: usize = places.values().map(Vec::len).sum();
        let mut told = format!("\"{}\" does not hold, in {count} ways:\n", rule.name());
        for (place, mut all) in places {
            all.sort_by(|(_, one), (_, other)| match rule {
                Rule::Reads => one.by.total_cmp(&other.by),
                _ => other.by.total_cmp(&one.by),
            });
            // What one thing moves is told of together.
            let shown = if tells { all.len() } else { 4 };
            let _ = writeln!(told, "  at {place}:");
            for (alike, fault) in all.iter().take(shown) {
                let more = match fault.times {
                    1 => String::new(),
                    times => format!(" (and at {} more)", times - 1),
                };
                let _ = writeln!(told, "    {}{more}", fault.what);
                if tells {
                    let within = fault.within.iter().take(6).cloned().collect::<Vec<_>>();
                    let _ = writeln!(
                        told,
                        "      known as {alike:?}, by {:.2}, within {}",
                        fault.by,
                        within.join(" < ")
                    );
                }
            }
            if all.len() > shown {
                let _ = writeln!(told, "    and {} more there", all.len() - shown);
            }
        }
        let may = rule.may();
        let _ = write!(
            told,
            "Mend it. If it has to be so, write .{may}(\"why\") on the element, name it at the end of your reply, and \
             hold the change until the owner has seen it."
        );
        Some(told)
    }

    /// Fails where something breaks `rule`, and where an exception to it or something that is known is needed no more.
    #[track_caller]
    fn keeps(&self, rule: Rule) {
        if let Some(told) = self.told(rule) {
            panic!("{told}");
        }
        // Who asks for some places alone may come to none where it holds, where an exception is needed or where a fault is
        // known.
        if std::env::var_os("RULES_AT").is_some() {
            return;
        }
        assert!(
            self.held.get(&rule).is_some_and(|times| *times > 0),
            "nothing was held to it"
        );
        let mended = KNOWN.iter().enumerate();
        let mended = mended.filter(|(at, own)| own.rule == rule && !self.known.contains_key(at));
        let mended: Vec<String> = mended
            .map(|(_, own)| format!("{} at {:?} in {:?}", own.alike, own.at, own.within))
            .collect();
        assert!(
            mended.is_empty(),
            "Nobody sees these faults any more. Take them out of rules/known.rs: {mended:?}"
        );
        let unneeded = self.drawn.difference(&self.needed);
        let unneeded = unneeded.filter(|(of, _)| *of == rule);
        let unneeded: Vec<&str> = unneeded.map(|(_, at)| &**at).collect();
        assert!(
            unneeded.is_empty(),
            "\"{}\" holds without these exceptions, which can go: {unneeded:?}",
            rule.name()
        );
    }
}

fn joins<K: Ord>(entry: std::collections::btree_map::Entry<K, Fault>, rule: Rule, own: Fault) {
    match entry {
        std::collections::btree_map::Entry::Vacant(entry) => _ = entry.insert(own),
        std::collections::btree_map::Entry::Occupied(mut entry) => {
            entry.get_mut().joins(rule, own);
        }
    }
}

/// All that the tests came to of `rule`: some of it is held to in windows of other sizes as well.
fn of(rule: Rule) -> Tally {
    let mut tally = match rule {
        Rule::Fits => tour::sizes().clone(),
        Rule::Reads => tour::themes().clone(),
        Rule::Stays => stays::tally().clone(),
        _ => tour::whole().tally.clone(),
    };
    if rule == Rule::Stays {
        tally.joins(tour::whole().tally.clone());
    }
    if rule == Rule::Clear {
        tally.joins(tour::sizes().clone());
    }
    tally
}

/// What could not be gone to or pressed was looked at by no rule.
#[test]
fn everything_the_tour_finds_is_gone_to_and_pressed() {
    let is_whole = std::env::var_os("RULES_AT").is_none();
    let told = lost::told(&tour::whole().lost, is_whole);
    assert!(told.is_empty(), "{told}");
}

/// A dialog, a menu or a thing in the side panel nothing of the tour opens would be held to no rule.
#[test]
fn everything_the_app_opens_is_reached() {
    let opened = &tour::whole().opened;
    let missed = reached::named()
        .into_iter()
        .filter(|(own, _)| !opened.contains(own));
    let missed: Vec<String> = missed
        .map(|(own, at)| format!("  {own}, which {at} opens"))
        .collect();
    assert!(
        missed.is_empty() || std::env::var_os("RULES_AT").is_some(),
        "No press of the tour leads to:\n{}\nGive the sample world what it needs (pictures/mock/window.mjs, then \
         --list), or the tour a place it opens at (rules/worlds.rs).",
        missed.join("\n")
    );
}

/// An exception on something nobody comes to is held to nothing, and one without which its rule holds is none: nobody
/// would know when it goes.
#[test]
fn every_exception_is_needed() {
    if std::env::var_os("RULES_AT").is_some() {
        return;
    }
    let mut needed: BTreeSet<(Rule, String)> = BTreeSet::new();
    for rule in Rule::ALL {
        needed.extend(of(*rule).needed);
    }
    let written = reached::exceptions();
    let missed: Vec<String> = written
        .difference(&needed)
        .map(|(rule, at)| format!("  {at}, to \"{}\"", rule.name()))
        .collect();
    assert!(
        missed.is_empty(),
        "Nothing these tests come to needs these exceptions. One that has to stay needs its place in the tour \
         (rules/worlds.rs):\n{}",
        missed.join("\n")
    );
}

#[test]
fn nothing_covers_or_spills() {
    of(Rule::Clear).keeps(Rule::Clear);
}

#[test]
fn everything_fits_every_size_and_number() {
    of(Rule::Fits).keeps(Rule::Fits);
}

#[test]
fn icons_explain_themselves() {
    of(Rule::Named).keeps(Rule::Named);
}

#[test]
fn text_is_easy_to_read_in_every_theme() {
    of(Rule::Reads).keeps(Rule::Reads);
}

#[test]
fn what_stands_side_by_side_is_lined_up() {
    of(Rule::Lined).keeps(Rule::Lined);
}

#[test]
fn there_is_always_a_way_out() {
    of(Rule::Closes).keeps(Rule::Closes);
}

#[test]
fn every_press_answers_at_once() {
    of(Rule::Answers).keeps(Rule::Answers);
}

#[test]
fn a_place_opens_whole() {
    of(Rule::Whole).keeps(Rule::Whole);
}

#[test]
fn a_place_is_found_as_it_was_left() {
    of(Rule::Found).keeps(Rule::Found);
}

#[test]
fn everything_else_stays_where_it_is() {
    of(Rule::Stays).keeps(Rule::Stays);
}
