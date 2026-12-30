//! The templates of each part of the window: some that are there from the start, and those its reader made of it. A
//! template is what of a look the part is made of, and leaves all else as it is.
use super::{
    choices::{PARTS, WHOLE},
    looks,
};
use crate::{
    kit,
    look::{
        self, Mine, Template,
        arranged::{Arranged, LOOKS, at},
        ways::{SETS, Way},
    },
    model::new_id,
};
use gpui_kit::{App, SharedString, Task, Window};
use serde_json::{Map, Value, json};
use std::{collections::HashSet, rc::Rc, sync::LazyLock};

/// A template to choose.
#[derive(Clone)]
pub struct Shown {
    pub id: SharedString,
    pub name: SharedString,
    /// What of it differs from the design's own.
    pub set: Value,
    /// Its reader made it, and can give it another name or take it away.
    pub mine: bool,
}

/// What of a look the part `id` is made of, by where the look keeps it: of the whole window what is no part's.
fn paths(id: &str) -> Vec<&'static str> {
    match id {
        "window" => WHOLE.to_vec(),
        "do" => vec!["do", "keys"],
        id => {
            let part = PARTS.iter().find(|part| part.id == id);
            let own = part.into_iter().flat_map(|part| part.options);
            let own = own
                .map(|choice| choice.path)
                .filter(|path| !path.is_empty());
            let way = (id == "row").then_some("row.way");
            own.chain(way).collect()
        }
    }
}

/// `own` with the part `id` of it as `set` has that.
pub fn worn(own: &Arranged, id: &str, set: &Value) -> Arranged {
    let to = Arranged::of(set);
    if id == "window" {
        return Arranged {
            acts: own.acts.clone(),
            keys: own.keys.clone(),
            ..to
        };
    }
    let to = to.value();
    let paths = paths(id);
    let sets = paths
        .iter()
        .filter_map(|path| Some((*path, at(&to, path)?.clone())));
    own.with_all(sets)
}

/// Whether the part `id` is the same in both, whatever else is not: the whole window but for what it does.
fn alike(one: &Arranged, other: &Arranged, id: &str) -> bool {
    if id == "window" {
        let looks = |own: &Arranged| Arranged {
            acts: Arranged::default().acts,
            keys: Arranged::default().keys,
            ..own.clone()
        };
        return looks(one) == looks(other);
    }
    same(one, other, id)
}

fn same(one: &Arranged, other: &Arranged, id: &str) -> bool {
    if one == other {
        return true;
    }
    let (one, other) = (one.value(), other.value());
    paths(id)
        .iter()
        .all(|path| at(&one, path) == at(&other, path))
}

/// Whether `own` has the part `id` as `set` does.
pub fn wears(own: &Arranged, id: &str, set: &Value) -> bool {
    alike(own, &worn(own, id, set), id)
}

/// Whether the part `id` is as the app has it at first.
pub fn is_first(own: &Arranged, id: &str) -> bool {
    alike(own, &Arranged::default(), id)
}

/// Whether something was changed that is told of beside the part `id`: beside the whole window what no other part is
/// told of.
pub fn is_changed(own: &Arranged, id: &str) -> bool {
    !same(own, &Arranged::default(), id)
}

/// Has the part `id` be as the app has it at first.
pub fn restore(id: &str, cx: &mut App) {
    let id = id.to_owned();
    look::change(cx, |own| {
        *own = match id.as_str() {
            "do" => Arranged {
                acts: Arranged::default().acts,
                keys: Arranged::default().keys,
                ..own.clone()
            },
            id => worn(own, id, &json!({})),
        };
    });
}

/// What of the part `id` differs from the design's own.
fn kept(own: &Arranged, id: &str) -> Value {
    let (own, first) = (own.value(), Arranged::default().value());
    let mut set = Value::Object(Map::new());
    for path in paths(id) {
        if let Some(now) = at(&own, path).filter(|now| at(&first, path) != Some(now)) {
            look::arranged::put(&mut set, path, now.clone());
        }
    }
    set
}

