//! Unsent drafts as this device saves them and as the devices of a workspace exchange them, in the
//! shape 1.x and the Viewer read and write too (src/lib/drafts.ts). Each is read leniently: a part
//! nobody here can read never takes the text with it.
use crate::{
    composer::{images::Attached, mentions},
    format::Millis,
    model::{ChatSettings, Flow, Location, Mention, Scratch, new_id, settings::LastBranch},
};
use gpui_kit::SharedString;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};

/// How long a draft that was sent, emptied or discarded is remembered, as the relay does, so that a
/// copy of it another device still holds does not come back.
pub const CLEARED_KEPT: Millis = 30 * 24 * 60 * 60 * 1000;
/// The largest number a time is, as JavaScript holds one exactly.
const LATEST: i64 = (1 << 53) - 1;
/// How much of a new chat's first line names it.
const TITLE: usize = 120;

/// What a draft belongs to: a chat, a sub-agent of one, or a new chat that has no message yet.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key(SharedString);

impl Key {
    pub fn chat(id: &str) -> Self {
        Self(format!("chat:{id}").into())
    }

    /// That of the sub-agent `id` of the chat `chat`, which this device alone keeps.
    pub fn agent(chat: &str, id: &str) -> Self {
        Self(format!("agent:{chat}/{id}").into())
    }

    pub fn scratch(id: &str) -> Self {
        Self(format!("scratch:{id}").into())
    }

    /// One as it was saved. `folder:` and `computer:` are the new-chat drafts of earlier releases.
    pub fn read(text: &str) -> Option<Self> {
        let kinds = ["chat:", "agent:", "scratch:", "folder:", "computer:"];
        let known = kinds.iter().any(|kind| text.starts_with(kind));
        known.then(|| Self(text.to_owned().into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn chat_id(&self) -> Option<&str> {
        self.0.strip_prefix("chat:")
    }

    /// The chat and the sub-agent of it whose it is.
    pub fn of_agent(&self) -> Option<(&str, &str)> {
        self.0.strip_prefix("agent:")?.split_once('/')
    }

    /// The chat it is of, whether of its own box or that of a sub-agent of it.
    pub fn of_chat(&self) -> Option<&str> {
        self.chat_id().or_else(|| Some(self.of_agent()?.0))
    }

    pub fn scratch_id(&self) -> Option<&str> {
        self.0.strip_prefix("scratch:")
    }

    /// Whether every device shows it: a chat's draft, and a new chat's.
    pub fn is_shared(&self) -> bool {
        let id = self.chat_id().or_else(|| self.scratch_id());
        id.is_some_and(is_id)
    }
}

/// Whether `text` is an id as everything the workspace holds has one.
fn is_id(text: &str) -> bool {
    text.len() == 36 && uuid::Uuid::parse_str(text).is_ok()
}

/// What a composer holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Content {
    pub text: SharedString,
    pub images: Vec<Attached>,
    pub mentions: Vec<Mention>,
    /// Mentions whose choice was lost, by their token: they are chosen again before they go.
    pub stale: Vec<SharedString>,
    /// Where the mentions were chosen (`mentions::scope`).
    pub scope: SharedString,
}

impl Content {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.images.is_empty()
    }

    /// Whether it says the same as another. Where mentions were chosen matters only while there are
    /// some.
    pub fn is_same(&self, other: &Self) -> bool {
        let ids = |images: &[Attached]| -> Vec<SharedString> {
            images.iter().map(|image| image.id.clone()).collect()
        };
        self.text == other.text
            && (self.scope == other.scope
                || (self.mentions.is_empty() && other.mentions.is_empty()))
            && ids(&self.images) == ids(&other.images)
            && self.mentions == other.mentions
            && self.stale == other.stale
    }

    /// It without the mentions its text no longer holds.
    pub fn kept(mut self) -> Self {
        self.mentions = mentions::kept(&self.text, &self.mentions);
        let mut stale: Vec<SharedString> = Vec::new();
        for token in self.stale {
            if mentions::holds(&self.text, &token) && !stale.contains(&token) {
                stale.push(token);
            }
        }
        self.stale = stale;
        self
    }

    /// What the sidebar calls a new chat that holds it: its first line.
    pub fn title(&self) -> SharedString {
        let line = self
            .text
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty());
        match line {
            Some(line) => first(line, TITLE).to_owned().into(),
            None if !self.images.is_empty() => "Image conversation".into(),
            None => SharedString::default(),
        }
    }
}

