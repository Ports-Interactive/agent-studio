//! The owner's rules of a good interface, as far as a program can tell them without taste, held over every place and
//! screen of the window: `cargo test --lib rules::`.
//!
//! One tour (`tour.rs`) goes to every place the app names and every place the pictures have, over the design's sample
//! world, and presses each control it finds there once: what that opens is a place too, and what is in it is pressed
//! next. So a new screen, dialog or menu comes under the rules as soon as something leads to it, and
//! `everything_the_app_opens_is_reached` fails for one nothing does: give the sample world what it needs.
//!
//! All of it takes five minutes or more on 16 threads, which `RULES_THREADS` changes, and up to twenty while other chats
//! build. For the screen you work on set `RULES_AT` to the names of places, or to the beginnings of some:
//! `RULES_AT=settings,now` goes to those alone, within one or two minutes. `RULES_TOLD=1` tells what each fault is known
//! by, and those that are known, too.
//!
//! **A test failed.** Each fault says its rule, the place, the part and by how much. Mend it. Where it has to be so, write
//! the exception on the element itself, with its reason, name it at the end of your reply, and hold the change until the
//! owner has seen it:
//!
//! ```ignore
//! el("div.start").key("welcome").may_move("It rises into its place, as in 1.x")
//! ```
//!
//! It holds for all that is in the element, and only where the rule would fail without it: one that is needed no more
//! fails as well, and goes. `node scripts/native-exceptions.mjs` lists them all, and with `--since origin/2.0` those a
//! branch brings. What a test leaves out for its own sake, as a clock that runs, is none: it stands in the test with
//! why. Nor is a fault one that nobody has mended yet: `known.rs` has those that wait for the owner's word, and one that
//! is mended goes from there.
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
//! | Full speed | `may_be_slow` | `scripts/native-speed.mjs` and `native-web-smoke.mjs pace`, measured by hand |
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

use agent_studio_markup::rules::{May, Part, Rule};
use known::{KNOWN, Known};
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
}

/// A fault as it is told of: where it was seen first, and at how many places.
#[derive(Clone, Debug)]
pub struct Fault {
    pub place: String,
    pub what: String,
    pub times: usize,
}

/// What the rules came to over some places.
#[derive(Clone, Default)]
pub struct Tally {
    pub faults: BTreeMap<(Rule, String), Fault>,
    /// The exceptions that were seen, and those that were needed, by where they are written.
    pub drawn: BTreeSet<(Rule, String)>,
    pub needed: BTreeSet<(Rule, String)>,
    /// How often each rule was held to something.
    pub held: BTreeMap<Rule, usize>,
}

/// The rules whose exceptions count for `rule` too.
fn beside(rule: Rule) -> Vec<Rule> {
    match rule {
        // What moves as a place opens may be written as either.
        Rule::Whole => seen::OPENS.to_vec(),
        // What may lie on something may do so in a window of any size.
        Rule::Fits => vec![Rule::Fits, Rule::Clear],
        rule => vec![rule],
    }
}

/// Where an exception is written, as every part of these tests names it.
fn written(may: &May) -> String {
    format!("{}:{}", may.file.replace('\\', "/"), may.line)
}

impl Tally {
    pub fn add(&mut self, rule: Rule, place: &str, own: Breaks) {
        let fault = self
            .faults
            .entry((rule, own.alike))
            .or_insert_with(|| Fault {
                place: place.to_owned(),
                what: own.what.clone(),
                times: 0,
            });
        if *place < *fault.place {
            (fault.place, fault.what) = (place.to_owned(), own.what);
        }
        fault.times += 1;
    }

    /// Holds `look` to `rule`, which `breaks` finds the parts that break it by.
    pub fn holds<'a>(
        &mut self,
        rule: Rule,
        place: &str,
        look: &'a Look,
        breaks: impl IntoIterator<Item = (&'a Part, Breaks)>,
    ) {
        *self.held.entry(rule).or_default() += 1;
        for part in &look.parts {
            for own in part.may.iter().filter(|own| own.rule == rule) {
                self.drawn.insert((rule, written(own)));
            }
        }
        for (part, own) in breaks {
            let may = beside(rule)
                .into_iter()
                .find_map(|rule| look.excepted(rule, part));
            match may {
                Some(may) => {
                    self.needed.insert((may.rule, written(&may)));
                }
                None => self.add(rule, place, own),
            }
        }
    }

