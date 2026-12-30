//! What changes from one frame to another: a place opens whole, is found again as it was left, and is there again as what
//! lay over it closes.
use super::{
    Breaks,
    seen::{Drawn, is_pointed, is_time, told},
    tour::plain,
};
use gpui_kit::{Bounds, Pixels, px};
use std::collections::BTreeMap;

/// What comes and goes for the sake of whoever drives the window: what the pointer rests on is told, and the control with
/// the keyboard has a ring.
fn is_ours(name: &str) -> bool {
    // How long a reply takes makes room for itself beside its line.
    let ours = ["focus on ", "strip/line"];
    is_pointed(name) || ours.iter().any(|own| name.starts_with(own))
}

fn is_near(one: &Bounds<Pixels>, other: &Bounds<Pixels>) -> bool {
    let near = |one: Pixels, other: Pixels| (one - other).abs() <= px(0.5);
    near(one.left(), other.left())
        && near(one.top(), other.top())
        && near(one.right(), other.right())
        && near(one.bottom(), other.bottom())
}

/// The name a part has, without the number that tells it from others of that name.
fn named(name: &str) -> &str {
    let is_number = |own: &str| own.bytes().all(|own| own.is_ascii_digit());
    let own = match name.rsplit_once(' ') {
        Some((name, number)) if is_number(number) => name,
        _ => name,
    };
    // So does that of what it stands for.
    match own.rsplit_once('-') {
        Some((own, number)) if number.len() > 6 && is_number(number) && !own.contains('-') => own,
        _ => own,
    }
}

/// Whether `is` writes something `was` does not, or writes it once more, or tells of what the pointer is on.
pub fn says_more(was: &Drawn, is: &Drawn) -> bool {
    if is.named.keys().any(|name| is_pointed(name)) {
        return true;
    }
    let times = |of: &Drawn, text: &str| of.texts.iter().filter(|(own, _)| own == text).count();
    is.texts
        .iter()
        .any(|(text, _)| times(is, text) > times(was, text))
}

/// What of what is there before and after begins elsewhere: one that has more room or less has not moved.
pub fn moves(was: &Drawn, is: &Drawn) -> Vec<(Bounds<Pixels>, Breaks)> {
    let near = |one: Pixels, other: Pixels| (one - other).abs() <= px(0.5);
    let found = all(was, is).into_iter().filter_map(|own| {
        let (from, to) = (own.was?, own.is?);
        let stays = near(from.left(), to.left()) && near(from.top(), to.top());
        (!stays).then_some((to, own.breaks))
    });
    found.collect()
}

/// What shows in a frame, by what it is called: its named parts, and its texts, those of a time as one.
type Shows = BTreeMap<String, Vec<Bounds<Pixels>>>;

fn parts(frame: &Drawn) -> Shows {
    let mut all = Shows::new();
    for (name, at) in frame.named.iter().filter(|(name, _)| !is_ours(name)) {
        // The number tells it from others of its name, and is another once its page is made anew.
        all.entry(named(name).to_owned()).or_default().push(*at);
    }
    all
}

fn texts(frame: &Drawn, is_hint: &dyn Fn(&Bounds<Pixels>) -> bool) -> Shows {
    let mut all = Shows::new();
    for (text, at) in &frame.texts {
        if !is_hint(at) {
            let text = if is_time(text) { A_TIME } else { text };
            all.entry(text.to_owned()).or_default().push(*at);
        }
    }
    all
}

const A_TIME: &str = "a time";

/// Everything that lies elsewhere in `is` than in `was`, comes or goes, by where it lay last.
pub fn changes(was: &Drawn, is: &Drawn) -> Vec<(Bounds<Pixels>, Breaks)> {
    let found = all(was, is).into_iter();
    found
        .map(|own| (own.is.or(own.was).unwrap_or_default(), own.breaks))
        .collect()
}

/// One thing that is not where it was.
struct Change {
    was: Option<Bounds<Pixels>>,
    is: Option<Bounds<Pixels>>,
    breaks: Breaks,
}

fn all(was: &Drawn, is: &Drawn) -> Vec<Change> {
    let hints = |frame: &Drawn| -> Vec<Bounds<Pixels>> {
        let own = frame.named.iter().filter(|(name, _)| is_pointed(name));
        own.map(|(_, at)| *at).collect()
    };
    let hints = [hints(was), hints(is)].concat();
    let is_hint = |at: &Bounds<Pixels>| hints.iter().any(|own| own.contains(&at.center()));
    let mut found = between(parts(was), parts(is), "");
    found.extend(between(texts(was, &is_hint), texts(is, &is_hint), "\""));
    found
}

fn between(before: Shows, mut now: Shows, quote: &str) -> Vec<Change> {
    let mut found = Vec::new();
    let mut add = |was: Option<Bounds<Pixels>>, is: Option<Bounds<Pixels>>, name: &str| {
        let what = match (&was, &is) {
            (Some(was), Some(is)) => format!(" was {}, and is {}", told(was), told(is)),
            (Some(was), None) => format!(", {}, is gone", told(was)),
            (None, Some(is)) => format!(" comes, {}", told(is)),
            (None, None) => return,
        };
        let short: String = name.chars().take(60).collect();
        let what = format!("{quote}{short}{quote}{what}");
        found.push(Change {
            was,
            is,
            breaks: Breaks {
                alike: plain(name),
                what,
            },
        });
    };
    for (name, places) in before {
        let mut here = now.remove(&name).unwrap_or_default();
        // How wide a time is goes with it.
        let same = |own: &Bounds<Pixels>, was: &Bounds<Pixels>| {
            is_near(own, was) || name == A_TIME && (own.top() - was.top()).abs() <= px(0.5)
        };
        let mut gone = Vec::new();
        for was in places {
            match here.iter().position(|own| same(own, &was)) {
                Some(at) => drop(here.swap_remove(at)),
                None => gone.push(was),
            }
        }
        let mut here = here.into_iter();
        for was in gone {
            add(Some(was), here.next(), &name);
        }
        for own in here {
            add(None, Some(own), &name);
        }
    }
    for (name, places) in now {
        for own in places {
            add(None, Some(own), &name);
        }
    }
    found
}
