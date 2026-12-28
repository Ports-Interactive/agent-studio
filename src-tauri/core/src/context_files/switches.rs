//! What agents begin without: the skills and the instructions Claude Code is told to leave out, and the
//! skills Codex is.
//!
//! Claude Code reads both from its user's settings (`skillOverrides`, `claudeMdExcludes`, found to hold
//! in 2.1.358). They go into those of every project, whatever they are of: what a project keeps in its
//! own local settings does not reach its worktrees. A path to leave out is told by its very letters,
//! and as the account that runs a chat names it: each has the computer's CLAUDE.md in a folder of its own.
use super::{
    found::Of,
    globs::Globs,
    keys::{self, Keys},
    kinds::{Agent, Kind},
    overview::Item,
};
use crate::light::fields;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Off {
    Off,
    /// Listed by its name, without what it is for.
    Name,
}

impl Off {
    /// As Claude Code's settings have it.
    pub fn word(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Name => "name-only",
        }
    }
}

/// A skill as the settings of its account name it.
#[derive(Clone, Debug, PartialEq)]
pub struct Skill {
    pub name: String,
    /// Its file, none for one that comes with its agent.
    pub path: String,
    pub account: Option<String>,
    /// What its folder is called, where that is another name and no other skill's: some have named it so.
    pub folder: Option<String>,
}

impl Skill {
    /// What the settings call one that calls itself `name`, by whose it is.
    pub fn named(of: &Of, name: &str) -> String {
        match of {
            Of::Plugin(plugin) => format!("{plugin}:{name}"),
            _ => name.to_owned(),
        }
    }

    pub fn of(item: &Item) -> Self {
        Self {
            path: item.path.clone(),
            name: Self::named(&item.of, &item.name),
            account: item.account.clone(),
            folder: None,
        }
    }

    /// Whether the settings mean it by `name`.
    pub fn is_called(&self, name: &str) -> bool {
        let name = keys::skill(name);
        let folder = self.folder.as_ref().map(|own| keys::skill(own));
        name == keys::skill(&self.name) || folder == Some(name)
    }
}

/// What a skill would be called by its folder.
fn by_folder(item: &Item) -> Option<String> {
    let folder = item.path.rsplit('/').nth(1)?;
    Some(Skill::named(&item.of, folder))
}

/// What the settings call this skill. They name one by its name, whatever it is of: one whose name another has
/// that is none of `chosen`, by its path, would have that switched with it.
pub fn skill(item: &Item, items: &[Item], chosen: &[String]) -> Result<Skill, String> {
    let mut own = Skill::of(item);
    let is_other = |name: &str, chosen: &[String]| {
        let name = keys::skill(name);
        items.iter().any(|other| {
            (other.kind, other.agent) == (Kind::Skill, Agent::Claude)
                && other.path != item.path
                && other.account == item.account
                && !chosen.contains(&other.path)
                && keys::skill(&Skill::of(other).name) == name
        })
    };
    if is_other(&own.name, chosen) {
        return Err("Another skill of this name would be switched with it.".into());
    }
    own.folder = by_folder(item).filter(|folder| !own.is_called(folder) && !is_other(folder, &[]));
    Ok(own)
}

/// The one the settings of its user call `name`.
pub fn called<'a>(name: &str, items: &'a [Item]) -> Option<&'a Item> {
    let key = keys::skill(name);
    items.iter().find(|item| {
        (item.kind, item.agent) == (Kind::Skill, Agent::Claude)
            && item.account.is_none()
            && keys::skill(&Skill::of(item).name) == key
    })
}

/// The same as it is switched.
pub fn named(name: &str, items: &[Item]) -> Result<Skill, String> {
    let own = called(name, items).ok_or("There is no skill of this name.")?;
    skill(own, items, &[])
}

pub const SKILLS: &str = "skillOverrides";
pub const EXCLUDES: &str = "claudeMdExcludes";

