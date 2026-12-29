//! The skills a reply used, and what tells one from another: two plugins may each have one of the same name, and so may a
//! project, its user, and two accounts that keep to themselves.
use super::{Moment, Place, at_home, command_read, is_done, parts_of};
use crate::model::{Category, Message};
use gpui_kit::SharedString;

/// A skill a reply used: its agent called it or read its file, or its user named it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skill {
    pub name: SharedString,
    /// Its file, where that was named.
    pub path: Option<SharedString>,
    /// The account that used it, where that keeps to itself (`Place::root`).
    pub root: Option<SharedString>,
    /// When it was first, in milliseconds into the reply.
    pub at: Option<u64>,
    /// Each time it was.
    pub moments: Vec<Moment>,
}

/// Where the file of a skill lies, as far as that tells it from another of its name.
struct Holder {
    /// The folder around the one that has all skills, whichever version of a plugin that is.
    around: String,
    /// What that is called, which of a plugin's is the plugin's name. None for one nobody gave a name.
    called: Option<String>,
    /// The same for its reader: a project's own are in its agent's folder, which is nobody's name.
    whose: Option<String>,
    /// It lies with the account, whose folder another has of its own where it keeps to itself.
    is_own: bool,
}

impl Holder {
    fn of(path: &str) -> Self {
        let is_version = |part: &str| {
            let number = part.strip_prefix('v').unwrap_or(part);
            let is_number = number.starts_with(|own: char| own.is_ascii_digit());
            let is_hash = part.len() >= 7 && part.bytes().all(|own| own.is_ascii_hexdigit());
            is_number && number.contains('.') || is_hash || part == "unknown"
        };
        let path = at_home(path).to_lowercase();
        let parts = parts_of(&path);
        // Beside its file and its own folder.
        let mut own = &parts[..parts.len().saturating_sub(2)];
        while let [rest @ .., last] = own
            && (*last == "skills" || is_version(last))
        {
            own = rest;
        }
        let own: Vec<&str> = own.iter().copied().filter(|part| *part != "~").collect();
        let is_agents = |part: &&str| part.starts_with('.');
        let mut names = own.iter().rev().filter(|part| !part.ends_with(':'));
        let called = names.clone().next();
        let whose = names.find(|part| !is_agents(part));
        Self {
            around: own.join("/"),
            called: called.map(|name| (*name).to_owned()),
            whose: whose.map(|name| (*name).to_owned()),
            is_own: own.first().is_some_and(is_agents),
        }
    }

    /// Whether it may be the plugin's of that name.
    fn is_of(&self, plugin: &str) -> bool {
        let called = self.called.as_deref();
        called.is_none_or(|called| called.eq_ignore_ascii_case(plugin))
    }
}

impl Skill {
    fn holder(&self) -> Option<Holder> {
        self.path.as_deref().map(Holder::of)
    }

    /// The plugin its name says it is of, and what it is called without that: it is called with it and read without.
    fn parted(&self) -> (Option<&str>, &str) {
        match self.name.rsplit_once(':') {
            Some((plugin, name)) => (Some(plugin), name),
            None => (None, &self.name),
        }
    }

    /// Whether both are the same one, as far as their names and their files tell.
    pub fn is(&self, other: &Self) -> bool {
        if self.path.is_some() && self.path == other.path {
            return true;
        }
        let ((plugin, name), (its_plugin, its_name)) = (self.parted(), other.parted());
        if !name.eq_ignore_ascii_case(its_name) {
            return false;
        }
        let (here, there) = (self.holder(), other.holder());
        // Of two accounts that keep to themselves each means its own, but for what is known to lie elsewhere.
        let mut known = here.iter().chain(&there).peekable();
        let is_own = known.peek().is_none() || known.any(|own| own.is_own);
        if self.root != other.root && is_own {
            return false;
        }
        if let (Some(plugin), Some(its)) = (plugin, its_plugin) {
            return plugin.eq_ignore_ascii_case(its);
        }
        match (here, there, plugin.or(its_plugin)) {
            (Some(one), Some(other), _) if one.around == other.around => true,
            // Whose the one is that is called by its name alone its file tells.
            (one, other, Some(of)) => {
                let plain = if plugin.is_none() { one } else { other };
                plain.is_none_or(|own| own.is_of(of))
            }
            (one, other, None) => one.is_none() || other.is_none(),
        }
    }

