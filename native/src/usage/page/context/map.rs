//! All of it as areas: as large as each file is, or as many chats as used it, in the color of when that was
//! last. A project opens into its files.
use super::{
    data::{Agent, Item, Kind, Look},
    state::{Files, Measure},
    words::{self, size},
};
use crate::{
    format,
    kit::{El, el, many, tabs},
    look::Tokens,
    model::HasModel,
    panel::squares,
};
use gpui_kit::{App, Entity, Hsla, SharedString, Window};
use std::{collections::HashMap, rc::Rc};

const DAY: i64 = 24 * 60 * 60;
/// How high it is, and how many files get an area of their own.
const HIGH: f64 = 470.;
const MOST: usize = 110;
/// What an area holds words from, and two lines of them.
const WORDS: [f64; 2] = [62., 30.];
const LINES: f64 = 50.;

/// When something was used last, as its color says.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Heat {
    Week,
    Month,
    Old,
    /// Written so lately that nobody could have used it yet.
    New,
    Never,
    /// Nobody knows yet, while the chats are read for the first time.
    Unknown,
}

const HEATS: [(Heat, &str, &str); 5] = [
    (Heat::Week, "Used this week", "var(--accent-strong)"),
    (Heat::Month, "This month", "var(--info)"),
    (Heat::Old, "Earlier", "var(--text-muted)"),
    (Heat::New, "New", "var(--warning)"),
    (Heat::Never, "Never", "var(--danger)"),
];
/// How long something is new, in days.
const YOUNG: i64 = 14;

impl Heat {
    fn of(item: &Item, now: i64) -> Self {
        let last = item.used.last.filter(|_| item.used.chats > 0);
        match last.map(|last| (now - last) / DAY) {
            Some(..7) => Self::Week,
            Some(..30) => Self::Month,
            Some(_) => Self::Old,
            None if now - item.changed < YOUNG * DAY => Self::New,
            None => Self::Never,
        }
    }

    /// That of a file in a look that has `counted` every chat once, or not yet.
    fn told(item: &Item, counted: bool, now: i64) -> Self {
        match counted && !item.is_untold() || item.used.chats > 0 {
            true => Self::of(item, now),
            false => Self::Unknown,
        }
    }

    pub fn of_look(item: &Item, look: &Look, now: i64) -> Self {
        Self::told(item, look.counted, now)
    }

    /// The color of a file in a look that has `counted` every chat once, or not yet.
    fn color_of(item: &Item, counted: bool, now: i64) -> &'static str {
        Self::told(item, counted, now).color()
    }

    fn color(self) -> &'static str {
        let known = HEATS.iter().find(|(own, ..)| *own == self);
        known.map_or("var(--text-faint)", |own| own.2)
    }

    /// The same color for what a canvas paints.
    pub fn ink(self, look: &Tokens) -> Hsla {
        match self {
            Self::Week => look.accent_strong,
            Self::Month => look.info,
            Self::Old => look.text_muted,
            Self::New => look.warning,
            Self::Never => look.danger,
            Self::Unknown => look.text_faint,
        }
    }
}

/// What the colors mean.
fn keys() -> [El; 5] {
    HEATS.map(|(_, name, color)| {
        el("span")
            .child(el("i").style(format!("background:{color}")))
            .child(name)
    })
}

/// The same as a line of its own.
pub fn legend() -> El {
    el("div.cx-legend").child(el("span.gap")).children(keys())
}

type Press = Rc<dyn Fn(&mut Files, &mut gpui_kit::Context<Files>)>;

/// An area of it.
struct Area {
    key: SharedString,
    name: SharedString,
    says: String,
    worth: u64,
    color: &'static str,
    press: Press,
}

/// What the map shows first: each project, and what is for all of them.
struct Group<'a> {
    key: SharedString,
    name: SharedString,
    items: Vec<&'a Item>,
}

fn groups(look: &Look) -> Vec<Group<'_>> {
    let mut groups: Vec<Group> = Vec::new();
    let mut add =
        |key: SharedString, name: &str, item| match groups.iter_mut().find(|own| own.key == key) {
            Some(own) => own.items.push(item),
            None => groups.push(Group {
                key,
                name: name.to_owned().into(),
                items: vec![item],
            }),
        };
    for item in &look.items {
        // What a folder around several projects says is for those in it alone.
        if let (None, Some(around)) = (item.project, &item.within) {
            add(
                format!("around {around}").into(),
                &words::of(item, look),
                item,
            );
            continue;
        }
        match (look.project_of(item), item.kind, item.agent) {
            // Each Standalone chat has a folder of its own.
            (Some(project), ..) if project.is_alone() => {
                add("standalone".into(), &project.called(), item)
            }
            (Some(project), ..) => add(
                format!("project {}", project.path).into(),
                &project.called(),
                item,
            ),
            (None, Kind::Skill, _) => add("skills".into(), "Skills", item),
            (None, Kind::Memory | Kind::List, Agent::Codex) => {
                add("codex".into(), "Codex\u{2019}s memories", item)
            }
            _ => add("all".into(), "Every project", item),
        }
    }
    groups
}