#[derive(Debug, Default)]
pub struct Switches {
    skills: HashMap<String, Off>,
    /// The same as the settings name them, in the order of their names.
    names: Vec<String>,
    /// The files left out by their very names, and by patterns.
    out: BTreeSet<String>,
    globs: Option<Globs>,
    /// What Codex's settings say of its skills, one after another: which are on, by their files or their names. None
    /// where nobody can tell.
    codex: Option<Vec<(By, bool)>>,
}

/// What Codex's settings mean a skill by.
#[derive(Clone, Debug, PartialEq)]
enum By {
    File(String),
    Name(String),
}

/// What Codex's settings say of its skills. None where these are not as anybody knows them.
fn codex_says(settings: &toml::Value, keys: &Keys) -> Option<Vec<(By, bool)>> {
    let skills = settings.get("skills").map(|own| own.as_table());
    let config = skills.map_or(Some(None), |own| Some(own?.get("config")))?;
    let config = config.map_or(Some(None), |own| own.as_array().map(Some))?;
    let mut says = Vec::new();
    for own in config.into_iter().flatten() {
        let is_on = own.get("enabled")?.as_bool()?;
        let text = |name: &str| match own.get(name) {
            Some(own) => own.as_str().map(Some),
            None => Some(None),
        };
        match (text("path")?, text("name")?) {
            (Some(path), None) => says.push((By::File(keys.of(path)), is_on)),
            (None, Some(name)) => says.push((By::Name(name.to_owned()), is_on)),
            // It passes over what says neither, and what says both.
            _ => {}
        }
    }
    Some(says)
}

/// A path as a pattern has it.
fn bare(path: &str) -> &str {
    path.trim_start_matches('/')
}

impl Switches {
    /// By Claude Code's settings and the text of Codex's, none where it has none.
    pub fn new(settings: &Value, codex: Option<&str>, keys: &Keys) -> Self {
        let skills = settings[SKILLS].as_object().into_iter().flatten();
        let skills = skills.filter_map(|(name, state)| {
            let off = match state.as_str()? {
                "off" | "user-invocable-only" => Off::Off,
                "name-only" => Off::Name,
                _ => return None,
            };
            Some((name, off))
        });
        let skills: BTreeMap<&String, Off> = skills.collect();
        let excludes = settings[EXCLUDES].as_array().into_iter().flatten();
        let excludes = excludes
            .filter_map(Value::as_str)
            .map(|own| own.replace('\\', "/"));
        let excludes: Vec<String> = excludes.collect();
        let codex: Result<toml::Value, _> = toml::from_str(codex.unwrap_or_default());
        let codex = codex.ok().and_then(|codex| codex_says(&codex, keys));
        Self {
            names: skills.keys().map(|name| (*name).clone()).collect(),
            skills: skills
                .into_iter()
                .map(|(name, off)| (keys::skill(name), off))
                .collect(),
            globs: Globs::exact(&excludes),
            out: excludes.iter().map(|own| bare(own).to_owned()).collect(),
            codex,
        }
    }

    /// Whether Claude Code leaves a file out: by its very name, whatever signs that has, or by a pattern (both
    /// found with 2.1.358, for a folder called `[ab]` and for one called `a` beside it).
    fn excludes(&self, path: &str) -> bool {
        let globs = || self.globs.as_ref().is_some_and(|own| own.has(bare(path)));
        self.out.contains(bare(path)) || globs()
    }

    /// The skills that are switched, as the settings call them.
    pub fn skills(&self) -> &[String] {
        &self.names
    }

    /// Whether the settings mean this skill by `name`.
    pub fn is_called(item: &Item, name: &str) -> bool {
        let name = keys::skill(name);
        let folder = || by_folder(item).map(|folder| keys::skill(&folder));
        keys::skill(&Skill::of(item).name) == name || folder() == Some(name)
    }

    /// Whether Codex uses the skill of this file, which calls itself `name`: what its settings say last of it holds.
    /// None where they cannot be read.
    pub fn has_codex(&self, path: &str, name: &str, keys: &Keys) -> Option<bool> {
        let path = keys.of(path);
        let mut says = self.codex.as_ref()?.iter().rev();
        let own = says.find(|(by, _)| match by {
            By::File(own) => *own == path,
            By::Name(own) => own == name,
        });
        Some(own.is_none_or(|(_, is_on)| *is_on))
    }

