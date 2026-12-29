//! What a chat used and was given, as one of its replies left it: what that reply looked up itself, what its
//! model had anyway, and the rest of the chat's; where each of it lies, and when it was looked up on the
//! picture above.
use super::{
    super::{
        Of,
        memory::{File, Home, read_abouts, read_skills},
    },
    graph::{Axis, Pin, fullness},
    history::History,
};
use crate::{
    model::{HasModel, Provider, places::folder_name},
    ui::made_of,
    work::known::{Along, How, Kind, Mark, Skill, Thing},
};
use agent_studio_core::memories;
use gpui_kit::{App, SharedString};
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
};

/// Something the chat used or was given, as the lit reply left it.
#[derive(Clone, Copy, Debug)]
pub struct Used<'a> {
    pub thing: &'a Thing,
    /// What the lit reply did with it, and when it first did.
    pub how: Option<How>,
    at: u64,
    /// It was still in the context then.
    pub has: bool,
    /// Its model had it without looking it up.
    pub given: bool,
    /// Nothing had used it by then.
    pub later: bool,
    /// How many replies used it.
    pub times: usize,
}

/// Those of the lit reply, those its model had anyway, and all others of the chat.
#[derive(Clone, Debug, Default)]
pub struct Groups<'a> {
    pub mine: Vec<Used<'a>>,
    pub given: Vec<Used<'a>>,
    pub rest: Vec<Used<'a>>,
}

/// Which kind of what a context holds something is (`history::NAMES`).
pub fn kind_of(thing: &Thing) -> usize {
    match thing.kind {
        Kind::Memory | Kind::List => 3,
        Kind::Skill => 2,
        Kind::Told => 1,
    }
}

pub fn icon_of(thing: &Thing) -> &'static str {
    match thing.kind {
        Kind::Memory => "brain",
        Kind::List => "list",
        Kind::Skill => "sparkles",
        Kind::Told if is_rule(thing) => "signpost",
        Kind::Told => "file-text",
    }
}

pub fn is_rule(thing: &Thing) -> bool {
    let path = thing.path.as_deref().unwrap_or_default();
    thing.kind == Kind::Told && path.replace('\\', "/").contains("/rules/")
}

/// Where a mark stands among the requests of its reply.
fn place_of(mark: &Mark, history: &History) -> (usize, f64) {
    let reply = history.replies.get(mark.reply);
    let share = reply.map_or(0., |own| own.share_at(mark.moment.at));
    (mark.reply, share)
}

#[cfg(test)]
impl<'a> Used<'a> {
    /// One nothing is known of but its name.
    pub fn plain(thing: &'a Thing) -> Self {
        used(thing, &History::default(), 0)
    }
}

fn used<'a>(thing: &'a Thing, history: &History, lit: usize) -> Used<'a> {
    let mine = || thing.marks.iter().filter(|mark| mark.reply == lit);
    let first = mine().next();
    let wrote = mine().any(|mark| mark.how == How::Wrote);
    // One a sub-agent looked up came into that one's context.
    let holds = |mark: &&Mark| {
        let (reply, share) = place_of(mark, history);
        let cut = history.cut_after(reply, share);
        !mark.moment.aside && cut.is_none_or(|(at, share)| at > lit || at == lit && share >= 1.)
    };
    let mut upto = thing.marks.iter().filter(|mark| mark.reply <= lit);
    let given = thing.had.iter().any(|own| own.from <= lit && lit <= own.to);
    let replies: HashSet<usize> = thing.marks.iter().map(|mark| mark.reply).collect();
    Used {
        thing,
        how: match wrote {
            true => Some(How::Wrote),
            false => first.map(|mark| mark.how),
        },
        at: first.and_then(|mark| mark.moment.at).unwrap_or(0),
        has: given || upto.clone().any(|mark| holds(&mark)),
        given,
        later: upto.next().is_none() && thing.had.iter().all(|own| own.from > lit),
        times: replies.len(),
    }
}

