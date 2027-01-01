//! What changes from one frame to another: a place opens whole, is found again as it was left, and is there again as what
//! lay over it closes. The same thing in two frames is found by the element it is and by what is in it, so that two of
//! one name that change places are seen to.
use super::{
    Breaks,
    seen::{Drawn, Thing, What, is_pointed, is_time, told},
    tour::plain,
};
use agent_studio_markup::rules::Rule;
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

/// The key a part has, without the number of what it stands for.
fn named(key: &str) -> &str {
    let is_number = |own: &str| own.bytes().all(|own| own.is_ascii_digit());
    match key.rsplit_once('-') {
        Some((own, number)) if number.len() > 6 && is_number(number) && !own.contains('-') => own,
        _ => key,
    }
}

/// Whether `is` writes something `was` does not, or writes it once more, or tells of what the pointer is on.
pub fn says_more(was: &Drawn, is: &Drawn) -> bool {
    if is.named().any(|(name, _)| is_pointed(name)) {
        return true;
    }
    let mut left: BTreeMap<&str, usize> = BTreeMap::new();
    let texts = |of: &Drawn| -> Vec<String> {
        let texts = of.things.iter().filter_map(|own| match &own.what {
            What::Text(text) => Some(text.clone()),
            _ => None,
        });
        texts.collect()
    };
    let (was, is) = (texts(was), texts(is));
    for text in &was {
        *left.entry(text).or_default() += 1;
    }
    is.iter().any(|text| match left.get_mut(&**text) {
        Some(count) if *count > 0 => {
            *count -= 1;
            false
        }
        _ => true,
    })
}

/// Something that is not where it was, or not there.
pub struct Moved {
    pub was: Option<Bounds<Pixels>>,
    pub is: Option<Bounds<Pixels>>,
    /// The exceptions it has, by itself and by what it is in.
    pub may: Vec<(Rule, String)>,
    /// What it is in, from the inside out, by the keys.
    pub within: Vec<String>,
    /// It is in something that does what it says as it is pressed.
    pub is_pressed: bool,
    pub breaks: Breaks,
}

impl Moved {
    /// Whether it went down by `way`, and not across: with an edge or its middle, as it may have more room by then, or less.
    pub fn goes_along(&self, way: f32) -> bool {
        let (Some(was), Some(is)) = (self.was, self.is) else {
            return false;
        };
        let along = |was: Pixels, is: Pixels| ((is - was).as_f32() - way).abs() <= 0.5;
        went(&was, &is)[0].abs() <= 0.5
            && (along(was.top(), is.top())
                || along(was.bottom(), is.bottom())
                || along(was.center().y, is.center().y))
    }

    /// How far it went, across and down, where it was there before.
    pub fn by(&self) -> Option<[f32; 2]> {
        Some(went(&self.was?, &self.is?))
    }
}

/// How far `is` lies from `was`, across and down. One that grows or gets smaller and keeps an edge or its middle where it
/// was has not gone anywhere.
fn went(was: &Bounds<Pixels>, is: &Bounds<Pixels>) -> [f32; 2] {
    let least = |by: [Pixels; 3]| {
        let mut by = by.map(Pixels::as_f32);
        by.sort_by(|one, other| one.abs().total_cmp(&other.abs()));
        by[0]
    };
    let (middle, own) = (was.center(), is.center());
    [
        least([
            is.left() - was.left(),
            is.right() - was.right(),
            own.x - middle.x,
        ]),
        least([
            is.top() - was.top(),
            is.bottom() - was.bottom(),
            own.y - middle.y,
        ]),
    ]
}

/// What of what is there before and after lies elsewhere: one that has more room or less has not moved.
pub fn moves(was: &Drawn, is: &Drawn) -> Vec<Moved> {
    let mut found = changes(was, is);
    found.retain(|own| {
        own.by()
            .is_some_and(|by| by.iter().any(|by| by.abs() > 0.5))
    });
    found
}

const A_TIME: &str = "a time";
const AN_ICON: &str = "an icon";
/// Stands between what something is called and what else tells it from others.
const APART: char = '\u{0}';

/// What shows in a frame, by what it is called, where each is among its things.
type Shows = BTreeMap<String, Vec<usize>>;

fn shows(frame: &Drawn, is_hint: &dyn Fn(&Bounds<Pixels>) -> bool) -> Shows {
    let mut all = Shows::new();
    for (at, thing) in frame.things.iter().enumerate() {
        let name = match &thing.what {
            What::Part(key) if key.is_empty() || is_ours(key) => continue,
            What::Part(key) => named(key).to_owned(),
            What::Drawing(_) | What::Text(_) if is_hint(&thing.at) => continue,
            What::Drawing(which) => format!("{AN_ICON}{APART}{which}"),
            What::Text(text) if is_time(text) => A_TIME.to_owned(),
            What::Text(text) => format!("\"{text}\""),
        };
        all.entry(name).or_default().push(at);
    }
    all
}