/// The first `count` letters of `text`, counted as JavaScript counts them.
pub fn first(text: &str, count: usize) -> &str {
    let mut units = 0;
    let over = text.char_indices().find(|(_, letter)| {
        units += letter.len_utf16();
        units > count
    });
    over.map_or(text, |(at, _)| &text[..at])
}

/// A draft, and when it was last written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub content: Content,
    pub updated_at: Millis,
}

/// When this device last knew a draft to change: written here or elsewhere, or cleared.
pub fn known_at(draft: Option<Millis>, cleared: Option<Millis>) -> Millis {
    draft.unwrap_or(-1).max(cleared.unwrap_or(-1))
}

/// The time of a change made here, after every version of the draft this device knows, so that it
/// replaces them on every device however far their clocks are apart.
pub fn next_stamp(known: Millis, now: Millis) -> Millis {
    now.max(known + 1)
}

/// What a new chat's draft records besides its text: where it is, and what it goes with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub computer: SharedString,
    pub location: Option<Location>,
    pub settings: Option<ChatSettings>,
    pub created_at: Millis,
    pub branch: Option<SharedString>,
    pub worktree: Option<bool>,
    pub last_branch: Option<LastBranch>,
    pub flow: Option<Flow>,
}

impl Place {
    pub fn of(scratch: &Scratch) -> Self {
        Self {
            computer: scratch.computer.clone(),
            location: scratch.location.clone(),
            settings: Some(scratch.settings.clone()),
            created_at: scratch.created_at,
            branch: scratch.branch.clone().filter(|branch| !branch.is_empty()),
            worktree: scratch.worktree,
            last_branch: scratch.last_branch.clone(),
            flow: scratch.flow.clone(),
        }
    }

    /// The new chat `id` in this place.
    pub fn scratch(self, id: SharedString, content: &Content) -> Scratch {
        Scratch {
            id,
            computer: self.computer,
            location: self.location,
            settings: self.settings.unwrap_or_default(),
            created_at: self.created_at,
            // One read from the disk keeps the account it had.
            balanced: false,
            branch: self.branch,
            worktree: self.worktree,
            last_branch: self.last_branch,
            flow: self.flow,
            title: content.title(),
            filled: !content.is_empty(),
        }
    }

    fn read(value: &Value) -> Option<Self> {
        let of = value.as_object()?;
        // Settings another release wrote must not move the chat out of its folder.
        let settings = part(of, "settings").filter(ChatSettings::is_known);
        let flow = of.get("workflow").and_then(|flow| {
            let mission = match flow["mode"].as_str()? {
                "workflow" => false,
                "mission" => true,
                _ => return None,
            };
            let id = flow["id"].as_str().filter(|id| is_id(id));
            let id = id.map(|id| id.to_owned().into());
            Some(Flow { mission, id })
        });
        Some(Self {
            computer: of.get("computerId")?.as_str()?.to_owned().into(),
            location: part(of, "location"),
            settings,
            created_at: stamp(of.get("createdAt"))?,
            branch: part::<SharedString>(of, "branch").filter(|branch| !branch.is_empty()),
            worktree: part(of, "worktree"),
            last_branch: part::<LastBranch>(of, "lastBranch")
                .filter(|last| !last.branch.is_empty()),
            flow,
        })
    }

    fn write(&self) -> Value {
        let mut place = json!({ "computerId": self.computer, "createdAt": self.created_at });
        let flow = self.flow.as_ref().map(|flow| {
            let mode = if flow.mission { "mission" } else { "workflow" };
            let mut written = json!({ "mode": mode });
            if let Some(id) = &flow.id {
                written["id"] = json!(id);
            }
            written
        });
        for (name, value) in [
            ("location", self.location.as_ref().map(|value| json!(value))),
            ("settings", self.settings.as_ref().map(|value| json!(value))),
            ("branch", self.branch.as_ref().map(|value| json!(value))),
            ("worktree", self.worktree.map(Value::Bool)),
            (
                "lastBranch",
                self.last_branch.as_ref().map(|value| json!(value)),
            ),
            ("workflow", flow),
        ] {
            if let Some(value) = value {
                place[name] = value;
            }
        }
        place
    }
}

impl ChatSettings {
    /// Whether they name what a chat goes with; the parts that may be missing read as none.
    fn is_known(&self) -> bool {
        const LEVELS: [&str; 9] = [
            "", "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
        ];
        LEVELS.contains(&&*self.reasoning)
    }
}