    /// The same of what a film shows, where a part is known by its box alone in the frame `of` it.
    pub fn holds_frames(
        &mut self,
        rule: Rule,
        place: &str,
        frames: [&Drawn; 2],
        breaks: Vec<(gpui_kit::Bounds<gpui_kit::Pixels>, Breaks)>,
    ) {
        *self.held.entry(rule).or_default() += 1;
        let rules = beside(rule);
        for own in frames.iter().flat_map(|frame| &frame.excepts) {
            if rules.contains(&own.rule) {
                self.drawn.insert((own.rule, own.at.clone()));
            }
        }
        let mut left: Vec<(f32, Breaks)> = Vec::new();
        for (bounds, own) in breaks {
            let may = frames
                .iter()
                .find_map(|frame| frame.excepted(&rules, &bounds));
            match may {
                Some(may) => {
                    self.needed.insert((may.rule, may.at.clone()));
                }
                None => {
                    let size = bounds.size;
                    left.push((size.width.as_f32() * size.height.as_f32(), own));
                }
            }
        }
        // What one thing moves is one fault, known by the largest of it.
        left.sort_by(|one, other| other.0.total_cmp(&one.0));
        let mut left = left.into_iter().map(|(_, own)| own);
        if let Some(mut first) = left.next() {
            let count = left.len();
            for own in left.take(2) {
                let _ = write!(first.what, "; {}", own.what);
            }
            if count > 2 {
                let _ = write!(first.what, "; and {} more", count - 2);
            }
            self.add(rule, place, first);
        }
    }

