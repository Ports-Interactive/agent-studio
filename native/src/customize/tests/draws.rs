//! Every choice changes what the window draws: each of its values is put over the design's sample world, where
//! what it is about shows, and the window drawn before and after.
use super::*;
use crate::customize::{
    bars::{called, missing},
    choices::{COLORS, Choice, Kind, LETTERS, PARTS, SHAPE},
};
use crate::{
    look::{
        Mode,
        arranged::{Arranged, at},
        vars,
    },
    shell_tests::workspace,
    testing::drawn,
};

/// Where what a choice is about shows.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Where {
    /// A chat whose reply runs, its side panel beside it.
    Running,
    /// The list of what is done with.
    History,
    Now,
}

/// Where `path` shows, and what has to be chosen for that beside it.
fn shows(path: &str) -> (Where, &'static [(&'static str, &'static str)]) {
    match path {
        "side.past" => (Where::History, &[]),
        "now.kind" | "now.computer" | "now.accounts" | "now.feed" => (Where::Now, &[]),
        // What runs is told in one line or with a look inside where its steps are not all to read.
        "chat.live" => (Where::Running, &[("chat.work", "steps")]),
        _ => (Where::Running, &[]),
    }
}

/// What shows no other way in a picture that stands still, and the test that holds it.
const MOVES: [&str; 2] = [
    // sidebar::tests::motion: a message travels from row to row, or does not.
    "row.wire",
    // customize::tests::does: `Off` is the wish for no motion, which every part goes by.
    "motion",
];

struct World<'a> {
    cx: &'a mut VisualTestContext,
}

impl World<'_> {
    fn go(&mut self, to: Where) {
        self.cx.update(|_, cx| {
            let nav = cx.model().nav.clone();
            let place = match to {
                Where::Now => Place::Now,
                _ => Place::Chat(tide()),
            };
            nav.update(cx, |nav, cx| nav.go(place, cx));
            let list = if to == Where::History {
                look::arranged::List::History
            } else {
                look::arranged::List::Chats
            };
            sidebar::show_list(list, cx);
        });
        settle(self.cx);
    }

    fn arrange(&mut self, own: &Arranged) -> Vec<String> {
        let own = own.clone();
        self.cx.update(|window, cx| {
            look::change(cx, |now| *now = own);
            window.refresh();
        });
        drawn(self.cx)
    }
}

/// The chat of the sample world that works.
fn tide() -> gpui_kit::SharedString {
    let world = workspace("world");
    world["names"]["tide"].as_str().unwrap().to_owned().into()
}

fn list(own: &Arranged, path: &str) -> Vec<String> {
    let value = own.value();
    let list = at(&value, path)
        .and_then(|list| list.as_array().cloned())
        .unwrap_or_default();
    list.iter()
        .map(|one| one.as_str().unwrap().to_owned())
        .collect()
}

/// Every value `choice` can be given but the one it has, by what it is called.
fn values(choice: &Choice, own: &Arranged) -> Vec<(String, Arranged)> {
    let value = own.value();
    let now = at(&value, choice.path).cloned().unwrap_or_default();
    let with = |to: Value| own.with(choice.path, to);
    match choice.kind {
        Kind::Pick { values, .. } => {
            let others = values.iter().filter(|(to, _)| !to.is(&now));
            others
                .map(|(to, name)| (name.to_string(), with(to.value())))
                .collect()
        }
        Kind::Slide { range, .. } => {
            let ends = range[..2].iter().filter(|end| now.as_f64() != Some(**end));
            ends.map(|end| (end.to_string(), with(json!(end))))
                .collect()
        }
        Kind::Flag => vec![("turned".into(), with(json!(now != json!(true))))],
        Kind::Pieces(bar) => {
            let has = list(own, choice.path);
            let without = has.iter().map(|id| {
                let rest: Vec<&String> = has.iter().filter(|own| *own != id).collect();
                (format!("without {id}"), with(json!(rest)))
            });
            let more = missing(bar, own).into_iter().map(|id| {
                let mut all = has.clone();
                all.insert(0, id.to_owned());
                (format!("with {id}, {}", called(id).0), with(json!(all)))
            });
            without.chain(more).collect()
        }
        Kind::Order(_) => {
            let has = list(own, choice.path);
            let turned: Vec<&String> = has.iter().rev().collect();
            let mut all = vec![("turned round".to_owned(), with(json!(turned)))];
            for id in &has {
                let rest: Vec<&String> = has.iter().filter(|own| *own != id).collect();
                all.push((format!("without {id}"), with(json!(rest))));
            }
            all
        }
        Kind::Letters(_) => vec![("Source Serif".into(), with(json!("Source Serif 4")))],
        Kind::Contrast | Kind::Themes | Kind::Wells | Kind::MoreColors | Kind::ThemeActs => {
            Vec::new()
        }
    }
}

#[gpui_kit::test]
fn every_choice_changes_what_the_window_draws(cx: &mut TestAppContext) {
    let (_, cx) = open(workspace("world"), Place::Chat(tide()), cx);
    cx.simulate_resize(size(px(1700.), px(1100.)));
    settle(cx);
    let mut world = World { cx };
    let first = Arranged::default();
    // What draws nothing else is told apart.
    world.go(Where::Running);
    world.arrange(&first);
    let is = world.arrange(&first);
    assert_eq!(world.arrange(&first.with("do.ask", json!(false))), is);
    let mut nothing: Vec<String> = Vec::new();
    let parts = PARTS
        .iter()
        .flat_map(|part| part.options.iter().map(move |own| (part.name, own)));
    let whole = COLORS
        .iter()
        .chain(&LETTERS)
        .chain(&SHAPE)
        .map(|own| ("All of it", own));
    let mut before: Option<(Where, Arranged, Vec<String>)> = None;
    for (of, choice) in parts.chain(whole) {
        if MOVES.contains(&choice.path) {
            continue;
        }
        let (at, also) = shows(choice.path);
        let mut own = first.clone();
        for (path, to) in also {
            own = own.with(path, json!(to));
        }
        let known = before
            .take()
            .filter(|known| (known.0, &known.1) == (at, &own));
        let (_, own, is) = known.unwrap_or_else(|| {
            world.go(at);
            world.arrange(&own);
            let is = world.arrange(&own);
            assert_eq!(world.arrange(&own), is, "{at:?} is drawn alike twice");
            (at, own, is)
        });
        for (name, to) in values(choice, &own) {
            // The tests' letters are all alike: a name of others reaches what the sheets draw with.
            let letters = matches!(choice.kind, Kind::Letters(_));
            let changes = match letters {
                true => vars::values(&to, Mode::Dark, &[]) != vars::values(&own, Mode::Dark, &[]),
                false => world.arrange(&to) != is,
            };
            if !changes {
                nothing.push(format!("{of}, {} ({}): {name}", choice.name, choice.path));
            }
        }
        world.arrange(&own);
        before = Some((at, own, is));
    }
    assert!(
        nothing.is_empty(),
        "these change nothing:\n{}",
        nothing.join("\n")
    );
}