/// A template of the rows as the file has it, where the phone reads its own (src/lib/row-ways.ts): what it has other
/// than a plain one, whose colors are a set's by its name. Nothing of the first one, which is the app's own.
fn way(own: &Value, plain: &Value) -> Option<Way> {
    let set = own["colors"].as_str()?;
    let hues = SETS.iter().find(|one| one.name == set)?.all();
    let mut way = plain.clone();
    for (name, value) in own.as_object()? {
        way[name] = value.clone();
    }
    way["colors"] = json!(hues);
    serde_json::from_value(way).ok()
}

fn rows() -> Vec<(&'static str, Value)> {
    static ROWS: LazyLock<Vec<(String, Value)>> = LazyLock::new(|| {
        let shared = include_str!("../../../src/lib/row-templates.json");
        let shared: Value = serde_json::from_str(shared).unwrap_or_default();
        let all = shared["templates"].as_array().into_iter().flatten();
        let all = all.filter_map(|own| {
            let set = match way(own, &shared["plain"]) {
                Some(way) => json!({ "row": { "way": way } }),
                None => json!({}),
            };
            Some((own["name"].as_str()?.to_owned(), set))
        });
        all.collect()
    });
    let rows = ROWS.iter();
    rows.map(|(name, set)| (name.as_str(), set.clone()))
        .collect()
}

/// Those of the part `id` that are there from the start.
fn first(id: &str) -> Vec<(&'static str, Value)> {
    match id {
        "window" => LOOKS.iter().map(|look| (look.name, (look.own)())).collect(),
        "row" => rows(),
        "sidebar" => vec![
            ("Projects", json!({})),
            ("By state", json!({"side": {"group": "state"}})),
            (
                "One list",
                json!({"side": {"group": "none", "find": "icon", "lights": false}}),
            ),
            ("Rail", json!({"side": {"kind": "rail"}})),
        ],
        "footer" => vec![
            ("Short", json!({})),
            (
                "Everything",
                json!({"foot": ["meters", "gauge", "usage", "accounts", "time", "gap", "power",
                                "customize", "settings"]}),
            ),
            (
                "In full",
                json!({"meters": "bars", "foot": ["meters", "usage", "gap", "settings"]}),
            ),
            ("Bare", json!({"foot": ["gap", "settings"]})),
        ],
        "tabs" => vec![
            ("Tabs", json!({})),
            ("None", json!({"top": {"tabs": false}})),
        ],
        "header" => vec![
            ("Short", json!({})),
            (
                "Everything",
                json!({"head": ["pr", "find", "time", "context", "pin", "snooze", "fork", "archive",
                                "more", "panel"]}),
            ),
            ("Bare", json!({"head": ["more"], "headProject": false})),
        ],
        "messages" => vec![
            ("To read", json!({})),
            (
                "Answers only",
                json!({"chat": {"work": "line", "thoughts": "hidden", "strip": false}}),
            ),
            (
                "Every step",
                json!({"chat": {"work": "all", "folds": "never"}}),
            ),
            (
                "Book",
                json!({
                    "chat": {"width": "narrow", "mine": "plain", "marks": "name", "work": "line",
                             "thoughts": "hidden", "strip": false},
                    "chatFont": "Source Serif 4", "chatText": 16,
                }),
            ),
            (
                "Summed up",
                json!({
                    "chat": {"width": "wide", "marks": "tile", "work": "steps", "thoughts": "grouped"},
                    "chatText": 13,
                }),
            ),
        ],
        "composer" => vec![
            ("Tall", json!({})),
            ("Card", json!({"composer": "card"})),
            (
                "One line",
                json!({"composer": "line", "tools": ["plus"], "limits": "off"}),
            ),
            (
                "Ring",
                json!({"composer": "card", "tools": ["plus", "mode", "fast"], "limits": "ring"}),
            ),
            (
                "Everything",
                json!({
                    "tools": ["plus", "mode", "fast", "attach", "templates", "compare"],
                    "engine": "two", "limits": "bars",
                }),
            ),
        ],
        "panel" => vec![
            ("Beside", json!({})),
            ("Below", json!({"panel": {"at": "bottom"}})),
            (
                "Two tabs",
                json!({"tabs": ["work", "changes"], "tiles": ["context", "limits"]}),
            ),
            ("Closed", json!({"panel": {"open": false}})),
        ],
        "now" => vec![
            ("Columns", json!({})),
            ("List", json!({"now": {"kind": "list"}})),
            (
                "Bare",
                json!({"now": {"kind": "list", "computer": false, "accounts": false, "feed": false}}),
            ),
        ],
        _ => Vec::new(),
    }
}