    pub fn joins(&mut self, other: Self) {
        for (of, own) in other.faults {
            match self.faults.entry(of) {
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(own);
                }
                std::collections::btree_map::Entry::Occupied(mut entry) => {
                    let known = entry.get_mut();
                    known.times += own.times;
                    if own.place < known.place {
                        (known.place, known.what) = (own.place, own.what);
                    }
                }
            }
        }
        self.drawn.extend(other.drawn);
        self.needed.extend(other.needed);
        for (rule, times) in other.held {
            *self.held.entry(rule).or_default() += times;
        }
    }

    /// The faults of `rule`, as the one who made them reads it.
    fn told(&self, rule: Rule) -> Option<String> {
        let is_known = |alike: &str, fault: &Fault| {
            let ratio: f64 = fault
                .place
                .split(' ')
                .next()
                .and_then(|own| own.parse().ok())
                .unwrap_or(f64::MAX);
            let mut known = KNOWN.iter().filter(|own| own.rule == rule);
            known.any(|own| alike.starts_with(own.alike) && ratio >= own.least)
        };
        let tells = std::env::var_os("RULES_TOLD").is_some();
        let own = self
            .faults
            .iter()
            .filter(|((of, alike), fault)| *of == rule && (tells || !is_known(alike, fault)));
        let own: Vec<(&str, &Fault)> = own.map(|((_, alike), fault)| (&**alike, fault)).collect();
        if own.is_empty() {
            return None;
        }
        let mut told = format!(
            "\"{}\" does not hold, in {} ways:\n",
            rule.name(),
            own.len()
        );
        for (alike, Fault { place, what, times }) in &own {
            let more = match times {
                1 => String::new(),
                times => format!(" (and at {} more)", times - 1),
            };
            let _ = writeln!(told, "  at {place}{more}: {what}");
            if tells {
                let _ = writeln!(told, "    known as {alike:?}");
                let mut known = KNOWN.iter().filter(|own| own.rule == rule);
                if let Some(own) = known.find(|own| alike.starts_with(own.alike)) {
                    let _ = writeln!(told, "    waits: {}", own.what);
                }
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

    /// Fails where something breaks `rule`.
    #[track_caller]
    fn keeps(&self, rule: Rule) {
        self.keeps_with(rule, BTreeSet::new);
    }

    /// The same, where some of its exceptions are `needed` elsewhere.
    #[track_caller]
    fn keeps_with(&self, rule: Rule, needed: impl FnOnce() -> BTreeSet<(Rule, String)>) {
        if let Some(told) = self.told(rule) {
            panic!("{told}");
        }
        assert!(
            self.held.get(&rule).is_some_and(|times| *times > 0),
            "nothing was held to it"
        );
        // Who asks for some places alone may not come to where one is needed, or to what is known.
        if std::env::var_os("RULES_AT").is_some() {
            return;
        }
        let is_seen = |own: &&Known| {
            self.faults
                .keys()
                .any(|(of, alike)| *of == rule && alike.starts_with(own.alike))
        };
        let mended = KNOWN.iter().filter(|own| own.rule == rule && !is_seen(own));
        let mended: Vec<&str> = mended.map(|own| own.alike).collect();
        assert!(
            mended.is_empty(),
            "Nobody sees these faults any more. Take them out of rules/known.rs: {mended:?}"
        );
        let unneeded = self
            .drawn
            .difference(&self.needed)
            .filter(|(of, _)| *of == rule);
        let mut unneeded: Vec<&(Rule, String)> = unneeded.collect();
        if !unneeded.is_empty() {
            let needed = needed();
            unneeded.retain(|own| !needed.contains(own));
        }
        let unneeded: Vec<&str> = unneeded.into_iter().map(|(_, at)| &**at).collect();
        assert!(
            unneeded.is_empty(),
            "\"{}\" holds without these exceptions, which can go: {unneeded:?}",
            rule.name()
        );
    }
}

/// A dialog, a menu or a thing in the side panel nothing of the tour opens would be held to no rule.
#[test]
fn everything_the_app_opens_is_reached() {
    let tour = tour::whole();
    let unreached: Vec<String> = tour
        .unreached()
        .map(|(place, why)| format!("  {place}: {why}"))
        .collect();
    assert!(
        unreached.is_empty(),
        "The tour does not come to these places:\n{}",
        unreached.join("\n")
    );
    let opened = &tour.opened;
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

/// An exception on something nobody comes to is held to nothing, so nobody would know when it is needed no more.
#[test]
fn every_exception_is_come_to() {
    // Shows while an account is read for the first time, which `../shell_tests/swaps.rs` comes to.
    const ELSEWHERE: &str = "src/usage/page/limits.rs:";
    if std::env::var_os("RULES_AT").is_some() {
        return;
    }
    let mut seen = tour::whole().excepted.clone();
    // Some come in a small window alone, or with news.
    seen.extend(
        tour::sizes()
            .drawn
            .iter()
            .chain(&stays::tally().drawn)
            .map(|(_, at)| at.clone()),
    );
    let unseen = reached::exceptions()
        .into_iter()
        .filter(|own| !seen.contains(own) && !own.starts_with(ELSEWHERE));
    let unseen: Vec<String> = unseen.collect();
    assert!(
        unseen.is_empty(),
        "The tour comes to no element that has these exceptions: {unseen:?}"
    );
}

#[test]
fn nothing_covers_or_spills() {
    // Some lie on others in a small window alone.
    tour::whole()
        .tally
        .keeps_with(Rule::Clear, || tour::sizes().needed.clone());
}

#[test]
fn everything_fits_every_size_and_number() {
    tour::sizes().keeps(Rule::Fits);
}

#[test]
fn icons_explain_themselves() {
    tour::whole().tally.keeps(Rule::Named);
}

#[test]
fn text_is_easy_to_read_in_every_theme() {
    tour::themes().keeps(Rule::Reads);
}

#[test]
fn what_stands_side_by_side_is_lined_up() {
    tour::whole().tally.keeps(Rule::Lined);
}

#[test]
fn there_is_always_a_way_out() {
    tour::whole().tally.keeps(Rule::Closes);
}

#[test]
fn every_press_answers_at_once() {
    tour::whole().tally.keeps(Rule::Answers);
}

#[test]
fn a_place_opens_whole() {
    tour::whole().tally.keeps(Rule::Whole);
}

#[test]
fn a_place_is_found_as_it_was_left() {
    tour::whole().tally.keeps(Rule::Found);
}

#[test]
fn everything_else_stays_where_it_is() {
    stays::tally().keeps(Rule::Stays);
}
