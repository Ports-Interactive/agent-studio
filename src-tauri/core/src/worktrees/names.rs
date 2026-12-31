//! The two names of the folder a chat works in that has a reused worktree (slots.rs). Its own is the chat's for
//! good: windows, other devices and all that is saved of the chat know the folder by it, and for as long as the
//! chat has a worktree it leads there. The worktree's is the one its CLI works in, since what is built there
//! holds the folder's name, and the next chat goes on with what was built.
//!
//! What goes between the two is told apart as it goes through the CLI's pipe (`pool::Process`): what the CLI
//! says names the chat's own folder, and what it is told names the worktree. So nothing outside a CLI ever holds
//! the name of a folder that is another chat's tomorrow.
use super::Place;
use crate::memories::{files::as_written, watch::from_git_bash};
use regex::Regex;
use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, LazyLock, Mutex, PoisonError, Weak};

/// Stands for the chat's own folder in what its agent is told, where that is to read of it by this name. The
/// letters around it are nobody's: Unicode gives them no meaning.
pub const OWN: &str = "\u{e0a5}own-folder\u{e0a5}";

/// What parts the folders of a path, by whichever program and within however many layers of JSON it was written, with the
/// dots that stay where they are.
const PARTS: &str = r"[\\/]+(?:\.[\\/]+)*";

#[derive(Debug)]
pub struct Names {
    place: Place,
    /// The chat's own folder, and the worktree it works in.
    pub own: String,
    pub at: String,
    /// The worktrees it worked in before, which other chats may have by now.
    pub before: Vec<String>,
    is_at: Folder,
    is_own: Folder,
    was: Vec<Folder>,
}

/// A folder as texts name it, by its whole path. How that begins differs with who writes it: `E:\`, `/e/` in Git Bash,
/// `/mnt/e/` in WSL, `~/`, or the share by which Windows reaches a distribution.
#[derive(Debug)]
struct Folder {
    /// All of the path but for the folder's own name, and then that.
    path: Regex,
    /// The end of it, which is found at once: nearly no text has it.
    end: Regex,
    name: String,
    /// The folder it lies in, by its real name on this computer's own system.
    within: Option<String>,
}

/// The names of the folders chats work in, by the chats' ids, for whoever hears of a call of theirs on another way
/// than their CLIs' pipes (reservations/codex_gate.rs). They go with whoever holds them: a CLI that rests between two
/// replies has its own, which each reply reads anew.
static KNOWN: Mutex<Option<HashMap<String, Vec<Weak<Names>>>>> = Mutex::new(None);

/// Those of the folder `chat` works in, where it has a worktree by turns or had one.
pub fn of(chat: &str) -> Option<Arc<Names>> {
    let known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let mut own = known.as_ref()?.get(chat)?.iter().rev();
    own.find_map(Weak::upgrade)
}

/// Where the folders of chats in distributions lead, by the distribution and the folder: Windows reaches both
/// through a share that says nothing of links (`folders::reached`).
static LEADS: Mutex<Option<HashMap<(String, String), String>>> = Mutex::new(None);

/// Notes that the folder `own` of a chat leads to `at` in a distribution, or nowhere any more.
pub(super) fn lead(distribution: &str, own: &str, at: Option<&str>) {
    let mut known = LEADS.lock().unwrap_or_else(PoisonError::into_inner);
    let known = known.get_or_insert_with(HashMap::new);
    let key = (distribution.to_lowercase(), own.to_owned());
    match at {
        Some(at) => drop(known.insert(key, at.into())),
        None => drop(known.remove(&key)),
    }
}

/// The path `path` of a distribution as it is reached there, where it is in the folder of a chat that leads
/// elsewhere.
pub fn leads(distribution: &str, path: &str) -> Option<String> {
    let known = LEADS.lock().unwrap_or_else(PoisonError::into_inner);
    let known = known.as_ref().filter(|known| !known.is_empty())?;
    let distribution = distribution.to_lowercase();
    let mut ends = path.match_indices('/').map(|(at, _)| at).skip(1);
    let ends = std::iter::from_fn(|| ends.next()).chain([path.len()]);
    let mut within = ends.filter_map(|end| {
        let at = known.get(&(distribution.clone(), path[..end].to_owned()))?;
        Some(format!("{at}{}", &path[end..]))
    });
    within.next()
}

/// The folder a path lies in.
pub(super) fn within(path: &str) -> Option<String> {
    split(path).map(|(within, _)| within.to_owned())
}

/// Whether two folders lie side by side.
pub(super) fn are_beside(place: &Place, one: &str, other: &str) -> bool {
    let folders = split(one).zip(split(other));
    folders.is_some_and(|(one, other)| place.is_same(one.0, other.0))
}

/// The folder a path lies in, and its own name.
fn split(path: &str) -> Option<(&str, &str)> {
    let path = path.trim_end_matches(['/', '\\']);
    let at = path.rfind(['/', '\\'])?;
    Some((&path[..at], &path[at + 1..]))
}

/// How a character of a path is written, as a regular expression. What is neither a letter nor a number has the sign before it by
/// which a shell takes it for one of the path, or stands as its numbers in an address.
fn loosely(own: char) -> String {
    let text = own.to_string();
    let plain = regex::escape(&text);
    if own.is_ascii_alphanumeric() || "-_.".contains(own) {
        return plain;
    }
    let numbers = text.bytes().map(|byte| format!("%{byte:02X}"));
    let numbers: String = numbers.collect();
    format!(r"(?:[\\`^]*{plain}|(?i:{numbers}))")
}

/// How a path to the folder `within` is written, as a regular expression.
fn ways(place: &Place, within: &str) -> String {
    let parts = within.split(['/', '\\']);
    let parts: Vec<&str> = parts.filter(|part| !part.is_empty()).collect();
    let is_drive = |part: &&&str| part.len() == 2 && part.ends_with(':');
    let drive = parts.first().filter(is_drive).map(|drive| &drive[..1]);
    let parts = &parts[drive.iter().count()..];
    let written = |parts: &[&str]| -> String {
        let named = |part: &str| part.chars().map(loosely).collect::<String>();
        let parts = parts.iter().map(|part| named(part));
        parts.map(|part| format!("{PARTS}{part}")).collect()
    };
    let whole = written(parts);
    let mut ways = vec![match (drive, place) {
        (Some(drive), _) => format!("(?:{drive}:|/(?:mnt/|cygdrive/)?{drive}){whole}"),
        (None, Place::Wsl(distribution)) => {
            let distribution = regex::escape(distribution);
            format!(r"(?:(?i:wsl(?:\.localhost|\$){PARTS}{distribution}))?{whole}")
        }
        (None, Place::Here) => whole,
    }];
    // From its user's own folder on.
    let home = match parts.first().map(|first| first.to_lowercase()).as_deref() {
        Some("users" | "home") => 2,
        Some("root") => 1,
        _ => 0,
    };
    if home > 0 && parts.len() >= home {
        const HOME: &str =
            r"(?:~|\$HOME|\$\{HOME\}|%USERPROFILE%|\$env:USERPROFILE|\$\{env:USERPROFILE\})";
        ways.push(format!("{HOME}{}", written(&parts[home..])));
    }
    ways.join("|")
}

