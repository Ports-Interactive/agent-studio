//! The chats of this computer, which the app keeps and changes (docs/decisions/one-core.md).
//!
//! The window used to save them itself: it held every chat, changed it, and sent the chats that
//! changed whole, to be written as it sent them. Now the app is the only one that changes what is
//! saved, so that it can change a chat itself and serve an interface that is no page. The window
//! reads the chats from the app (workspace_file.rs) and asks for changes. Of each chat it changed it
//! sends what changed since the app last took a change of that chat from it: its fields beside its
//! messages (`head`), the order of its messages when that moved, and the messages that changed or
//! came (`put`). A chat the window has no earlier change of, as one it just made, one a sync brought
//! or one this page never sent, goes whole. The app applies each change to the chat as it saved it,
//! so a message the window did not name stays as the app holds it, and writes what changed as
//! chat_files.rs does: a change cut short anywhere changed nothing.
//!
//! The window holds most messages light (light.rs) and names those it sends so in `kept`: the app
//! gives each the work its file holds. Where the app cannot apply a change it saves nothing, and
//! says which chats the window is to send whole (`SEND_WHOLE`), or whole with their work
//! (`light::NEEDS_WORK`).
use crate::{
    light, parts,
    relay_sync::{self, settings, window, Told},
    workspace_file::{self, Held, INVALID, NEEDS_WHOLE},
};
use serde::Deserialize;
use serde_json::{value::RawValue, Value};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    path::Path,
};

/// Told when a change builds on what the app does not hold of a chat, so the window sends those
/// chats whole.
pub const SEND_WHOLE: &str = "These chats must be sent whole:";

/// The changes a window asks for in one call: the workspace without its conversations, the ids of
/// every conversation in order, which adds, removes and moves them, and a change of each
/// conversation that changed, beside those sent ahead under the name `staged` gives.
#[derive(Deserialize)]
pub struct Asked {
    pub index: Value,
    pub order: Vec<String>,
    #[serde(default)]
    pub changes: Vec<Box<RawValue>>,
    #[serde(default)]
    pub staged: Option<String>,
    /// The copies of chats the window took from the app since its last change, by the file each
    /// was read from (relay_sync.rs), and the settings, by the number of their reading.
    #[serde(default)]
    pub adopted: Vec<Adopted>,
    #[serde(default, rename = "adoptedMeta")]
    pub adopted_meta: Option<u64>,
}

/// A copy of a chat the window took from the app: what the save it was read from is called, or none for
/// a chat it took as gone.
#[derive(Deserialize)]
pub struct Adopted {
    pub id: String,
    pub file: Option<String>,
}

/// Changes a window sends ahead of the call that asks for them, under that call's name, when one
/// call cannot carry them all (parts.rs).
#[derive(Deserialize)]
pub struct Ahead {
    pub save: String,
    pub changes: Vec<Box<RawValue>>,
}

impl From<Ahead> for parts::Ahead {
    fn from(ahead: Ahead) -> Self {
        Self {
            save: ahead.save,
            upsert: ahead.changes,
        }
    }
}

/// What a window asks of one conversation: all of it, or what changed in it.
#[derive(Deserialize)]
struct Change<'a> {
    id: String,
    /// The whole conversation, as the window holds it.
    #[serde(borrow, default)]
    whole: Option<&'a RawValue>,
    /// Its fields beside its messages, which take the place of those saved; `messages` among them
    /// marks where its messages go.
    #[serde(borrow, default)]
    head: Option<&'a RawValue>,
    /// The ids of its messages in order, when messages came, went or moved.
    #[serde(default)]
    messages: Option<Vec<String>>,
    /// The messages that changed or came.
    #[serde(borrow, default)]
    put: Vec<&'a RawValue>,
    /// The messages it sends light, in `whole`, `put` or the rewind of `head`, whose work the app
    /// keeps (light.rs).
    #[serde(default)]
    kept: Vec<String>,
}

/// Which chats a window's changes say are closed, in History, and which are not: only some of what changes tells.
pub fn closed(changes: &[Box<RawValue>]) -> Vec<(String, bool)> {
    #[derive(Deserialize)]
    struct Head {
        #[serde(default)]
        archived: bool,
    }
    #[derive(Deserialize)]
    struct Change {
        id: String,
        #[serde(default)]
        whole: Option<Head>,
        #[serde(default)]
        head: Option<Head>,
    }
    let told = changes.iter().filter_map(|change| {
        let change: Change = serde_json::from_str(change.get()).ok()?;
        Some((change.id, change.whole.or(change.head)?.archived))
    });
    told.collect()
}

/// Why a change cannot be applied to a conversation as the app saved it.
#[derive(Debug, PartialEq)]
enum Refused {
    /// It builds on what the app does not hold: the window sends the conversation whole.
    Whole,
    /// A message sent light is not saved as the change expects (light.rs).
    Work,
    /// It is no change of a conversation.
    Invalid,
}

/// What a change saved: how many bytes of conversations it wrote, and what the window is to take
/// from the app because the sync's save of it and the window's change were merged (relay_sync.rs),
/// with the conversations it changed and whether the workspace's settings changed, which tell the
/// app what may have come to send (sends.rs), and what the other interfaces that hold the chats are
/// to take, as they take what the sync saved (`others`).
#[derive(Default, Debug)]
pub struct Changed {
    pub bytes: u64,
    pub told: Told,
    pub chats: Vec<String>,
    pub settings: bool,
    pub others: Told,
}