    /// What it is asked for by: its file, or, where nobody named that, what the account calls it that keeps to itself.
    pub fn named(&self) -> SharedString {
        match (&self.path, &self.root) {
            (Some(path), _) => path.clone(),
            (None, Some(root)) => format!("{root}/{}", self.name).into(),
            (None, None) => self.name.clone(),
        }
    }
}

/// What each of these is called: with whose it is before that where another is called alike and its file tells it, as one of
/// a plugin is.
pub fn names_of<'a>(skills: impl Iterator<Item = &'a Skill>) -> Vec<SharedString> {
    let skills: Vec<&Skill> = skills.collect();
    let names: Vec<String> = skills
        .iter()
        .map(|own| own.parted().1.to_lowercase())
        .collect();
    let each = skills.iter().zip(&names).map(|(own, name)| {
        let is_alone = names.iter().filter(|other| *other == name).count() == 1;
        let whose = own
            .holder()
            .filter(|_| !is_alone && own.parted().0.is_none());
        match whose.and_then(|own| own.whose) {
            Some(whose) => format!("{whose}:{}", own.name).into(),
            None => own.name.clone(),
        }
    });
    let told: Vec<SharedString> = each.collect();
    // Two agents may each keep one of that name for the same project.
    let each = skills.iter().zip(&told).map(|(own, name)| {
        let is_alone = told.iter().filter(|other| *other == name).count() == 1;
        let whose = own
            .holder()
            .filter(|_| !is_alone && own.parted().0.is_none());
        match whose.and_then(|own| own.called) {
            Some(called) => format!("{called}:{}", own.name).into(),
            None => name.clone(),
        }
    });
    each.collect()
}

/// The skills the reply used, each as it was first.
pub fn used(message: &Message, place: &Place) -> Vec<Skill> {
    let mut all: Vec<Skill> = Vec::new();
    let mut add =
        |name: SharedString, path: Option<SharedString>, at: Option<u64>, moments: Vec<Moment>| {
            let skill = Skill {
                name,
                path,
                root: place.root.clone(),
                at,
                moments,
            };
            match all.iter_mut().find(|own| own.is(&skill)) {
                Some(known) => {
                    known.at = known.at.or(skill.at);
                    known.moments.extend(skill.moments);
                    known.path = known.path.take().or(skill.path);
                    if skill.name.contains(':') {
                        known.name = skill.name;
                    }
                }
                None => all.push(skill),
            }
        };
    let named = message.memory.iter().flat_map(|own| &own.named);
    named.for_each(|own| {
        add(
            own.name.clone(),
            own.path.clone(),
            None,
            vec![Moment::default()],
        );
    });
    // A skill's file is called alike in the folder of each.
    let of = |path: &str| {
        let mut parts = path.rsplit(['/', '\\']).filter(|part| !part.is_empty());
        let is_one = parts.next()?.eq_ignore_ascii_case("skill.md");
        // Which ones a wildcard is, or a variable, only the shell knew.
        let is_name = |name: &&str| !name.contains(['*', '?', '$', '{', '[', '<', '%']);
        let name = parts.next().filter(|_| is_one).filter(is_name)?;
        Some(name.to_owned())
    };
    for tool in message.tools().filter(|tool| is_done(tool)) {
        // One call may both load it and read its file.
        let mut moments = vec![Moment::of(tool)];
        if tool.category == Category::Skill {
            let called = tool.name.strip_prefix("Skill: ").map(str::to_owned);
            let path = tool.path.as_deref();
            if let Some(name) = called.or(path.and_then(of)) {
                let path = path.map(|path| place.whole(path));
                add(
                    name.into(),
                    path,
                    tool.start_ms,
                    std::mem::take(&mut moments),
                );
            }
        }
        // A command may read several, whatever its CLI calls it.
        for path in command_read(tool) {
            if let Some(name) = of(path) {
                add(
                    name.into(),
                    Some(place.whole(path)),
                    tool.start_ms,
                    moments.clone(),
                );
            }
        }
    }
    all
}