/// The end of `text`, of about so many bytes.
fn tail(text: &str, bytes: usize) -> &str {
    let mut from = text.len().saturating_sub(bytes);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    &text[from..]
}

/// Whether a path begins where `before` ends, rather than go on there from another folder or drive.
fn begins(before: &str) -> bool {
    /// Letters before a path that are none of it: a line break and the like as JSON writes them, a colour as terminals
    /// are told of it, and an option that has its folder right after it, as compilers do.
    static SIGNS: LazyLock<Regex> = LazyLock::new(|| {
        let colour = r"(?:\x1b|\\(?:u001[bB]|x1[bB]|033|e))\[[0-9;?]*[A-Za-z]";
        let option = r#"(?:^|[\s"'=,;(])-[A-Za-z]"#;
        let signs = format!(r"(?:\\[bfnrtv]|\\u[0-9a-fA-F]{{4}}|{colour}|{option})$");
        Regex::new(&signs).expect("it is one")
    });
    let before = tail(before, 64);
    if before.ends_with(|own: char| own.is_ascii_alphanumeric()) && SIGNS.is_match(before) {
        return true;
    }
    let mut before = before.chars().rev();
    match before.next() {
        None => true,
        Some(':') => {
            let is_letter = before.next().is_some_and(|own| own.is_ascii_alphabetic());
            !is_letter || before.next().is_some_and(char::is_alphanumeric)
        }
        Some(own) => !(own.is_alphanumeric() || "._-~$%".contains(own)),
    }
}

/// Whether a path goes on with its last name where `rest` begins.
fn goes_on(rest: &str) -> bool {
    let is_named = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
    let mut rest = rest.chars();
    match rest.next() {
        // At the end of a sentence it does not.
        Some('.') => rest.next().is_some_and(is_named),
        next => next.is_some_and(is_named),
    }
}

impl Folder {
    fn new(place: &Place, path: &str) -> Option<Self> {
        let (within, name) = split(path)?;
        let parent = split(within).map_or(within, |(_, parent)| parent);
        if parent.is_empty() || parent.ends_with(':') || name.is_empty() {
            return None;
        }
        let mut ways = ways(place, within);
        let mut parents = regex::escape(parent);
        let real = (*place == Place::Here)
            .then(|| super::real(within))
            .flatten();
        // Where a folder of it is a link, programs tell of it by its real path as well.
        if let Some(real) = &real {
            if !place.is_same(real, within) {
                ways = format!("{ways}|{}", self::ways(place, real));
                let parent = split(real).map_or(String::new(), |(_, own)| regex::escape(own));
                parents = format!("{parents}|{parent}");
            }
        }
        let case = match cfg!(windows) && *place == Place::Here {
            true => "(?i)",
            false => "",
        };
        let last = regex::escape(name);
        let path = Regex::new(&format!("{case}((?:{ways}){PARTS}){last}")).ok()?;
        let end = Regex::new(&format!("{case}(?:{parents}){PARTS}{last}")).ok()?;
        Some(Self {
            path,
            end,
            name: name.into(),
            within: real,
        })
    }

    /// Where `text` names the folder or something in it: where that begins, and the place of the folder's own name.
    fn places<'a>(&'a self, text: &'a str) -> impl Iterator<Item = (usize, Range<usize>)> + 'a {
        let found = self
            .end
            .is_match(text)
            .then(|| self.path.captures_iter(text));
        found.into_iter().flatten().filter_map(|found| {
            let (whole, within) = (found.get(0)?, found.get(1)?);
            let is_it = begins(&text[..whole.start()]) && !goes_on(&text[whole.end()..]);
            is_it.then(|| (whole.start(), within.end()..whole.end()))
        })
    }

    fn is_in(&self, text: &str) -> bool {
        self.places(text).next().is_some()
    }

    /// Whether `path` leads there from `cwd`, by its names or by another one of a folder it lies in, as by a short one of
    /// Windows or by a link. One that leads to the folder itself is another chat's, which may be asked about.
    fn is_led_to(&self, cwd: &str, path: &str) -> bool {
        let path = from_git_bash(&as_written(path));
        let is_whole = path.starts_with(['/', '\\']) || path.get(1..2) == Some(":");
        let goes_back = path.contains("..");
        let led = leads_to(cwd, &path);
        if goes_back && self.is_in(&led) {
            return true;
        }
        let within = self.within.as_ref().filter(|_| is_whole || goes_back);
        let Some(within) = within else {
            return false;
        };
        let is_name = |own: &str| match cfg!(windows) {
            true => own.eq_ignore_ascii_case(&self.name),
            false => own == self.name,
        };
        let ends = led.match_indices('/').map(|(at, _)| at).chain([led.len()]);
        let mut folders = ends.filter_map(|end| split(&led[..end]));
        folders.any(|(parent, name)| {
            is_name(name)
                && super::real(parent).is_some_and(|real| Place::Here.is_same(&real, within))
        })
    }

    /// Whether `text` names the folder or something in it, also by a path that goes there from `cwd` or by way of others.
    fn is_named(&self, text: &str, cwd: &str) -> bool {
        const QUOTES: [char; 3] = ['"', '\'', '`'];
        // A sign before a space says that this is one of the path.
        const SPACE: &str = "\u{e0a6}";
        let is_end = |own: char| own.is_whitespace() || "\"'`|<>;,()=&".contains(own);
        let goes = |cwd: &str, own: &str| {
            let own = own.replace(SPACE, " ");
            self.is_led_to(cwd, &own) || self.is_from_disk(cwd, &own)
        };
        let mut steps = steps(text, cwd).into_iter().map(|(cwd, step)| {
            // What a shell calls the folder it is in.
            let step = in_here(step, &cwd.replace(' ', SPACE));
            (cwd, step)
        });
        // It is one path itself, or has some in quotes, where a space is one of theirs, or as words.
        self.is_in(text)
            || steps.any(|(cwd, step)| {
                let goes = |own: &str| goes(&cwd, own);
                let spaced = step.replace("\\ ", SPACE);
                QUOTES.iter().any(|sign| step.split(*sign).any(goes))
                    || spaced.split(is_end).any(goes)
            })
    }

    /// Whether all of `text` is one path to the folder or to something in it, as far as that can be told.
    fn is_all_of(&self, text: &str, cwd: &str) -> bool {
        let text = text.trim().trim_matches(['"', '\'', '`', '@']);
        let text = text.strip_prefix("file://").unwrap_or(text);
        let text = &*as_written(text);
        let is_from_start = |(at, _): (usize, Range<usize>)| ["", "/"].contains(&&text[..at]);
        !text.contains('\n')
            && (self.places(text).next().is_some_and(is_from_start)
                || self.is_led_to(cwd, text)
                || self.is_from_disk(cwd, text))
    }

    fn is_from_disk(&self, cwd: &str, path: &str) -> bool {
        on_its_disk(cwd, path).is_some_and(|path| self.is_in(&path))
    }