/// Applies the changes a window asks for to the conversations as they are saved, and saves those
/// that changed with everything else the workspace holds. Nothing is saved when a change cannot be
/// applied: it fails with `SEND_WHOLE` or `light::NEEDS_WORK` and the ids of the conversations
/// the window is to send otherwise, or with `NEEDS_WHOLE` when the changes sent ahead of it are gone
/// or `order` does not name each one sent. With `sync` and the interface that asks, a change of a
/// chat the sync, the app or another interface saved over the copy that interface builds on is
/// merged with what they saved, as are its order of its chats and its settings
/// (relay_sync/window.rs); what it changes marks what the next poll publishes, and what each other
/// interface that holds the chats is to take from the app. With `records`, the copies of the replies
/// this app records or recorded that a change carries are merged with the app's (reply_record.rs).
pub fn change(
    root: &Path,
    held: &mut Held,
    asked: Asked,
    sync: Option<(&relay_sync::Sync, u64)>,
    records: Option<&crate::reply_record::Records>,
) -> Result<Changed, String> {
    let Asked {
        index,
        mut order,
        changes,
        staged,
        adopted,
        adopted_meta,
    } = asked;
    // Sent ahead by this call, or by one that never finished and is forgotten here.
    let mut sent = held.staged.take(staged.as_deref()).ok_or(NEEDS_WHOLE)?;
    let mut index = workspace_file::index_of(index)?;
    for change in changes {
        let id = parts::id(&change).ok_or(INVALID)?;
        sent.insert(id, change);
    }
    // One named twice would be saved twice, and one sent but not named would be silently dropped.
    let named: HashSet<&str> = order.iter().map(String::as_str).collect();
    if named.len() != order.len() || sent.keys().any(|id| !named.contains(id.as_str())) {
        return Err(NEEDS_WHOLE.into());
    }
    let ids = order.clone();
    let asked: Vec<(&str, &RawValue)> = ids
        .iter()
        .filter_map(|id| sent.get(id).map(|change| (id.as_str(), &**change)))
        .collect();
    let (applied, mut listed) = {
        let saved = workspace_file::saved(root, held)?;
        let applied = light::each(&asked, |(id, change)| {
            let change: Change = serde_json::from_str(change.get()).map_err(|_| INVALID)?;
            // A chat holding a reply this app records or recorded, whose copy the change may carry.
            let recorded = records.filter(|records| records.holds(id));
            Ok::<_, String>(match (change.whole, change.kept.is_empty(), recorded) {
                // A whole chat that names no work to keep is written as it came, unless it is
                // saved so already, or was rewound, whose saved copy may hold more of it.
                (Some(whole), true, None)
                    if parts::id(whole).as_deref() == Some(*id)
                        && !light::may_be_rewound(whole.get()) =>
                {
                    Ok((!saved.holds(id, whole.get())?).then(|| whole.get().to_owned()))
                }
                (_, _, None) => apply(saved.text(id)?.as_deref(), &change),
                (_, _, Some(records)) => {
                    let before = saved.text(id)?;
                    apply(before.as_deref(), &change).map(|text| {
                        let text = text?;
                        match records.settle(id, &text, before.as_deref()) {
                            Some(settled) if before.as_deref() == Some(settled.as_str()) => None,
                            Some(settled) => Some(settled),
                            None => Some(text),
                        }
                    })
                }
            })
        });
        (applied, saved.lists(&index, &order))
    };
    let mut texts: HashMap<String, Box<RawValue>> = HashMap::new();
    let (mut whole, mut work) = (Vec::new(), Vec::new());
    for ((id, _), applied) in asked.iter().zip(applied) {
        match applied? {
            Ok(Some(text)) => {
                let text = RawValue::from_string(text).map_err(|_| INVALID)?;
                texts.insert((*id).to_owned(), text);
            }
            Ok(None) => {}
            Err(Refused::Whole) => whole.push(*id),
            Err(Refused::Work) => work.push(*id),
            Err(Refused::Invalid) => return Err(INVALID.into()),
        }
    }
    if !whole.is_empty() {
        return Err(format!("{SEND_WHOLE} {}", whole.join(" ")));
    }
    if !work.is_empty() {
        return Err(format!("{} {}", light::NEEDS_WORK, work.join(" ")));
    }
    let mut told = Told::default();
    let mut meta_changed = false;
    // The views of the interfaces that hold the chats, while this change is worked out and saved,
    // what the one that asks holds once it is, and what the others held of what it changes, for each
    // to merge its next change with this one.
    let mut views = None;
    let mut sent = window::Sent::default();
    let mut before = Before::default();
    if let Some((sync, interface)) = sync {
        let mut held_views = sync.views.lock().map_err(|_| "Sync state failed")?;
        let saved = workspace_file::saved(root, held)?;
        let saved_meta = saved.rest().map(window::shared);
        let view = held_views.of(interface);
        // What the interface took from the app since its last change, which this one builds on.
        for chat in &adopted {
            let current = saved.name(&chat.id);
            view.acknowledge(&chat.id, chat.file.as_deref(), current.as_deref());
        }
        if let (Some(read), Some(saved_meta)) = (adopted_meta, &saved_meta) {
            view.acknowledge_meta(read, saved_meta);
        }
        if !view.current() {
            sent = merge_with_sync(view, &saved, &asked, &mut texts, &mut order, &mut told)?;
            if let Some(saved_meta) = &saved_meta {
                let own = window::shared(&index);
                let merged = view.settings(&own, saved_meta)?;
                if !settings::same_meta(&merged, &own) {
                    told.meta = true;
                }
                index = window::with_shared(&index, &merged);
                sent.meta = Some(own);
            }
            listed = saved.lists(&index, &order);
        }
        meta_changed = saved_meta
            .as_ref()
            .is_none_or(|saved| !settings::same_meta(saved, &window::shared(&index)));
        // Every other interface hears what changed; those that hold the chats merge with it.
        let holding = held_views.others_hold(interface);
        let meta = meta_changed.then_some(saved_meta).flatten();
        before = Before::of(&saved, &texts, &order, meta, holding)?;
        views = Some((held_views, interface));
    }
    // A change that changes nothing writes nothing.
    if texts.is_empty() && listed {
        if let Some((views, interface)) = &mut views {
            views.of(*interface).took(sent);
        }
        return Ok(Changed {
            told,
            ..Changed::default()
        });
    }
    let bytes = texts.values().map(|text| text.get().len() as u64).sum();
    let chats: Vec<(&str, Option<&RawValue>)> = order
        .iter()
        .map(|id| (id.as_str(), texts.get(id.as_str()).map(|text| &**text)))
        .collect();
    workspace_file::save(root, held, &index, &chats)?;
    if let Some((sync, _)) = sync {
        sync.mark_chats(texts.keys().map(String::as_str), meta_changed);
    }
    let others = match views {
        Some((mut views, interface)) => {
            views.of(interface).took(sent);
            before.tell(views.others(Some(interface)))
        }
        None => Told::default(),
    };
    Ok(Changed {
        bytes,
        told,
        chats: texts.into_keys().collect(),
        settings: meta_changed,
        others,
    })
}