/// All the chat used, by what the reply at `lit` did.
pub fn groups<'a>(along: &'a Along, history: &History, lit: usize) -> Groups<'a> {
    let mut all = Groups::default();
    for thing in &along.things {
        let own = used(thing, history, lit);
        match () {
            () if own.how.is_some() => all.mine.push(own),
            () if own.given => all.given.push(own),
            () => all.rest.push(own),
        }
    }
    // Skills first, then what was written and what was read, as they came.
    let order = |own: &Used| match own.how {
        Some(How::Used) => 0,
        Some(How::Wrote) => 1,
        _ => 2,
    };
    all.mine.sort_by_key(|own| (order(own), own.at));
    let rest = |own: &Used| (own.later, !own.has, Reverse(own.times));
    all.rest.sort_by_key(rest);
    all
}

/// What is to be said of one beside its name.
pub fn note(own: &Used) -> &'static str {
    match own.how {
        Some(How::Wrote) => "Written by this reply",
        Some(How::Used) => "Used by this reply",
        Some(How::Read) => "Read by this reply",
        None if own.given => "Given",
        None if own.later => "Later in this chat",
        None if own.has => "Still in its context",
        None => "Gone from its context",
    }
}

/// When `thing` was looked up on the picture whose replies stand as `axis` has them, and how long it stayed. How full it
/// was then is told only where that is drawn: a chat may have used hundreds.
pub fn pins(thing: &Thing, history: &History, axis: &Axis, is_full: bool) -> Vec<Pin> {
    let last = history.replies.len().saturating_sub(1);
    let end = axis.x(last, 1.);
    let kind = kind_of(thing);
    let marks: Vec<(usize, f64)> = thing
        .marks
        .iter()
        .map(|own| place_of(own, history))
        .collect();
    let full = match is_full {
        true => fullness(history, &marks),
        false => vec![0; marks.len()],
    };
    let had = thing.had.iter().map(|own| {
        let share = history.replies.get(own.from).filter(|_| own.at.is_some());
        let share = share.map_or(0., |reply| reply.share_at(own.at));
        Pin {
            kind,
            reply: own.from,
            how: None,
            from: axis.x(own.from, share),
            to: match own.to >= last {
                true => end,
                false => ends(history, (own.to, 1.), axis, axis.x(own.to, 1.)),
            },
            full: 0,
        }
    });
    let looked = thing.marks.iter().zip(marks).zip(full);
    let looked = looked.map(|((mark, (reply, share)), full)| {
        let from = axis.x(reply, share);
        Pin {
            kind,
            reply,
            how: Some(mark.how),
            from,
            to: match mark.moment.aside {
                true => from,
                false => ends(history, (reply, share), axis, end),
            },
            full,
        }
    });
    had.chain(looked).collect()
}

/// Where the first compaction after a moment stands, or `end` where none came.
fn ends(history: &History, (reply, share): (usize, f64), axis: &Axis, end: f32) -> f32 {
    let cut = history.cut_after(reply, share);
    cut.map_or(end, |(reply, share)| axis.x(reply, share))
}

// ── Where they lie ──────────────────────────────────────────────────────

/// What a file is for.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Place {
    /// A project, by what tells it from others, and its name.
    Project(String, SharedString),
    Every,
    Plugin(SharedString),
    /// It comes with the agent.
    Agent(&'static str),
}

impl Place {
    pub fn name(&self) -> SharedString {
        match self {
            Self::Project(_, name) | Self::Plugin(name) => name.clone(),
            Self::Every => "Every project".into(),
            Self::Agent(name) => (*name).into(),
        }
    }

    pub fn icon(&self) -> &'static str {
        match self {
            Self::Project(..) => "folder-git-2",
            Self::Every => "globe",
            Self::Plugin(_) => "puzzle",
            Self::Agent(_) => "package",
        }
    }
}

