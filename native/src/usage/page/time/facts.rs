//! What the page Time counts: every reply once with its time, and each chat its user began as one that took all of its
//! replies. The window only takes hold of the rows; what they come to is put in order off its thread.
use crate::{
    format::{self, Millis},
    model::{
        HasModel, Location, Provider, folder_icons, folder_name,
        settings::{Fleet, Head, Installation},
    },
    usage::{
        cost::facts::named_model,
        estimate::records::{Record, Records, Times},
    },
};
use gpui_kit::{App, SharedString};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

/// A chat as its row tells of it.
struct Chat {
    head: Arc<Head>,
    spent: Records,
    workflow_began: bool,
    /// It replies now.
    works: bool,
}

/// What the facts are made of.
#[derive(Default)]
pub struct Source {
    chats: Vec<Chat>,
    fleet: Fleet,
    here: Option<Installation>,
}

impl Source {
    pub fn read(cx: &App) -> Self {
        let workspace = cx.model().workspace.read(cx);
        let chats = workspace.rows().map(|row| Chat {
            head: row.head().clone(),
            spent: workspace.spent(row, cx),
            workflow_began: row.workflow_began,
            works: row.running().is_some(),
        });
        Self {
            chats: chats.collect(),
            fleet: workspace.settings().fleet.clone(),
            here: workspace.installation().cloned(),
        }
    }

    /// Whether both say the same of the chats and their replies.
    pub fn is(&self, other: &Self) -> bool {
        let same = |one: &Chat, other: &Chat| {
            one.works == other.works
                && Arc::ptr_eq(&one.spent, &other.spent)
                && Arc::ptr_eq(&one.head, &other.head)
        };
        self.chats.len() == other.chats.len()
            && self.chats.iter().zip(&other.chats).all(|(a, b)| same(a, b))
            && self.here == other.here
            && self.fleet == other.fleet
    }
}

/// A model, by the name of its maker.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Model {
    pub provider: Provider,
    pub name: SharedString,
}

/// A folder that chats work in, or what has none.
#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    /// What it is known by, whatever its spelling.
    pub key: SharedString,
    pub name: SharedString,
    pub location: Location,
    /// What tells it from another of its name: the computer it is on, where that is not this one, and what it is in,
    /// where two there are called alike.
    pub more: Option<SharedString>,
}

impl Project {
    /// What it is called where nothing stands beside it.
    pub fn named(&self) -> SharedString {
        match &self.more {
            Some(more) => format!("{} · {more}", self.name).into(),
            None => self.name.clone(),
        }
    }
}

/// A reply or a chat, as it counts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item {
    /// When a reply began, and a chat had its last one.
    pub at: Millis,
    pub times: Times,
    /// Its chat, model and project, by their places in `Facts`.
    pub chat: usize,
    pub model: usize,
    pub project: Option<usize>,
    /// It counts for an average.
    pub counts: bool,
}

/// They, put in order.
#[derive(Debug, Default, PartialEq)]
pub struct Facts {
    /// Every reply that has a time, by when it began. Of these only those count for an average that somebody asked
    /// something with, in a chat its user began and that rests.
    pub replies: Vec<Item>,
    /// The chats their user began and that rest, by when their last reply ended, each with all of its replies.
    pub chats: Vec<Item>,
    pub ids: Vec<SharedString>,
    pub models: Vec<Model>,
    pub projects: Vec<Project>,
    /// The moment they are of.
    pub now: Millis,
}

/// The model that took most of the time among `of`.
fn most(of: impl Iterator<Item = (usize, f64)>) -> usize {
    let mut by: HashMap<usize, f64> = HashMap::new();
    for (model, took) in of {
        *by.entry(model).or_default() += took;
    }
    let mut all: Vec<(usize, f64)> = by.into_iter().collect();
    all.sort_by(|one, other| other.1.total_cmp(&one.1).then(one.0.cmp(&other.0)));
    all.first().map_or(0, |(model, _)| *model)
}

fn millis(seconds: f64) -> Millis {
    (seconds * 1000.).round() as Millis
}

