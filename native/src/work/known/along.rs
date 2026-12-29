//! What the replies of a chat used and were given, each of it with every moment it was looked up or
//! written and the replies along which its model had it anyway (asked for on 2026-12-28: "can you unify the
//! "this reply" with the "whole chat"?"). The tab Context of the side panel lights one reply in it.
use super::{Known, Moment, Place, Skill, called, is_kept, is_text, names_of};
use crate::model::{GivenFile, Message, Provider};
use agent_studio_core::memories;
use gpui_kit::SharedString;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Kind {
    Memory,
    /// The list agents keep of their memories.
    List,
    Skill,
    /// Instructions and rules.
    Told,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum How {
    Read,
    Wrote,
    Used,
}

/// A moment something was looked up or written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    /// Which of the chat's replies did.
    pub reply: usize,
    pub how: How,
    pub moment: Moment,
}

/// Some replies one after another whose model had something without looking it up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stretch {
    pub from: usize,
    /// How far into the first of them it came, where that was on the way.
    pub at: Option<u64>,
    /// The last of them.
    pub to: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    /// What tells it from every other, however its file is named.
    pub key: SharedString,
    pub kind: Kind,
    pub name: SharedString,
    pub path: Option<SharedString>,
    /// In the order in which they were.
    pub marks: Vec<Mark>,
    pub had: Vec<Stretch>,
    /// How much of the context it takes, by its CLI's own count.
    pub tokens: Option<u64>,
    /// The last reply that used it, or had it, and the account that ran that one.
    pub reply: SharedString,
    pub account: Option<SharedString>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Along {
    /// The chat's replies, but for those that only compacted it.
    pub replies: Vec<SharedString>,
    pub things: Vec<Thing>,
    pub skills: Vec<SkillUse>,
}

/// A skill as a reply called it, and its file as that had it, with which of the things it is.
#[derive(Clone, Debug, PartialEq)]
pub struct SkillUse {
    pub reply: usize,
    pub name: SharedString,
    pub path: Option<SharedString>,
    /// What it is asked for by (`Skill::named`).
    pub named: SharedString,
    pub thing: usize,
}

/// What a session's model has without its agent asking, as its replies go by: what it began with, and what
/// came by the way since its context was compacted last.
#[derive(Default)]
pub struct Had<'a> {
    began: Vec<&'a GivenFile>,
    came: Vec<&'a GivenFile>,
    provider: Option<Provider>,
}

impl<'a> Had<'a> {
    pub fn goes_on(&mut self, message: &'a Message) {
        let now = message.settings.as_ref().map(|own| own.provider);
        if now != self.provider {
            // Another agent begins a session of its own.
            *self = Self {
                provider: now,
                ..Self::default()
            };
        }
        let since = super::compacted(message);
        if since.is_some() {
            self.came.clear();
        }
        let Some(memory) = &message.memory else {
            return;
        };
        let (own, first): (Vec<&GivenFile>, Vec<&GivenFile>) =
            memory.given.iter().partition(|file| file.by.is_some());
        if !first.is_empty() {
            self.began = first;
        }
        let stays =
            |file: &&GivenFile| since.is_none_or(|since| file.at.is_some_and(|at| at >= since));
        self.came.extend(own.into_iter().filter(stays));
    }

    /// Each file once.
    pub fn files(&self) -> impl Iterator<Item = &'a GivenFile> + '_ {
        let mut seen: HashSet<String> = HashSet::new();
        let all = self.began.iter().chain(&self.came).copied();
        all.filter(move |file| seen.insert(super::path_key(&file.path)))
    }
}

/// A reply with what it knew and where its paths lead.
pub struct Reply<'a> {
    pub message: &'a Message,
    pub known: &'a Known,
    pub place: Place,
}

struct Things {
    all: Vec<Thing>,
    /// Where each stands, by its key.
    places: HashMap<SharedString, usize>,
    /// The skills, each as it was called last and where that file lies, with where it stands, and where those stand that
    /// have such a file.
    skills: Vec<(usize, Skill)>,
    files: HashMap<String, usize>,
}

impl Things {
    fn at(
        &mut self,
        message: &Message,
        thing: impl FnOnce() -> Thing,
        key: &SharedString,
    ) -> usize {
        let at = match self.places.get(key) {
            Some(at) => *at,
            None => {
                self.all.push(thing());
                self.places.insert(key.clone(), self.all.len() - 1);
                self.all.len() - 1
            }
        };
        let own = &mut self.all[at];
        own.reply = message.id.clone();
        own.account = account_of(message);
        at
    }