    /// `is_other` says whether another skill is called so itself.
    pub fn of(&self, item: &Item, keys: &Keys, is_other: &dyn Fn(&str) -> bool) -> Option<Off> {
        match (item.kind, item.agent) {
            (Kind::Skill, Agent::Claude) => {
                let named = self.skills.get(&keys::skill(&Skill::of(item).name));
                // It may be called otherwise than its folder, by which some have named it.
                let folder = || {
                    let own = keys::skill(&by_folder(item)?);
                    self.skills.get(&own).filter(|_| !is_other(&own))
                };
                named.or_else(folder).copied()
            }
            (Kind::Skill, Agent::Codex) => {
                let is_on = self.has_codex(&item.path, &item.name, keys);
                (is_on == Some(false)).then_some(Off::Off)
            }
            (Kind::Rule | Kind::Instructions, Agent::Claude) => {
                self.excludes(&item.path).then_some(Off::Off)
            }
            _ => None,
        }
    }
}

/// Where else a file lies by which an agent finds it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Names {
    /// What it is called from each of these folders down. Empty where it lies in one place alone.
    pub within: String,
    /// The other checkouts of its project.
    pub folders: Vec<String>,
    /// The folders that hold nothing but checkouts of the project, or the folders of the accounts: one pattern
    /// stands for all in them, those yet to be made included.
    pub around: Vec<String>,
    /// The folders around its checkouts, however few, in which no other project has a file of its name: a
    /// pattern for all in one of them is for this file alone.
    pub alone: Vec<String>,
}

/// The patterns that leave the file `path` out wherever an agent finds it.
pub fn patterns(path: &str, names: &Names) -> Vec<String> {
    let mut own = vec![path.to_owned()];
    let within = &names.within;
    if within.is_empty() {
        return own;
    }
    own.extend(names.around.iter().map(|up| format!("{up}/*/{within}")));
    let apart = names.folders.iter().filter(|folder| {
        let up = folder.rsplit_once('/').map(|(up, _)| up);
        !names.around.iter().any(|own| Some(own.as_str()) == up)
    });
    own.extend(apart.map(|folder| format!("{folder}/{within}")));
    own
}

/// Whether a pattern of the settings is one of those that leave out the file `path` and no other, whenever it
/// was put there: the checkouts of its project may have been others by then.
pub fn is_of(pattern: &str, path: &str, names: &Names) -> bool {
    let pattern = pattern.replace('\\', "/");
    if pattern == path {
        return true;
    }
    let within = format!("/{}", names.within);
    let Some(folder) = pattern.strip_suffix(&within).filter(|_| within.len() > 1) else {
        return false;
    };
    let around = |own: &String| folder.strip_suffix("/*") == Some(own.as_str());
    names.folders.iter().any(|own| own == folder)
        || names.around.iter().chain(&names.alone).any(around)
}

/// Whether a pattern made of a file's very name could mean others as well.
pub fn has_signs(pattern: &str) -> bool {
    pattern.contains(|sign| "[]{}()*?!+@".contains(sign))
}

/// The first of the patterns that leaves out the file `path`.
pub fn leaves_out(patterns: &[String], path: &str) -> Option<String> {
    let has = |pattern: &&String| {
        let globs = Globs::exact(&[pattern.replace('\\', "/")]);
        globs.is_some_and(|globs| globs.has(bare(path)))
    };
    patterns.iter().find(has).cloned()
}