impl Facts {
    pub fn new(source: &Source, now: Millis) -> Self {
        let mut facts = Self {
            now,
            ..Self::default()
        };
        // A fork holds the replies of the chat it was made of too, which stay that one's. So each chat comes after all it
        // was made of, and an older fork, which does not name those, by when it was made.
        let mut chats: Vec<&Chat> = source.chats.iter().collect();
        chats.sort_by_cached_key(|chat| {
            let head = &chat.head;
            let of = head.forked_from.len().max(usize::from(head.forked));
            (of, head.created_at.clone())
        });
        let mut counted: HashSet<&SharedString> = HashSet::new();
        // There are many replies to a model and many chats to a folder, which both are long to name.
        let mut models: HashMap<(Provider, &SharedString), usize> = HashMap::new();
        let mut folders: HashMap<Location, usize> = HashMap::new();
        for chat in chats {
            let records = chat.spent.iter();
            let records = records.filter_map(|record| Some((record, record.times?)));
            let records: Vec<(&Record, Times)> = records
                .filter(|(record, _)| counted.insert(&record.run))
                .collect();
            if records.is_empty() {
                continue;
            }
            let is_users = !chat.workflow_began && chat.head.started_by.is_none();
            let counts = is_users && !chat.works;
            // What a fork holds from before it was made is none of its own, also once the chat that had it is gone.
            let made = chat
                .head
                .forked
                .then(|| format::parse(&chat.head.created_at));
            let made = made.flatten();
            let location = chat.head.listed_at(&source.fleet, source.here.as_ref());
            let project = location.map(|location| {
                let known = folders.get(&location).copied();
                known.unwrap_or_else(|| {
                    let at = facts.project(source, &location);
                    folders.insert(location, at);
                    at
                })
            });
            let place = facts.ids.len();
            facts.ids.push(chat.head.id.clone());
            let mut own: Vec<(usize, Times)> = Vec::new();
            let mut ended: Option<Millis> = None;
            for (record, times) in records {
                let model = models.entry((record.provider, &record.model));
                let model = *model.or_insert_with(|| facts.model(record.provider, &record.model));
                let at = millis(record.began);
                let is_own = made.is_none_or(|made| at >= made);
                let asked = is_own && !record.compacts;
                // What the clock of another computer has ahead is of now.
                if let Some(over) = record.over.filter(|_| asked) {
                    ended = ended.max(Some(millis(over).min(now)));
                }
                if is_own {
                    own.push((model, times));
                }
                facts.replies.push(Item {
                    at: at.min(now),
                    times,
                    chat: place,
                    model,
                    project,
                    counts: counts && asked,
                });
            }
            let Some(at) = ended.filter(|_| counts) else {
                continue;
            };
            let mut times = Times::default();
            own.iter().for_each(|(_, took)| times.add(took));
            facts.chats.push(Item {
                at,
                times,
                chat: place,
                model: most(own.iter().map(|(model, took)| (*model, took.all()))),
                project,
                counts: true,
            });
        }
        facts.tell_apart();
        facts.replies.sort_by_key(|item| item.at);
        facts.chats.sort_by_key(|item| item.at);
        facts
    }

    /// The place of a model, which is one by its id and by the name its catalog has for it.
    fn model(&mut self, provider: Provider, model: &str) -> usize {
        let own = Model {
            provider,
            name: named_model(provider, model),
        };
        let known = self.models.iter().position(|known| *known == own);
        known.unwrap_or_else(|| {
            self.models.push(own);
            self.models.len() - 1
        })
    }

    /// The place of the folder at `location`. Chats without one are of one kind, wherever they are.
    fn project(&mut self, source: &Source, location: &Location) -> usize {
        let key = match location.has_folder() {
            true => folder_icons::key(&location.environment_id, &location.path),
            false => String::new(),
        };
        let known = self.projects.iter().position(|known| known.key == key);
        known.unwrap_or_else(|| {
            let on = source.fleet.computer_of(location);
            let here = source.here.as_ref().map(|here| &here.computer_id);
            let mut views = source.fleet.computer_views().into_iter();
            let view = views.find(|view| view.id == on && Some(&view.id) != here);
            let view = view.filter(|_| location.has_folder());
            self.projects.push(Project {
                key: key.into(),
                name: match location.has_folder() {
                    true => folder_name(&location.path).to_owned().into(),
                    false => "Standalone".into(),
                },
                location: location.clone(),
                more: view.map(|view| view.name),
            });
            self.projects.len() - 1
        })
    }

    /// Has folders that are called alike on one computer say what each is in, as far up as no other is in the same.
    fn tell_apart(&mut self) {
        let mut alike: HashMap<_, Vec<usize>> = HashMap::new();
        for (at, own) in self.projects.iter().enumerate() {
            let called = (own.name.to_lowercase(), own.more.clone());
            alike.entry(called).or_default().push(at);
        }
        for same in alike.into_values().filter(|same| same.len() > 1) {
            // The nearest first.
            let around = same.iter().map(|at| {
                let path = self.projects[*at].location.path.rsplit(['/', '\\']);
                let names = path.filter(|name| !name.is_empty()).skip(1);
                names.map(str::to_owned).collect()
            });
            let around: Vec<Vec<String>> = around.collect();
            for (at, own) in same.into_iter().zip(&around) {
                let is_apart = |up: &usize| {
                    let near = |names: &[String]| names[..names.len().min(*up)].join("/");
                    let own = near(own).to_lowercase();
                    let same = around
                        .iter()
                        .filter(|names| near(names).to_lowercase() == own);
                    same.count() == 1
                };
                let up = (1..=own.len()).find(is_apart).unwrap_or(own.len());
                let within = own[..up].iter().rev().map(String::as_str);
                let within = within.collect::<Vec<_>>().join("/");
                let project = &mut self.projects[at];
                let more = project.more.as_deref().into_iter().chain([&*within]);
                let more = more.filter(|own| !own.is_empty()).collect::<Vec<_>>();
                project.more = (!more.is_empty()).then(|| more.join(" · ").into());
            }
        }
    }

    /// When the first of them began.
    pub fn first(&self) -> Option<Millis> {
        self.replies.first().map(|item| item.at)
    }
}