/// What a change of one interface changed, as the chats were saved before it: each chat it wrote
/// as it was saved, or none for one it added, each it removed, and the settings where it changed
/// them. The other interfaces that hold the chats take these as what the sync saved; the texts are
/// read only where one does.
#[derive(Default)]
struct Before {
    written: Vec<(String, Option<String>)>,
    removed: Vec<(String, Option<String>)>,
    meta: Option<Value>,
}

impl Before {
    fn of(
        saved: &workspace_file::Saved,
        texts: &HashMap<String, Box<RawValue>>,
        order: &[String],
        meta: Option<Value>,
        holding: bool,
    ) -> Result<Self, String> {
        let text = |id: &str| -> Result<Option<String>, String> {
            if holding {
                saved.text(id)
            } else {
                Ok(None)
            }
        };
        let mut written = Vec::new();
        for id in texts.keys() {
            written.push((id.clone(), text(id)?));
        }
        let listed: HashSet<&str> = order.iter().map(String::as_str).collect();
        let mut removed = Vec::new();
        for id in saved.ids() {
            if !listed.contains(id.as_str()) {
                let was = text(&id)?;
                removed.push((id, was));
            }
        }
        written.sort();
        removed.sort();
        Ok(Self {
            written,
            removed,
            meta,
        })
    }

    /// Marks each other interface's view, and says what they are to take.
    fn tell<'a>(self, views: impl Iterator<Item = &'a mut window::View>) -> Told {
        for view in views {
            for (id, was) in &self.written {
                view.synced(id, was.as_deref());
            }
            for (id, was) in &self.removed {
                if let Some(was) = was {
                    view.unsaved(id, was);
                }
            }
            if let Some(meta) = &self.meta {
                view.meta_synced(meta);
            }
        }
        Told {
            chats: self.written.into_iter().map(|(id, _)| id).collect(),
            removed: self.removed.into_iter().map(|(id, _)| id).collect(),
            meta: self.meta.is_some(),
        }
    }
}

/// A change the app makes by itself, and what it answers.
pub type Own<T> = Result<(workspace_file::Edited, T), String>;

/// Who a change the app makes asked for it: the app itself or another device, which every
/// interface hears of, or an interface, which holds it already while the others hear of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    App,
    Interface(u64),
}

impl By {
    /// The interface that holds the change already, which nobody tells of it.
    pub fn interface(self) -> Option<u64> {
        match self {
            Self::App => None,
            Self::Interface(interface) => Some(interface),
        }
    }

    /// Tells every interface but the one that asked.
    pub fn tell<S: serde::Serialize>(self, app: &crate::App, event: &str, payload: S) {
        let _ = match self {
            Self::App => app.emit(event, payload),
            Self::Interface(interface) => app.emit_except(interface, event, payload),
        };
    }
}

/// Adds a chat the app starts itself, as a workflow or another chat's agent starts one, first in the
/// lists: the window hears of it as of one the sync saved, and it goes to the relay with the next
/// poll. Answers false where a chat of its id is saved already.
pub async fn add_own(app: &crate::App, id: &str, text: String) -> Result<bool, String> {
    let (app, id) = (app.clone(), id.to_owned());
    crate::panics::spawn_blocking(move || {
        let added = crate::with_workspace(&app, |root, held| {
            let added = workspace_file::add(root, held, &id, text.clone())?;
            if let (true, Some(sync)) = (added, app.try_state::<relay_sync::Sync>()) {
                let mut views = sync.views.lock().map_err(|_| "Sync state failed")?;
                for view in views.others(None) {
                    view.synced(&id, None);
                }
            }
            Ok(added)
        })?;
        if added {
            if let Some(sync) = app.try_state::<relay_sync::Sync>() {
                sync.mark_chats([id.as_str()], false);
            }
            let told = Told {
                chats: vec![id],
                removed: Vec::new(),
                meta: false,
            };
            let _ = app.emit(relay_sync::EVENT, told);
        }
        Ok(added)
    })
    .await
    .map_err(|_| "Cannot save the workspace")?
}