    /// Where a skill stands: by its file, or by what it is called and where that lies.
    fn skill(&mut self, message: &Message, skill: &Skill) -> usize {
        let file = skill.path.as_deref().map(super::path_key);
        let filed = file.as_ref().and_then(|file| self.files.get(file));
        let known = filed.copied().or_else(|| {
            let like = self.skills.iter().filter(|(_, own)| own.is(skill));
            // By its name alone an agent means its account's own before what another has, and none of a plugin before one
            // that is called so.
            let is_plain = |own: &Skill| !own.name.contains(':');
            let like = like.min_by_key(|(_, own)| {
                let is_plugins = is_plain(skill) && !is_plain(own);
                (own.root != skill.root, is_plugins)
            });
            like.map(|(at, _)| *at)
        });
        // Until all of them are known, by which each has one of its own.
        let key = match known {
            Some(at) => self.all[at].key.clone(),
            None => format!("skill {}", self.skills.len()).into(),
        };
        let make = || Thing::new(key.clone(), Kind::Skill, skill.name.clone(), None, message);
        let at = self.at(message, make, &key);
        match self.skills.iter_mut().find(|(own, _)| *own == at) {
            Some((_, own)) => {
                if skill.name.contains(':') {
                    own.name = skill.name.clone();
                }
                if skill.path.is_some() || own.path.is_none() {
                    (own.path, own.root) = (skill.path.clone(), skill.root.clone());
                }
            }
            None => self.skills.push((at, skill.clone())),
        }
        if let Some(file) = file {
            self.files.insert(file, at);
        }
        at
    }
}

fn account_of(message: &Message) -> Option<SharedString> {
    message.settings.as_ref()?.connection_id.clone()
}

/// What the key of a skill begins with, before what that is asked for by.
const SKILL: &str = "skill ";

impl Thing {
    /// What a skill is asked for by, whichever reply is lit (`Skill::named`).
    pub fn named(&self) -> &str {
        self.key.strip_prefix(SKILL).unwrap_or(&self.key)
    }

    fn new(
        key: SharedString,
        kind: Kind,
        name: SharedString,
        path: Option<SharedString>,
        message: &Message,
    ) -> Self {
        Self {
            key,
            kind,
            name,
            path,
            marks: Vec::new(),
            had: Vec::new(),
            tokens: None,
            reply: message.id.clone(),
            account: account_of(message),
        }
    }

    /// Whether a reply used it, rather than only having it.
    pub fn is_used(&self) -> bool {
        !self.marks.is_empty()
    }
}

/// What a file is that an agent has or looks up.
fn kind_of(path: &str) -> Kind {
    match () {
        () if memories::is_list(path) => Kind::List,
        () if is_kept(path) => Kind::Memory,
        () => Kind::Told,
    }
}

/// A rule, whose name says enough without its ending.
fn is_rule(path: &str) -> bool {
    path.replace('\\', "/").contains("/rules/")
}