/// Everything that lies elsewhere in `is` than in `was`, comes or goes.
pub fn changes(was: &Drawn, is: &Drawn) -> Vec<Moved> {
    let hints = |frame: &Drawn| -> Vec<Bounds<Pixels>> {
        let own = frame.named().filter(|(name, _)| is_pointed(name));
        own.map(|(_, thing)| thing.at).collect()
    };
    let hints = [hints(was), hints(is)].concat();
    let is_hint = |at: &Bounds<Pixels>| hints.iter().any(|own| own.contains(&at.center()));
    let (before, mut now) = (shows(was, &is_hint), shows(is, &is_hint));
    let mut found = Vec::new();
    for (name, places) in before {
        let here = now.remove(&name).unwrap_or_default();
        between([was, is], &name, places, here, &mut found);
    }
    for (name, here) in now {
        between([was, is], &name, Vec::new(), here, &mut found);
    }
    found
}

/// Whether a text, as it is told of, is a value: it counts or measures something, or says that it is on its way.
fn is_value(alike: &str) -> bool {
    alike == A_TIME || alike.contains('#') || alike.trim_end_matches('"').ends_with('…')
}

/// `all` that changed as a place opened, but for a text that comes on the line of another in the same part: its last known
/// value, or that it is on its way, stood there until then. What a button says is what a press of it does: that is another
/// button by then, unless it is a value as well.
pub fn refreshed(all: Vec<Moved>) -> Vec<Moved> {
    let is_text = |own: &Moved| own.breaks.alike.starts_with('"') || own.breaks.alike == A_TIME;
    let takes_its_place = |one: &Moved, other: &Moved| {
        let (Some(was), Some(is)) = (one.was.or(one.is), other.was.or(other.is)) else {
            return false;
        };
        let is_near = |one: Pixels, other: Pixels| (one - other).abs() <= px(0.5);
        let comes_as_it_goes =
            one.was.is_some() == other.is.is_some() && one.is.is_some() == other.was.is_some();
        let on_its_line = is_near(was.top(), is.top()) && is_near(was.bottom(), is.bottom());
        let at_its_edge = is_near(was.left(), is.left())
            || is_near(was.right(), is.right())
            || is_near(was.center().x, is.center().x);
        let says_the_same = !one.is_pressed && !other.is_pressed
            || is_value(&one.breaks.alike) && is_value(&other.breaks.alike);
        let in_its_place = comes_as_it_goes && on_its_line && at_its_edge;
        one.within == other.within && says_the_same && in_its_place
    };
    let is_only_new = |own: &Moved| own.was.is_some() != own.is.is_some() && is_text(own);
    let is_refreshed = |own: &Moved| {
        is_only_new(own)
            && (all.iter().filter(|other| is_only_new(other)))
                .any(|other| takes_its_place(own, other))
    };
    let stays: Vec<bool> = all.iter().map(|own| !is_refreshed(own)).collect();
    let mut stays = stays.into_iter();
    let mut all = all;
    all.retain(|_| stays.next().unwrap_or(true));
    all
}

