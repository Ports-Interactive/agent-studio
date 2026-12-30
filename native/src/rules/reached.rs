//! Every dialog, menu and thing in the side panel that the window's source opens is one the tour comes to, so that a new
//! one is held to the rules without anyone thinking of it. They are read out of the source by how each is opened:
//! `open_dialog(NAME, …)`, `nav.open(NAME, …)`, `menu("kind", …)` and `At::of("kind", …)`.
use super::seen::Look;
use agent_studio_markup::rules::Rule;
use regex::Regex;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

/// What `look` shows of those, as the source names them.
pub fn shown(look: &Look, at: Option<&'static str>) -> BTreeSet<String> {
    let dialogs = look.over.iter().filter(|id| *id != "menu");
    let mut all: BTreeSet<String> = dialogs.map(|id| format!("dialog {id}")).collect();
    for part in &look.parts {
        if let Some(classes) = part.sign.strip_prefix("div.menu.m-") {
            let kind = classes.split(['.', '[']).next().unwrap_or_default();
            all.insert(format!("menu {kind}"));
        }
    }
    all.extend(look.menus.iter().map(|name| format!("menu {name}")));
    all.extend(at.map(|kind| format!("panel {kind}")));
    all
}

/// Everything the source opens, each with where it says so.
pub fn named() -> BTreeMap<String, String> {
    let mut files = Vec::new();
    gathers(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let consts = Regex::new(r#"const (\w+): &(?:'static )?str\s*=\s*"([^"]+)""#).unwrap();
    let known: Vec<BTreeMap<&str, &str>> = files
        .iter()
        .map(|(_, text)| {
            let own = consts.captures_iter(text).map(|own| own.extract::<2>().1);
            own.map(|[name, value]| (name, value)).collect()
        })
        .collect();
    let opens = [
        (
            "dialog",
            Regex::new(r#"(?:open_dialog|nav\.open)\(\s*("[^"]+"|[\w:]+)\s*,"#).unwrap(),
        ),
        (
            "menu",
            Regex::new(r#"\b(?:menu|menu_here|menu_at)\(\s*("[^"]+"|[A-Z]\w*)\s*,"#).unwrap(),
        ),
        (
            "panel",
            Regex::new(r#"\bAt::(?:new|of)\(\s*("[^"]+")"#).unwrap(),
        ),
    ];
    let mut all = BTreeMap::new();
    for (at, (name, text)) in files.iter().enumerate() {
        for (what, opens) in &opens {
            for own in opens.captures_iter(text) {
                let id = own.get(1).expect("it is named");
                let is_literal = id.as_str().starts_with('"');
                let (owner, last) = id.as_str().rsplit_once("::").unwrap_or(("", id.as_str()));
                let value = match is_literal {
                    true => id.as_str().trim_matches('"'),
                    false => {
                        let holds = |at: &usize| files[*at].1.contains(&format!("impl {owner} {{"));
                        let near =
                            std::iter::once(at).filter(|_| owner.is_empty() || owner == "Self");
                        let far = (0..files.len()).filter(|at| !owner.is_empty() && holds(at));
                        let mut found = near.chain(far).filter_map(|at| known[at].get(last));
                        // One that is handed on is named by whoever calls it.
                        let Some(value) = found.next() else { continue };
                        value
                    }
                };
                let line = text[..id.start()].matches('\n').count() + 1;
                all.entry(format!("{what} {value}"))
                    .or_insert_with(|| format!("src/{name}:{line}"));
            }
        }
    }
    // Menus lie over the window under this name, each of a kind of its own.
    all.remove("dialog menu");
    all
}

/// Where the source writes an exception, but for one to the pace, which is measured by hand.
pub fn exceptions() -> BTreeSet<String> {
    let mut files = Vec::new();
    gathers(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let rules = Rule::ALL.iter().filter(|rule| **rule != Rule::Pace);
    let mays: Vec<String> = rules.map(|rule| format!(".{}(", rule.may())).collect();
    let mut found = BTreeSet::new();
    for (name, text) in &files {
        for (at, line) in text.lines().enumerate() {
            let is_code = !line.trim_start().starts_with("//");
            if is_code && mays.iter().any(|may| line.contains(may)) {
                found.insert(format!("src/{name}:{}", at + 1));
            }
        }
    }
    found
}

/// Each file of the window's own source beside its tests, without the tests it holds itself.
fn gathers(folder: &Path, files: &mut Vec<(String, String)>) {
    let mut entries: Vec<_> = std::fs::read_dir(folder)
        .expect("the source")
        .flatten()
        .collect();
    entries.sort_by_key(std::fs::DirEntry::path);
    for entry in entries {
        let (path, name) = (
            entry.path(),
            entry.file_name().to_string_lossy().into_owned(),
        );
        if name.contains("tests") || ["testing.rs", "rules"].contains(&name.as_str()) {
            continue;
        }
        if path.is_dir() {
            gathers(&path, files);
        } else if name.ends_with(".rs") {
            let text = std::fs::read_to_string(&path)
                .expect("a source is text")
                .replace("\r\n", "\n");
            let own = text
                .split("#[cfg(test)]\nmod ")
                .next()
                .unwrap_or_default()
                .to_owned();
            let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
            let name = path
                .strip_prefix(from)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            files.push((name, own));
        }
    }
}