impl Along {
    /// What these replies of a chat used and had, which are all its messages of that kind in their order.
    pub fn of<'a>(messages: impl Iterator<Item = Reply<'a>>) -> Self {
        let mut things = Things {
            all: Vec::new(),
            places: HashMap::new(),
            skills: Vec::new(),
            files: HashMap::new(),
        };
        let mut had = Had::default();
        let mut skills = Vec::new();
        let mut replies: Vec<SharedString> = Vec::new();
        // Replies are given the same files again and again.
        let mut keys: HashMap<(SharedString, Option<SharedString>), SharedString> = HashMap::new();
        for Reply {
            message,
            known,
            place,
        } in messages
        {
            had.goes_on(message);
            if message.compact {
                continue;
            }
            let reply = replies.len();
            replies.push(message.id.clone());
            for file in had.files() {
                let key = keys.entry((file.path.clone(), place.root.clone()));
                let key = key.or_insert_with(|| place.key(&file.path).into()).clone();
                let make = || {
                    let path = Some(file.path.clone());
                    let kind = kind_of(&file.path);
                    Thing::new(key.clone(), kind, SharedString::default(), path, message)
                };
                let at = things.at(message, make, &key);
                let own = &mut things.all[at];
                own.tokens = file.tokens.or(own.tokens);
                match own.had.last_mut() {
                    Some(last) if last.to + 1 == reply => last.to = reply,
                    // Named twice, by two of its names.
                    Some(last) if last.to == reply => {}
                    _ => own.had.push(Stretch {
                        from: reply,
                        at: file.at.filter(|_| file.by.is_some()),
                        to: reply,
                    }),
                }
            }
            let marks = |how: How, moments: &[Moment]| {
                let own = moments.iter().map(move |moment| Mark {
                    reply,
                    how,
                    moment: *moment,
                });
                own.collect::<Vec<_>>()
            };
            for skill in &known.skills {
                let at = things.skill(message, skill);
                skills.push(SkillUse {
                    reply,
                    name: skill.name.clone(),
                    path: skill.path.clone(),
                    named: skill.named(),
                    thing: at,
                });
                things.all[at]
                    .marks
                    .extend(marks(How::Used, &skill.moments));
            }
            let written = known.wrote.iter().chain(&known.lists);
            let written = written.filter(|own| !own.file.undone);
            let written = written.map(|own| (&own.memory, How::Wrote));
            let read = known.read.iter().map(|own| (own, How::Read));
            for (memory, how) in written.chain(read) {
                let make = || {
                    let (kind, path) = (kind_of(&memory.path), Some(memory.path.clone()));
                    Thing::new(
                        memory.key.clone(),
                        kind,
                        SharedString::default(),
                        path,
                        message,
                    )
                };
                let at = things.at(message, make, &memory.key);
                let own = &mut things.all[at];
                own.path = Some(memory.path.clone());
                own.marks.extend(marks(how, &memory.moments));
                if how == How::Wrote {
                    own.marks.extend(marks(How::Read, &memory.also_read));
                }
            }
        }
        let called = names_of(things.skills.iter().map(|(_, own)| own));
        for ((at, own), name) in things.skills.into_iter().zip(called) {
            let thing = &mut things.all[at];
            thing.key = format!("{SKILL}{}", own.named()).into();
            (thing.name, thing.path) = (name, own.path);
        }
        let mut things = things.all;
        name_all(&mut things);
        for thing in &mut things {
            // What nobody timed was at the beginning.
            let place = |mark: &Mark| (mark.reply, mark.moment.at.unwrap_or(0));
            thing.marks.sort_by_key(place);
        }
        Self {
            replies,
            things,
            skills,
        }
    }

    /// The skill `named` means, with its file as the reply at `reply` had it, where that used it: what is asked for by that,
    /// or is called so, by that reply before any other.
    pub fn skill(
        &self,
        reply: Option<usize>,
        named: &str,
    ) -> Option<(&Thing, Option<&SharedString>)> {
        let is_of = |own: &&SkillUse| Some(own.reply) == reply;
        let find = |is: &dyn Fn(&SkillUse) -> bool| {
            let used = || self.skills.iter().filter(|own| is(own));
            used().find(is_of).or_else(|| used().next())
        };
        let own = find(&|own| own.named == named);
        let own = own.or_else(|| find(&|own| own.name == named));
        let is_it = |own: &Thing| own.kind == Kind::Skill && own.name == named;
        let place = own.map(|own| own.thing);
        let place = place.or_else(|| self.things.iter().position(is_it))?;
        let mut used = self.skills.iter().filter(is_of);
        let file = used.find(|own| own.thing == place);
        let file = file.and_then(|own| own.path.as_ref());
        Some((self.things.get(place)?, file))
    }

    /// The skill whose file `path` is, or that lies in its folder.
    pub fn skill_at(&self, path: &str) -> Option<&Thing> {
        let path = super::path_key(path);
        let is_in = |own: &&SkillUse| {
            let file = own.path.as_deref().map(super::path_key);
            let folder = file
                .as_deref()
                .and_then(|file| Some(file.rsplit_once('/')?.0));
            let rest = folder.and_then(|folder| path.strip_prefix(folder));
            rest.is_some_and(|rest| rest.starts_with('/'))
        };
        self.things.get(self.skills.iter().find(is_in)?.thing)
    }

    pub fn place(&self, reply: &str) -> Option<usize> {
        self.replies.iter().rposition(|own| own == reply)
    }
}

/// Names what has a file by that, with as much of its folders as tells it from another of that name.
fn name_all(things: &mut [Thing]) {
    let mut named: Vec<(&mut SharedString, SharedString, Kind)> = Vec::new();
    for thing in things.iter_mut().filter(|own| own.kind != Kind::Skill) {
        if let Some(path) = thing.path.clone() {
            named.push((&mut thing.name, path, thing.kind));
        }
    }
    let paths: Vec<SharedString> = named.iter().map(|(_, path, _)| path.clone()).collect();
    let paths: Vec<&str> = paths.iter().map(|path| path.as_ref()).collect();
    for ((own, path, kind), name) in named.into_iter().zip(called(&paths)) {
        let plain = kind == Kind::Memory || kind == Kind::Told && is_rule(&path);
        let length = name.len().saturating_sub(3);
        *own = match plain && is_text(&name) {
            true => name[..length].to_owned().into(),
            false => name.into(),
        };
    }
}