/// The field `name` of `of`, or none where it is missing or not what it should be.
fn part<T: serde::de::DeserializeOwned>(of: &Map<String, Value>, name: &str) -> Option<T> {
    serde_json::from_value(of.get(name)?.clone()).ok()
}

fn stamp(value: Option<&Value>) -> Option<Millis> {
    let at = value?.as_i64()?;
    (0..=LATEST).contains(&at).then_some(at)
}

/// The images of a list that can be read.
fn images(value: Option<&Value>) -> Vec<Attached> {
    let list = value.and_then(Value::as_array).into_iter().flatten();
    list.filter_map(Attached::read).collect()
}

/// A draft as it is saved.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub key: Key,
    pub draft: Draft,
    pub place: Option<Place>,
    /// When the version of it was written that the relay was last known to hold, from which what was
    /// written here since tells itself apart (exchange.rs), and the images it named, by id.
    pub shared: Option<Millis>,
    pub shared_images: Vec<SharedString>,
}

impl Saved {
    /// `draft` as it is saved, or none of an empty one: its text, the mentions it still holds, and
    /// references to its images.
    pub fn of(key: &Key, draft: &Draft, place: Option<Place>) -> Option<Self> {
        let content = &draft.content;
        if content.is_empty() {
            return None;
        }
        let mut content = content.clone().kept();
        if content.mentions.is_empty() {
            content.scope = SharedString::default();
        }
        Some(Self {
            key: key.clone(),
            draft: Draft {
                content,
                updated_at: draft.updated_at,
            },
            place: place.filter(|_| key.scratch_id().is_some()),
            shared: None,
            shared_images: Vec::new(),
        })
    }

    /// One as it was saved, whatever of it can be read, or none without a key, a time or content.
    pub fn read(value: &Value) -> Option<Self> {
        let of = value.as_object()?;
        let key = Key::read(of.get("key")?.as_str()?)?;
        let list = |name: &str| of.get(name).and_then(Value::as_array).into_iter().flatten();
        let mentions = list("mentions").filter_map(|mention| Mention::deserialize(mention).ok());
        let tokens = list("staleMentions").filter_map(Value::as_str);
        let content = Content {
            text: of.get("text")?.as_str()?.to_owned().into(),
            images: images(of.get("images")),
            mentions: mentions.filter(mentions::is_valid).collect(),
            stale: tokens
                .filter(|token| !token.is_empty())
                .map(|token| token.to_owned().into())
                .collect(),
            scope: part(of, "mentionScope").unwrap_or_default(),
        };
        if content.is_empty() {
            return None;
        }
        let ids = list("sharedImages").filter_map(Value::as_str);
        Some(Self {
            key,
            draft: Draft {
                content,
                updated_at: stamp(of.get("updatedAt"))?,
            },
            place: of.get("scratch").and_then(Place::read),
            shared: stamp(of.get("shared")),
            shared_images: ids
                .filter(|id| is_id(id))
                .map(|id| id.to_owned().into())
                .collect(),
        })
    }

    pub fn write(&self) -> Value {
        let content = &self.draft.content;
        let mut draft = json!({ "key": self.key.as_str(), "text": content.text });
        put_list(&mut draft, "images", &content.images);
        put_list(&mut draft, "mentions", &content.mentions);
        put_list(&mut draft, "staleMentions", &content.stale);
        if !content.scope.is_empty() {
            draft["mentionScope"] = json!(content.scope);
        }
        if let Some(place) = &self.place {
            draft["scratch"] = place.write();
        }
        draft["updatedAt"] = self.draft.updated_at.into();
        if let Some(shared) = self.shared {
            draft["shared"] = shared.into();
        }
        put_list(&mut draft, "sharedImages", &self.shared_images);
        draft
    }