/// `text`, the settings of Claude Code, with the field `name` as `value` says, and all else in it as its
/// user wrote it. None where it is no settings, which are then left as they are.
fn with_field(text: &str, name: &str, value: Option<&Value>) -> Option<String> {
    if text.trim().is_empty() {
        return with_field("{}", name, value);
    }
    let own = fields(text)?;
    let at = |value: &str| value.as_ptr() as usize - text.as_ptr() as usize;
    let pretty = |value: &Value| {
        let text = serde_json::to_string_pretty(value).unwrap_or_default();
        text.replace('\n', "\n  ")
    };
    let known = own.iter().position(|(own, _)| own == name);
    let mut out = text.to_owned();
    match (known, value) {
        (Some(known), Some(value)) => {
            let was = own[known].1.get();
            out.replace_range(at(was)..at(was) + was.len(), &pretty(value));
        }
        (Some(_), None) if own.len() == 1 => {
            let (open, close) = (text.find('{')? + 1, text.rfind('}')?);
            out.replace_range(open..close, "");
        }
        (Some(known), None) => {
            let was = own[known].1.get();
            let key = text[..at(was)].rfind(&serde_json::to_string(name).ok()?)?;
            let end = at(was) + was.len();
            // With the comma that parted it from the next one, or from the one before.
            let range = match own.get(known + 1) {
                Some((next, value)) => {
                    key..text[..at(value.get())].rfind(&serde_json::to_string(next).ok()?)?
                }
                None => match known.checked_sub(1) {
                    Some(before) => {
                        let before = own[before].1.get();
                        at(before) + before.len()..end
                    }
                    None => key..end,
                },
            };
            out.replace_range(range, "");
        }
        (None, None) => {}
        (None, Some(value)) => {
            let line = format!("{}: {}", serde_json::to_string(name).ok()?, pretty(value));
            match own.last() {
                Some((_, last)) => {
                    let end = at(last.get()) + last.get().len();
                    out.insert_str(end, &format!(",\n  {line}"));
                }
                None => {
                    let open = text.find('{')? + 1;
                    let close = text.rfind('}')?;
                    out.replace_range(open..close, &format!("\n  {line}\n"));
                }
            }
        }
    }
    fields(&out)?;
    Some(out)
}

fn settings(text: &str) -> Option<Value> {
    match text.trim().is_empty() {
        true => Some(json!({})),
        false => serde_json::from_str(text).ok(),
    }
}

/// The skills the settings `text` switch, each by the name it has there. None where it is no settings, or has
/// something else in that field, which is not to be written over.
pub fn entries(text: &str) -> Option<Map<String, Value>> {
    match &settings(text)?[SKILLS] {
        Value::Null => Some(Map::new()),
        Value::Object(own) => Some(own.clone()),
        _ => None,
    }
}

/// The settings `text` with these entries of its skills as they are given, gone where there is none.
pub fn with_entries(text: &str, changes: &[(String, Option<Value>)]) -> Option<String> {
    let mut own = entries(text)?;
    for (name, value) in changes {
        match value {
            Some(value) => drop(own.insert(name.clone(), value.clone())),
            None => own.retain(|known, _| known != name),
        }
    }
    let own = (!own.is_empty()).then_some(Value::Object(own));
    with_field(text, SKILLS, own.as_ref())
}

/// The patterns by which the settings `text` leave files out. None as with their skills.
pub fn patterns_of(text: &str) -> Option<Vec<String>> {
    match &settings(text)?[EXCLUDES] {
        Value::Null => Some(vec![]),
        Value::Array(own) => {
            let own = own.iter().map(|own| own.as_str().map(str::to_owned));
            own.collect()
        }
        _ => None,
    }
}