/// All templates of the part `id`, those its reader made after the others.
pub fn of(id: &str, cx: &App) -> Vec<Shown> {
    let first = first(id).into_iter().map(|(name, set)| Shown {
        id: name.to_lowercase().replace(' ', "-").into(),
        name: name.into(),
        set,
        mine: false,
    });
    let mine = |id: &str, name: &str, set: &Value| Shown {
        id: id.to_owned().into(),
        name: name.to_owned().into(),
        set: set.clone(),
        mine: true,
    };
    let own: Vec<Shown> = match id {
        // A whole look is kept, copied and pasted as one.
        "window" => {
            let looks = look::mine(cx);
            let looks = looks.iter();
            looks
                .map(|own| mine(&own.id, &own.name, &own.look))
                .collect()
        }
        id => {
            let all = look::templates(cx);
            let all = all.iter().filter(|own| own.part == id);
            all.map(|own| mine(&own.id, &own.name, &own.set)).collect()
        }
    };
    first.chain(own).collect()
}

/// Has the window wear the template from now on.
pub fn wear(id: &str, set: &Value, cx: &mut App) {
    let to = worn(&look::chosen(cx), id, set);
    look::change(cx, |own| *own = to);
}

/// A name nothing of `names` has: Mine, Mine 2 and so on.
fn free(names: &[SharedString]) -> String {
    let taken: HashSet<&str> = names.iter().map(SharedString::as_ref).collect();
    let mut name = "Mine".to_owned();
    let mut count = 2;
    while taken.contains(name.as_str()) {
        name = format!("Mine {count}");
        count += 1;
    }
    name
}

/// Keeps the part `part` as it is now as a template, which can be given another name at once.
pub fn keep(part: &'static str, cx: &mut App) {
    let names: Vec<SharedString> = of(part, cx).into_iter().map(|own| own.name).collect();
    let (id, name) = (new_id().to_string(), free(&names));
    match part {
        "window" => {
            let look = looks::worn(cx);
            let (id, name) = (id.clone(), name.clone());
            look::change_mine(cx, |all| all.push(Mine { id, name, look }.into()));
        }
        part => {
            let set = kept(&look::chosen(cx), part);
            let own = Template {
                part: part.into(),
                id: id.clone(),
                name: name.clone(),
                set,
            };
            look::change_templates(cx, |all| all.push(own.into()));
        }
    }
    let says = format!("\u{201c}{name}\u{201d} is kept.");
    let names = move |window: &mut Window, cx: &mut App| rename(part, &id, window, cx);
    kit::tell_with(says, "Rename", names, cx);
}

/// Asks for another name of a template of the reader's own.
pub fn rename(part: &'static str, id: &str, window: &mut Window, cx: &mut App) {
    let now = of(part, cx).into_iter().find(|own| *own.id == *id);
    let Some(now) = now.filter(|own| own.mine) else {
        return;
    };
    let id = id.to_owned();
    let run = move |name: SharedString, _: &mut Window, cx: &mut App| {
        match part {
            "window" => look::change_mine(cx, |all| {
                if let Some(own) = all.iter_mut().find(|own| own.id == id) {
                    Rc::make_mut(own).name = name.to_string();
                }
            }),
            _ => look::change_templates(cx, |all| {
                if let Some(own) = all.iter_mut().find(|own| own.id == id) {
                    Rc::make_mut(own).name = name.to_string();
                }
            }),
        }
        Task::ready(Ok(()))
    };
    kit::name("Rename the template", "Rename")
        .value(now.name)
        .ask(run, window, cx);
}