    /// `text` with the folder `to` in the place of this one, which lies beside it.
    fn swapped<'a>(&self, text: &'a str, to: &Self) -> Cow<'a, str> {
        let mut swapped = String::new();
        let mut from = 0;
        for (_, place) in self.places(text) {
            swapped.push_str(&text[from..place.start]);
            swapped.push_str(&to.name);
            from = place.end;
        }
        if from == 0 {
            return Cow::Borrowed(text);
        }
        swapped.push_str(&text[from..]);
        Cow::Owned(swapped)
    }
}

/// What a command does one after the other, each with the folder a shell is in by then that began in `cwd`. The whole of it comes
/// first, as if it stayed there.
fn steps<'a>(text: &'a str, cwd: &str) -> Vec<(String, &'a str)> {
    static ENDS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"&&|\|\||[;\n|]").expect("it is one"));
    static GOES: LazyLock<Regex> = LazyLock::new(|| {
        let goes = r"(?:cd|chdir|pushd|sl|set-location|push-location)";
        let says = r"(?:/d|--|-(?:literal)?path)";
        let to = r#"("[^"]*"|'[^']*'|(?:[^\s"'\\]|\\.)+)"#;
        let all = format!(r"^\s*(?i:{goes}\s+(?:{says}\s+)*){to}\s*$");
        Regex::new(&all).expect("it is one")
    });
    let mut steps = vec![(cwd.to_owned(), text)];
    let mut at = cwd.to_owned();
    for step in ENDS.split(text) {
        if at != cwd {
            steps.push((at.clone(), step));
        }
        let to = GOES.captures(step).and_then(|found| found.get(1));
        if let Some(to) = to {
            let to = in_here(to.as_str().trim_matches(['"', '\'']), &at);
            at = leads_to(&at, &from_git_bash(&to));
        }
    }
    steps
}

/// `text` with the folder `cwd` where it says that of a shell.
fn in_here<'a>(text: &'a str, cwd: &str) -> Cow<'a, str> {
    static HERE: LazyLock<Regex> = LazyLock::new(|| {
        let here =
            r"\$\{(?:env:)?PWD\}|\$(?:env:)?PWD(?:\.Path)?\b|%CD%|\$\(pwd\)|\$\(Get-Location\)";
        Regex::new(&format!("(?i:{here})")).expect("it is one")
    });
    HERE.replace_all(text, regex::NoExpand(cwd))
}

/// Where the path `path` leads from the folder `cwd`, by its names alone.
fn leads_to(cwd: &str, path: &str) -> String {
    // The folder an option has right after it.
    let path = match path.strip_prefix('-').and_then(|_| path.find("..")) {
        Some(at) => &path[at..],
        None => path,
    };
    let parts = ['/', '\\'];
    let is_whole = path.starts_with(['/', '\\', '~', '$', '%']) || path.get(1..2) == Some(":");
    let from = if is_whole { "" } else { cwd };
    let root = if is_whole { path } else { cwd };
    let mut led: Vec<&str> = Vec::new();
    for part in from.split(parts).chain(path.split(parts)) {
        match part {
            "" | "." => {}
            ".." => drop(led.pop()),
            part => led.push(part),
        }
    }
    let begins = if root.starts_with(parts) { "/" } else { "" };
    format!("{begins}{}", led.join("/"))
}

/// Where `path` leads on the disk of `cwd`, where it begins at the top of one and does not say which: so Windows takes it.
fn on_its_disk(cwd: &str, path: &str) -> Option<String> {
    let separators = path.bytes().take_while(|own| b"/\\".contains(own));
    let is_rooted = separators.count() == 1;
    let disk = cwd.get(..2).filter(|own| own.ends_with(':') && is_rooted)?;
    Some(format!("{disk}{}", leads_to("", path)))
}

/// What the records a chat's CLI keeps call the folder it worked in: every worktree it ever had by turns.
#[derive(Debug)]
pub struct Worked {
    own: Folder,
    was: Vec<Folder>,
}

impl Worked {
    /// Of a chat whose folder is `own`, which had these worktrees.
    pub(super) fn new<'a>(
        place: &Place,
        own: &str,
        had: impl Iterator<Item = &'a String>,
    ) -> Option<Self> {
        let had = had.filter(|had| are_beside(place, own, had));
        let was: Vec<Folder> = had.filter_map(|had| Folder::new(place, had)).collect();
        let own = Folder::new(place, own)?;
        (!was.is_empty()).then_some(Self { own, was })
    }

    /// A line of such a record, with the chat's own folder in place of each.
    pub fn said<'a>(&self, line: &'a [u8]) -> Cow<'a, [u8]> {
        let Ok(text) = std::str::from_utf8(line) else {
            return Cow::Borrowed(line);
        };
        let mut said = Cow::Borrowed(text);
        for was in &self.was {
            if let Cow::Owned(swapped) = was.swapped(&said, &self.own) {
                said = Cow::Owned(swapped);
            }
        }
        match said {
            Cow::Owned(said) => Cow::Owned(said.into_bytes()),
            Cow::Borrowed(_) => Cow::Borrowed(line),
        }
    }
}

impl Names {
    /// The names of a chat's folder `own` that leads to the worktree `at`, which lies beside it.
    pub(crate) fn new(place: &Place, own: &str, at: &str, before: &[String]) -> Option<Self> {
        if !are_beside(place, own, at) {
            return None;
        }
        let before = before.iter().filter(|was| !place.is_same(was, at));
        let before: Vec<String> = before.cloned().collect();
        Some(Self {
            is_at: Folder::new(place, at)?,
            is_own: Folder::new(place, own)?,
            was: before
                .iter()
                .filter_map(|was| Folder::new(place, was))
                .collect(),
            place: place.clone(),
            own: own.into(),
            at: at.into(),
            before,
        })
    }

    /// Has them be known as those of the folder `chat` works in.
    pub fn are_of(self: &Arc<Self>, chat: &str) {
        let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
        let known = known.get_or_insert_with(HashMap::new);
        known.retain(|_, own| {
            own.retain(|own| own.strong_count() > 0);
            !own.is_empty()
        });
        let own = known.entry(chat.into()).or_default();
        own.retain(|own| !std::ptr::eq(own.as_ptr(), Arc::as_ptr(self)));
        own.push(Arc::downgrade(self));
    }

    /// Whether the folder has two names, rather than one that a chat had before.
    fn are_two(&self) -> bool {
        !self.place.is_same(&self.own, &self.at)
    }