/// The settings `text` that leave out what `patterns` name and nothing else.
pub fn with_patterns(text: &str, patterns: &[String]) -> Option<String> {
    let own = (!patterns.is_empty()).then(|| json!(patterns));
    with_field(text, EXCLUDES, own.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The settings with these skills switched, on again where there is no word.
    fn with(text: &str, skills: &[(&str, Option<Off>)]) -> Option<String> {
        let own = skills
            .iter()
            .map(|(name, to)| (name.to_string(), to.map(|to| Value::from(to.word()))));
        with_entries(text, &own.collect::<Vec<_>>())
    }

    #[test]
    fn settings_change_by_one_field_alone() {
        let text = "{\n  \"model\": \"fable[1m]\",\n  \"env\": { \"A\": \"1\" },\n\t\"tui\" : \"fullscreen\"\n}\n";
        let off = with(text, &[("docx", Some(Off::Off))]).unwrap();
        assert_eq!(off, "{\n  \"model\": \"fable[1m]\",\n  \"env\": { \"A\": \"1\" },\n\t\"tui\" : \"fullscreen\",\n  \"skillOverrides\": {\n    \"docx\": \"off\"\n  }\n}\n");
        let name = with(&off, &[("docx", Some(Off::Name)), ("pdf", Some(Off::Name))]).unwrap();
        let known = entries(&name).unwrap();
        assert_eq!(
            Value::Object(known),
            json!({"docx": "name-only", "pdf": "name-only"})
        );
        let one = with(&name, &[("docx", None)]).unwrap();
        assert_eq!(
            Value::Object(entries(&one).unwrap()),
            json!({"pdf": "name-only"})
        );
        // With the last of them it is as it was.
        assert_eq!(with(&one, &[("pdf", None)]).unwrap(), text);
        for empty in ["", "{}", " { } "] {
            let own = with(empty, &[("pdf", Some(Off::Off))]).unwrap();
            assert_eq!(
                own.trim(),
                "{\n  \"skillOverrides\": {\n    \"pdf\": \"off\"\n  }\n}"
            );
        }
        assert_eq!(with("{ broken", &[("pdf", Some(Off::Off))]), None);
        // What somebody else has in these fields is not written over.
        for theirs in [r#"{"skillOverrides": "all"}"#, r#"{"skillOverrides": [1]}"#] {
            assert_eq!(with(theirs, &[("pdf", Some(Off::Off))]), None);
        }
        assert_eq!(patterns_of(r#"{"claudeMdExcludes": ["a", 5]}"#), None);
        assert_eq!(
            patterns_of(r#"{"claudeMdExcludes": ["a"]}"#),
            Some(vec!["a".into()])
        );
        assert_eq!(entries("{ broken"), None);
        let first = "{\"skillOverrides\": {\"a\": \"off\"}, \"model\": \"x\"}";
        assert_eq!(with(first, &[("a", None)]).unwrap(), "{\"model\": \"x\"}");
        let alone = "{\"skillOverrides\": {\"a\": \"off\"}}";
        assert_eq!(with(alone, &[("a", None)]).unwrap(), "{}");
    }

    #[test]
    fn a_rule_is_left_out_of_every_checkout_of_its_project() {
        let keys = Keys {
            windows: true,
            home: "C:/Users/me".into(),
            ..Keys::default()
        };
        let own = |all: &[&str]| all.iter().map(|own| own.to_string()).collect::<Vec<_>>();
        let project = Names {
            within: ".claude/rules/web.md".into(),
            folders: own(&[
                "E:/mixed/app-x",
                "E:/trees/App/one",
                "E:/trees/App/three",
                "E:/trees/App/two",
            ]),
            around: own(&["E:/trees/App"]),
            alone: own(&["E:/trees/App"]),
        };
        let rule = "C:/work/app/.claude/rules/web.md";
        let out = patterns(rule, &project);
        assert_eq!(
            out,
            [
                rule,
                "E:/trees/App/*/.claude/rules/web.md",
                "E:/mixed/app-x/.claude/rules/web.md",
            ]
        );
        let text = with_patterns("{}", &out).unwrap();
        let settings: Value = serde_json::from_str(&text).unwrap();
        let off = Switches::new(&settings, None, &keys);
        for path in [rule, "E:/trees/App/new/.claude/rules/web.md"] {
            assert!(off.excludes(path), "{path}");
        }
        assert!(!off.excludes("E:/mixed/other/.claude/rules/web.md"));
        assert_eq!(with_patterns(&text, &[]).unwrap(), "{}");
        // On again takes those of this file and no others, whichever checkouts there were by then.
        for own in out.iter().map(String::as_str).chain([
            "E:/trees/App/one/.claude/rules/web.md",
            "E:\\trees\\App\\two\\.claude\\rules\\web.md",
        ]) {
            assert!(is_of(own, rule, &project), "{own}");
        }
        for other in [
            // Another project has one of that name beside its checkout there.
            "E:/mixed/*/.claude/rules/web.md",
            "**/.claude/rules/web.md",
            "C:/work/app/.claude/rules/**",
            "E:/trees/App/one/.claude/rules/other.md",
            "E:/other/.claude/rules/web.md",
            "C:/work/other/.claude/rules/web.md",
        ] {
            assert!(!is_of(other, rule, &project), "{other}");
        }
        let left = own(&["**/tone.md", "C:/work/app/.claude/rules/**"]);
        assert_eq!(leaves_out(&left, rule), Some(left[1].clone()));
        assert_eq!(leaves_out(&left[..1], rule), None);
        // Each account names one for every project by a path of its own.
        let all = "C:/Users/me/.claude/rules/tone.md";
        let accounts = Names {
            within: "rules/tone.md".into(),
            around: own(&["D:/data/profiles/claude"]),
            ..Names::default()
        };
        assert_eq!(
            patterns(all, &accounts),
            [all, "D:/data/profiles/claude/*/rules/tone.md"]
        );
        assert_eq!(patterns(all, &Names::default()), [all]);
        assert!(!is_of(
            "C:/Users/me/.claude/rules/x.md",
            all,
            &Names::default()
        ));
    }

    #[test]
    fn a_path_that_begins_at_the_root_is_one_too() {
        let keys = Keys {
            home: "/home/me".into(),
            wsl: Some("Ubuntu".into()),
            ..Keys::default()
        };
        let settings = json!({EXCLUDES: ["/home/me/app/CLAUDE.md", "**/.claude/rules/x.md", 5]});
        let off = Switches::new(&settings, Some("[[skills.config]]\npath = \"/home/me/.codex/skills/a/SKILL.md\"\nenabled = false\n"), &keys);
        assert!(off.excludes("/home/me/app/CLAUDE.md") && off.excludes("/srv/.claude/rules/x.md"));
        assert!(!off.excludes("/home/me/other/CLAUDE.md"));
        let codex = |path: &str| off.has_codex(path, "own", &keys);
        assert_eq!(codex("/home/me/.codex/skills/a/SKILL.md"), Some(false));
        assert_eq!(codex("/home/me/.codex/skills/b/SKILL.md"), Some(true));
    }

    /// Asked of a real Codex 0.180 on 2026-12-28: it has each by its file or by its name, what stands last of one holds,
    /// and it lists no skill at all with settings that are otherwise.
    #[test]
    fn what_codex_s_settings_say_of_a_skill_is_known_or_not_told() {
        let path = "/home/me/.codex/skills/a/SKILL.md";
        let own = |more: &str| format!("[[skills.config]]\n{more}\n");
        let by_file = |is_on: bool| own(&format!("path = \"{path}\"\nenabled = {is_on}"));
        let by_name = |name: &str| own(&format!("name = \"{name}\"\nenabled = false"));
        for (settings, is_on) in [
            (Some("model = \"x\"".to_owned()), Some(true)),
            (Some("[skills]\nmore = 1".into()), Some(true)),
            (Some(by_file(false)), Some(false)),
            (Some(by_name("paint")), Some(false)),
            (Some(by_name("other")), Some(true)),
            (Some(by_name("paint") + &by_file(true)), Some(true)),
            (Some(by_file(true) + &by_name("paint")), Some(false)),
            (
                Some(own(&format!(
                    "path = \"{path}\"\nname = \"paint\"\nenabled = false"
                ))),
                Some(true),
            ),
            (Some(own("enabled = false")), Some(true)),
            (None, Some(true)),
            // As nobody knows them.
            (Some("?".into()), None),
            (Some("skills = 1".into()), None),
            (Some("[skills]\nconfig = \"all\"".into()), None),
            (Some("[skills.config]\npath = \"x\"".into()), None),
            (Some(own("path = 1\nenabled = false")), None),
            (Some(own("name = \"paint\"")), None),
            (Some(own("path = \"x\"\nenabled = \"no\"")), None),
        ] {
            let keys = Keys::default();
            let switches = Switches::new(&Value::Null, settings.as_deref(), &keys);
            let known = switches.has_codex(path, "paint", &keys);
            assert_eq!(known, is_on, "{settings:?}");
        }
    }
}