/// The project of the chat, by which its files are told from those of others.
pub struct Project {
    /// The folder it works in and the one its project lies in, which differ in a worktree. A Standalone chat has none.
    folders: Vec<String>,
    name: SharedString,
    chat: SharedString,
}

/// What the sidebar calls chats that work in no project.
const ALONE: &str = "Standalone";

/// The Standalone chat whose own folder has its memories in one called `slug`.
fn alone(slug: &str) -> Option<&str> {
    let (_, id) = slug.rsplit_once("-standalone-")?;
    (id.len() == 36).then_some(id)
}

/// A path with slashes, and its drive as Windows writes it.
fn slashed(path: &str) -> String {
    let path = path.replace('\\', "/");
    path.trim_end_matches('/').to_owned()
}

/// What Claude Code calls the folder of a project's memories: its path with every other character a dash.
fn key(path: &str) -> String {
    let own = |c: char| {
        if c.is_ascii_alphanumeric() {
            c.to_ascii_lowercase()
        } else {
            '-'
        }
    };
    path.chars().map(own).collect()
}

impl Project {
    pub fn of(of: &Of, cx: &App) -> Self {
        let chat = of.chat.read(cx);
        let tree = chat.worktree.as_ref().map(|own| own.folder.clone());
        let folder = chat.location.as_ref().map(|own| own.path.clone());
        let folders: Vec<SharedString> = tree.into_iter().chain(folder).collect();
        let folders = folders.into_iter().filter(|path| !path.is_empty());
        let folders: Vec<String> = folders.map(|path| slashed(&path)).collect();
        let name = folders.first().map(|path| folder_name(path).to_owned());
        Self {
            name: name.map_or(ALONE.into(), Into::into),
            folders,
            chat: of.id.clone(),
        }
    }

    fn own(&self) -> Place {
        Place::Project(String::new(), self.name.clone())
    }

    /// The project whose memories lie in a folder called `slug`: `known` names those of the other chats.
    fn of_slug(&self, slug: &str, known: impl Fn(&str) -> Option<SharedString>) -> Place {
        let slug = slug.to_ascii_lowercase();
        if let Some(id) = alone(&slug) {
            return match self.folders.is_empty() && *id == *self.chat {
                true => self.own(),
                false => Place::Project(slug, ALONE.into()),
            };
        }
        // A chat may work in a folder of its repository, whose memories are those of all of that. Another one may be
        // called as this is and go on from there: `app-next` beside `app`.
        let above = |path: &String| {
            let ends = path.match_indices('/').map(|(at, _)| at);
            let mut folders = ends.chain([path.len()]).map(|at| key(&path[..at]));
            folders.any(|own| own == slug)
        };
        if self.folders.iter().any(above) {
            return self.own();
        }
        let keys: Vec<String> = self.folders.iter().map(|path| key(path)).collect();
        let name = known(&slug).unwrap_or_else(|| {
            // Nothing else is known of it but where it lies beside this one.
            let beside = keys.iter().map(|own| {
                let same = own.bytes().zip(slug.bytes()).take_while(|(a, b)| a == b);
                let same = same.count();
                slug[..same].rfind('-').map_or(0, |at| at + 1)
            });
            let from = beside.max().unwrap_or(0);
            slug[from..].trim_start_matches('-').to_owned().into()
        });
        Place::Project(slug, name)
    }

    fn of_folder(&self, folder: &str) -> Place {
        let own = |path: &String| {
            let (path, folder) = (path.to_lowercase(), folder.to_lowercase());
            folder == path
                || folder
                    .strip_prefix(&path)
                    .is_some_and(|rest| rest.starts_with('/'))
        };
        match self.folders.iter().any(own) {
            true => self.own(),
            false => Place::Project(key(folder), folder_name(folder).to_owned().into()),
        }
    }