fn worth(item: &Item, measure: Measure) -> u64 {
    match measure {
        // Of a skill its agent keeps to itself only what it takes of every start is known.
        Measure::Size => item.tokens.max(item.listed.unwrap_or(0)),
        Measure::Use => item.used.chats as u64,
    }
}

/// Whether nobody knows of any of these which chats had it.
fn all_untold(items: &[&Item]) -> bool {
    items.iter().all(|item| item.is_untold())
}

/// What a number of the map is of.
fn told(worth: u64, measure: Measure) -> String {
    match measure {
        Measure::Size => size(worth),
        Measure::Use => many(worth as usize, "use", "uses"),
    }
}

/// The color most of these are of, by what they are worth: of those no chat used by use, where any was.
fn main_color(items: &[&Item], measure: Measure, counted: bool, now: i64) -> &'static str {
    let mut all: HashMap<&'static str, (u64, usize)> = HashMap::new();
    for item in items {
        let own = all.entry(Heat::color_of(item, counted, now)).or_default();
        *own = (own.0 + worth(item, measure), own.1 + 1);
    }
    let most = all.into_iter().max_by_key(|(color, own)| (*own, *color));
    most.map_or("", |(color, _)| color)
}

fn tops(look: &Look, measure: Measure, now: i64) -> Vec<Area> {
    let mut areas: Vec<Area> = groups(look)
        .into_iter()
        .map(|group| {
            let worth: u64 = group.items.iter().map(|item| worth(item, measure)).sum();
            let into = group.key.clone();
            let files = many(group.items.len(), "file", "files");
            // Nobody counts what accounts keep to themselves.
            let is_told = measure == Measure::Size || worth > 0 || !all_untold(&group.items);
            Area {
                says: match is_told {
                    true => format!("{}, {files}", told(worth, measure)),
                    false => files,
                },
                color: main_color(&group.items, measure, look.counted, now),
                key: group.key,
                name: group.name,
                // One with nothing any chat used is still there to be gone into.
                worth: worth.max(1),
                press: Rc::new(move |files, cx| {
                    files.into = Some(into.clone());
                    cx.notify();
                }),
            }
        })
        .collect();
    let gone: u64 = look.gone.iter().map(|own| own.tokens).sum();
    if measure == Measure::Size && gone > 0 {
        areas.push(Area {
            key: "gone".into(),
            name: "Projects that are gone".into(),
            says: format!(
                "{} in {}",
                size(gone),
                many(look.gone.len(), "folder", "folders")
            ),
            worth: gone,
            color: Heat::Never.color(),
            press: Rc::new(|files, cx| {
                files.open.insert("tidy/gone".into());
                files.shows(None, cx);
            }),
        });
    }
    areas
}