    /// What the CLI says, with the chat's own folder in place of the worktree.
    pub fn outward<'a>(&self, said: &'a str) -> Cow<'a, str> {
        match self.are_two() {
            true => self.is_at.swapped(said, &self.is_own),
            false => Cow::Borrowed(said),
        }
    }

    /// The same of a line of JSON, which is anybody's from then on. What it tells of a file's own content stays as that
    /// is: whoever undoes an edit looks for just that in the file.
    pub fn said(&self, line: String) -> String {
        // JSON may write what parts folders by its number as well.
        const PARTS: [&str; 4] = [r"\u005c", r"\u005C", r"\u002f", r"\u002F"];
        let may_name = |line: &str| {
            self.is_at.end.is_match(line) || PARTS.iter().any(|part| line.contains(part))
        };
        if !self.are_two() || !may_name(&line) {
            return line;
        }
        match serde_json::from_str::<serde_json::Value>(&line) {
            Ok(mut said) if said.is_object() || said.is_array() => {
                self.retells(&mut said);
                said.to_string()
            }
            _ => self.outward(&line).into_owned(),
        }
    }

    fn retells(&self, said: &mut serde_json::Value) {
        match said {
            serde_json::Value::String(text) => {
                if let Cow::Owned(told) = self.outward(text) {
                    *text = told;
                }
            }
            serde_json::Value::Array(all) => all.iter_mut().for_each(|one| self.retells(one)),
            serde_json::Value::Object(all) => {
                let is_file = all.iter().any(|(key, own)| {
                    let key = key.as_str();
                    EDITS.contains(&key)
                        || NAMES_FILE.contains(&key) && own.is_string()
                        || key == "type" && own == "create"
                });
                let is_content =
                    |key: &str| EDITS.contains(&key) || is_file && CONTENT.contains(&key);
                let told = all.iter_mut();
                told.filter(|(key, _)| !is_content(key))
                    .for_each(|(_, one)| self.retells(one));
            }
            _ => {}
        }
    }

    /// A line of JSON the CLI is told, with the worktree in place of the chat's own folder.
    pub fn inward<'a>(&self, told: &'a str) -> Cow<'a, str> {
        let swapped = match self.are_two() {
            true => self.is_own.swapped(told, &self.is_at),
            false => Cow::Borrowed(told),
        };
        if !swapped.contains(OWN) {
            return swapped;
        }
        let own = serde_json::json!(self.own).to_string();
        Cow::Owned(swapped.replace(OWN, own.trim_matches('"')))
    }

    /// A path in the chat's own folder in words its agent reads as that (`OWN`), or none where it is another.
    pub fn in_own(&self, path: &str) -> Option<String> {
        let own = self.own.trim_end_matches(['/', '\\']);
        let path = as_written(path);
        let rest = path.get(own.len()..)?;
        self.place
            .inside(&path, own)
            .then(|| format!("{OWN}{rest}"))
    }

    /// A folder of the chat's own as it is in the worktree.
    pub fn real(&self, path: &str) -> String {
        let own = self.own.trim_end_matches(['/', '\\']);
        let plain = as_written(path);
        let rest = plain
            .get(own.len()..)
            .filter(|_| self.place.inside(&plain, own));
        match rest {
            Some(rest) => format!("{}{rest}", self.at.trim_end_matches(['/', '\\'])),
            None => path.into(),
        }
    }

    /// The answer to a call by which Codex uses one of Agent Studio's own tools, for which no hook asks, where it is
    /// refused (`refuses`).
    pub fn refuses_codex(
        &self,
        value: &serde_json::Value,
        cwd: Option<&str>,
    ) -> Option<serde_json::Value> {
        let is_call = value["method"] == "item/tool/call";
        let why = self
            .refuses(&value["params"]["arguments"], cwd)
            .filter(|_| is_call)?;
        let says = serde_json::json!([{"type": "inputText", "text": why}]);
        Some(
            serde_json::json!({"id": value["id"], "result": {"success": false, "contentItems": says}}),
        )
    }

    /// Why a call is refused that works in a worktree the chat had before, by what `input` holds of it or by the
    /// folder `cwd` it runs in: the files there can be another chat's by now.
    pub fn refuses(&self, input: &serde_json::Value, cwd: Option<&str>) -> Option<String> {
        let cwd = leads_to("", &as_written(cwd.unwrap_or(&self.at)));
        // A call can say itself where it runs, from where the paths in it go then.
        let from = match runs_in(input).map(as_written) {
            Some(own) => {
                let from = [Some(leads_to(&cwd, &own)), on_its_disk(&cwd, &own)];
                from.into_iter().flatten().collect()
            }
            None => vec![cwd.clone()],
        };
        let mut was = self.before.iter().zip(&self.was);
        let (was, _) = was.find(|(_, was)| {
            let is_there = |at: &String| was.is_in(at) || was.is_led_to("", at);
            let works =
                |from: &String| is_there(from) || works_in(was, input, Says::Anything, from);
            is_there(&cwd) || from.iter().any(works)
        })?;
        Some(format!(
            "{was} is no longer this chat's worktree and can be another chat's now. This one works in {} since, where its files are. Run the call again with that folder.",
            self.at
        ))
    }
}

/// By which a line of a CLI tells of a file, and what it says of what is in the file, before or after an edit: Claude
/// Code's tools and their results, Codex's changes, the Agent Client Protocol's. `EDITS` say that whatever is beside
/// them, for a result does not always name its file again, and `CONTENT` only where something else tells of a file.
const NAMES_FILE: [&str; 4] = ["file_path", "filePath", "notebook_path", "path"];
const EDITS: [&str; 12] = [
    "old_string",
    "new_string",
    "old_source",
    "new_source",
    "oldString",
    "newString",
    "originalFile",
    "structuredPatch",
    "unified_diff",
    "oldText",
    "newText",
    "file_text",
];
const CONTENT: [&str; 3] = ["content", "edits", "diff"];

/// How far what a call holds says where it works, by what that is called.
#[derive(Clone, Copy)]
enum Says {
    /// Whatever path it names is one the call works on.
    Where,
    /// Nobody knows: it does where all of it is one path.
    Anything,
    /// It is what a file is to hold, or words for somebody: these may tell of any folder.
    Words,
}

impl Says {
    /// By its key, within something that says so much.
    fn of(key: &str, within: Self) -> Self {
        match key {
            key if WHERE.contains(&key) => Self::Where,
            key if EDITS.contains(&key) || CONTENT.contains(&key) || WORDS.contains(&key) => {
                Self::Words
            }
            _ => within,
        }
    }
}

const WORDS: [&str; 12] = [
    "message",
    "prompt",
    "text",
    "description",
    "title",
    "caption",
    "purpose",
    "body",
    "comment",
    "question",
    "instructions",
    "query",
];
const WHERE: [&str; 16] = [
    "command",
    "cmd",
    "script",
    "file_path",
    "filePath",
    "notebook_path",
    "path",
    "paths",
    "file",
    "files",
    "folder",
    "cwd",
    "workdir",
    "directory",
    "pattern",
    "glob",
];

/// The files a patch works on, which its headers say, and none of what it writes. None where `text` is no patch.
fn patched(text: &str) -> Option<impl Iterator<Item = &str>> {
    let is_one = text.trim_start().starts_with("*** Begin Patch");
    let headers = text.lines().filter_map(|line| line.strip_prefix("*** "));
    // Each is one path, whatever stands in it.
    let files = headers.filter_map(|says| says.split_once(": ").map(|(_, file)| file));
    is_one.then_some(files)
}

/// The folder a call says that it runs in.
fn runs_in(input: &serde_json::Value) -> Option<&str> {
    let all = input.as_object()?;
    let own = ["workdir", "cwd"]
        .iter()
        .find_map(|key| all.get(*key)?.as_str());
    own.or_else(|| all.values().find_map(runs_in))
}