    /// What the file at `path` is for. One without a path comes with its `agent`.
    pub fn place(
        &self,
        path: Option<&str>,
        agent: &'static str,
        known: impl Fn(&str) -> Option<SharedString>,
    ) -> Place {
        let Some(path) = path.filter(|path| !path.is_empty()).map(slashed) else {
            return Place::Agent(agent);
        };
        let parts: Vec<&str> = path.split('/').collect();
        let at = |name: &str| {
            parts
                .iter()
                .position(|part| part.eq_ignore_ascii_case(name))
        };
        let named = |at: usize| parts.get(at).filter(|name| !name.is_empty()).copied();
        if let Some(kept) = memories::folder_of(&path) {
            if kept.to_lowercase().ends_with("/memory") {
                let slug = kept.rsplit('/').nth(1).unwrap_or_default();
                return self.of_slug(slug, known);
            }
            if kept.to_lowercase().ends_with("/memories") {
                return Place::Agent("Codex");
            }
        }
        if let Some(from) = at("plugins") {
            // `plugins/cache/<where it is from>/<plugin>/…`, or where all of those are kept.
            let own = match named(from + 1) {
                Some("cache") => named(from + 3),
                Some("marketplaces") => match named(from + 3) {
                    Some("plugins" | "external_plugins") => named(from + 4),
                    _ => named(from + 2),
                },
                own => own,
            };
            if let Some(own) = own {
                return Place::Plugin(own.to_owned().into());
            }
        }
        let folder = [".claude", ".agents", ".codex"]
            .iter()
            .find_map(|own| at(own));
        let is_profile = at("profiles").is_some_and(|at| {
            matches!(named(at + 1), Some("claude" | "codex")) && named(at + 2).is_some()
        });
        // A project's own skill lies in its agent's folder: one that lies elsewhere is every project's.
        let is_skill = parts
            .last()
            .is_some_and(|file| file.eq_ignore_ascii_case("SKILL.md"));
        let folder = match folder {
            Some(to) => parts[..to].join("/"),
            None if is_profile || is_skill => return Place::Every,
            None => parts[..parts.len().saturating_sub(1)].join("/"),
        };
        match is_home(&folder) {
            true => Place::Every,
            false => self.of_folder(&folder),
        }
    }
}

/// Whether a folder is somebody's home, however a shell or a CLI names it.
fn is_home(folder: &str) -> bool {
    let names = [
        "~",
        "$HOME",
        "${HOME}",
        "$env:USERPROFILE",
        "%USERPROFILE%",
        "/root",
        "",
    ];
    if names.contains(&folder) {
        return true;
    }
    let drive = folder.get(1..2) == Some(":");
    let within = if drive { &folder[2..] } else { folder };
    let users = ["/home/", "/Users/", "/users/"];
    let name = users.iter().find_map(|users| within.strip_prefix(users));
    name.is_some_and(|name| !name.is_empty() && !name.contains('/'))
}

/// The files of what a chat used, each where it lies.
pub struct Files {
    homes: HashMap<Option<SharedString>, Home>,
    folder: Option<SharedString>,
    project: Project,
}

impl Files {
    /// Has all of `along` read where it lies.
    pub fn of(of: &Of, along: &Along, cx: &mut App) -> Self {
        let mut homes: HashMap<Option<SharedString>, Home> = HashMap::new();
        for thing in &along.things {
            if !homes.contains_key(&thing.account) {
                let home = Home::of(of, thing.account.as_deref(), cx);
                homes.insert(thing.account.clone(), home);
            }
        }
        for (account, home) in &homes {
            let own = || along.things.iter().filter(|own| own.account == *account);
            let shown = format!("used/{}/{}", of.id, account.as_deref().unwrap_or_default());
            let paths = own().filter_map(|own| own.path.clone()).collect();
            read_abouts(of, home, &shown, paths, cx);
            let named = own().filter(|own| own.path.is_none());
            let named: Vec<Skill> = named.map(skill).collect();
            if !named.is_empty() {
                read_skills(of, home, &shown, &named.iter().collect::<Vec<_>>(), cx);
            }
        }
        Self {
            homes,
            folder: super::super::changes::folder(of, cx),
            project: Project::of(of, cx),
        }
    }

