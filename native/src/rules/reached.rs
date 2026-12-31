//! Every dialog, menu and thing in the side panel that the window's source opens is one the tour comes to, so that a new
//! one is held to the rules without anyone thinking of it. They are read out of the source by how each is opened:
//! `open_dialog(NAME, …)`, `nav.open(NAME, …)`, `menu("kind", …)` and `At::of("kind", …)`. One whose name cannot be read
//! there stands in `HANDED_ON`, and any other fails.
use super::seen::Look;
use agent_studio_markup::rules::Rule;
use regex::Regex;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

/// Where something is opened by a name its caller has, which is read where that calls it.
const HANDED_ON: [(&str, &str); 2] = [("connections/forms.rs", "id"), ("kit/dialog.rs", "id")];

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
                        match found.next() {
                            Some(value) => value,
                            None if HANDED_ON.contains(&(&**name, id.as_str())) => continue,
                            None => id.as_str(),
                        }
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

/// The files whose exceptions are of what this system has not: Windows alone has its snap layouts.
const OF_ANOTHER_SYSTEM: &[&str] = match cfg!(windows) {
    true => &[],
    false => &["frame/window_keys.rs"],
};

/// The exceptions the source writes, by where, but for those to the pace, which is measured by hand.
pub fn exceptions() -> BTreeSet<(Rule, String)> {
    let mut files = Vec::new();
    gathers(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let rules = Rule::ALL.iter().filter(|rule| **rule != Rule::Pace);
    // However it is laid out: what stands between its name and its reason is where it is written.
    let mays: Vec<(Rule, Regex)> = rules
        .map(|rule| {
            (
                *rule,
                Regex::new(&format!(r"\.\s*{}\s*\(", rule.may())).unwrap(),
            )
        })
        .collect();
    let mut found = BTreeSet::new();
    let files = files
        .iter()
        .filter(|(name, _)| !OF_ANOTHER_SYSTEM.contains(&&**name));
    for (name, text) in files {
        for (rule, may) in &mays {
            for own in may.find_iter(text) {
                let before = &text[..own.start()];
                let line = before.rsplit('\n').next().unwrap_or_default();
                if line.trim_start().starts_with("//") {
                    continue;
                }
                // The compiler tells of it by the line its name is on.
                let name_at = own.start() + own.as_str().find("may_").unwrap_or_default();
                let line = text[..name_at].matches('\n').count() + 1;
                found.insert((*rule, format!("src/{name}:{line}")));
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