/// Whether a call that runs in `cwd` works in the folder `was`, by what it holds.
fn works_in(was: &Folder, input: &serde_json::Value, says: Says, cwd: &str) -> bool {
    match (input, says) {
        (serde_json::Value::String(text), Says::Where | Says::Anything) => match patched(text) {
            Some(mut files) => files.any(|file| was.is_all_of(file, cwd)),
            None if matches!(says, Says::Where) => was.is_named(text, cwd),
            None => was.is_all_of(text, cwd),
        },
        (serde_json::Value::Array(all), _) => all.iter().any(|one| works_in(was, one, says, cwd)),
        (serde_json::Value::Object(all), _) => all
            .iter()
            .any(|(key, one)| works_in(was, one, Says::of(key, says), cwd)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const OWNS: &str = r"E:\work\agent-studio-worktrees\app\fix-login-1a2b3c";
    const AT: &str = r"E:\work\agent-studio-worktrees\app\3";

    fn here() -> Names {
        let before = [
            r"E:\work\agent-studio-worktrees\app\1".to_owned(),
            AT.into(),
        ];
        Names::new(&Place::Here, OWNS, AT, &before).unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn what_a_cli_says_names_the_chat_s_own_folder() {
        let names = here();
        for (said, told) in [
            (
                r"in E:\work\agent-studio-worktrees\app\3.",
                r"in E:\work\agent-studio-worktrees\app\fix-login-1a2b3c.",
            ),
            (
                r"E:\work\agent-studio-worktrees\app\3\src\a.rs:12",
                r"E:\work\agent-studio-worktrees\app\fix-login-1a2b3c\src\a.rs:12",
            ),
            (
                "/e/work/agent-studio-worktrees/app/3/src",
                "/e/work/agent-studio-worktrees/app/fix-login-1a2b3c/src",
            ),
            (
                "cd /mnt/e/work/agent-studio-worktrees/app/3 && ls",
                "cd /mnt/e/work/agent-studio-worktrees/app/fix-login-1a2b3c && ls",
            ),
            (
                "file:///E:/work/agent-studio-worktrees/app/3/index.html",
                "file:///E:/work/agent-studio-worktrees/app/fix-login-1a2b3c/index.html",
            ),
            // Right after a line break, which JSON writes as a letter, or a colour, and as a compiler's option.
            (
                "Written to\nE:\\work\\agent-studio-worktrees\\app\\3\\a.md\n\t/e/work/agent-studio-worktrees/app/3",
                "Written to\nE:\\work\\agent-studio-worktrees\\app\\fix-login-1a2b3c\\a.md\n\t/e/work/agent-studio-worktrees/app/fix-login-1a2b3c",
            ),
            (
                "\u{1b}[36mE:\\work\\agent-studio-worktrees\\app\\3\u{1b}[39m",
                "\u{1b}[36mE:\\work\\agent-studio-worktrees\\app\\fix-login-1a2b3c\u{1b}[39m",
            ),
            (
                r"cl -IE:\work\agent-studio-worktrees\app\3\include",
                r"cl -IE:\work\agent-studio-worktrees\app\fix-login-1a2b3c\include",
            ),
            (
                r"E:\work\agent-studio-worktrees\.\app\.\3\a.rs",
                r"E:\work\agent-studio-worktrees\.\app\.\fix-login-1a2b3c\a.rs",
            ),
            (
                "E:/work//agent-studio-worktrees/app//3//a.rs",
                "E:/work//agent-studio-worktrees/app//fix-login-1a2b3c//a.rs",
            ),
        ] {
            assert_eq!(names.outward(said), told);
            // The same within JSON, and within JSON that is a string of another.
            let once = json!({ "text": said }).to_string();
            let twice = json!({ "input": once }).to_string();
            let read = |text: &str| -> serde_json::Value { serde_json::from_str(text).unwrap() };
            assert_eq!(read(&names.outward(&once))["text"], told);
            let inner = read(&names.outward(&twice))["input"]
                .as_str()
                .unwrap()
                .to_owned();
            assert_eq!(read(&inner)["text"], told);
            assert_eq!(read(&names.said(once))["text"], told);
            // And back again, as it is told something.
            assert_eq!(names.inward(told), said);
            assert_eq!(
                read(&names.inward(&json!({ "text": told }).to_string()))["text"],
                said
            );
        }
    }

    #[test]
    fn other_folders_stay_as_they_are() {
        let names = here();
        for other in [
            r"E:\work\agent-studio-worktrees\app\30\src",
            r"E:\work\agent-studio-worktrees\app\3-old",
            r"E:\work\agent-studio-worktrees\app\3.removing",
            r"E:\work\agent-studio-worktrees\other\3\src",
            r"E:\work\agent-studio-worktrees\app",
            r"C:\code\app\3",
            // As Claude Code calls the folder of a project's transcripts.
            r"C:\Users\a\.claude\projects\E--work-agent-studio-worktrees-app-3\x.jsonl",
            // Of the same end on another disk, or in another folder.
            r"F:\work\agent-studio-worktrees\app\3\report.md",
            r"E:\archive\agent-studio-worktrees\app\3\report.md",
            r"E:\archive\work\agent-studio-worktrees\app\3\report.md",
            "/f/work/agent-studio-worktrees/app/3/report.md",
            "/backup/e/work/agent-studio-worktrees/app/3/report.md",
        ] {
            assert!(matches!(names.outward(other), Cow::Borrowed(_)), "{other}");
        }
        assert!(matches!(names.inward("nothing of it"), Cow::Borrowed(_)));
    }

    #[test]
    fn a_folder_in_app_data_is_told_by_more_than_its_last_names() {
        let own = "/home/a/.local/share/studio/worktrees/app/fix-1a2b3c";
        let at = "/home/a/.local/share/studio/worktrees/app/2";
        let names = Names::new(&Place::Wsl("Ubuntu".into()), own, at, &[]).unwrap();
        assert_eq!(
            names.outward(&format!("{at}/a.txt")),
            format!("{own}/a.txt")
        );
        let unc = r"\\wsl.localhost\Ubuntu\home\a\.local\share\studio\worktrees\app\2\a.txt";
        assert!(names.outward(unc).ends_with(r"\app\fix-1a2b3c\a.txt"));
        for (said, told) in [
            (
                "cd ~/.local/share/studio/worktrees/app/2",
                "cd ~/.local/share/studio/worktrees/app/fix-1a2b3c",
            ),
            (
                "file:///home/a/.local/share/studio/worktrees/app/2",
                "file:///home/a/.local/share/studio/worktrees/app/fix-1a2b3c",
            ),
            (
                "cwd:/home/a/.local/share/studio/worktrees/app/2",
                "cwd:/home/a/.local/share/studio/worktrees/app/fix-1a2b3c",
            ),
        ] {
            assert_eq!(names.outward(said), told);
        }
        for other in [
            // Another program keeps folders of that name as well, and so does another distribution or user.
            "/home/a/app/.claude/worktrees/app/2/a.txt",
            r"\\wsl.localhost\Debian\home\a\.local\share\studio\worktrees\app\2",
            r"C:\home\a\.local\share\studio\worktrees\app\2",
            "/mnt/backup/home/a/.local/share/studio/worktrees/app/2",
            "/x/home/a/.local/share/studio/worktrees/app/2",
            "/home/b/.local/share/studio/worktrees/app/2",
            // Linux tells folders apart by their case.
            "/home/a/.local/share/studio/WORKTREES/app/2",
        ] {
            assert_eq!(names.outward(other), other);
        }
    }

    /// As where a user keeps worktrees behind a link to another disk, by whose real path git and others tell of them.
    #[test]
    fn a_folder_behind_a_link_is_told_by_its_real_path_too() {
        let dir = tempfile::tempdir().unwrap();
        let (disk, link) = (dir.path().join("disk"), dir.path().join("trees"));
        std::fs::create_dir_all(disk.join("app/3")).unwrap();
        if crate::linking::make_link(&disk, &link, true).is_err() {
            return;
        }
        let path = |of: &std::path::Path, name: &str| {
            of.join("app").join(name).to_string_lossy().into_owned()
        };
        let own = path(&link, "fix-1a2b3c");
        let names = Names::new(&Place::Here, &own, &path(&link, "3"), &[]).unwrap();
        assert_eq!(names.outward(&path(&link, "3")), own);
        let real = disk.canonicalize().unwrap();
        assert_eq!(names.outward(&path(&real, "3")), path(&real, "fix-1a2b3c"));
        // Also where the link is the very folder they lie in, whose real one has another name.
        let path = |of: &std::path::Path, name: &str| of.join(name).to_string_lossy().into_owned();
        let (link, real) = (dir.path().join("trees"), real.as_path());
        let own = path(&link, "fix-1a2b3c");
        let names = Names::new(&Place::Here, &own, &path(&link, "3"), &[]).unwrap();
        assert_eq!(names.outward(&path(real, "3")), path(real, "fix-1a2b3c"));
    }

    /// What a file holds may name the folder it is in, which an Undo has to find there as it is.
    #[test]
    fn what_a_file_holds_is_told_as_it_is() {
        let names = here();
        let (file, own) = (format!(r"{AT}\a.md"), format!(r"{OWNS}\a.md"));
        for (said, told) in [
            // Claude Code: a call and what came of it.
            (
                json!({"name": "Edit", "input": {"file_path": file, "old_string": AT, "new_string": format!("{AT}2")}}),
                json!({"name": "Edit", "input": {"file_path": own, "old_string": AT, "new_string": format!("{AT}2")}}),
            ),
            (
                json!({"tool_use_result": {"filePath": file, "originalFile": AT, "structuredPatch": [{"lines": [AT]}]}}),
                json!({"tool_use_result": {"filePath": own, "originalFile": AT, "structuredPatch": [{"lines": [AT]}]}}),
            ),
            // Not each result says which file it is of.
            (
                json!({"tool_use_result": {"structuredPatch": [{"lines": [AT]}], "cwd": AT}}),
                json!({"tool_use_result": {"structuredPatch": [{"lines": [AT]}], "cwd": OWNS}}),
            ),
            (
                json!({"tool_use_result": {"type": "create", "content": AT, "structuredPatch": []}}),
                json!({"tool_use_result": {"type": "create", "content": AT, "structuredPatch": []}}),
            ),
            (
                json!({"tool_use_result": {"type": "create", "content": AT}}),
                json!({"tool_use_result": {"type": "create", "content": AT}}),
            ),
            // Codex, and the Agent Client Protocol.
            (
                json!({"changes": [{"path": file, "kind": {"type": "update"}, "diff": format!("-old\n+{AT}\n")}]}),
                json!({"changes": [{"path": own, "kind": {"type": "update"}, "diff": format!("-old\n+{AT}\n")}]}),
            ),
            (
                json!({"content": [{"type": "diff", "path": file, "oldText": AT, "newText": ""}]}),
                json!({"content": [{"type": "diff", "path": own, "oldText": AT, "newText": ""}]}),
            ),
            // What it writes and what a command prints names no file beside it.
            (
                json!({"message": {"content": [{"type": "text", "text": AT}], "cwd": AT}, "n": 1.5}),
                json!({"message": {"content": [{"type": "text", "text": OWNS}], "cwd": OWNS}, "n": 1.5}),
            ),
        ] {
            let line = names.said(said.to_string());
            let line: serde_json::Value = serde_json::from_str(&line).unwrap();
            assert_eq!(line, told);
        }
        // One that writes what parts folders by its number.
        for number in [r"\u005c", r"\u005C", r"\u002f", r"\u002F"] {
            let line = json!({ "cwd": AT }).to_string().replace(r"\\", number);
            assert!(line.contains(&format!("{number}3")));
            let told: serde_json::Value = serde_json::from_str(&names.said(line)).unwrap();
            let own = told["cwd"].as_str().unwrap().replace('/', r"\");
            assert_eq!(own, OWNS);
        }
        let plain = "no JSON at all".to_owned();
        assert_eq!(names.said(plain.clone()), plain);
        assert_eq!(
            names.said(format!("warning: {AT}")),
            format!("warning: {OWNS}")
        );
    }

    /// A chat may have a worktree of its own again after one of those.
    #[test]
    fn a_folder_of_one_name_is_told_as_it_is() {
        let names = Names::new(&Place::Here, OWNS, OWNS, &[AT.into()]).unwrap();
        for text in [AT, OWNS] {
            assert_eq!((&*names.outward(text), &*names.inward(text)), (text, text));
            assert_eq!(names.said(text.into()), text);
        }
        assert_eq!(names.real(OWNS), OWNS);
        let why = names.refuses(&json!({ "path": AT }), None).unwrap();
        assert!(why.contains(OWNS), "{why}");
        assert_eq!(names.inward(OWN), json!(OWNS).to_string().trim_matches('"'));
    }

    /// A CLI that rests between two replies keeps its own, and the next reply reads them anew.
    #[test]
    fn they_are_known_for_as_long_as_somebody_works_by_them() {
        let chat = uuid::Uuid::new_v4().to_string();
        let (cli, reply) = (Arc::new(here()), Arc::new(here()));
        cli.are_of(&chat);
        reply.are_of(&chat);
        reply.are_of(&chat);
        assert!(Arc::ptr_eq(&of(&chat).unwrap(), &reply));
        drop(reply);
        assert!(Arc::ptr_eq(&of(&chat).unwrap(), &cli));
        drop(cli);
        assert!(of(&chat).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn windows_tells_no_folders_apart_by_their_case() {
        let said = r"e:\work\Agent-Studio-Worktrees\App\3\a.rs";
        let told = r"e:\work\Agent-Studio-Worktrees\App\fix-login-1a2b3c\a.rs";
        assert_eq!(here().outward(said), told);
        assert_eq!(
            here().real(&format!(r"{}\app", OWNS.to_lowercase())),
            format!(r"{AT}\app")
        );
    }

    #[test]
    fn a_chat_s_folder_leads_to_one_beside_it_alone() {
        let names = here();
        assert_eq!(names.real(OWNS), AT);
        assert_eq!(
            names.real(&format!(r"{OWNS}\app\src")),
            format!(r"{AT}\app\src")
        );
        assert_eq!(names.real(r"C:\code\app"), r"C:\code\app");
        assert_eq!(names.real(&format!("{OWNS}-2")), format!("{OWNS}-2"));
        for elsewhere in [r"E:\work\agent-studio-worktrees\other\3", r"D:\x\3", "3"] {
            assert!(Names::new(&Place::Here, OWNS, elsewhere, &[]).is_none());
        }
    }

    #[test]
    fn windows_reaches_a_folder_in_a_distribution_where_it_leads() {
        use crate::folders::reached;
        use std::path::Path;
        let (own, at) = ("/home/a/w/app/fix-1a2b3c", "/home/a/w/app/2");
        let share = r"\\wsl.localhost\Leading\home\a\w\app";
        let of = |path: &str| reached(Path::new(path)).to_string_lossy().into_owned();
        let file = format!(r"{share}\fix-1a2b3c\src\a.rs");
        assert_eq!(of(&file), file);
        lead("Leading", own, Some(at));
        assert_eq!(of(&file), format!(r"{share}\2\src\a.rs"));
        assert_eq!(of(&format!(r"{share}\fix-1a2b3c")), format!(r"{share}\2"));
        for other in [
            format!(r"{share}\fix-1a2b3c-2\a.rs"),
            r"\\wsl.localhost\Other\home\a\w\app\fix-1a2b3c\a.rs".into(),
            r"C:\home\a\w\app\fix-1a2b3c\a.rs".into(),
        ] {
            assert_eq!(of(&other), other);
        }
        lead("Leading", own, None);
        assert_eq!(of(&file), file);
    }

    #[test]
    fn its_agent_reads_of_the_chat_s_folder_where_it_is_to() {
        let names = here();
        let own = names.in_own(&format!(r"{OWNS}\app")).unwrap();
        let note = format!("It works in {OWNS}. Call it {OWN} in notes, and that {own}.");
        let note = json!({ "text": note }).to_string();
        let told: serde_json::Value = serde_json::from_str(&names.inward(&note)).unwrap();
        let expected = format!(r"It works in {AT}. Call it {OWNS} in notes, and that {OWNS}\app.");
        assert_eq!(told["text"], expected);
        assert_eq!(names.in_own(OWNS).as_deref(), Some(OWN));
        for other in [AT, "E:", &format!("{OWNS}-2")] {
            assert_eq!(names.in_own(other), None);
        }
    }

    #[test]
    fn a_record_of_a_chat_names_its_own_folder_whatever_worktree_it_had() {
        let had = [
            r"E:\work\agent-studio-worktrees\app\1".to_owned(),
            AT.into(),
        ];
        let worked = Worked::new(&Place::Here, OWNS, had.iter()).unwrap();
        let line = json!({ "one": format!(r"{}\a.rs", had[0]), "two": format!(r"{AT}\b.rs") });
        let line = line.to_string().into_bytes();
        let said: serde_json::Value = serde_json::from_slice(&worked.said(&line)).unwrap();
        let own = json!({ "one": format!(r"{OWNS}\a.rs"), "two": format!(r"{OWNS}\b.rs") });
        assert_eq!(said, own);
        let other = b"{\"cwd\":\"C:/code\"}\n";
        assert!(matches!(worked.said(other), Cow::Borrowed(_)));
        assert!(Worked::new(&Place::Here, OWNS, [].iter()).is_none());
    }

    /// Many people's names, and so their folders, have a space or a letter that addresses write by numbers.
    #[cfg(windows)]
    #[test]
    fn a_folder_is_known_by_every_way_to_write_its_name() {
        let within = r"C:\Users\João da Silva\AppData\Local\studio (2)\worktrees\app";
        let of = |name: &str| format!(r"{within}\{name}");
        let (own, at) = (of("fix-login-1a2b3c"), of("3"));
        let names = Names::new(&Place::Here, &own, &at, &[of("1"), at.clone()]).unwrap();
        let shell = r"/c/Users/João\ da\ Silva/AppData/Local/studio\ \(2\)/worktrees/app";
        let address =
            "file:///C:/Users/Jo%C3%A3o%20da%20Silva/AppData/Local/studio%20(2)/worktrees/app";
        let power = "C:\\Users\\João` da` Silva\\AppData\\Local\\studio` `(2`)\\worktrees\\app";
        for of in [
            within,
            shell,
            address,
            &address.replace("%C3%A3", "%c3%a3"),
            power,
        ] {
            for call in [
                json!({ "command": format!("cat {of}/1/a.md") }),
                json!({ "url": format!("{of}/1/a.md") }),
            ] {
                assert!(names.refuses(&call, None).is_some(), "{call}");
            }
            let own = json!({ "command": format!("cat {of}/3/a.md {of}/12/a.md") });
            assert_eq!(names.refuses(&own, None), None, "{own}");
            let said = names.outward(&format!("{of}/3/a.md")).into_owned();
            assert_eq!(said, format!("{of}/fix-login-1a2b3c/a.md"));
        }
    }

    /// A folder above has another name, by a link or by the short one Windows has for it.
    #[cfg(windows)]
    #[test]
    fn a_folder_is_known_by_another_name_of_one_above_it() {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
        let dir = tempfile::tempdir().unwrap();
        let within = dir.path().join("a long name of worktrees").join("app");
        for name in ["1", "3"] {
            std::fs::create_dir_all(within.join(name)).unwrap();
            std::fs::write(within.join(name).join("a.md"), name).unwrap();
        }
        let link = dir.path().join("linked");
        crate::linking::make_link(&within, &link, true).unwrap();
        crate::linking::make_link(&within.join("1"), &within.join("fix-other"), true).unwrap();
        let wide: Vec<u16> = within.as_os_str().encode_wide().chain([0]).collect();
        let mut short = vec![0; 1024];
        // SAFETY: the path ends with a 0, and the answer has room for as much as is said.
        let count = unsafe { GetShortPathNameW(wide.as_ptr(), short.as_mut_ptr(), 1024) };
        let short = std::ffi::OsString::from_wide(&short[..count as usize]);
        let text = |path: &std::path::Path| path.to_string_lossy().into_owned();
        let of = |name: &str| text(&within.join(name));
        let names = Names::new(&Place::Here, &of("fix-login"), &of("3"), &[of("1")]).unwrap();
        for of in [link, short.into()] {
            let of = |name: &str| text(&of.join(name).join("a.md"));
            for (name, is_refused) in [("1", true), ("3", false), ("fix-other", false)] {
                let calls = [
                    json!({ "file_path": of(name) }),
                    json!({ "command": format!("type \"{}\"", of(name)) }),
                    json!({ "paths": [of(name).replace('\\', "/")] }),
                ];
                for call in calls {
                    assert_eq!(names.refuses(&call, None).is_some(), is_refused, "{call}");
                }
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_call_that_names_an_earlier_worktree_is_refused_with_the_one_of_now() {
        let names = here();
        assert_eq!(names.before, [r"E:\work\agent-studio-worktrees\app\1"]);
        let old = r"E:\work\agent-studio-worktrees\app\1\src";
        // Where a call runs and what it works on may be told from there, or by way of another folder.
        let cwd = format!(r"{AT}\app");
        for refused in [
            json!({ "command": "cd /e/work/agent-studio-worktrees/app/1 && cargo test" }),
            json!({ "command": "git -C ../../1 status" }),
            // From the folder a shell is in, by what it calls that, and once it went to another.
            json!({ "command": r#"cat "$PWD/../../1/a.md""# }),
            json!({ "command": r#"Get-Content "$PWD\..\..\1\a.md""# }),
            json!({ "command": "type %CD%\\..\\..\\1\\a.md" }),
            json!({ "command": "cd src && cat ../../../1/a.md" }),
            json!({ "command": "Set-Location -LiteralPath 'src'; Get-Content ../../../1/a.md | more" }),
            json!({ "command": r#"type "..\..\1\a.md" | more"# }),
            json!({ "command": "ls /e/work/agent-studio-worktrees/x/../app/1/src" }),
            json!({ "command": "*** Begin Patch\n*** Update File: ../../1/a.md\n@@\n-a\n+b\n*** End Patch" }),
            json!({ "command": "*** Begin Patch\n*** Add File: b.md\n+b\n*** Delete File: ../../middle folder/../1/a.md\n*** End Patch" }),
            json!({ "input": format!("*** Begin Patch\n*** Update File: a.md\n*** Move to: {old}\\a.md\n*** End Patch") }),
            json!({ "path": r"..\..\1" }),
            // By the name Windows has for a long one.
            json!({ "destination": r"\\?\E:\work\agent-studio-worktrees\app\1\a.md" }),
            json!({ "command": "*** Begin Patch\n*** Update File: \\\\?\\E:\\work\\agent-studio-worktrees\\app\\1\\a.md\n*** End Patch" }),
            // From the disk the call runs on.
            json!({ "file_path": r"\work\agent-studio-worktrees\app\1\a.md" }),
            json!({ "command": r"type \work\agent-studio-worktrees\app\1\a.md" }),
            // By the folder it says it runs in, on that disk as well.
            json!({ "workdir": r"\work\agent-studio-worktrees\app\1", "command": "git status" }),
            json!({ "workdir": r"\\?\E:\work\agent-studio-worktrees\app\3", "command": r"type \work\agent-studio-worktrees\app\1\a.md" }),
            json!({ "cwd": r"\work\agent-studio-worktrees\app\3\src", "file": r"..\..\1\a.md" }),
            json!({ "command": "*** Begin Patch\n*** Update File: /work/agent-studio-worktrees/app/1/a.md\n*** End Patch" }),
            json!({ "file_path": r"E:\work\agent-studio-worktrees\app\.\1\a.md" }),
            json!({ "source": old, "destination": r"C:\kept" }),
            json!({ "source": "a.md", "to_file": "../../1/a.md" }),
            json!({ "url": "file:///E:/work/agent-studio-worktrees/app/1/index.html" }),
            json!({ "content": [{ "type": "image", "path": old }] }),
            json!({ "path": "E:/work/agent-studio-worktrees/app//1/a.png" }),
            // By way of a folder with a space in its name.
            json!({ "paths": [r"E:\work\agent-studio-worktrees\app\middle folder\..\1\a.png"] }),
            json!({ "command": r#"cat "/e/work/agent-studio-worktrees/app/middle folder/../1/a.md""# }),
            json!({ "command": r"cat /e/work/agent-studio-worktrees/app/middle\ folder/../1/a.md" }),
            // From where the call says that it runs.
            json!({ "input": { "command": "git -C ../../../1 status", "workdir": r"E:\work\agent-studio-worktrees\app\3\app\sub" } }),
            json!({ "command": "git status", "workdir": "../../1" }),
            json!({ "file_path": old }),
            json!({ "files": [{ "path": old }] }),
            json!({ "arguments": { "cwd": old } }),
            json!({ "purpose": "Land it", "path": old }),
        ] {
            let why = names.refuses(&refused, Some(&cwd)).unwrap_or_default();
            let is_told = why.contains(AT) && why.contains(r"app\1 is no longer");
            assert!(is_told, "{refused}: {why}");
        }
        let status = json!({ "command": "git status" });
        for runs in [
            old,
            &format!(r"{AT}\..\1"),
            &old.replace(r"app\1", r"app\\1"),
        ] {
            assert!(names.refuses(&status, Some(runs)).is_some(), "{runs}");
        }
        for goes in [
            json!({ "command": format!("cd {AT} && cargo test") }),
            json!({ "command": r"dir E:\work\agent-studio-worktrees\app\12" }),
            json!({ "file_path": r"C:\notes.md", "content": format!("It was built in {old}.") }),
            json!({ "message": old }),
            json!({ "plan": format!("Read what is in {old} first.") }),
            json!({ "files": [{ "path": "a.md", "content": old }] }),
            // The same end on another disk.
            json!({ "file_path": r"F:\work\agent-studio-worktrees\app\1\a.md" }),
            // From where it runs these are its own.
            json!({ "command": "cat ../1/a.md ../../3/a.md && git log main..HEAD" }),
            json!({ "command": "cd .. && cat $PWD/a.md && cd ../3 && git status" }),
            json!({ "command": r#"cat "../../3/middle folder/../1/a.md""# }),
            status,
        ] {
            assert_eq!(names.refuses(&goes, Some(&cwd)), None, "{goes}");
        }
        // From a folder by the name Windows has for a long one.
        let long = r"\\?\E:\work\agent-studio-worktrees\app\3";
        for rooted in [
            json!({ "workdir": r"\\?\E:\work\agent-studio-worktrees\app\1", "command": "git status" }),
            json!({ "workdir": r"\work\agent-studio-worktrees\app\1", "command": "git status" }),
            json!({ "file_path": r"\work\agent-studio-worktrees\app\1\a.md" }),
            json!({ "file_path": r"..\1\a.md" }),
        ] {
            assert!(names.refuses(&rooted, Some(long)).is_some(), "{rooted}");
        }
        // On another disk that is another folder.
        let rooted = json!({ "file_path": r"\work\agent-studio-worktrees\app\1\a.md" });
        assert_eq!(names.refuses(&rooted, Some(r"C:\code\app")), None);
        // From the worktree itself where nobody says.
        assert!(names.refuses(&json!({ "path": "../1" }), None).is_some());
        // One of Agent Studio's own tools, for which Codex asks no hook.
        let calls = |method: &str, path: &str| {
            let call = json!({"id": 34, "method": method,
                "params": {"tool": "pc_land", "arguments": {"purpose": "Land it", "path": path}}});
            names.refuses_codex(&call, Some(&cwd))
        };
        let answer = calls("item/tool/call", old).unwrap();
        assert_eq!(
            (&answer["id"], &answer["result"]["success"]),
            (&json!(34), &json!(false))
        );
        let says = answer["result"]["contentItems"][0]["text"]
            .as_str()
            .unwrap();
        assert!(says.contains(AT), "{says}");
        assert!(calls("item/tool/call", r"..\..\1").is_some());
        assert_eq!(calls("item/tool/call", AT), None);
        assert_eq!(calls("item/commandExecution/requestApproval", old), None);
    }
}