    /// A number of all this tells but what is known of the files (`Shows::changes`).
    pub fn told(&self) -> u64 {
        let mut homes: Vec<_> = self.homes.iter().collect();
        homes.sort_by_key(|(account, _)| *account);
        let homes = homes.into_iter();
        let homes: Vec<_> = homes.map(|(own, home)| (own, &home.environment)).collect();
        made_of((homes, &self.folder, &self.project.folders))
    }

    /// What is known of the file of `thing`.
    pub fn file<'a>(&self, of: &Of, thing: &Thing, cx: &'a App) -> Option<&'a File> {
        let home = self.homes.get(&thing.account)?;
        let key = match &thing.path {
            Some(path) => home.key(path),
            None => home.key_of_skill(&skill(thing), self.folder.as_deref()),
        };
        of.side.read(cx).memory.known(&key)
    }

    /// What it is for, by where its file lies, or by the path its agent named where nothing tells that.
    pub fn place(&self, of: &Of, thing: &Thing, cx: &App) -> Place {
        let file = self.file(of, thing, cx);
        let path = file.map(|file| &file.path).filter(|path| !path.is_empty());
        let lies = file.and_then(|file| file.lies.as_ref());
        // One that is a link of its account's leads to the folder of all of them, but a project's own
        // folder is known by the name the chat has for it.
        let is_kept = |path: &&SharedString| memories::folder_of(&slashed(path)).is_some();
        let path = lies.filter(is_kept).or(path).or(thing.path.as_ref());
        let codex = |id: &SharedString| {
            let workspace = cx.model().workspace.read(cx);
            let account = workspace.settings().fleet.account_of(id);
            account.is_some_and(|own| own.provider == Provider::Codex)
        };
        let agent = match thing.account.as_ref().is_some_and(codex) {
            true => "Codex",
            false => "Claude Code",
        };
        let known = |slug: &str| of.side.read(cx).context.called(slug);
        self.project
            .place(path.map(|path| path.as_ref()), agent, known)
    }

    /// Learns the names of the projects whose memories the chat used and that are not its own.
    pub fn name_all(&self, of: &Of, along: &Along, cx: &mut App) {
        let mut unknown: Vec<String> = Vec::new();
        for thing in along.things.iter().filter(|own| own.kind != Kind::Skill) {
            if let Place::Project(slug, _) = self.place(of, thing, cx)
                && !slug.is_empty()
                && !of.side.read(cx).context.names.contains_key(slug.as_str())
                && !unknown.contains(&slug)
            {
                unknown.push(slug);
            }
        }
        if unknown.is_empty() {
            return;
        }
        let mut folders: HashSet<SharedString> = HashSet::new();
        let workspace = cx.model().workspace.read(cx);
        let projects = workspace.rows().filter_map(|row| row.project());
        folders.extend(projects.map(|own| own.path));
        let names = unknown.into_iter().map(|slug| {
            let found = folders.iter().find(|path| key(&slashed(path)) == slug);
            let name = found.map(|path| folder_name(path).to_owned().into());
            (SharedString::from(slug), name)
        });
        let names: Vec<(SharedString, Option<SharedString>)> = names.collect();
        of.side
            .update(cx, |side, _| side.context.names.extend(names));
    }
}