/// Deletes a template of the reader's own, which can be taken back.
pub fn forget(part: &'static str, id: &str, cx: &mut App) {
    if part == "window" {
        return looks::forget_look(id, cx);
    }
    let before = look::templates(cx);
    let Some(at) = before.iter().position(|own| own.id == id) else {
        return;
    };
    let gone = before[at].clone();
    let says = format!("\u{201c}{}\u{201d} is gone.", gone.name);
    look::change_templates(cx, |all| all.retain(|own| own.id != id));
    let back = move |cx: &mut App| {
        look::change_templates(cx, |all| {
            if all.iter().all(|own| own.id != gone.id) {
                all.insert(at.min(all.len()), gone.clone());
            }
        });
    };
    kit::tell_undo(says, look::way_back(back, cx), cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::customize::parts::NAMED;

    #[test]
    fn a_template_changes_its_part_alone() {
        let own = Arranged::of(&json!({
            "corners": "soft", "chat": {"width": "wide"}, "do": {"enter": "line"}, "foot": ["settings"],
        }));
        for part in NAMED {
            for (name, set) in first(part.id) {
                let to = worn(&own, part.id, &set);
                assert!(wears(&to, part.id, &set), "{} of {}", name, part.id);
                assert_eq!((&to.acts, &to.keys), (&own.acts, &own.keys), "{name}");
                // Whatever is no part of it stays.
                let others = NAMED.iter().filter(|_| part.id != "window");
                for other in others.filter(|other| !matches!(other.id, "window" | "do")) {
                    if other.id != part.id {
                        assert!(
                            alike(&own, &to, other.id),
                            "{name} of {} and {}",
                            part.id,
                            other.id
                        );
                    }
                }
            }
        }
    }

    /// Each differs from the others, or one could not tell which is on.
    #[test]
    fn one_template_of_a_part_is_on_at_most() {
        for part in NAMED {
            let all = first(part.id);
            for (name, set) in &all {
                let own = worn(&Arranged::default(), part.id, set);
                let on = all.iter().filter(|(_, other)| wears(&own, part.id, other));
                assert_eq!(on.count(), 1, "{name} of {}", part.id);
            }
        }
    }

    #[test]
    fn what_is_kept_of_a_part_brings_it_back() {
        let own = Arranged::of(&json!({
            "row": {"lines": 2, "way": {"mark": ["edge"], "power": 80}}, "density": "roomy", "corners": "soft",
        }));
        let set = kept(&own, "row");
        assert_eq!(at(&set, "corners"), None);
        let back = worn(&Arranged::default(), "row", &set);
        assert!(alike(&back, &own, "row"));
        assert_eq!(back.corners, Arranged::default().corners);
        assert!(!is_first(&own, "row") && is_first(&own, "composer"));
        assert!(is_changed(&own, "window") && !is_first(&own, "window"));
        let rows = Arranged::of(&json!({"row": {"lines": 2}}));
        assert!(!is_changed(&rows, "window"), "its rows tell of that");
        assert!(!is_first(&rows, "window"), "and all of it can be as it was");
        // The same template shows as the one that is on, though it keeps only what differs.
        assert!(wears(&own, "row", &set));
    }

    /// The file the phone reads as well is read whole, with what the app begins with in it.
    #[test]
    fn the_templates_of_the_rows_are_the_phones() {
        let shared = include_str!("../../../src/lib/row-templates.json");
        let shared: Value = serde_json::from_str(shared).unwrap();
        let first = way(&shared["first"], &shared["plain"]).unwrap();
        assert_eq!(first, Way::first());
        let all = shared["templates"].as_array().unwrap();
        assert_eq!(rows().len(), all.len());
        for (own, (name, set)) in all.iter().zip(rows()) {
            let named = own["colors"].is_string();
            assert_eq!(
                (own["name"].as_str(), named),
                (Some(name), set != json!({}))
            );
            let of = |name: &str| own.get(name).unwrap_or(&shared["plain"][name]).clone();
            for part in ["work", "mark", "read", "light", "sides"] {
                let told = at(&set, &format!("row.way.{part}")).cloned();
                assert_eq!(told, named.then(|| of(part)), "{part} of {name}");
            }
            for part in ["power", "reach"] {
                let told = at(&set, &format!("row.way.{part}")).and_then(Value::as_f64);
                assert_eq!(
                    told,
                    of(part).as_f64().filter(|_| named),
                    "{part} of {name}"
                );
            }
        }
    }

    #[test]
    fn a_kept_one_is_called_as_no_other() {
        let names = ["Studio", "Mine", "Mine 3"].map(SharedString::from);
        assert_eq!(free(&names), "Mine 2");
        assert_eq!(free(&names[..1]), "Mine");
    }
}