    /// The new chat this draft belongs to, or none of a chat's. An earlier release's draft for a
    /// folder (`folder:`) or a computer (`computer:`) becomes a new chat in the same place, under a
    /// new id.
    pub fn scratch(&self) -> Option<Scratch> {
        let content = &self.draft.content;
        let elsewhere = |place: Place| Some(place.scratch(new_id(), content));
        let created_at = self.draft.updated_at;
        if let Some(id) = self.key.scratch_id() {
            let place = self.place.clone().unwrap_or(Place {
                created_at,
                ..Place::default()
            });
            return is_id(id).then(|| place.scratch(id.to_owned().into(), content));
        }
        if let Some(computer) = self.key.as_str().strip_prefix("computer:") {
            return elsewhere(Place {
                computer: computer.to_owned().into(),
                created_at,
                ..Place::default()
            });
        }
        // The computer, the environment that runs its CLI, the folder's own, then the path, which
        // holds slashes of its own.
        let rest = self.key.as_str().strip_prefix("folder:")?;
        let mut parts = rest.splitn(4, '/');
        let [computer, execution, environment] = [(); 3].map(|()| parts.next().unwrap_or(""));
        if ![computer, execution, environment].into_iter().all(is_id) {
            return None;
        }
        let apart = (execution != environment).then(|| execution.to_owned().into());
        elsewhere(Place {
            computer: computer.to_owned().into(),
            location: Some(Location {
                computer_id: computer.to_owned().into(),
                environment_id: environment.to_owned().into(),
                execution_environment_id: apart,
                path: parts.next().unwrap_or("").to_owned().into(),
            }),
            created_at,
            ..Place::default()
        })
    }
}

fn put_list<T: serde::Serialize>(into: &mut Value, name: &str, list: &[T]) {
    if !list.is_empty() {
        into[name] = json!(list);
    }
}

/// A draft that was sent, emptied or discarded.
#[derive(Clone, Debug, PartialEq)]
pub struct Cleared {
    pub key: Key,
    pub updated_at: Millis,
    pub shared: Option<Millis>,
}

/// Every draft this device saved, and those it remembers as cleared.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct File {
    pub drafts: HashMap<Key, Saved>,
    pub cleared: HashMap<Key, Cleared>,
}

impl File {
    /// A saved copy, whatever of it can be read: the newest of a key, and of those cleared the ones
    /// of the last month.
    pub fn read(value: &Value, now: Millis) -> Self {
        let mut file = Self::default();
        if value["version"] != 1 {
            return file;
        }
        for saved in value["drafts"].as_array().into_iter().flatten() {
            let Some(saved) = Saved::read(saved) else {
                continue;
            };
            let held = file.drafts.get(&saved.key);
            if held.is_none_or(|held| held.draft.updated_at < saved.draft.updated_at) {
                file.drafts.insert(saved.key.clone(), saved);
            }
        }
        for cleared in value["cleared"].as_array().into_iter().flatten() {
            let (Some(key), Some(updated_at)) = (
                cleared["key"].as_str().and_then(Key::read),
                stamp(cleared.get("updatedAt")),
            ) else {
                continue;
            };
            let held = file.cleared.get(&key).map(|held| held.updated_at);
            if key.is_shared() && now - updated_at <= CLEARED_KEPT && held < Some(updated_at) {
                let shared = stamp(cleared.get("shared"));
                let cleared = Cleared {
                    key: key.clone(),
                    updated_at,
                    shared,
                };
                file.cleared.insert(key, cleared);
            }
        }
        file
    }

    /// Applies this window's changes over the saved copy. What another window saved stays, and a
    /// newer save or clearing of the same draft is not replaced by an older change.
    pub fn apply(&mut self, changes: &BTreeMap<Key, Change>) {
        for (key, change) in changes {
            let known = known_at(
                self.drafts.get(key).map(|saved| saved.draft.updated_at),
                self.cleared.get(key).map(|cleared| cleared.updated_at),
            );
            if known > change.at {
                continue;
            }
            match &change.draft {
                Some(draft) => {
                    self.drafts.insert(key.clone(), draft.clone());
                    self.cleared.remove(key);
                }
                None => {
                    self.drafts.remove(key);
                    if key.is_shared() {
                        let cleared = Cleared {
                            key: key.clone(),
                            updated_at: change.at,
                            shared: change.shared,
                        };
                        self.cleared.insert(key.clone(), cleared);
                    }
                }
            }
        }
    }

    /// Every draft, the most recently written first, with those cleared within the last month that
    /// no later draft of their key replaced.
    pub fn write(&self, now: Millis) -> Value {
        let mut drafts: Vec<&Saved> = self.drafts.values().collect();
        drafts.sort_by_key(|saved| (-saved.draft.updated_at, saved.key.clone()));
        let gone = self.cleared.values().filter(|cleared| {
            let live = self.drafts.get(&cleared.key);
            live.is_none_or(|live| live.draft.updated_at < cleared.updated_at)
                && now - cleared.updated_at <= CLEARED_KEPT
        });
        let mut gone: Vec<&Cleared> = gone.collect();
        gone.sort_by_key(|cleared| (-cleared.updated_at, cleared.key.clone()));
        let drafts: Vec<Value> = drafts.into_iter().map(Saved::write).collect();
        let mut file = json!({ "version": 1, "drafts": drafts });
        let gone = gone.into_iter().map(|cleared| {
            let mut gone = json!({
                "key": cleared.key.as_str(), "updatedAt": cleared.updated_at,
            });
            if let Some(shared) = cleared.shared {
                gone["shared"] = shared.into();
            }
            gone
        });
        put_list(&mut file, "cleared", &gone.collect::<Vec<_>>());
        file
    }
}