/// Changes the chat `chat` and the workspace's settings beside it in one save, or the settings alone,
/// as the app does when it sends a message by itself (sends.rs): `edit` gets the chat's text and those
/// settings as they are saved. Answers what `edit` did, or `None` for a chat that is not saved. What
/// it changed goes to the relay with the next poll. Each interface hears of it and takes it as it
/// takes what the sync saved, and a change it asks for meanwhile is merged with it, but the one
/// that asked for this (`by`), which already holds it.
pub async fn change_own<T: Send + 'static>(
    app: &crate::App,
    chat: Option<&str>,
    by: By,
    edit: impl FnOnce(&str, &serde_json::Map<String, Value>) -> Own<T> + Send + 'static,
) -> Result<Option<T>, String> {
    let (app, chat) = (app.clone(), chat.map(str::to_owned));
    crate::panics::spawn_blocking(move || {
        let mut answer = None;
        let replaced = crate::with_workspace(&app, |root, held| {
            let replaced =
                workspace_file::change_own(root, held, chat.as_deref(), |text, index| {
                    let (mut edited, given) = edit(text, index)?;
                    answer = Some(given);
                    // A reply of the chat whose background work still reports is in its record
                    // too, which takes this change of its message in.
                    let records = app.try_state::<crate::reply_record::Records>();
                    if let (Some(records), Some(chat), Some(changed)) =
                        (records, chat.as_deref(), &edited.text)
                    {
                        if let Some(settled) = records
                            .holds(chat)
                            .then(|| records.settle(chat, changed, Some(text)))
                            .flatten()
                        {
                            edited.text = Some(settled);
                        }
                    }
                    Ok(edited)
                })?;
            let sync = app.try_state::<relay_sync::Sync>();
            if let (Some(sync), Some(replaced)) = (sync, &replaced) {
                let mut views = sync.views.lock().map_err(|_| "Sync state failed")?;
                for view in views.others(by.interface()) {
                    if let (Some(chat), Some(text)) = (&chat, &replaced.text) {
                        view.synced(chat, Some(text));
                    }
                    if let Some(index) = &replaced.index {
                        view.meta_synced(&window::shared(index));
                    }
                }
            }
            Ok(replaced)
        })?;
        if let Some(replaced) = replaced {
            let chats: Vec<String> = chat
                .filter(|_| replaced.text.is_some())
                .into_iter()
                .collect();
            let meta = replaced.index.is_some();
            if let Some(sync) = app.try_state::<relay_sync::Sync>() {
                sync.mark_chats(chats.iter().map(String::as_str), meta);
            }
            let told = Told {
                chats,
                removed: Vec::new(),
                meta,
            };
            by.tell(&app, relay_sync::EVENT, told);
        }
        Ok(answer)
    })
    .await
    .map_err(|_| "Cannot save the workspace".to_owned())?
}

/// The window's changes of chats the sync saved over the copies they build on, or removed, each
/// applied to the copy the window holds and merged with what the sync saved, by the sync's rules;
/// and the window's order of its chats with what the sync added and removed. A result other than
/// the window's copy is told, for the window to take it. Answers what the window holds once all of it
/// is saved: a save that fails leaves it building on the copies it did, for the change it asks for
/// again.
fn merge_with_sync(
    view: &window::View,
    saved: &workspace_file::Saved,
    asked: &[(&str, &RawValue)],
    texts: &mut HashMap<String, Box<RawValue>>,
    order: &mut Vec<String>,
    told: &mut Told,
) -> Result<window::Sent, String> {
    let saved_ids = saved.ids();
    let mut holds = window::Sent::default();
    for (id, change) in asked {
        let (base, gone) = match (view.base(id), view.gone(id)) {
            (Some(base), _) => (base.to_owned(), false),
            (None, Some(base)) => (base.to_owned(), true),
            (None, None) => continue,
        };
        let change: Change = serde_json::from_str(change.get()).map_err(|_| INVALID)?;
        let current = if gone { None } else { saved.text(id)? };
        if (current.as_deref()).is_some_and(|current| builds_on(&change, current, &base)) {
            continue;
        }
        // The window's copy, as its change builds on the copy it holds; one that does not build
        // on it is left as the change made it of what is saved.
        let sent = match apply(Some(&base), &change) {
            Ok(Some(text)) => text,
            Ok(None) => base.clone(),
            Err(_) => continue,
        };
        // Of what a rewind took out, the copy it holds may know less than what is saved.
        let sent = (current.as_deref())
            .and_then(|current| light::whole_rewind(&sent, current))
            .unwrap_or(sent);
        let results = window::merged(&base, &sent, current.as_deref())?;
        texts.remove(*id);
        let sent_value: Value = serde_json::from_str(&sent).map_err(|_| INVALID)?;
        for chat in &results {
            let Some(result) = chat.get("id").and_then(Value::as_str) else {
                continue;
            };
            if relay_sync::schema::conversation_problem(chat).is_some() {
                return Err(INVALID.into());
            }
            let text = serde_json::value::to_raw_value(chat).map_err(|_| INVALID)?;
            if current.as_deref() != Some(text.get()) {
                texts.insert(result.to_owned(), text);
            }
            if result != *id && !order.iter().any(|known| known == result) {
                holds.added.push(result.to_owned());
            }
            if !relay_sync::json_same(chat, &sent_value) {
                told.chats.push(result.to_owned());
            }
        }
        if gone {
            told.removed.push((*id).to_owned());
        } else {
            holds.chats.push(((*id).to_owned(), sent));
        }
    }
    *order = view.order(order, &saved_ids);
    order.extend(holds.added.iter().cloned());
    Ok(holds)
}

/// Whether a change of a chat's fields alone builds on `saved` rather than on `base`, the copy its
/// window held as it opened the chats: a window reads each of them a moment later, and so may hold
/// already what the sync saved since. The two histories tell where one of them was rewound, which
/// `base` with the fields of the other would be neither.
fn builds_on(change: &Change, saved: &str, base: &str) -> bool {
    let Some(head) = change
        .head
        .filter(|_| change.messages.is_none() && change.put.is_empty())
    else {
        return false;
    };
    let of = |text: &str| light::fields(text).map(|fields| history(&fields));
    let own = of(head.get());
    own != of(base) && own == of(saved)
}

/// Which history of its messages a conversation has: each rewind, and each file Undo, begins another.
fn history(conversation: &light::Fields) -> u64 {
    let revision = light::field(conversation, "historyRevision");
    revision.and_then(|it| it.get().parse().ok()).unwrap_or(0)
}