fn within(items: Vec<&Item>, measure: Measure, counted: bool, now: i64) -> Vec<Area> {
    let mut items = items;
    items.sort_by_key(|item| std::cmp::Reverse((worth(item, measure), item.tokens)));
    let (own, none): (Vec<&Item>, Vec<&Item>) =
        items.into_iter().partition(|item| worth(item, measure) > 0);
    // By size one without a word has no area: what nobody used is told by use alone. How many chats of an
    // account that keeps to itself began with a file is not known.
    let is_told = |item: &&Item| !item.is_untold();
    let none: Vec<&Item> = match measure {
        Measure::Use => none.into_iter().filter(is_told).collect(),
        Measure::Size => vec![],
    };
    let (new, never): (Vec<&Item>, Vec<&Item>) = none
        .into_iter()
        .partition(|item| Heat::of(item, now) == Heat::New);
    let all: u64 = own.iter().map(|item| worth(item, measure)).sum();
    let together = |key: &'static str, name: String, items: &[&Item], worth: u64, color| {
        let paths: Vec<SharedString> = items.iter().map(|item| item.path.clone()).collect();
        let all = items.iter().map(|item| self::worth(item, Measure::Size));
        let says = match measure {
            Measure::Use => size(all.sum()),
            Measure::Size => size(worth),
        };
        let named = SharedString::from(name);
        Area {
            key: key.into(),
            name: named.clone(),
            says,
            worth,
            color,
            press: Rc::new(move |files, cx| files.opens_some(named.clone(), paths.clone(), cx)),
        }
    };
    let (large, small) = own.split_at(own.len().min(MOST));
    let mut areas: Vec<Area> = large
        .iter()
        .map(|item| {
            let path = item.path.clone();
            let chats = many(item.used.chats, "chat", "chats");
            let takes = size(worth(item, Measure::Size));
            Area {
                key: item.path.clone(),
                name: item.name.clone(),
                says: match measure {
                    Measure::Size if item.used.chats > 0 => format!("{takes}, {chats}"),
                    Measure::Size => takes,
                    Measure::Use => format!("{chats}, {takes}"),
                },
                worth: worth(item, measure),
                color: Heat::color_of(item, counted, now),
                press: Rc::new(move |files, cx| files.opens(&path, None, cx)),
            }
        })
        .collect();
    if !small.is_empty() {
        let worth = small.iter().map(|item| worth(item, measure)).sum();
        let name = match measure {
            Measure::Size => format!("{} smaller", format::count(small.len() as i64)),
            Measure::Use => format!("{} less used", format::count(small.len() as i64)),
        };
        areas.push(together("small", name, small, worth, "var(--text-faint)"));
    }
    // They have no area of their own, and are what this map is looked at for.
    let apart = [
        ("never", "never used", never, Heat::Never),
        ("new", "new", new, Heat::New),
    ];
    for (key, says, items, heat) in apart.into_iter().filter(|own| !own.2.is_empty()) {
        let worth = (all / 12).max(1);
        let name = format!("{} {says}", format::count(items.len() as i64));
        areas.push(together(key, name, &items, worth, heat.color()));
    }
    areas
}