/// A skill as its file is looked for.
fn skill(thing: &Thing) -> Skill {
    Skill {
        name: thing.name.clone(),
        path: thing.path.clone(),
        ..Skill::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::known::{Moment, Stretch};
    use serde_json::json;

    fn thing(name: &str, kind: Kind, marks: &[(usize, u64, How)], had: &[(usize, usize)]) -> Thing {
        let mark = |(reply, at, how): &(usize, u64, How)| Mark {
            reply: *reply,
            how: *how,
            moment: Moment {
                at: Some(*at),
                aside: false,
            },
        };
        Thing {
            key: name.to_owned().into(),
            kind,
            name: name.to_owned().into(),
            path: None,
            marks: marks.iter().map(mark).collect(),
            had: had
                .iter()
                .map(|(from, to)| Stretch {
                    from: *from,
                    at: None,
                    to: *to,
                })
                .collect(),
            tokens: None,
            reply: "r".into(),
            account: None,
        }
    }

    /// Three replies of 1,000 milliseconds, the second compacted in its middle.
    fn history() -> History {
        let point = |share: f64, ms: i64| json!([share, ms, [0, 0, 0, 0, 0, 0, 100]]);
        let points = json!([point(0., 0), point(1., 1000)]);
        let plain = json!({ "requests": 1, "points": points });
        let cut = json!({ "requests": 1, "points": points,
            "cuts": [{ "at": 0.5, "from": 100, "to": 10 }] });
        serde_json::from_value(json!({ "replies": [plain, cut, plain] })).unwrap()
    }

    #[test]
    fn what_a_reply_used_stands_apart_from_what_its_model_had() {
        let along = Along {
            replies: vec!["a".into(), "b".into(), "c".into()],
            things: vec![
                thing("read", Kind::Memory, &[(1, 900, How::Read)], &[]),
                thing("early", Kind::Memory, &[(0, 5, How::Read)], &[]),
                thing(
                    "wrote",
                    Kind::Memory,
                    &[(1, 100, How::Read), (1, 200, How::Wrote)],
                    &[],
                ),
                thing(
                    "skill",
                    Kind::Skill,
                    &[(0, 1, How::Used), (1, 950, How::Used)],
                    &[],
                ),
                thing("told", Kind::Told, &[], &[(0, 2)]),
                thing("late", Kind::Memory, &[(2, 10, How::Read)], &[]),
                thing("rule", Kind::Told, &[], &[(2, 2)]),
            ],
            ..Along::default()
        };
        let history = history();
        let names = |all: &[Used]| -> Vec<(String, &str)> {
            let own = all.iter();
            own.map(|own| (own.thing.name.to_string(), note(own)))
                .collect()
        };
        let all = groups(&along, &history, 1);
        let told = |name: &str, says: &'static str| (name.to_owned(), says);
        assert_eq!(
            names(&all.mine),
            [
                told("skill", "Used by this reply"),
                told("wrote", "Written by this reply"),
                told("read", "Read by this reply"),
            ]
        );
        assert_eq!(names(&all.given), [told("told", "Given")]);
        assert_eq!(
            names(&all.rest),
            [
                told("early", "Gone from its context"),
                told("late", "Later in this chat"),
                told("rule", "Later in this chat"),
            ]
        );
        // The last reply still has what was looked up after the compaction, and nothing from before it.
        let all = groups(&along, &history, 2);
        let has: Vec<&str> = (all.rest.iter().filter(|own| own.has))
            .map(|own| own.thing.name.as_ref())
            .collect();
        assert_eq!(has, ["skill", "read"]);
        assert_eq!(all.rest[0].times, 2);
    }

    #[test]
    fn a_pin_says_when_something_was_looked_up_and_how_long_it_stayed() {
        let history = history();
        let axis = Axis::new(&history.replies, 300.);
        let mut own = thing(
            "a",
            Kind::Memory,
            &[(0, 500, How::Read), (1, 750, How::Read)],
            &[],
        );
        let told = |thing: &Thing| {
            let pins = pins(thing, &history, &axis, true).into_iter();
            pins.map(|pin| (pin.from.round(), pin.to.round(), pin.how.map(|_| pin.full)))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            told(&own),
            [(50., 150., Some(100)), (175., 300., Some(100))]
        );
        // What a sub-agent looked up never came into the chat's own context.
        own.marks[1].moment.aside = true;
        assert_eq!(told(&own)[1], (175., 175., Some(100)));
        // What it had anyway stays along those replies, or until that was compacted away.
        let own = thing("b", Kind::Told, &[], &[(0, 0), (2, 2)]);
        assert_eq!(told(&own), [(0., 150., None), (200., 300., None)]);
    }

    #[test]
    fn a_file_is_for_what_its_folder_says() {
        let project = Project {
            folders: vec!["C:/work/app".into(), "E:/trees/app/one".into()],
            name: "app".into(),
            chat: "a".into(),
        };
        let place = |path: &str| {
            let known = |slug: &str| (slug == "d--other-game").then(|| "Game".into());
            project.place(Some(path), "Claude Code", known)
        };
        let own = Place::Project(String::new(), "app".into());
        for path in [
            "C:\\Users\\me\\.claude\\projects\\C--work-app\\memory\\a.md",
            "/x/profiles/claude/38b7/projects/c--work-app/memory/a.md",
            "E:\\trees\\app\\one\\CLAUDE.md",
            "e:/trees/app/one/.claude/rules/a.md",
            "C:/work/app/native/CLAUDE.md",
            "C:/work/app/.claude/skills/draw/SKILL.md",
        ] {
            assert_eq!(place(path), own, "{path}");
        }
        for path in [
            "C:\\Users\\me\\.claude\\CLAUDE.md",
            "~/.claude/rules/a.md",
            "/home/me/.claude/skills/draw/SKILL.md",
            "/root/.agents/skills/draw/SKILL.md",
            "D:/data/profiles/claude/38b7-06ab/CLAUDE.md",
            "D:/data/profiles/codex/38b7-06ab/AGENTS.md",
            "D:/shared/skills/draw/SKILL.md",
        ] {
            assert_eq!(place(path), Place::Every, "{path}");
        }
        let named = |path: &str| place(path).name().to_string();
        assert_eq!(
            named("~/.claude/projects/D--other-game/memory/a.md"),
            "Game"
        );
        // One that is called as this is and goes on from there is another, unlike the folders within this one.
        let beside = Project {
            folders: vec!["C:/work/app-next".into(), "C:/work/tools/deep/in".into()],
            name: "app-next".into(),
            chat: "a".into(),
        };
        let kept = |slug: &str| format!("~/.claude/projects/{slug}/memory/a.md");
        let at = |slug: &str| beside.place(Some(&kept(slug)), "Claude Code", |_| None);
        assert_eq!(at("C--work-app").name(), "app");
        assert_ne!(at("C--work-app"), at("C--work-app-next"));
        for slug in ["C--work-app-next", "C--work-tools", "C--work-tools-deep-in"] {
            assert_eq!(
                at(slug),
                Place::Project(String::new(), "app-next".into()),
                "{slug}"
            );
        }
        // One nothing else is known of goes by where it lies beside this one.
        assert_eq!(
            named("~/.claude/projects/C--work-new-look/memory/a.md"),
            "new-look"
        );
        assert_eq!(named("D:/other/game/CLAUDE.md"), "game");
        assert_eq!(
            named("~/.claude/plugins/cache/official/tools/1.2/skills/x/SKILL.md"),
            "tools"
        );
        assert_eq!(named("~/.codex/memories/a.md"), "Codex");
        // A Standalone chat has a folder of its own, which only tells it by its number.
        let [own, other] = [
            "cd177994-8141-4910-9bb7-c383abc3a76e",
            "0e908f6d-47b4-43c3-9192-93da01e279e5",
        ];
        let kept = |id: &str| format!("~/.claude/projects/C--data-standalone-{id}/memory/a.md");
        assert_eq!(named(&kept(other)), "Standalone");
        let standalone = Project {
            folders: vec![],
            name: ALONE.into(),
            chat: own.into(),
        };
        let place = |id: &str| standalone.place(Some(&kept(id)), "Claude Code", |_| None);
        assert_eq!(
            place(own),
            Place::Project(String::new(), "Standalone".into())
        );
        assert_ne!(place(other), place(own));
        let none = |_: &str| None;
        assert_eq!(project.place(None, "Codex", none), Place::Agent("Codex"));
    }
}