/// The conversation `saved` with `change` applied: its text, or `None` when that is what is saved.
fn apply(saved: Option<&str>, change: &Change) -> Result<Option<String>, Refused> {
    let kept: HashSet<&str> = change.kept.iter().map(String::as_str).collect();
    let text = match change.whole {
        Some(whole) => {
            if parts::id(whole).as_deref() != Some(change.id.as_str()) {
                return Err(Refused::Invalid);
            }
            if kept.is_empty() {
                whole.get().to_owned()
            } else {
                let saved = saved.ok_or(Refused::Work)?;
                let text = light::restore(whole.get(), saved, &kept).ok_or(Refused::Work)?;
                // Sent as it is saved, as by a save that names every conversation.
                if text.len() == saved.len() && light::same(&text, saved) {
                    return Ok(None);
                }
                text
            }
        }
        None => patched(saved.ok_or(Refused::Whole)?, change, &kept)?,
    };
    let whole = saved.and_then(|saved| light::whole_rewind(&text, saved));
    let text = whole.unwrap_or(text);
    Ok((saved != Some(text.as_str())).then_some(text))
}

/// A saved conversation with what changed in it since the window last sent a change of it.
fn patched(saved: &str, change: &Change, kept: &HashSet<&str>) -> Result<String, Refused> {
    let before = light::fields(saved).ok_or(Refused::Whole)?;
    // Every message saved, those a rewind removed included, which a change can bring back.
    let held = light::messages(&before).ok_or(Refused::Whole)?;
    let mut put = HashMap::with_capacity(change.put.len());
    for message in &change.put {
        let id = light::fields(message.get())
            .and_then(|fields| light::id(&fields))
            .ok_or(Refused::Invalid)?;
        if put.insert(id, *message).is_some() {
            return Err(Refused::Invalid);
        }
    }
    let listed;
    let order: Vec<&str> = match &change.messages {
        Some(order) => order.iter().map(String::as_str).collect(),
        None => {
            listed = ids(light::field(&before, "messages").ok_or(Refused::Whole)?)?;
            listed.iter().map(String::as_str).collect()
        }
    };
    if order.iter().collect::<HashSet<_>>().len() != order.len() {
        return Err(Refused::Invalid);
    }
    let mut messages = Vec::with_capacity(order.len());
    for id in &order {
        messages.push(match put.remove(*id) {
            Some(message) if kept.contains(id) => {
                let saved = held.get(*id).ok_or(Refused::Work)?;
                Cow::Owned(light::restored(message.get(), saved.get()).ok_or(Refused::Work)?)
            }
            Some(message) => Cow::Borrowed(message.get()),
            None => Cow::Borrowed(held.get(*id).ok_or(Refused::Whole)?.get()),
        });
    }
    // A message sent that takes no place among the messages.
    if !put.is_empty() {
        return Err(Refused::Whole);
    }
    let mut list = String::new();
    light::array(&mut list, messages.iter().map(|message| &**message));
    let sent;
    let head = match change.head {
        Some(head) => {
            sent = light::fields(head.get()).ok_or(Refused::Invalid)?;
            &sent
        }
        None => &before,
    };
    if light::id(head).as_deref() != Some(change.id.as_str()) {
        return Err(Refused::Invalid);
    }
    let stands = stands(change, head, &before, &held);
    // The messages a rewind removed, in a head sent: those sent light get their work back.
    let rewind = match change.head.and_then(|_| light::field(head, "rewind")) {
        Some(rewind) if stands.is_empty() => rewound(rewind.get(), &held, kept)?,
        _ => None,
    };
    let placed = head.iter().any(|(name, _)| name == "messages");
    let mut out = String::with_capacity(saved.len() + list.len() / 2);
    light::object(
        &mut out,
        head.iter()
            .filter(|(name, _)| !stands.contains(&name.as_str()))
            .map(|(name, value)| match (name.as_str(), &rewind) {
                ("messages", _) => (name.as_str(), list.as_str()),
                ("rewind", Some(rewind)) => (name.as_str(), rewind.as_str()),
                _ => (name.as_str(), value.get()),
            })
            .chain((!placed).then_some(("messages", list.as_str())))
            .chain(
                stands
                    .iter()
                    .filter_map(|name| Some((*name, light::field(&before, name)?.get()))),
            ),
    );
    Ok(out)
}

/// The fields of a conversation's rewind that stay as they are saved, whatever the head sent says of
/// them, where it tells of a chat as it was before: one of an earlier history, which knows nothing of
/// what a later rewind took out, or one of a rewind that ended since, as with a turn the chat's CLI
/// began by itself, of whose messages the chat holds none any more.
fn stands(
    change: &Change,
    head: &light::Fields,
    saved: &light::Fields,
    held: &HashMap<String, &RawValue>,
) -> &'static [&'static str] {
    if change.head.is_none() {
        return &[];
    }
    let (own, now) = (history(head), history(saved));
    let out = light::taken_out(head);
    let ended = !out.is_empty() && !out.iter().any(|id| held.contains_key(id));
    if own < now && change.messages.is_none() && change.put.is_empty() {
        &["historyRevision", "rewind"]
    } else if own == now && ended {
        &["rewind"]
    } else {
        &[]
    }
}

/// A rewind sent with messages light, with the work `held` keeps for those `kept` names. `None`
/// when it names none of them.
fn rewound(
    rewind: &str,
    held: &HashMap<String, &RawValue>,
    kept: &HashSet<&str>,
) -> Result<Option<String>, Refused> {
    let fields = light::fields(rewind).ok_or(Refused::Invalid)?;
    let Some(removed) = light::field(&fields, "removed").filter(|_| !kept.is_empty()) else {
        return Ok(None);
    };
    let removed = light::restored_list(removed.get(), held, kept).ok_or(Refused::Work)?;
    let mut out = String::with_capacity(rewind.len() + removed.len());
    light::object(
        &mut out,
        fields.iter().map(|(name, value)| match name.as_str() {
            "removed" => (name.as_str(), removed.as_str()),
            _ => (name.as_str(), value.get()),
        }),
    );
    Ok(Some(out))
}

