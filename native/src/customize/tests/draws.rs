//! Every choice changes what the window draws: each of its values is put over the design's sample world, where
//! what it is about shows, and the window drawn before and after.
use super::*;
use crate::customize::{
    bars::{all_of, called},
    choices::{COLORS, Choice, Kind, LETTERS, PARTS, SHAPE},
    parts::Of,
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
use std::time::Duration;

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

    /// Goes to another chat, so that the one it was in is made anew.
    fn another(&mut self) {
        let world = workspace("world");
        let other = world["names"]["map"].as_str().unwrap().to_owned();
        self.cx.update(|_, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(Place::Chat(other.into()), cx));
        });
        settle(self.cx);
    }

    /// What a reply does now stands at the end of its chat, where the view glides.
    fn see_end(&mut self) {
        self.cx.update(|_, cx| crate::chat::show_end(&tide(), cx));
        for _ in 0..8 {
            self.cx.executor().advance_clock(Duration::from_millis(50));
            drawn(self.cx);
        }
    }

    fn arrange(&mut self, own: &Arranged) -> Vec<String> {
        let own = own.clone();
        self.cx.update(|window, cx| {
            look::change(cx, |now| *now = own);
            window.refresh();
        });
        drawn(self.cx).into_iter().map(untiled).collect()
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

/// A line of a drawing without the number of the tile its picture lies in: the prints of the models are made
/// anew with every change of the look, whatever that is.
fn untiled(line: String) -> String {
    let tile = line
        .find("tile: AtlasTile {")
        .filter(|_| line.contains("Polychrome"));
    let Some((from, to)) = tile.and_then(|from| Some((from, line.find("padding: 0, bounds")?)))
    else {
        return line;
    };
    format!("{}{}", &line[..from], &line[to..])
}

/// The texts of the chat in a drawing from the last to the first, each with how far to the right it stands
/// and its size.
fn texts(drawn: &[String]) -> Vec<String> {
    let mut texts: Vec<(f64, String)> = Vec::new();
    for line in drawn.iter().filter(|line| line.starts_with('"')) {
        let Some((from, rest)) = line.split_once("y: ") else {
            continue;
        };
        let before = |text: &str| text.split_once("px").unwrap().0.parse::<f64>().unwrap();
        // Between the sidebar and the side panel.
        if (340. ..1290.).contains(&before(from.rsplit_once("x: ").unwrap().1)) {
            let (_, size) = rest.split_once("px").unwrap();
            texts.push((before(rest), format!("{from}{size}")));
        }
    }
    texts.sort_by(|(one, a), (other, b)| other.total_cmp(one).then_with(|| a.cmp(b)));
    texts.into_iter().map(|(_, text)| text).collect()
}

/// What one of two drawings has and the other lacks.
fn differs(is: &[String], other: &[String]) -> Vec<String> {
    let less = is.iter().filter(|line| !other.contains(line));
    let less = less.map(|line| format!("- {line}"));
    let more = other.iter().filter(|line| !is.contains(line));
    less.chain(more.map(|line| format!("+ {line}"))).collect()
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
            let more = all_of(bar, own).into_iter();
            let more = more.filter(|id| *id != "gap" && !has.iter().any(|own| own == id));
            let more = more.map(|id| {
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
    let asks = first.with("do.ask", json!(false));
    assert_eq!(
        asks.with("do.ask", json!(true)),
        first,
        "one choice changes no other"
    );
    assert_eq!(differs(&is, &world.arrange(&asks)), Vec::<String>::new());
    let mut nothing: Vec<String> = Vec::new();
    let parts = PARTS
        .iter()
        .flat_map(|part| part.options.iter().map(move |own| (part.id, own)));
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
            if at == Where::Running {
                world.see_end();
            }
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
    // Each way of the rows by itself, over chats that work, ended, ask and were read.
    world.go(Where::Running);
    for of in [Of::Work, Of::Mark, Of::Read, Of::Light] {
        let none = first.with(of.path(), json!([]));
        // What was read is marked as before where nothing else is chosen for it.
        let none = match of {
            Of::Read => none,
            _ => none.with("row.way.read", json!([])),
        };
        world.arrange(&none);
        let is = world.arrange(&none);
        for (word, name) in of.all() {
            // Those that color or weigh what is there, which the tests of the rows hold.
            const INKS: [&str; 10] = [
                "grey", "soft", "white", "tint", "full", "sweep", "faded", "name", "bold",
                "letters",
            ];
            if INKS.contains(&word) {
                continue;
            }
            if world.arrange(&none.with(of.path(), json!([word]))) == is {
                nothing.push(format!("{} ({}): {name}", of.path(), word));
            }
        }
    }
    assert!(
        nothing.is_empty(),
        "these change nothing:\n{}",
        nothing.join("\n")
    );
}

/// What is chosen of the messages while a chat is open is what they are as the chat is opened with it.
#[gpui_kit::test]
fn a_chat_that_shows_takes_what_is_chosen_at_once(cx: &mut TestAppContext) {
    let (_, cx) = open(workspace("world"), Place::Chat(tide()), cx);
    cx.simulate_resize(size(px(1700.), px(1100.)));
    settle(cx);
    let mut world = World { cx };
    let messages = PARTS.iter().find(|part| part.id == "messages").unwrap();
    let mut late: Vec<String> = Vec::new();
    for work in ["read", "steps"] {
        let still = Arranged::default().with("motion", json!("off"));
        let first = still.with("chat.work", json!(work));
        let choices = messages.options.iter();
        for choice in choices.filter(|choice| choice.path.starts_with("chat.")) {
            for (name, to) in values(choice, &first) {
                world.arrange(&first);
                world.arrange(&to);
                world.see_end();
                let now = world.arrange(&to);
                world.go(Where::Now);
                world.another();
                world.go(Where::Running);
                world.see_end();
                let (now, anew) = (texts(&now), texts(&world.arrange(&to)));
                assert!(now.len() > 12, "{now:#?}");
                // One of them may show a line more at the top.
                let count = now.len().min(anew.len()) - 4;
                let other = (0..count).find(|at| now[*at] != anew[*at]);
                if let Some(at) = other {
                    let (now, anew) = (&now[at..at + 3], &anew[at..at + 3]);
                    let of = format!("{} ({}): {name}, over {work}", choice.name, choice.path);
                    late.push(format!("{of}: {now:#?} for {anew:#?}"));
                }
            }
        }
    }
    assert!(late.is_empty(), "these come late:\n{}", late.join("\n"));
}