/// Finds what became of each of one name.
fn between(
    [was, is]: [&Drawn; 2],
    name: &str,
    mut before: Vec<usize>,
    mut now: Vec<usize>,
    found: &mut Vec<Moved>,
) {
    let name = name.split(APART).next().unwrap_or_default();
    let is_a_time = name == A_TIME;
    // How wide a time is goes with it.
    let same_place = |one: &Thing, other: &Thing| {
        is_near(&one.at, &other.at) || is_a_time && (one.at.top() - other.at.top()).abs() <= px(0.5)
    };
    let same_part = |one: &Thing, other: &Thing| one.path != 0 && one.path == other.path;
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    let mut takes =
        |is_one: &dyn Fn(usize, usize) -> bool, before: &mut Vec<usize>, now: &mut Vec<usize>| {
            before.retain(
                |one| match now.iter().position(|other| is_one(*one, *other)) {
                    Some(at) => {
                        pairs.push((*one, now.remove(at)));
                        false
                    }
                    None => true,
                },
            );
        };
    let of = |one: usize, other: usize| (&was.things[one], &is.things[other]);
    // A word, a time and an icon have no name of their own: one that is in another part by now is another.
    let is_named = !name.starts_with('"') && ![A_TIME, AN_ICON].contains(&name);
    let at_home = |one: usize, other: usize| is_named || was.home(one) == is.home(other);
    let stays = |one: usize, other: usize| {
        let (one, other) = of(one, other);
        same_place(one, other) && (same_part(one, other) || one.path == 0 && other.path == 0)
    };
    takes(&stays, &mut before, &mut now);
    if !before.is_empty() && !now.is_empty() {
        // What is in each tells two apart that are other elements since, as those of a page that was made anew are.
        let held = |frame: &Drawn, all: &[usize]| -> BTreeMap<usize, Vec<(What, i64, i64)>> {
            all.iter().map(|at| (*at, frame.holds(*at))).collect()
        };
        let (own, others) = (held(was, &before), held(is, &now));
        let alike = |one: usize, other: usize| own[&one] == others[&other];
        let is_there = |one: usize, other: usize| {
            let (a, b) = of(one, other);
            same_place(a, b) && alike(one, other)
        };
        takes(&is_there, &mut before, &mut now);
        takes(
            &|one, other| same_part(of(one, other).0, of(one, other).1),
            &mut before,
            &mut now,
        );
        // Of those the nearest first.
        let far = |one: usize, other: usize| {
            let (a, b) = of(one, other);
            let by = b.at.origin - a.at.origin;
            by.x.as_f32().abs() + by.y.as_f32().abs()
        };
        for asks_alike in [true, false] {
            if !asks_alike {
                takes(
                    &|one, other| same_place(of(one, other).0, of(one, other).1),
                    &mut before,
                    &mut now,
                );
            }
            let mut near: Vec<(f32, usize, usize)> = Vec::new();
            for one in &before {
                let own = now
                    .iter()
                    .filter(|other| at_home(*one, **other))
                    .filter(|other| !asks_alike || alike(*one, **other));
                near.extend(own.map(|other| (far(*one, *other), *one, *other)));
            }
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, one, other) in near {
                takes(&|a, b| (a, b) == (one, other), &mut before, &mut now);
            }
        }
    }
    let mut add = |one: Option<usize>, other: Option<usize>| {
        let (from, to) = (
            one.map(|at| was.things[at].at),
            other.map(|at| is.things[at].at),
        );
        let (says, by) = match (&from, &to) {
            (Some(from), Some(to)) => {
                let by = went(from, to)
                    .into_iter()
                    .fold(0_f32, |most, by| most.max(by.abs()));
                (format!("was {}, and is {}", told(from), told(to)), by)
            }
            (Some(from), None) => (format!("{}, is gone", told(from)), 0.),
            (None, Some(to)) => (format!("comes, {}", told(to)), 0.),
            (None, None) => return,
        };
        let short: String = name.chars().take(60).collect();
        let mut may = one.map(|at| was.may(at)).unwrap_or_default();
        may.extend(other.map(|at| is.may(at)).unwrap_or_default());
        let within = match (one, other) {
            (_, Some(at)) => is.within(at),
            (Some(at), None) => was.within(at),
            (None, None) => Vec::new(),
        };
        let is_pressed =
            one.is_some_and(|at| was.is_pressed(at)) || other.is_some_and(|at| is.is_pressed(at));
        found.push(Moved {
            was: from,
            is: to,
            may,
            within,
            is_pressed,
            breaks: Breaks {
                alike: plain(name),
                what: format!("{short} {says}"),
                by: f64::from(by),
            },
        });
    };
    for (one, other) in &pairs {
        let (a, b) = of(*one, *other);
        if !same_place(a, b) {
            add(Some(*one), Some(*other));
        }
    }
    before.into_iter().for_each(|one| add(Some(one), None));
    now.into_iter().for_each(|other| add(None, Some(other)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{bounds, point, size};

    fn thing(what: What, path: u64, [x, y]: [f32; 2], around: Option<usize>) -> Thing {
        Thing {
            what,
            path,
            at: bounds(point(px(x), px(y)), size(px(40.), px(20.))),
            around,
            presses: false,
            may: Vec::new(),
        }
    }

    fn frame(things: Vec<Thing>) -> Drawn {
        let mut own = Drawn::default();
        own.things = things;
        own
    }

    fn opens(word: &str, path: u64, at: [f32; 2], from: usize) -> [Thing; 2] {
        [
            thing(What::Part("open".into()), path, at, None),
            thing(What::Text(word.into()), 0, at, Some(from)),
        ]
    }

    /// How far each went that is not where it was, by what it is called.
    fn went(was: Vec<Thing>, is: Vec<Thing>) -> Vec<(String, Option<[f32; 2]>)> {
        let all = changes(&frame(was), &frame(is));
        let all = all.iter().map(|own| (own.breaks.alike.clone(), own.by()));
        all.collect()
    }

    #[test]
    fn an_icon_is_a_part_like_any_other() {
        let icon = |x: f32| vec![thing(What::Drawing("a bell".into()), 7, [x, 0.], None)];
        assert_eq!(went(icon(0.), icon(0.)), []);
        assert_eq!(
            went(icon(0.), icon(100.)),
            [("an icon".into(), Some([100., 0.]))]
        );
    }

    /// It is anchored at its other edge, or at its middle.
    #[test]
    fn what_grows_where_it_is_has_not_moved() {
        let one = |left: f32, width: f32| {
            let mut own = thing(What::Part("news".into()), 1, [left, 0.], None);
            own.at.size.width = px(width);
            frame(vec![own])
        };
        assert!(moves(&one(100., 40.), &one(60., 80.)).is_empty());
        assert!(moves(&one(100., 40.), &one(80., 80.)).is_empty());
        assert_eq!(moves(&one(100., 40.), &one(90., 80.)).len(), 1);
    }

    /// The same word in two parts is two words.
    #[test]
    fn a_word_that_goes_from_one_part_and_comes_to_another_has_not_moved() {
        let card = |key: &str, x: f32| {
            let part = thing(What::Part(key.into()), 0, [x, 0.], None);
            frame(vec![
                part,
                thing(What::Text("Porto Novo".into()), 0, [x, 0.], Some(0)),
            ])
        };
        assert!(moves(&card("a file", 0.), &card("a table", 90.)).is_empty());
        assert_eq!(moves(&card("a file", 0.), &card("a file", 90.)).len(), 2);
    }

    #[test]
    fn two_of_one_name_that_change_places_are_seen_to() {
        let pair = |one: u64, other: u64, places: [f32; 2]| {
            let one = opens("One", one, [places[0], 0.], 0);
            [one, opens("Two", other, [places[1], 0.], 2)].concat()
        };
        // As the same elements, and as those of a page that was made anew.
        for paths in [[1, 2], [3, 4]] {
            let moved = went(pair(1, 2, [0., 100.]), pair(paths[0], paths[1], [100., 0.]));
            let parts = moved.iter().filter(|(name, _)| name == "open");
            let by: Vec<_> = parts.map(|(_, by)| by.unwrap()[0]).collect();
            assert_eq!(by, [100., -100.], "{moved:?}");
        }
        assert_eq!(went(pair(1, 2, [0., 100.]), pair(3, 4, [0., 100.])), []);
    }

    /// One whose words are others by now is where it was.
    #[test]
    fn another_word_moves_nothing() {
        let says = |one: &str, other: &str| {
            [opens(one, 1, [0., 0.], 0), opens(other, 2, [0., 40.], 2)].concat()
        };
        let moved = went(says("0", "1"), says("1", "2"));
        assert!(moved.iter().all(|(name, _)| name != "open"), "{moved:?}");
    }

    #[test]
    fn an_exception_goes_by_its_element_and_not_by_its_place() {
        let may = |mut thing: Thing| {
            thing.may = vec![(Rule::Stays, "a.rs:1".into())];
            thing
        };
        let around = |x: f32| {
            let mut own = may(thing(What::Part("box".into()), 1, [0., 0.], None));
            own.at.size.width = px(400.);
            let word = |word: &str, around| thing(What::Text(word.into()), 0, [x, 0.], around);
            // One word is in the box, and the other only lies there.
            frame(vec![own, word("in it", Some(0)), word("over it", None)])
        };
        let moved = changes(&around(0.), &around(50.));
        let excused: Vec<(&str, bool)> = moved
            .iter()
            .map(|own| (&*own.breaks.alike, !own.may.is_empty()))
            .collect();
        assert_eq!(excused, [("\"in it\"", true), ("\"over it\"", false)]);
    }

    /// One without a key that lies over another is not what that is in.
    #[test]
    fn an_exception_is_not_of_what_lies_beneath() {
        let pair = |x: f32| {
            let mut over = thing(What::Part(String::new()), 1, [x, 0.], None);
            over.at.size.width = px(90.);
            over.may = vec![(Rule::Stays, "a.rs:1".into())];
            frame(vec![
                over,
                thing(What::Part("save".into()), 2, [x, 0.], None),
            ])
        };
        let moved = changes(&pair(0.), &pair(70.));
        assert!(matches!(&moved[..], [own] if own.may.is_empty()));
    }

    /// A value that was known before is another by now, and a button that does something else is another one.
    #[test]
    fn only_a_value_is_refreshed_in_a_button() {
        let found = |was: &str, is: &str, presses: bool| {
            let says = |word: &str| {
                let [mut button, word] = opens(word, 1, [100., 80.], 0);
                button.presses = presses;
                frame(vec![button, word])
            };
            refreshed(changes(&says(was), &says(is))).len()
        };
        assert_eq!(found("Cancel", "Delete", true), 2);
        assert_eq!(found("12% left", "9% left", true), 0);
        assert_eq!(found("Reads…", "9% left", true), 0);
        assert_eq!(found("main", "develop", false), 0);
    }
}