/// The ids of a list of messages, in order.
fn ids(messages: &RawValue) -> Result<Vec<String>, Refused> {
    light::list(messages.get())
        .ok_or(Refused::Whole)?
        .iter()
        .map(|message| light::fields(message.get()).and_then(|fields| light::id(&fields)))
        .collect::<Option<_>>()
        .ok_or(Refused::Whole)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        chat_files::{Found, WORKSPACE},
        parts::Opened,
    };
    use serde_json::json;

    const A: &str = "a0000000-0000-4000-8000-000000000000";
    const B: &str = "b0000000-0000-4000-8000-000000000000";
    const C: &str = "c0000000-0000-4000-8000-000000000000";

    fn index() -> Value {
        json!({"version": 3, "preferences": {"x": 1}})
    }
    fn whole(chats: &[Value]) -> Value {
        json!({"version": 3, "preferences": {"x": 1}, "conversations": chats})
    }
    fn raw(value: &Value) -> Box<RawValue> {
        serde_json::value::to_raw_value(value).unwrap()
    }
    fn ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }
    fn message(id: &str, text: &str) -> Value {
        json!({"id": id, "role": "user", "blocks": [{"type": "markdown", "text": text}]})
    }
    /// A reply that recorded work.
    fn reply(id: &str, text: &str) -> Value {
        json!({
            "id": id,
            "role": "assistant",
            "blocks": [
                {"type": "activity", "tool": {"id": format!("{id}-t"), "revision": 1}},
                {"type": "markdown", "text": text}
            ],
            "fileChanges": {"revision": 1},
            "status": "complete"
        })
    }
    /// The same reply as a window holds it light.
    fn light(id: &str, text: &str) -> Value {
        json!({
            "id": id,
            "role": "assistant",
            "blocks": [{"type": "markdown", "text": text}],
            "status": "complete"
        })
    }
    fn chat(id: &str, title: &str, messages: Vec<Value>) -> Value {
        json!({"id": id, "title": title, "messages": messages, "updatedAt": "1"})
    }
    /// A conversation's fields beside its messages, as a window sends them.
    fn head(chat: &Value) -> Value {
        let mut head = chat.clone();
        head["messages"] = json!([]);
        head
    }
    fn ask(root: &Path, held: &mut Held, order: &[&str], changes: &[Value]) -> Result<u64, String> {
        change(
            root,
            held,
            Asked {
                index: index(),
                order: ids(order),
                changes: changes.iter().map(raw).collect(),
                staged: None,
                adopted: Vec::new(),
                adopted_meta: None,
            },
            None,
            None,
        )
        .map(|changed| changed.bytes)
    }
    fn saved(root: &Path) -> Value {
        workspace_file::read_whole(root, &mut Held::default())
            .unwrap()
            .unwrap()
    }
    fn list(root: &Path) -> String {
        std::fs::read_to_string(root.join("workspace.json")).unwrap()
    }
    /// A workspace saved with these conversations, and opened by a window.
    fn workspace(chats: &[Value]) -> (tempfile::TempDir, Held) {
        let folder = tempfile::tempdir().unwrap();
        let mut held = Held::default();
        workspace_file::save_whole(folder.path(), &mut held, whole(chats)).unwrap();
        assert!(matches!(
            workspace_file::open(folder.path(), &mut held).unwrap(),
            Some(Opened::Parts { .. })
        ));
        (folder, held)
    }

    #[test]
    fn a_change_names_what_changed_and_the_rest_stays_as_saved() {
        let first = chat(A, "One", vec![message("u1", "Do it"), reply("r1", "Done")]);
        let (folder, mut held) = workspace(&[first.clone(), chat(B, "Two", vec![])]);
        let root = folder.path();
        // A new title and a message added, while the reply the window holds light is not named.
        let mut now = first.clone();
        now["title"] = "Renamed".into();
        let added = message("u2", "Again");
        now["messages"].as_array_mut().unwrap().push(added.clone());
        let asked = json!({
            "id": A,
            "head": head(&now),
            "messages": ["u1", "r1", "u2"],
            "put": [added],
        });
        let bytes = ask(root, &mut held, &[A, B], &[asked]).unwrap();
        assert_eq!(bytes, raw(&now).get().len() as u64);
        assert_eq!(saved(root)["conversations"][0], now);
        // A message changed in place, with no head and no order.
        let mut answered = reply("r1", "Done");
        answered["usage"] = json!({"input": 3});
        let asked = json!({"id": A, "put": [answered.clone()]});
        ask(root, &mut held, &[A, B], &[asked]).unwrap();
        now["messages"][1] = answered;
        assert_eq!(saved(root)["conversations"][0], now);
        assert_eq!(saved(root)["conversations"][1], chat(B, "Two", vec![]));
    }

    #[test]
    fn messages_sent_light_keep_the_work_their_file_holds() {
        let first = chat(A, "One", vec![message("u1", "Do it"), reply("r1", "Done")]);
        let (folder, mut held) = workspace(std::slice::from_ref(&first));
        let root = folder.path();
        let mut sent = light("r1", "Done");
        sent["usage"] = json!({"input": 4});
        let asked = json!({"id": A, "put": [sent], "kept": ["r1"]});
        ask(root, &mut held, &[A], &[asked]).unwrap();
        let mut now = first.clone();
        now["messages"][1]["usage"] = json!({"input": 4});
        assert_eq!(saved(root)["conversations"][0], now);
        // Whole, as a chat this page never sent goes, it keeps its work the same way.
        let mut sent = now.clone();
        sent["title"] = "Whole".into();
        sent["messages"][1] = light("r1", "Done");
        sent["messages"][1]["usage"] = json!({"input": 4});
        let asked = json!({"id": A, "whole": sent, "kept": ["r1"]});
        ask(root, &mut held, &[A], &[asked]).unwrap();
        now["title"] = "Whole".into();
        assert_eq!(saved(root)["conversations"][0], now);
    }

    #[test]
    fn a_change_the_files_cannot_take_saves_nothing_and_says_which_chats_go_whole() {
        let first = chat(A, "One", vec![message("u1", "Do it"), reply("r1", "Done")]);
        let (folder, mut held) = workspace(&[first, chat(B, "Two", vec![])]);
        let root = folder.path();
        let before = list(root);
        // Light text that moved on since it was saved.
        let moved = json!({"id": A, "put": [light("r1", "Other")], "kept": ["r1"]});
        // A message the change keeps that the app does not hold.
        let unknown = json!({"id": B, "messages": ["gone"]});
        assert_eq!(
            ask(root, &mut held, &[A, B], &[moved.clone(), unknown]).unwrap_err(),
            format!("{SEND_WHOLE} {B}")
        );
        assert_eq!(
            ask(root, &mut held, &[A, B], &[moved]).unwrap_err(),
            format!("{} {A}", light::NEEDS_WORK)
        );
        // A message sent that the order leaves out, and a chat the app never had.
        let stray = json!({"id": B, "messages": [], "put": [message("u9", "x")]});
        let new = json!({"id": C, "put": [message("u9", "x")]});
        assert_eq!(
            ask(root, &mut held, &[A, B, C], &[stray, new]).unwrap_err(),
            format!("{SEND_WHOLE} {B} {C}")
        );
        assert_eq!(list(root), before);
        // A change that is none of its chat's.
        let other = json!({"id": B, "head": head(&chat(A, "Mixed", vec![]))});
        assert_eq!(
            ask(root, &mut held, &[A, B], &[other]).unwrap_err(),
            INVALID
        );
        let mixed = json!({"id": B, "whole": chat(A, "Mixed", vec![])});
        assert_eq!(
            ask(root, &mut held, &[A, B], &[mixed]).unwrap_err(),
            INVALID
        );
        assert_eq!(list(root), before);
    }

    #[test]
    fn a_rewind_moves_messages_with_their_work() {
        let first = chat(
            A,
            "One",
            vec![
                message("u1", "Do it"),
                reply("r1", "Done"),
                message("u2", "More"),
            ],
        );
        let (folder, mut held) = workspace(&[first]);
        let root = folder.path();
        // The window rewinds to the first message: the reply goes into the rewind as it holds it.
        let mut now = chat(A, "One", vec![message("u1", "Do it")]);
        now["rewind"] = json!({
            "removed": [light("r1", "Done"), message("u2", "More")],
            "createdAt": "2"
        });
        let asked = json!({
            "id": A, "head": head(&now), "messages": ["u1"], "kept": ["r1"]
        });
        ask(root, &mut held, &[A], &[asked]).unwrap();
        now["rewind"]["removed"][0] = reply("r1", "Done");
        assert_eq!(saved(root)["conversations"][0], now);
        // And it comes back the same way, from the rewind's own copy.
        let mut back = chat(
            A,
            "One",
            vec![
                message("u1", "Do it"),
                reply("r1", "Done"),
                message("u2", "More"),
            ],
        );
        let asked = json!({"id": A, "head": head(&back), "messages": ["u1", "r1", "u2"]});
        ask(root, &mut held, &[A], &[asked]).unwrap();
        back["messages"][1] = reply("r1", "Done");
        assert_eq!(saved(root)["conversations"][0], back);
    }

    /// A chat whose rewind took a reply with work and a page out of it.
    fn rewound() -> Value {
        let mut paged = reply("r1", "Done");
        paged["artifacts"] =
            json!([{"id": "x", "revision": 2, "title": "Report", "source": "<p>Page</p>"}]);
        let mut chat = chat(A, "One", vec![message("u1", "Do it")]);
        chat["rewind"] = json!({
            "removed": [message("u2", "More"), paged, reply("r2", "")],
            "createdAt": "2"
        });
        chat
    }
    /// The chat as a window that lists it holds it.
    fn listed(chat: &Value) -> Value {
        serde_json::from_str(&light::listed(chat.to_string()).text).unwrap()
    }

    /// The native window's lists hold a chat without the work of its replies and their pages, those a
    /// rewind took out included, and name none of it as they change its fields.
    #[test]
    fn a_rewound_chat_keeps_what_its_rewind_took_out_whoever_changes_it() {
        let mut now = rewound();
        let (folder, mut held) = workspace(std::slice::from_ref(&now));
        let root = folder.path();
        let mut sent = listed(&now);
        assert_eq!(sent["rewind"]["removed"][1]["artifacts"][0]["source"], "");
        // Moved to History, renamed whole, and with the plain light copy of 1.x's page.
        sent["archived"] = true.into();
        ask(
            root,
            &mut held,
            &[A],
            &[json!({"id": A, "head": head(&sent)})],
        )
        .unwrap();
        now["archived"] = true.into();
        assert_eq!(saved(root)["conversations"][0], now);
        sent["title"] = "Whole".into();
        ask(root, &mut held, &[A], &[json!({"id": A, "whole": sent})]).unwrap();
        now["title"] = "Whole".into();
        assert_eq!(saved(root)["conversations"][0], now);
        let mut sent: Value = serde_json::from_str(&light::light(now.to_string()).text).unwrap();
        sent["updatedAt"] = "3".into();
        ask(
            root,
            &mut held,
            &[A],
            &[json!({"id": A, "head": head(&sent)})],
        )
        .unwrap();
        now["updatedAt"] = "3".into();
        assert_eq!(saved(root)["conversations"][0], now);
        // Nothing changed in it: nothing is written.
        let same = json!({"id": A, "head": head(&listed(&now))});
        assert_eq!(ask(root, &mut held, &[A], &[same]).unwrap(), 0);
        // What the rewind took out comes back with all of it as well.
        let taken = now["rewind"]["removed"].as_array().unwrap().clone();
        let mut back = listed(&now);
        let returns = back["rewind"]["removed"].take();
        back.as_object_mut().unwrap().remove("rewind");
        let asked = json!({
            "id": A, "head": head(&back), "messages": ["u1", "u2", "r1", "r2"], "put": returns
        });
        ask(root, &mut held, &[A], &[asked]).unwrap();
        now.as_object_mut().unwrap().remove("rewind");
        now["messages"].as_array_mut().unwrap().extend(taken);
        assert_eq!(saved(root)["conversations"][0], now);
    }

    #[test]
    fn a_rewind_that_ended_meanwhile_does_not_come_back() {
        let stale = listed(&rewound());
        // The app added a turn its chat's CLI began by itself, which ends the rewind.
        let mut now = chat(
            A,
            "One",
            vec![message("u1", "Do it"), message("u3", "A report")],
        );
        let (folder, mut held) = workspace(std::slice::from_ref(&now));
        let root = folder.path();
        let mut sent = stale;
        sent["title"] = "Renamed".into();
        ask(
            root,
            &mut held,
            &[A],
            &[json!({"id": A, "head": head(&sent)})],
        )
        .unwrap();
        now["title"] = "Renamed".into();
        assert_eq!(saved(root)["conversations"][0], now);
    }

    #[test]
    fn a_change_tells_whether_its_chat_is_closed() {
        let changes = [
            json!({"id": A, "head": {"id": A, "archived": true, "messages": []}, "put": [message("m", "archived")]}),
            json!({"id": B, "whole": {"id": B, "messages": []}}),
            // Its fields beside its messages are as they were.
            json!({"id": C, "put": [message("m", "one")]}),
        ];
        assert_eq!(
            closed(&changes.each_ref().map(raw)),
            [(A.to_owned(), true), (B.to_owned(), false)]
        );
    }

    #[test]
    fn a_change_that_changes_nothing_writes_nothing() {
        let first = chat(A, "One", vec![message("u1", "Do it"), reply("r1", "Done")]);
        let (folder, mut held) = workspace(std::slice::from_ref(&first));
        let root = folder.path();
        let before = list(root);
        let modified = || {
            std::fs::metadata(root.join("workspace.json"))
                .unwrap()
                .modified()
                .unwrap()
        };
        let written = modified();
        let asked = [
            json!({"id": A, "put": [message("u1", "Do it")]}),
            json!({"id": A, "head": head(&first)}),
            json!({"id": A, "put": [light("r1", "Done")], "kept": ["r1"]}),
            json!({"id": A, "whole": first}),
        ];
        for asked in asked {
            assert_eq!(ask(root, &mut held, &[A], &[asked]).unwrap(), 0);
        }
        assert_eq!(list(root), before);
        assert_eq!(modified(), written);
        // So a window that read the chats is not sent back to the start.
        assert!(workspace_file::read_chats(root, &held, 1, &ids(&[A])).is_ok());
        // Another order is a change.
        let second = chat(B, "Two", vec![]);
        ask(
            root,
            &mut held,
            &[B, A],
            &[json!({"id": B, "whole": second})],
        )
        .unwrap();
        assert_eq!(saved(root)["conversations"][0]["title"], "Two");
    }

    #[test]
    fn what_the_app_changed_itself_stays_when_the_window_names_other_messages() {
        let first = chat(A, "One", vec![message("u1", "Do it"), reply("r1", "Done")]);
        let (folder, mut held) = workspace(std::slice::from_ref(&first));
        let root = folder.path();
        // As Undo marks a reply whose file edits it undid.
        workspace_file::change(root, &mut held, A, |chat| {
            chat["messages"][1]["filesUndone"] = true.into()
        })
        .unwrap();
        let mut now = first;
        let added = message("u2", "Next");
        now["messages"].as_array_mut().unwrap().push(added.clone());
        now["updatedAt"] = "2".into();
        let asked = json!({
            "id": A, "head": head(&now), "messages": ["u1", "r1", "u2"], "put": [added]
        });
        ask(root, &mut held, &[A], &[asked]).unwrap();
        now["messages"][1]["filesUndone"] = true.into();
        assert_eq!(saved(root)["conversations"][0], now);
    }

    #[test]
    fn changes_sent_ahead_join_the_call_that_names_them() {
        let (folder, mut held) = workspace(&[chat(A, "One", vec![])]);
        let root = folder.path();
        let ahead = |save: &str, chats: &[Value]| -> parts::Ahead {
            Ahead {
                save: save.into(),
                changes: chats
                    .iter()
                    .map(|chat| raw(&json!({"id": chat["id"], "whole": chat})))
                    .collect(),
            }
            .into()
        };
        held.staged
            .add(ahead("one", &[chat(B, "Two", vec![])]))
            .unwrap();
        let asked = Asked {
            index: index(),
            order: ids(&[C, B, A]),
            changes: vec![raw(&json!({"id": C, "whole": chat(C, "Three", vec![])}))],
            staged: Some("one".into()),
            adopted: Vec::new(),
            adopted_meta: None,
        };
        change(root, &mut held, asked, None, None).unwrap();
        let titles: Vec<Value> = saved(root)["conversations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|chat| chat["title"].clone())
            .collect();
        assert_eq!(titles, [json!("Three"), json!("Two"), json!("One")]);
        // What was sent ahead of a call that never came is gone: the window sends all again.
        held.staged
            .add(ahead("two", &[chat(B, "Lost", vec![])]))
            .unwrap();
        let asked = Asked {
            index: index(),
            order: ids(&[C, B, A]),
            changes: vec![],
            staged: Some("three".into()),
            adopted: Vec::new(),
            adopted_meta: None,
        };
        assert_eq!(
            change(root, &mut held, asked, None, None).unwrap_err(),
            NEEDS_WHOLE
        );
        assert!(matches!(WORKSPACE.read(root).unwrap(), Found::Listed(_)));
        assert_eq!(saved(root)["conversations"][1]["title"], "Two");
    }
}