pub fn draw(
    files: &Entity<Files>,
    look: &Look,
    wide: f32,
    _: &mut Window,
    cx: &mut App,
) -> Vec<El> {
    let now = cx.now() / 1000;
    let own = files.read(cx);
    let (measure, into) = (own.measure, own.into.clone());
    let group = into.and_then(|key| groups(look).into_iter().find(|group| group.key == key));
    let name = group.as_ref().map(|group| group.name.clone());
    let is_untold = group.as_ref().is_some_and(|own| all_untold(&own.items));
    let areas = match group {
        // Until every chat was read once nobody can tell.
        _ if measure == Measure::Use && !look.counted => vec![],
        Some(group) => within(group.items, measure, look.counted, now),
        None => tops(look, measure, now),
    };
    let areas: Vec<Area> = areas.into_iter().filter(|area| area.worth > 0).collect();
    let sets = files.clone();
    let list = vec![
        (Measure::Size, "By size".into(), None),
        (Measure::Use, "By use".into(), None),
    ];
    let measures = tabs("Areas", &measure, list, move |measure, _, cx| {
        sets.update(cx, |files, cx| {
            files.measure = measure;
            cx.notify();
        });
    });
    let up = files.clone();
    let place: Vec<El> = match name {
        Some(name) => vec![
            el("button.link")
                .key("context/map/all")
                .child("All")
                .press(move |_, _, cx| {
                    up.update(cx, |files, cx| {
                        files.into = None;
                        cx.notify();
                    });
                }),
            el("span").child(format!("/ {name}")),
        ],
        None => vec![],
    };
    let head = el("div.cx-legend")
        .child(measures.class("small"))
        .children(place)
        .child(el("span.gap"))
        .children(keys());
    if areas.is_empty() {
        let says = match look.counted {
            true if is_untold => el("p.none").child("Which chats had it is not counted."),
            true => el("p.none").child("Nothing was used yet."),
            false => el("p.none")
                .role("status")
                .child("Counting which chats used what\u{2026}"),
        };
        return vec![head, says];
    }
    let sizes: Vec<u64> = areas.iter().map(|area| area.worth).collect();
    let tiles = squares(&sizes, f64::from(wide), HIGH)
        .into_iter()
        .map(|tile| {
            let area = &areas[tile.at];
            let words = tile.w > WORDS[0] && tile.h > WORDS[1];
            let style = format!(
                "left:{}px;top:{}px;width:{}px;height:{}px;--in:{}",
                tile.x + 1.,
                tile.y + 1.,
                (tile.w - 2.).max(1.),
                (tile.h - 2.).max(1.),
                area.color,
            );
            let title = format!("{}, {}", area.name, area.says);
            let (own, press) = (files.clone(), area.press.clone());
            el("button")
                .key(SharedString::from(format!("context/area/{}", area.key)))
                .class_if(!words, "tiny")
                .title(title.clone())
                .says(title)
                .style(style)
                .children(words.then(|| el("b").child(area.name.clone())))
                .children((words && tile.h > LINES).then(|| el("small").child(area.says.clone())))
                .press(move |_, _, cx| own.update(cx, |files, cx| press(files, cx)))
        });
    let tree = el("div.k-tree")
        .style(format!("height:{HIGH}px"))
        .children(tiles.collect::<Vec<_>>());
    vec![head, tree]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::page::context::data::Used;

    const NOW: i64 = 1_800_000_000;

    fn item(name: &str, tokens: u64, chats: usize, days: i64) -> Item {
        let used = Used {
            chats,
            last: (chats > 0).then_some(NOW - days * DAY),
            ..Used::default()
        };
        Item {
            path: name.to_owned().into(),
            name: name.to_owned().into(),
            tokens,
            used,
            ..Item::default()
        }
    }

    #[test]
    fn a_map_by_use_has_the_unused_together() {
        let items = [
            item("a", 100, 30, 1),
            item("b", 900, 6, 20),
            item("c", 50, 0, 0),
            item("d", 60, 0, 0),
        ];
        let all: Vec<&Item> = items.iter().collect();
        let by_size = within(all.clone(), Measure::Size, true, NOW);
        let names = |areas: &[Area]| {
            areas
                .iter()
                .map(|own| format!("{} {}", own.name, own.worth))
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&by_size), ["b 900", "a 100", "d 60", "c 50"]);
        assert_eq!(by_size[2].color, Heat::Never.color());
        let uncounted = within(all.clone(), Measure::Size, false, NOW);
        assert_eq!(
            (uncounted[1].color, uncounted[2].color),
            (Heat::Week.color(), Heat::Unknown.color())
        );
        let by_use = within(all.clone(), Measure::Use, true, NOW);
        assert_eq!(names(&by_use), ["a 30", "b 6", "2 never used 3"]);
        assert_eq!(
            (by_use[0].color, by_use[1].color),
            (Heat::Week.color(), Heat::Month.color())
        );
        assert_eq!(
            (by_use[1].says.as_str(), by_use[2].says.as_str()),
            ("6 chats, 900", "110")
        );
    }

    /// One nobody could have used yet is no worse for it, and one of which only its line is known is as large as
    /// that.
    #[test]
    fn what_is_new_or_kept_by_its_agent_is_not_never_used() {
        let new = Item {
            changed: NOW - 3 * DAY,
            ..item("new", 70, 0, 0)
        };
        let kept = Item {
            listed: Some(40),
            ..item("kept", 0, 5, 1)
        };
        let empty = item("empty", 0, 0, 0);
        let all = vec![&new, &kept, &empty];
        let names = |areas: Vec<Area>| -> Vec<String> {
            areas.iter().map(|own| own.name.to_string()).collect()
        };
        let by_size = within(all.clone(), Measure::Size, true, NOW);
        assert_eq!(by_size[1].says, "40, 5 chats");
        assert_eq!(names(by_size), ["new", "kept"]);
        let by_use = within(all.clone(), Measure::Use, true, NOW);
        assert_eq!(by_use[2].color, Heat::New.color());
        assert_eq!(names(by_use), ["kept", "1 never used", "1 new"]);
        // Those nobody used have no say in the color of their project by use.
        let color = |measure| main_color(&all, measure, true, NOW);
        assert_eq!(color(Measure::Use), Heat::Week.color());
        assert_eq!(color(Measure::Size), Heat::New.color());
    }

    #[test]
    fn what_is_small_stands_together_past_what_can_be_seen() {
        let items: Vec<Item> = (0..200)
            .map(|at| item(&format!("f{at}"), 1000 - at, 1, 40))
            .collect();
        let areas = within(items.iter().collect(), Measure::Size, true, NOW);
        assert_eq!(areas.len(), MOST + 1);
        assert_eq!(areas[MOST].name, "90 smaller");
        let all: u64 = areas.iter().map(|own| own.worth).sum();
        assert_eq!(all, items.iter().map(|own| own.tokens).sum::<u64>());
    }
}