/// A draft set or cleared in this window, applied over the copy saved on this device.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub at: Millis,
    /// None once it was cleared.
    pub draft: Option<Saved>,
    pub shared: Option<Millis>,
}

/// A draft as the devices exchange it: what a device saves of it, or the time it was cleared.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub key: Key,
    pub updated_at: Millis,
    /// None once it was cleared.
    pub said: Option<Said>,
    /// None from an app that knows of no images in drafts, which says nothing of them.
    pub images: Option<Vec<Attached>>,
}

/// What an entry says besides its images.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said {
    pub text: SharedString,
    pub mentions: Vec<Mention>,
    pub stale: Vec<SharedString>,
    pub scope: SharedString,
    pub place: Option<Place>,
}

impl Entry {
    pub fn cleared(key: Key, updated_at: Millis) -> Self {
        Self {
            key,
            updated_at,
            said: None,
            images: None,
        }
    }

    /// What this device saves of a draft, as the others get it.
    pub fn of(saved: Saved) -> Self {
        let Draft {
            content,
            updated_at,
        } = saved.draft;
        Self {
            key: saved.key,
            updated_at,
            said: Some(Said {
                text: content.text,
                mentions: content.mentions,
                stale: content.stale,
                scope: content.scope,
                place: saved.place,
            }),
            images: (!content.images.is_empty()).then_some(content.images),
        }
    }

    pub fn text(&self) -> &str {
        self.said.as_ref().map_or("", |said| &said.text)
    }

    /// The draft it tells of, its images where the relay keeps them.
    pub fn draft(&self) -> Option<Draft> {
        let said = self.said.clone()?;
        let content = Content {
            text: said.text,
            images: self.images.clone().unwrap_or_default(),
            mentions: said.mentions,
            stale: said.stale,
            scope: said.scope,
        };
        Some(Draft {
            content,
            updated_at: self.updated_at,
        })
    }

    /// As the relay gets it. One of images alone is cleared with its images, as it is to apps that
    /// know of none in drafts.
    pub fn write(&self) -> Value {
        let mut entry = json!({ "key": self.key.as_str(), "updatedAt": self.updated_at });
        match &self.said {
            Some(said) => {
                if said.text.is_empty() {
                    entry["cleared"] = true.into();
                } else {
                    entry["text"] = json!(said.text);
                    put_list(&mut entry, "mentions", &said.mentions);
                    put_list(&mut entry, "staleMentions", &said.stale);
                    if !said.scope.is_empty() {
                        entry["mentionScope"] = json!(said.scope);
                    }
                }
                if let Some(place) = &said.place {
                    entry["scratch"] = place.write();
                }
            }
            None => entry["cleared"] = true.into(),
        }
        if let Some(images) = &self.images {
            entry["images"] = json!(images);
        }
        entry
    }

    /// One the relay sent, or none where this version cannot read it: the copy held here stays.
    pub fn read(value: &Value) -> Option<Self> {
        let told = value["images"].is_array();
        let sent = images(value.get("images"));
        let images = told.then(|| sent.clone());
        if value["cleared"] == true && sent.is_empty() {
            let key = Key::read(value["key"].as_str()?).filter(Key::is_shared)?;
            return Some(Self {
                images,
                ..Self::cleared(key, stamp(value.get("updatedAt"))?)
            });
        }
        let mut whole = value.clone();
        if value["cleared"] == true {
            whole["text"] = "".into();
        }
        let saved = Saved::read(&whole).filter(|saved| saved.key.is_shared())?;
        Some(Self {
            images,
            ..Self::of(saved)
        })
    }

    /// The drafts of an answer of the relay's.
    pub fn read_all(value: &Value) -> Vec<Self> {
        let list = value.as_array().into_iter().flatten();
        list.filter_map(Self::read).collect()
    }
}

#[cfg(test)]
mod tests;
