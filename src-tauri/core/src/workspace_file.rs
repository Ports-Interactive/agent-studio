//! The workspace saved on this computer: `workspace.json`, which lists its conversations, and a file
//! for each of them (chat_files.rs). A window opens it, reads its conversations a few megabytes at a
//! time (parts.rs), and asks for changes, which the app applies and saves (chats.rs).
use crate::{
    chat_additions::Change,
    chat_files::{Added, Entry, Found, Listed, Reading, Unsaved, WORKSPACE},
    chat_images, light,
    parts::{self, Chats, Opened, Split, Staged},
    relay_sync, saved,
    sync_state::{self, Agreed},
};
use serde::Deserialize;
use serde_json::{value::RawValue, Map, Value};
use std::{
    collections::{HashMap, HashSet},
    io,
    path::Path,
    time::{Duration, SystemTime},
};

/// Told when a change names a conversation that it does not send and that is not saved, or when
/// what was sent ahead of it is gone, so the window sends everything.
pub const NEEDS_WHOLE: &str = "The whole workspace is needed to save this change.";
const CANNOT_READ: &str = "Cannot read the saved workspace. Check your app data permissions.";
const UNREADABLE: &str = "Saved workspace is unreadable. Your existing file has been preserved.";
const LIST_GONE: &str = "workspace.json is missing, and the chats it listed are still there.";
pub(crate) const INVALID: &str = "Invalid workspace";
/// How long the last workspace that held its conversations itself is kept beside the one made of it.
const BACKUP_KEPT: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// What the app holds of the workspace between a window's calls.
#[derive(Default)]
pub struct Held {
    /// Counts the saves, so a window reading the conversations a few at a time learns that one was
    /// made between two of its reads.
    saves: u64,
    /// The conversations of the workspace a window opened, until a save: their files, or the texts
    /// of a workspace that held them itself, which that save gives files.
    opened: Option<Reading>,
    /// The conversations a save sent ahead of its last call.
    pub staged: Staged,
}

/// Opens the workspace for a window: everything but its conversations, which the window then reads
/// a few at a time. `None` for one to read whole (`read_whole`): one an earlier version wrote, whose
/// conversations cannot be told apart by id, or that holds images to move into the image store.
pub fn open(root: &Path, held: &mut Held) -> Result<Option<Opened>, String> {
    held.opened = None;
    let (found, missing) = WORKSPACE.open(root).map_err(unreadable)?;
    let (listed, lost) = match found {
        Found::Nothing if WORKSPACE.holds_files(root) => return Err(LIST_GONE.into()),
        Found::Nothing => return Ok(Some(Opened::Fresh { light: true })),
        Found::Whole => return open_whole(root, held),
        Found::Listed(listed) if missing.is_empty() => (listed, 0),
        Found::Listed(listed) => recover(root, listed, &missing, &sync_state::agreed(root)?)?,
    };
    tidy(root);
    let mut ids = HashSet::new();
    if !listed
        .chats
        .iter()
        .all(|chat| !chat.id.is_empty() && ids.insert(chat.id.as_str()))
    {
        return Ok(None);
    }
    saved::keep_fleet(root, listed.rest.get("fleet"));
    let chats = listed
        .chats
        .iter()
        .map(|chat| (chat.id.clone(), chat.size() as usize))
        .collect();
    held.opened = Some(Reading::files(listed.chats));
    Ok(Some(Opened::Parts {
        rest: Value::Object(listed.rest),
        chats,
        read: held.saves,
        lost,
        light: true,
    }))
}

/// Has the list name no conversation whose file is gone, as `open` does for a window, and answers whether
/// there was one. A sync that finds one so, where no window opens, would read nothing from then on. `agreed`
/// is what it last agreed on, where the checkpoint may be behind that.
pub(crate) fn mend(root: &Path, held: &mut Held, agreed: Option<&Agreed>) -> Result<bool, String> {
    let Found::Listed(listed) = WORKSPACE.read(root).map_err(unreadable)? else {
        return Ok(false);
    };
    if !WORKSPACE.lacks_any(root, &listed).map_err(unreadable)? {
        return Ok(false);
    }
    // A window that reads the files of the list from before opens it again.
    held.opened = None;
    let (Found::Listed(listed), missing) = WORKSPACE.open(root).map_err(unreadable)? else {
        return Ok(false);
    };
    match agreed {
        Some(agreed) => recover(root, listed, &missing, agreed)?,
        None => recover(root, listed, &missing, &sync_state::agreed(root)?)?,
    };
    Ok(true)
}

/// The list a computer that never saved a workspace starts with, for the save that writes it. One
/// whose list is gone while the files of its conversations are still there is no such computer: an
/// empty list written over them would drop each of them here, and a sync would take each for deleted
/// here and delete it on every device. So nothing writes or syncs it while that lasts, as no window
/// opens it (`open`), until the list is put back.
pub(crate) fn fresh_list(root: &Path) -> Result<Listed, String> {
    if WORKSPACE.holds_files(root) {
        return Err(LIST_GONE.into());
    }
    Ok(Listed::empty(crate::relay_sync::initial_index()))
}

/// Opens a workspace that holds its conversations itself.
fn open_whole(root: &Path, held: &mut Held) -> Result<Option<Opened>, String> {
    let bytes = std::fs::read(root.join("workspace.json")).map_err(|_| CANNOT_READ)?;
    let Ok(file) = serde_json::from_slice::<Split>(&bytes) else {
        return Ok(None);
    };
    drop(bytes);
    if file.rest.get("version").and_then(Value::as_i64) != Some(3)
        || file
            .conversations
            .iter()
            .any(|conversation| chat_images::holds_inline(conversation.get()))
    {
        return Ok(None);
    }
    let Some((chats, texts)) = parts::named(file.conversations) else {
        return Ok(None);
    };
    saved::keep_fleet(root, file.rest.get("fleet"));
    held.opened = Some(Reading::Texts(texts));
    Ok(Some(Opened::Parts {
        rest: Value::Object(file.rest),
        chats,
        read: held.saves,
        lost: 0,
        light: true,
    }))
}

/// Brings conversations whose files are gone back, from other files of theirs or from the sync
/// checkpoint, where that has a whole copy of them, and counts those that are left out. The sync reads
/// those from the relay again (`Listed::gone`).
///
/// Another file counts only if it is no older than what the sync last `agreed` on, with what was added to
/// either: what stands in an older one would pass for a change made here, and undo on every device what came
/// since.
fn recover(
    root: &Path,
    listed: Listed,
    missing: &HashSet<String>,
    agreed: &Agreed,
) -> Result<(Listed, usize), String> {
    let mut copies = Chats::new();
    let mut gone = HashSet::new();
    for id in missing {
        let newest = WORKSPACE.newest(root, id);
        let counts = |save| match agreed.get(id) {
            Some(since) => since.is_some_and(|since| save >= since),
            None => true,
        };
        match newest.filter(|(save, _)| counts(*save)) {
            Some((_, copy)) => drop(copies.insert(id.clone(), copy)),
            None => drop(gone.insert(id.as_str())),
        }
    }
    copies.extend(sync_state::copies(root, &gone)?);
    let chats: Vec<_> = listed
        .chats
        .iter()
        .filter(|chat| !missing.contains(&chat.id) || copies.contains_key(&chat.id))
        .map(|chat| (chat.id.as_str(), copies.get(&chat.id).map(|copy| &**copy)))
        .collect();
    WORKSPACE
        .save(root, &listed.rest, &chats, &Chats::new(), &HashSet::new())
        .map_err(unsaved)?;
    match WORKSPACE.read(root).map_err(unreadable)? {
        Found::Listed(listed) => Ok((listed, missing.len() - copies.len())),
        _ => Err(CANNOT_READ.into()),
    }
}

/// Removes what earlier saves left in the data folder: files a save was cut short writing, and in
/// time the last workspace that held its conversations itself.
fn tidy(root: &Path) {
    let older = |file: &Path, age: Duration| {
        std::fs::metadata(file)
            .and_then(|file| file.modified())
            .ok()
            .and_then(|modified| SystemTime::now().duration_since(modified).ok())
            .is_some_and(|since| since > age)
    };
    let backup = root.join(backup(3));
    if older(&backup, BACKUP_KEPT) {
        let _ = std::fs::remove_file(backup);
    }
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let name = entry.file_name();
        // As `tempfile` names the files a save writes before they take the place of others.
        let cut_short = name
            .to_str()
            .and_then(|name| name.strip_prefix(".tmp"))
            .is_some_and(|rest| rest.len() == 6 && rest.bytes().all(|b| b.is_ascii_alphanumeric()));
        let path = entry.path();
        if cut_short && path.is_file() && older(&path, Duration::from_secs(24 * 60 * 60)) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Some of the conversations of the workspace a window opened, as the bytes of their JSON list.
/// Fails with `parts::MOVED` once the workspace was saved since, so the window opens it again.
pub fn read_chats(root: &Path, held: &Held, read: u64, ids: &[String]) -> Result<Vec<u8>, String> {
    match &held.opened {
        Some(opened) if held.saves == read => {
            opened.list(&WORKSPACE, root, ids, |text| with_stored_images(root, text))
        }
        _ => Err(parts::MOVED.into()),
    }
}

/// Some of the conversations of the workspace a window opened, light (light.rs): the bytes of a
/// JSON list that holds, for each, `{"chat": …, "kept": […]}`, the conversation without the work of
/// its replies and the ids of the messages whose work was left out.
pub fn read_light(root: &Path, held: &Held, read: u64, ids: &[String]) -> Result<Vec<u8>, String> {
    match &held.opened {
        Some(opened) if held.saves == read => opened.list(&WORKSPACE, root, ids, |text| {
            let light = light::light(with_stored_images(root, text));
            let kept = serde_json::to_string(&light.kept).unwrap_or_else(|_| "[]".into());
            format!(r#"{{"chat":{},"kept":{kept}}}"#, light.text)
        }),
        _ => Err(parts::MOVED.into()),
    }
}

/// A saved conversation's text, whole.
fn saved_text(root: &Path, held: &Held, id: &str) -> Result<Option<String>, String> {
    if let Some(Reading::Texts(texts)) = &held.opened {
        return Ok(texts.get(id).map(|text| text.get().to_owned()));
    }
    WORKSPACE.find(root, id).map_err(unreadable)
}

/// These conversations whole, as they are saved now: the bytes of a JSON list that holds each, or
/// `null` for one that is not saved. A window that holds its conversations light reads one so to
/// show it, and to sync, fork or export it.
pub fn read_saved(root: &Path, held: &Held, ids: &[String]) -> Result<Vec<u8>, String> {
    let texts = light::each(ids, |id| {
        saved_text(root, held, id)
            .map(|text| text.map_or_else(|| "null".into(), |text| with_stored_images(root, text)))
    });
    let texts = texts.into_iter().collect::<Result<Vec<_>, _>>()?;
    Ok(parts::joined(texts.iter().map(String::as_str)))
}

/// The saved conversations whole, in place of those `workspace` holds: an export of a window that
/// holds its conversations light. One that is not saved stays as the window sent it.
pub fn with_saved(root: &Path, held: &Held, workspace: &mut Value) -> Result<(), String> {
    let Some(Value::Array(conversations)) = workspace.get_mut("conversations") else {
        return Ok(());
    };
    for conversation in conversations {
        let Some(id) = conversation["id"].as_str() else {
            continue;
        };
        if let Some(text) = saved_text(root, held, id)? {
            *conversation = serde_json::from_str(&text).map_err(|_| UNREADABLE)?;
        }
    }
    Ok(())
}

/// The conversations saved otherwise than the sync checkpoint holds them, and those only one of
/// the two holds: what this computer changed since it last agreed with the relay, as far as its
/// files tell. A window that holds its conversations light asks this where it would compare every
/// one of them. In two steps, so that saves need not wait while the files are read: `listed`,
/// under the storage lock, gives what the two files list, or `None` when one of them still holds
/// its conversations itself, and `unsynced` compares the conversations they name.
pub fn listed(root: &Path, held: &mut Held) -> Result<Option<Lists>, String> {
    use crate::chat_files::CHECKPOINT;
    // Files of releases up to 1.5.0 become lists first, which tell their conversations apart.
    settle(root, held)?;
    sync_state::settle(root)?;
    let (Found::Listed(here), found) = (
        WORKSPACE.read(root).map_err(unreadable)?,
        CHECKPOINT.read(root).map_err(unreadable)?,
    ) else {
        return Ok(None);
    };
    Ok(match found {
        Found::Listed(listed) => Some((here.chats, listed.chats)),
        Found::Nothing => Some((here.chats, Vec::new())),
        Found::Whole => None,
    })
}

/// The conversations the workspace lists, and those the sync checkpoint does.
pub type Lists = (Vec<Entry>, Vec<Entry>);

/// The second step of `listed`: the ids of the conversations the workspace holds otherwise than
/// the checkpoint, or that only one of them holds. One saved again meanwhile counts as changed.
/// `agreed` has the marks of the files that hold what the checkpoint does (`Entry::mark`), which need
/// no reading.
pub fn unsynced(
    root: &Path,
    here: &[Entry],
    there: &[Entry],
    agreed: &HashMap<String, Value>,
) -> Vec<String> {
    use crate::chat_files::CHECKPOINT;
    let there: HashMap<&str, _> = there.iter().map(|chat| (chat.id.as_str(), chat)).collect();
    let differs = light::each(here, |chat| {
        let Some(other) = there.get(chat.id.as_str()) else {
            return true;
        };
        if agreed.get(&chat.id) == Some(&chat.mark()) {
            return false;
        }
        let Ok(copy) = CHECKPOINT.text(root, other) else {
            // One that cannot be read is looked at.
            return true;
        };
        let names = relay_sync::names_pieces(&copy);
        // The same conversation is as long however its fields are ordered.
        let lengths = chat.length().zip(other.length());
        if !names && lengths.is_some_and(|(own, other)| own != other) {
            return true;
        }
        match WORKSPACE.text(root, chat) {
            Ok(text) if names => !relay_sync::stands_for(&copy, &text),
            Ok(text) => !light::same(&text, &copy),
            Err(_) => true,
        }
    });
    let held: HashSet<&str> = here.iter().map(|chat| chat.id.as_str()).collect();
    let mut changed: Vec<String> = here
        .iter()
        .zip(differs)
        .filter(|(_, differs)| *differs)
        .map(|(chat, _)| chat.id.clone())
        .collect();
    changed.extend(
        there
            .keys()
            .filter(|id| !held.contains(*id))
            .map(|id| id.to_string()),
    );
    changed
}

/// Gives a workspace that holds its conversations itself, as releases up to 1.5.0 saved it, a file
/// for each, as its first save would. One that a window must read whole stays as it is.
fn settle(root: &Path, held: &mut Held) -> Result<(), String> {
    if !WORKSPACE.is_whole(root) {
        return Ok(());
    }
    let bytes = std::fs::read(root.join("workspace.json")).map_err(|_| CANNOT_READ)?;
    let Ok(file) = serde_json::from_slice::<Split>(&bytes) else {
        return Ok(());
    };
    drop(bytes);
    if file
        .conversations
        .iter()
        .any(|conversation| chat_images::holds_inline(conversation.get()))
    {
        return Ok(());
    }
    let (Some((chats, texts)), Ok(index)) = (
        parts::named(file.conversations),
        index_of(Value::Object(file.rest)),
    ) else {
        return Ok(());
    };
    held.opened = Some(Reading::Texts(texts));
    let chats: Vec<_> = chats.iter().map(|(id, _)| (id.as_str(), None)).collect();
    save(root, held, &index, &chats)
}

/// A conversation's text, with the images it holds inline moved into the image store: an earlier
/// release on another device can have sent it so.
fn with_stored_images(root: &Path, text: String) -> String {
    if !chat_images::holds_inline(&text) {
        return text;
    }
    let Ok(chat) = serde_json::from_str::<Value>(&text) else {
        return text;
    };
    let mut chats = Value::Array(vec![chat]);
    if chat_images::store_inline(&root.join("images"), &mut chats) {
        chats[0].to_string()
    } else {
        text
    }
}

/// The whole workspace as one value.
pub fn read_whole(root: &Path, held: &mut Held) -> Result<Option<Value>, String> {
    match WORKSPACE.read(root).map_err(unreadable)? {
        Found::Nothing => Ok(None),
        Found::Listed(Listed {
            mut rest, chats, ..
        }) => {
            let mut conversations = Vec::with_capacity(chats.len());
            for chat in &chats {
                let text = WORKSPACE.text(root, chat).map_err(unreadable)?;
                conversations.push(serde_json::from_str(&text).map_err(|_| UNREADABLE)?);
            }
            rest.insert("conversations".into(), Value::Array(conversations));
            Ok(Some(Value::Object(rest)))
        }
        Found::Whole => {
            let path = root.join("workspace.json");
            let bytes = std::fs::read(&path).map_err(|_| CANNOT_READ)?;
            let mut value: Value = serde_json::from_slice(&bytes).map_err(|_| UNREADABLE)?;
            // Images saved inline before the image store move into it once; the file they came
            // from is kept beside it.
            let moved = value["version"] == 3
                && value.get_mut("conversations").is_some_and(|conversations| {
                    chat_images::store_inline(&root.join("images"), conversations)
                });
            if moved {
                let backup = path.with_file_name("workspace-before-images.json");
                if !backup.exists() {
                    std::fs::write(&backup, &bytes)
                        .map_err(|_| "Cannot keep the workspace before moving its images")?;
                }
                save_whole(root, held, value.clone())?;
            }
            Ok(Some(value))
        }
    }
}

/// The conversations as they are saved, for a change to build on (chats.rs): the list is read
/// once, and each conversation as it is asked for.
pub(crate) struct Saved<'a> {
    root: &'a Path,
    held: &'a Held,
    /// What the list holds, or `None` for a file that is no list yet.
    listed: Option<Listed>,
    files: HashMap<String, Entry>,
}

impl Saved<'_> {
    /// A conversation's text, or `None` for one that is not saved.
    pub(crate) fn text(&self, id: &str) -> Result<Option<String>, String> {
        if let Some(Reading::Texts(texts)) = &self.held.opened {
            return Ok(texts.get(id).map(|text| text.get().to_owned()));
        }
        self.files
            .get(id)
            .map(|chat| WORKSPACE.text(self.root, chat))
            .transpose()
            .map_err(unreadable)
    }

    /// Whether a conversation is saved as exactly this text.
    pub(crate) fn holds(&self, id: &str, text: &str) -> Result<bool, String> {
        if let Some(Reading::Texts(texts)) = &self.held.opened {
            return Ok(texts.get(id).is_some_and(|saved| saved.get() == text));
        }
        let fits = |length| length == text.len() as u64;
        match self.files.get(id) {
            Some(chat) if chat.length().is_none_or(fits) => {
                Ok(WORKSPACE.text(self.root, chat).map_err(unreadable)? == text)
            }
            _ => Ok(false),
        }
    }

    /// Everything the list holds but the conversations.
    pub(crate) fn rest(&self) -> Option<&Map<String, Value>> {
        self.listed.as_ref().map(|listed| &listed.rest)
    }

    /// What the save of a conversation is called.
    pub(crate) fn name(&self, id: &str) -> Option<String> {
        self.files.get(id).map(|chat| chat.name().into_owned())
    }

    /// The ids of the conversations the list names, in order.
    pub(crate) fn ids(&self) -> Vec<String> {
        self.listed
            .iter()
            .flat_map(|listed| &listed.chats)
            .map(|chat| chat.id.clone())
            .collect()
    }

    /// Whether the list holds this index and these conversations, in this order.
    pub(crate) fn lists(&self, index: &Map<String, Value>, order: &[String]) -> bool {
        self.listed.as_ref().is_some_and(|listed| {
            listed.rest == *index
                && listed.chats.len() == order.len()
                && listed
                    .chats
                    .iter()
                    .zip(order)
                    .all(|(chat, id)| chat.id == *id)
        })
    }
}

/// The saved conversations, for a change to build on.
pub(crate) fn saved<'a>(root: &'a Path, held: &'a Held) -> Result<Saved<'a>, String> {
    let listed = match WORKSPACE.read(root) {
        Ok(Found::Listed(listed)) => Some(listed),
        Ok(Found::Nothing | Found::Whole) => None,
        // A list that cannot be read holds nothing to build on: a change of everything heals it.
        Err(error) if error.kind() == io::ErrorKind::InvalidData => None,
        Err(error) => return Err(unreadable(error)),
    };
    let files = listed
        .iter()
        .flat_map(|listed| &listed.chats)
        .map(|chat| (chat.id.clone(), chat.clone()))
        .collect();
    Ok(Saved {
        root,
        held,
        listed,
        files,
    })
}

/// Saves a whole workspace.
pub fn save_whole(root: &Path, held: &mut Held, workspace: Value) -> Result<(), String> {
    let Value::Object(mut index) = workspace else {
        return Err(INVALID.into());
    };
    let Some(Value::Array(conversations)) = index.remove("conversations") else {
        return Err(INVALID.into());
    };
    let index = index_of(Value::Object(index))?;
    // Each conversation's values go as it becomes text.
    let chats = conversations
        .into_iter()
        .map(|conversation| {
            let id = conversation["id"].as_str().unwrap_or_default().to_owned();
            serde_json::value::to_raw_value(&conversation).map(|text| (id, text))
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| "Cannot serialize workspace")?;
    let chats: Vec<_> = chats
        .iter()
        .map(|(id, text)| (id.as_str(), Some(&**text)))
        .collect();
    save(root, held, &index, &chats)
}

/// Changes one saved conversation.
pub fn change(
    root: &Path,
    held: &mut Held,
    id: &str,
    change: impl FnOnce(&mut Value),
) -> Result<(), String> {
    match WORKSPACE.read(root).map_err(unreadable)? {
        Found::Nothing => Err(CANNOT_READ.into()),
        Found::Listed(listed) => {
            let Some(chat) = listed.chats.iter().find(|chat| chat.id == id) else {
                return Ok(());
            };
            let text = WORKSPACE.text(root, chat).map_err(unreadable)?;
            let mut conversation: Value = serde_json::from_str(&text).map_err(|_| UNREADABLE)?;
            change(&mut conversation);
            let text = serde_json::value::to_raw_value(&conversation).map_err(|_| UNREADABLE)?;
            let chats: Vec<_> = listed
                .chats
                .iter()
                .map(|chat| (chat.id.as_str(), (chat.id == id).then_some(&*text)))
                .collect();
            save(root, held, &listed.rest, &chats)
        }
        Found::Whole => {
            let bytes = std::fs::read(root.join("workspace.json")).map_err(|_| CANNOT_READ)?;
            let mut workspace: Value = serde_json::from_slice(&bytes).map_err(|_| UNREADABLE)?;
            if let Some(conversation) = workspace["conversations"]
                .as_array_mut()
                .and_then(|list| list.iter_mut().find(|chat| chat["id"] == id))
            {
                change(conversation);
            }
            save_whole(root, held, workspace)
        }
    }
}

/// Saves what a reply that goes on came to without writing its conversation again (`Store::add_to`):
/// `change` tells what changed in its message from how that is saved, or nothing where the
/// conversation is to be written whole. It is to be as well where nothing can be added beside it. A
/// window reading the conversations goes on, as with `change_text`.
pub fn add_to_reply(
    root: &Path,
    held: &mut Held,
    id: &str,
    run: &str,
    change: impl FnOnce(&Map<String, Value>) -> Option<Vec<Change>>,
) -> Added {
    let Ok(Found::Listed(listed)) = WORKSPACE.read(root) else {
        return Added::Not;
    };
    let Some(chat) = listed.chats.iter().find(|chat| chat.id == id) else {
        return Added::NoReply;
    };
    let added = WORKSPACE.add_to(root, chat, run, change);
    let added = added.unwrap_or(Added::Not);
    if let (Added::To(now), Some(Reading::Files(files))) = (&added, &mut held.opened) {
        if let Some(entry) = files.get_mut(id) {
            entry.clone_from(now);
        }
    }
    added
}

/// Writes each conversation whole that replies added to, but one that cannot be read. None is left so as
/// the app ends: an app that knows nothing of additions, as 1.x up to 1.5.11, opens the same then.
pub fn make_whole(root: &Path, held: &mut Held) -> Result<(), String> {
    let Found::Listed(listed) = WORKSPACE.read(root).map_err(unreadable)? else {
        return Ok(());
    };
    for chat in listed.chats.iter().filter(|chat| chat.added() > 0) {
        if let Ok(text) = WORKSPACE.text(root, chat) {
            write_one(root, held, &listed, &listed.rest, Some((&chat.id, text)))?;
        }
    }
    Ok(())
}

/// Changes one saved conversation's text, as the app records a reply in it (reply_record.rs):
/// `change` gives the text to save in its place, or `None` to leave it. Answers how many bytes
/// were written, or `None` when nothing was, as for a conversation that is not saved. A window
/// reading the conversations a few at a time goes on from this one's new file, since nothing else
/// moved: a reply saving every second or so would otherwise keep a window that reloads from ever
/// reading them all.
pub fn change_text(
    root: &Path,
    held: &mut Held,
    id: &str,
    edit: impl FnOnce(&str) -> Result<Option<String>, String>,
) -> Result<Option<u64>, String> {
    match WORKSPACE.read(root).map_err(unreadable)? {
        Found::Nothing => Ok(None),
        Found::Listed(listed) => {
            let Some(chat) = listed.chats.iter().find(|chat| chat.id == id) else {
                return Ok(None);
            };
            let text = WORKSPACE.text(root, chat).map_err(unreadable)?;
            let Some(next) = edit(&text)?.filter(|next| *next != text) else {
                return Ok(None);
            };
            write_one(root, held, &listed, &listed.rest, Some((id, next))).map(Some)
        }
        Found::Whole => {
            let mut written = None;
            let mut failed = None;
            change(root, held, id, |conversation| {
                let Ok(text) = serde_json::to_string(conversation) else {
                    return;
                };
                match edit(&text) {
                    Ok(Some(next)) if next != text => match serde_json::from_str(&next) {
                        Ok(value) => {
                            written = Some(next.len() as u64);
                            *conversation = value;
                        }
                        Err(_) => failed = Some(INVALID.to_owned()),
                    },
                    Ok(_) => {}
                    Err(error) => failed = Some(error),
                }
            })?;
            match failed {
                Some(error) => Err(error),
                None => Ok(written),
            }
        }
    }
}

/// Writes one conversation's new text, if any, and `index` over the list `listed`, and answers how
/// many bytes of the conversation it wrote. A window reading the conversations goes on.
fn write_one(
    root: &Path,
    held: &mut Held,
    listed: &Listed,
    index: &Map<String, Value>,
    changed: Option<(&str, String)>,
) -> Result<u64, String> {
    let changed = match changed {
        Some((id, text)) => {
            let text = RawValue::from_string(text).map_err(|_| INVALID)?;
            readable(&text)?;
            Some((id, text))
        }
        None => None,
    };
    let text_of = |chat: &str| {
        changed
            .as_ref()
            .filter(|(id, _)| *id == chat)
            .map(|(_, text)| &**text)
    };
    let chats: Vec<_> = listed
        .chats
        .iter()
        .map(|chat| (chat.id.as_str(), text_of(&chat.id)))
        .collect();
    std::fs::create_dir_all(root).map_err(|_| "Cannot create app data directory")?;
    let none = Chats::new();
    let kept = match &held.opened {
        Some(Reading::Texts(texts)) => texts,
        _ => &none,
    };
    WORKSPACE
        .save(root, index, &chats, kept, &HashSet::new())
        .map_err(unsaved)?;
    let Some((id, text)) = &changed else {
        return Ok(0);
    };
    let moved = match (&mut held.opened, WORKSPACE.read(root)) {
        (Some(Reading::Files(files)), Ok(Found::Listed(now))) => {
            match now.chats.into_iter().find(|chat| chat.id == *id) {
                Some(entry) => {
                    files.insert((*id).to_owned(), entry);
                    false
                }
                None => true,
            }
        }
        (None, _) => false,
        _ => true,
    };
    if moved {
        held.saves += 1;
        held.opened = None;
    }
    Ok(text.get().len() as u64)
}

/// What a change the app makes by itself leaves of a conversation and of everything the workspace
/// holds beside its conversations: each as it is to be saved, or none where it stays.
#[derive(Default)]
pub struct Edited {
    pub text: Option<String>,
    pub index: Option<Map<String, Value>>,
}

/// What such a change replaced.
pub struct Replaced {
    pub text: Option<String>,
    pub index: Option<Map<String, Value>>,
}

/// Changes one saved conversation and the workspace beside it in one save, as a message the app sends
/// by itself does (sends.rs), or only what is beside it without `id`. `edit` gets the conversation's
/// text and that index as they are saved. Answers what was replaced, or `None` when nothing changed
/// or no such conversation is saved. A window reading the conversations goes on as with
/// `change_text`: it holds what was there when it read, which the change is then merged with
/// (relay_sync/window.rs).
pub fn change_own(
    root: &Path,
    held: &mut Held,
    id: Option<&str>,
    edit: impl FnOnce(&str, &Map<String, Value>) -> Result<Edited, String>,
) -> Result<Option<Replaced>, String> {
    // A workspace of a release up to 1.5.0 holds its conversations itself until its first save.
    settle(root, held)?;
    let listed = match WORKSPACE.read(root).map_err(unreadable)? {
        Found::Listed(listed) => listed,
        // A computer that never saved a workspace starts one with a change beside the chats, as a
        // window's first save did with the computer it registered (server/fleet.rs).
        Found::Nothing if id.is_none() => fresh_list(root)?,
        _ => return Ok(None),
    };
    let before = match id {
        Some(id) => match listed.chats.iter().find(|chat| chat.id == id) {
            Some(chat) => Some(WORKSPACE.text(root, chat).map_err(unreadable)?),
            None => return Ok(None),
        },
        None => None,
    };
    let edited = edit(before.as_deref().unwrap_or_default(), &listed.rest)?;
    let text = edited
        .text
        .filter(|text| before.as_ref().is_some_and(|before| before != text));
    let index = edited.index.filter(|index| *index != listed.rest);
    if text.is_none() && index.is_none() {
        return Ok(None);
    }
    let (wrote, moved) = (text.is_some(), index.is_some());
    write_one(
        root,
        held,
        &listed,
        index.as_ref().unwrap_or(&listed.rest),
        id.zip(text),
    )?;
    saved::keep_fleet(root, index.as_ref().unwrap_or(&listed.rest).get("fleet"));
    Ok(Some(Replaced {
        text: before.filter(|_| wrote),
        index: moved.then_some(listed.rest),
    }))
}

/// Adds a conversation the app starts itself, first in the order, as a window adds a new chat.
/// Answers false, changing nothing, where one of its id is saved already.
pub fn add(root: &Path, held: &mut Held, id: &str, text: String) -> Result<bool, String> {
    settle(root, held)?;
    let listed = match WORKSPACE.read(root).map_err(unreadable)? {
        Found::Listed(listed) => listed,
        // A computer that never saved a workspace starts one with it.
        Found::Nothing => fresh_list(root)?,
        Found::Whole => return Err(CANNOT_READ.into()),
    };
    if listed.chats.iter().any(|chat| chat.id == id) {
        return Ok(false);
    }
    let text = RawValue::from_string(text).map_err(|_| INVALID)?;
    readable(&text)?;
    let chats: Vec<(&str, Option<&RawValue>)> = std::iter::once((id, Some(&*text)))
        .chain(listed.chats.iter().map(|chat| (chat.id.as_str(), None)))
        .collect();
    save(root, held, &listed.rest, &chats)?;
    Ok(true)
}

/// Saves `index` and these conversations, in this order: each as the text given with it, or else as
/// it is saved.
pub(crate) fn save(
    root: &Path,
    held: &mut Held,
    index: &Map<String, Value>,
    chats: &[(&str, Option<&RawValue>)],
) -> Result<(), String> {
    std::fs::create_dir_all(root).map_err(|_| "Cannot create app data directory")?;
    back_up(root)?;
    let none = Chats::new();
    let kept = match &held.opened {
        Some(Reading::Texts(texts)) => texts,
        _ => &none,
    };
    WORKSPACE
        .save(root, index, chats, kept, &HashSet::new())
        .map_err(unsaved)?;
    saved::keep_fleet(root, index.get("fleet"));
    held.saves += 1;
    held.opened = None;
    Ok(())
}

/// Saves as `save` does, and leaves a window's read of the conversations going on where every
/// conversation it reads is still listed, each read from its file now, as `write_one` does: what the
/// sync takes in while a window opens the workspace again, as a reply on another computer goes on,
/// would otherwise move it on every few seconds, and a window that loads again would never finish.
pub(crate) fn save_keeping_reads(
    root: &Path,
    held: &mut Held,
    index: &Map<String, Value>,
    chats: &[(&str, Option<&RawValue>)],
) -> Result<(), String> {
    std::fs::create_dir_all(root).map_err(|_| "Cannot create app data directory")?;
    back_up(root)?;
    let none = Chats::new();
    let kept = match &held.opened {
        Some(Reading::Texts(texts)) => texts,
        _ => &none,
    };
    WORKSPACE
        .save(root, index, chats, kept, &HashSet::new())
        .map_err(unsaved)?;
    saved::keep_fleet(root, index.get("fleet"));
    let reading = match (&mut held.opened, WORKSPACE.read(root)) {
        (Some(Reading::Files(files)), Ok(Found::Listed(now))) => {
            let entries: HashMap<&str, &Entry> = now
                .chats
                .iter()
                .map(|chat| (chat.id.as_str(), chat))
                .collect();
            let listed = files.keys().all(|id| entries.contains_key(id.as_str()));
            if listed {
                for (id, entry) in files.iter_mut() {
                    *entry = entries[id.as_str()].clone();
                }
            }
            listed
        }
        (None, _) => true,
        _ => false,
    };
    if !reading {
        held.saves += 1;
        held.opened = None;
    }
    Ok(())
}

/// Everything a workspace holds but its conversations, checked as a version 3 workspace.
pub(crate) fn index_of(index: Value) -> Result<Map<String, Value>, String> {
    let Value::Object(mut index) = index else {
        return Err(INVALID.into());
    };
    if index.get("version").and_then(Value::as_i64) != Some(3)
        || !index.get("preferences").is_some_and(Value::is_object)
    {
        return Err(INVALID.into());
    }
    index.remove("conversations");
    Ok(index)
}

/// Keeps the last workspace of each earlier version, and the last one that held its conversations
/// itself, as it was: another name for the file that a save is about to replace.
fn back_up(root: &Path) -> Result<(), String> {
    #[derive(Deserialize)]
    struct Versioned {
        version: Option<u64>,
    }
    if !WORKSPACE.is_whole(root) {
        return Ok(());
    }
    let path = root.join("workspace.json");
    let version = std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Versioned>(&bytes).ok())
        .and_then(|file| file.version);
    let Some(version @ 1..=3) = version else {
        return Ok(());
    };
    let backup = root.join(backup(version));
    if backup.exists() {
        return Ok(());
    }
    std::fs::hard_link(&path, &backup)
        .or_else(|_| std::fs::copy(&path, &backup).map(drop))
        // It is kept from now on, whenever it was written.
        .and_then(|()| std::fs::File::options().write(true).open(&backup))
        .and_then(|file| file.set_modified(SystemTime::now()))
        .map_err(|_| "Cannot back up the previous workspace".into())
}

fn backup(version: u64) -> String {
    format!("workspace-v{version}-backup.json")
}

/// Refuses JSON text a `serde_json::Value` parse would refuse, without building the value. A
/// conversation saved as the text the page sent must be one the next start of the app reads,
/// and reading text as raw JSON checks less: it lets a lone surrogate escape through.
pub fn readable(conversation: &RawValue) -> Result<(), String> {
    struct Read;
    impl<'de> Deserialize<'de> for Read {
        fn deserialize<D: serde::Deserializer<'de>>(json: D) -> Result<Self, D::Error> {
            json.deserialize_any(Read)
        }
    }
    impl<'de> serde::de::Visitor<'de> for Read {
        type Value = Read;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("JSON")
        }
        fn visit_bool<E>(self, _: bool) -> Result<Read, E> {
            Ok(Read)
        }
        fn visit_i64<E>(self, _: i64) -> Result<Read, E> {
            Ok(Read)
        }
        fn visit_u64<E>(self, _: u64) -> Result<Read, E> {
            Ok(Read)
        }
        fn visit_f64<E>(self, _: f64) -> Result<Read, E> {
            Ok(Read)
        }
        fn visit_str<E>(self, _: &str) -> Result<Read, E> {
            Ok(Read)
        }
        fn visit_unit<E>(self) -> Result<Read, E> {
            Ok(Read)
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut list: A) -> Result<Read, A::Error> {
            while list.next_element::<Read>()?.is_some() {}
            Ok(Read)
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Read, A::Error> {
            while map.next_entry::<Read, Read>()?.is_some() {}
            Ok(Read)
        }
    }
    serde_json::from_str::<Read>(conversation.get())
        .map(|_| ())
        .map_err(|_| INVALID.into())
}

fn unreadable(error: io::Error) -> String {
    match error.kind() {
        io::ErrorKind::InvalidData => UNREADABLE,
        _ => CANNOT_READ,
    }
    .into()
}

fn unsaved(error: Unsaved) -> String {
    match error {
        Unsaved::Unknown => NEEDS_WHOLE.into(),
        Unsaved::Failed(error) => {
            format!("Cannot write the workspace, which was kept as it was. {error}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_files::CHECKPOINT;
    use crate::parts::{Ahead, MOVED};
    use crate::sent::Sent;
    use serde_json::json;

    const A: &str = "a0000000-0000-4000-8000-000000000000";
    const B: &str = "b0000000-0000-4000-8000-000000000000";
    const C: &str = "c0000000-0000-4000-8000-000000000000";
    // Text a parser and a writer could change between them: key order, escapes, a long number.
    const ODD: &str =
        r#"{"title":"\u00e9\/","id":"odd","n":1.0000000000000000000001,"messages":[]}"#;

    fn raw(text: &str) -> Box<RawValue> {
        RawValue::from_string(text.into()).unwrap()
    }
    fn chat(id: &str, title: &str) -> Value {
        json!({"id": id, "title": title, "messages": []})
    }
    fn text(chat: &Value) -> Box<RawValue> {
        serde_json::value::to_raw_value(chat).unwrap()
    }
    fn index() -> Value {
        json!({"version": 3, "preferences": {"x": 1}})
    }
    fn whole(chats: &[Value]) -> Value {
        json!({"version": 3, "preferences": {"x": 1}, "conversations": chats})
    }
    fn patch(
        root: &Path,
        held: &mut Held,
        upsert: Vec<Box<RawValue>>,
        order: &[&str],
    ) -> Result<(), String> {
        let order: Vec<String> = order.iter().map(|id| id.to_string()).collect();
        save_patch(root, held, index(), upsert, &order, None)
    }
    /// As the app ends no conversation is left with additions, which a version from before would not read.
    /// A window that reads the conversations goes on.
    #[test]
    fn conversations_that_replies_added_to_are_made_whole() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let mut held = Held::default();
        let reply = json!({"id": "m", "role": "assistant", "runId": "r", "blocks": []});
        let first = json!({"id": A, "title": "a", "messages": [reply]});
        save_whole(root, &mut held, whole(&[first, chat(B, "b")])).unwrap();
        let files = |root: &Path| -> Vec<String> {
            let Ok(Found::Listed(listed)) = WORKSPACE.read(root) else {
                panic!("the workspace is a list");
            };
            listed.chats.iter().map(|chat| chat.name().into()).collect()
        };
        let before = files(root);
        make_whole(root, &mut held).unwrap();
        assert_eq!(files(root), before, "nothing was added");
        let Some(Opened::Parts { read, .. }) = open(root, &mut held).unwrap() else {
            panic!("the workspace opens in parts");
        };
        let says = |held: &mut Held, id: &str, said: &str| {
            add_to_reply(root, held, id, "r", |message| {
                let mut now = message.clone();
                now.insert("blocks".into(), json!([said]));
                Some(crate::chat_additions::differ(message, &now))
            })
        };
        assert!(matches!(says(&mut held, A, "one"), Added::To(_)));
        assert_eq!(says(&mut held, B, "one"), Added::NoReply);
        assert_eq!(says(&mut held, C, "one"), Added::NoReply);
        let reads = |held: &Held| {
            let list = read_chats(root, held, read, &[A.into(), B.into()]).unwrap();
            serde_json::from_slice::<Value>(&list).unwrap()
        };
        let now = reads(&held);
        assert_eq!(now[0]["messages"][0]["blocks"], json!(["one"]));
        assert_ne!(files(root), before);
        make_whole(root, &mut held).unwrap();
        assert_eq!(files(root), [format!("{A}.2.json"), format!("{B}.1.json")]);
        assert_eq!(reads(&held), now);
        // The file holds all of it itself.
        let own = std::fs::read_to_string(root.join("chats").join(format!("{A}.2.json")));
        assert_eq!(
            serde_json::from_str::<Value>(&own.unwrap()).unwrap(),
            now[0]
        );
        assert!(!WORKSPACE.has_additions(root));
    }

    /// Where nothing can be added beside a conversation, it is written whole.
    #[test]
    fn a_reply_is_saved_where_nothing_can_be_added() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let mut held = Held::default();
        let reply = json!({"id": "m", "role": "assistant", "runId": "r", "blocks": []});
        let first = json!({"id": A, "title": "a", "messages": [reply]});
        save_whole(root, &mut held, whole(&[first])).unwrap();
        // A file stands where their folder would be.
        std::fs::write(root.join("chat-additions"), "").unwrap();
        let added = add_to_reply(root, &mut held, A, "r", |message| {
            let now = json!({"id": "m", "role": "assistant", "runId": "r", "blocks": ["one"]});
            Some(crate::chat_additions::differ(
                message,
                now.as_object().unwrap(),
            ))
        });
        assert_eq!(added, Added::Not);
        let whole = change_text(root, &mut held, A, |text| {
            Ok(Some(text.replace(r#""blocks":[]"#, r#""blocks":["one"]"#)))
        });
        assert!(whole.unwrap().is_some());
        assert!(open(root, &mut held).unwrap().is_some());
        let saved = WORKSPACE.find(root, A).unwrap().unwrap();
        let saved: Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(saved["messages"][0]["blocks"], json!(["one"]));
    }

    /// The sync had what was added to a conversation, whose file is gone. Another file of it from before
    /// that would pass for a change made here, and undo it on every device.
    #[test]
    fn an_older_save_never_stands_in_for_what_the_sync_had() {
        let reply = json!({"id": "m", "role": "assistant", "runId": "r", "blocks": []});
        let first = json!({"id": A, "title": "a", "messages": [reply]});
        for (agreed, stands) in [(Some((1, 0)), true), (Some((1, 150)), false), (None, false)] {
            let folder = tempfile::tempdir().unwrap();
            let root = folder.path();
            let mut held = Held::default();
            save_whole(root, &mut held, whole(&[first.clone(), chat(B, "b")])).unwrap();
            let own = root.join("chats").join(format!("{A}.1.json"));
            let text = std::fs::read(&own).unwrap();
            save_whole(root, &mut held, whole(&[chat(A, "a2"), chat(B, "b")])).unwrap();
            // A program held the first file, so it is still there, and the one since is gone.
            std::fs::write(&own, text).unwrap();
            std::fs::remove_file(root.join("chats").join(format!("{A}.2.json"))).unwrap();
            let agreed = Agreed::from([(A.to_owned(), agreed), (B.to_owned(), Some((1, 0)))]);
            assert!(mend(root, &mut held, Some(&agreed)).unwrap());
            assert_eq!(
                WORKSPACE.find(root, A).unwrap().is_some(),
                stands,
                "{agreed:?}"
            );
        }
    }

    /// The change of a whole conversation, as a window asks for one it sent no change of yet,
    /// naming the messages it holds light whose work the files keep.
    fn whole_change(conversation: &RawValue, kept: &[String]) -> Box<RawValue> {
        let id = parts::id(conversation)
            .map(|id| format!(r#""id":{},"#, Value::from(id)))
            .unwrap_or_default();
        let kept = match kept {
            [] => String::new(),
            kept => format!(r#","kept":{}"#, json!(kept)),
        };
        raw(&format!(r#"{{{id}"whole":{}{kept}}}"#, conversation.get()))
    }
    /// Asks for these conversations whole, in the `order` given, beside the changes sent ahead
    /// under the name `staged` gives (chats.rs).
    fn save_patch(
        root: &Path,
        held: &mut Held,
        index: Value,
        upsert: Vec<Box<RawValue>>,
        order: &[String],
        staged: Option<&str>,
    ) -> Result<(), String> {
        save_restoring(root, held, index, upsert, order, staged, &HashMap::new()).map(drop)
    }
    /// As `save_patch`, with `restore` naming by conversation the messages sent light.
    fn save_restoring(
        root: &Path,
        held: &mut Held,
        index: Value,
        upsert: Vec<Box<RawValue>>,
        order: &[String],
        staged: Option<&str>,
        restore: &HashMap<String, Vec<String>>,
    ) -> Result<u64, String> {
        let changes = upsert
            .iter()
            .map(|conversation| {
                let kept = parts::id(conversation)
                    .and_then(|id| restore.get(&id))
                    .cloned()
                    .unwrap_or_default();
                whole_change(conversation, &kept)
            })
            .collect();
        crate::chats::change(
            root,
            held,
            crate::chats::Asked {
                index,
                order: order.to_vec(),
                changes,
                staged: staged.map(String::from),
                adopted: Vec::new(),
                adopted_meta: None,
            },
            None,
            None,
        )
        .map(|changed| changed.bytes)
    }
    /// Saves a workspace as releases up to 1.5.0 did, with its conversations inside.
    fn before(root: &Path, text: &str) {
        std::fs::write(root.join("workspace.json"), text).unwrap();
    }
    fn list(root: &Path) -> String {
        std::fs::read_to_string(root.join("workspace.json")).unwrap()
    }
    fn saved(root: &Path) -> Value {
        read_whole(root, &mut Held::default()).unwrap().unwrap()
    }
    fn parts_of(root: &Path, held: &mut Held) -> (Value, Vec<(String, usize)>, u64, usize) {
        match open(root, held).unwrap() {
            Some(Opened::Parts {
                rest,
                chats,
                read,
                lost,
                ..
            }) => (rest, chats, read, lost),
            _ => panic!("read whole"),
        }
    }
    /// What a window reads of the conversations named, as text.
    fn read(root: &Path, held: &Held, read: u64, ids: &[&str]) -> Result<String, String> {
        let ids: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
        read_chats(root, held, read, &ids).map(|bytes| String::from_utf8(bytes).unwrap())
    }
    fn files(root: &Path) -> Vec<String> {
        let Found::Listed(listed) = WORKSPACE.read(root).unwrap() else {
            panic!("not a list");
        };
        listed.chats.iter().map(|chat| chat.file().into()).collect()
    }
    /// A conversation whose reply recorded work.
    fn worked(id: &str, title: &str) -> Value {
        json!({
            "id": id,
            "title": title,
            "messages": [
                {"id": format!("{id}-u"), "blocks": [{"type": "markdown", "text": "Do it"}]},
                {
                    "id": format!("{id}-a"),
                    "blocks": [
                        {"type": "activity", "tool": {"id": "t", "revision": 1}},
                        {"type": "markdown", "text": "Done"}
                    ],
                    "fileChanges": {"revision": 1}
                }
            ]
        })
    }
    fn ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }
    fn parsed(bytes: Vec<u8>) -> Value {
        serde_json::from_slice(&bytes).unwrap()
    }

    #[test]
    fn a_window_reads_conversations_light_and_one_whole_to_show_it() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let mut held = Held::default();
        let chats = [worked(A, "one"), chat(B, "two")];
        save_whole(root, &mut held, whole(&chats)).unwrap();
        let (_, _, read, _) = parts_of(root, &mut held);
        let light = parsed(read_light(root, &held, read, &ids(&[A, B])).unwrap());
        assert_eq!(light[0]["kept"], json!([format!("{A}-a")]));
        assert_eq!(light[0]["chat"]["title"], "one");
        assert_eq!(
            light[0]["chat"]["messages"][1],
            json!({"id": format!("{A}-a"), "blocks": [{"type": "markdown", "text": "Done"}]})
        );
        assert_eq!(light[1], json!({"chat": chats[1], "kept": []}));
        // Whole, as it is saved, whatever was opened; one that is not saved is told.
        assert_eq!(
            parsed(read_saved(root, &held, &ids(&[B, "none", A])).unwrap()),
            json!([chats[1], null, chats[0]])
        );
        // A save since then moves what was opened, not what is saved.
        patch(root, &mut held, vec![text(&chat(B, "renamed"))], &[A, B]).unwrap();
        assert_eq!(
            read_light(root, &held, read, &ids(&[A])).unwrap_err(),
            MOVED
        );
        assert_eq!(
            parsed(read_saved(root, &held, &ids(&[B])).unwrap()),
            json!([chat(B, "renamed")])
        );
    }

    #[test]
    fn a_save_of_a_light_conversation_keeps_the_work_its_file_holds() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let mut held = Held::default();
        save_whole(
            root,
            &mut held,
            whole(&[worked(A, "one"), worked(B, "two")]),
        )
        .unwrap();
        let (_, _, read, _) = parts_of(root, &mut held);
        let light = parsed(read_light(root, &held, read, &ids(&[A])).unwrap());
        let mut sent = light[0]["chat"].clone();
        sent["title"] = "renamed".into();
        let restore = HashMap::from([(A.to_string(), ids(&[&format!("{A}-a")]))]);
        let order = ids(&[A, B]);
        let bytes = save_restoring(
            root,
            &mut held,
            index(),
            vec![text(&sent)],
            &order,
            None,
            &restore,
        )
        .unwrap();
        let mut expected = worked(A, "renamed");
        assert_eq!(bytes, text(&expected).get().len() as u64);
        assert_eq!(
            saved(root)["conversations"],
            json!([expected, worked(B, "two")])
        );
        // Sent again as it is saved, as by a save that names no conversation, it keeps its file.
        let files =
            |root: &Path| serde_json::from_str::<Value>(&list(root)).unwrap()["chats"].clone();
        let before = files(root);
        let again = vec![text(&sent)];
        assert_eq!(
            save_restoring(root, &mut held, index(), again, &order, None, &restore).unwrap(),
            0
        );
        assert_eq!(files(root), before);
        assert_eq!(
            saved(root)["conversations"],
            json!([expected, worked(B, "two")])
        );
        // Sent light without being named, a message is saved as it was sent: only the window knows
        // whether its work was left out or is gone.
        save_restoring(
            root,
            &mut held,
            index(),
            vec![text(&sent)],
            &order,
            None,
            &HashMap::new(),
        )
        .unwrap();
        expected["messages"][1] = sent["messages"][1].clone();
        assert_eq!(saved(root)["conversations"][0], expected);
    }

    #[test]
    fn a_save_that_names_work_the_file_does_not_hold_saves_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let mut held = Held::default();
        save_whole(root, &mut held, whole(&[worked(A, "one"), chat(B, "two")])).unwrap();
        let before = list(root);
        let mut sent = worked(A, "one");
        sent["messages"][1]["blocks"] = json!([{"type": "markdown", "text": "Moved on"}]);
        sent["messages"][1]
            .as_object_mut()
            .unwrap()
            .remove("fileChanges");
        let restore = HashMap::from([
            (A.to_string(), ids(&[&format!("{A}-a")])),
            // A conversation that is not sent is none of this save's.
            (B.to_string(), ids(&["x"])),
        ]);
        let order = ids(&[A, B]);
        let refused = save_restoring(
            root,
            &mut held,
            index(),
            vec![text(&sent), text(&chat(C, "new"))],
            &ids(&[A, B, C]),
            None,
            &restore,
        )
        .unwrap_err();
        assert_eq!(refused, format!("{} {A}", light::NEEDS_WORK));
        assert_eq!(list(root), before);
        // Whole, it is saved.
        save_restoring(
            root,
            &mut held,
            index(),
            vec![text(&sent)],
            &order,
            None,
            &HashMap::new(),
        )
        .unwrap();
        assert_eq!(saved(root)["conversations"][0], sent);
    }

    #[test]
    fn an_export_holds_the_saved_conversations_whole() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let mut held = Held::default();
        save_whole(root, &mut held, whole(&[worked(A, "one"), chat(B, "two")])).unwrap();
        // As a window that holds them light sends them, with one it has not saved yet.
        let mut sent = whole(&[chat(A, "one"), chat(B, "two"), chat(C, "new")]);
        sent["workflowStore"] = json!({"x": 1});
        with_saved(root, &held, &mut sent).unwrap();
        assert_eq!(
            sent["conversations"],
            json!([worked(A, "one"), chat(B, "two"), chat(C, "new")])
        );
        assert_eq!(sent["workflowStore"], json!({"x": 1}));
    }

    #[test]
    fn the_files_tell_what_changed_since_the_checkpoint() {
        use crate::sync_state;
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let mut held = Held::default();
        save_whole(
            root,
            &mut held,
            whole(&[
                worked(A, "same"),
                chat(B, "changed here"),
                chat(C, "only here"),
            ]),
        )
        .unwrap();
        let unsynced = |root: &Path| {
            listed(root, &mut Held::default())
                .unwrap()
                .map(|(here, there)| super::unsynced(root, &here, &there, &HashMap::new()))
        };
        // Nothing to compare with: everything is this computer's own.
        let mut all = unsynced(root).unwrap();
        all.sort();
        assert_eq!(all, ids(&[A, B, C]));
        // The same conversation with its fields in another order, one that differs, one more.
        let same = r#"{"title":"same","id":"ID","messages":MESSAGES}"#
            .replace("ID", A)
            .replace("MESSAGES", &worked(A, "same")["messages"].to_string());
        let checkpoint = format!(
            r#"{{"value":{{"url":"u","instanceId":"i","base":{{"fleet":{{}}}}}},"order":["{A}","{B}","gone"],"upsert":[{same},{},{}]}}"#,
            chat(B, "as it was"),
            chat("gone", "deleted here"),
        );
        sync_state::save(
            root,
            Sent::Bytes(checkpoint.into_bytes()),
            &mut Default::default(),
        )
        .unwrap();
        let mut changed = unsynced(root).unwrap();
        changed.sort();
        assert_eq!(changed, ids(&[B, C, "gone"]));
        // Files of releases up to 1.5.0, which hold their conversations themselves, become lists.
        let other = tempfile::tempdir().unwrap();
        let root = other.path();
        before(
            root,
            &whole(&[worked(A, "same"), chat(B, "changed here")]).to_string(),
        );
        let checkpoint = json!({
            "url": "u",
            "instanceId": "i",
            "base": {"fleet": {}, "conversations": [worked(A, "same"), chat(B, "as it was")]},
        });
        std::fs::write(root.join("sync-state.json"), checkpoint.to_string()).unwrap();
        assert_eq!(unsynced(root).unwrap(), ids(&[B]));
        assert!(!WORKSPACE.is_whole(root) && !crate::chat_files::CHECKPOINT.is_whole(root));
        assert_eq!(
            read_whole(root, &mut Held::default()).unwrap().unwrap()["conversations"],
            json!([worked(A, "same"), chat(B, "changed here")])
        );
        assert_eq!(
            sync_state::read_whole(root, &Default::default())
                .unwrap()
                .unwrap()["base"],
            checkpoint["base"]
        );
    }

    #[test]
    fn saves_what_changed_and_keeps_the_rest() {
        let folder = tempfile::tempdir().unwrap();
        let (root, mut held) = (folder.path(), Held::default());
        let all = whole(&[chat(A, "First"), chat(B, "Second")]);
        save_whole(root, &mut held, all.clone()).unwrap();
        assert_eq!(saved(root), all);
        let kept = files(root);
        // One conversation, in the order given.
        let sent = vec![text(&chat(B, "Renamed"))];
        patch(root, &mut held, sent, &[A, B]).unwrap();
        assert_eq!(saved(root), whole(&[chat(A, "First"), chat(B, "Renamed")]));
        assert_eq!(files(root)[0], kept[0]);
        // The order adds, removes and moves conversations without every one of them sent.
        let sent = vec![text(&chat(C, "New"))];
        patch(root, &mut held, sent, &[C, B]).unwrap();
        assert_eq!(saved(root), whole(&[chat(C, "New"), chat(B, "Renamed")]));
        // Everything but the conversations alone.
        let order = [C.to_string(), B.to_string()];
        let index = json!({"version": 3, "preferences": {"x": 2}});
        save_patch(root, &mut held, index, vec![], &order, None).unwrap();
        assert_eq!(saved(root)["preferences"], json!({"x": 2}));
        assert_eq!(saved(root)["conversations"][0]["title"], "New");
    }

    #[test]
    fn asks_for_the_whole_workspace_rather_than_dropping_a_conversation() {
        let folder = tempfile::tempdir().unwrap();
        let (root, mut held) = (folder.path(), Held::default());
        // Nothing was saved yet, so the conversations left out are nowhere.
        let sent = vec![text(&chat(A, "First"))];
        assert_eq!(
            patch(root, &mut held, sent, &[A, B]).unwrap_err(),
            NEEDS_WHOLE
        );
        assert!(matches!(
            open(root, &mut held).unwrap(),
            Some(Opened::Fresh { light: true })
        ));
        save_whole(root, &mut held, whole(&[chat(A, "First")])).unwrap();
        // A conversation sent but missing from the order would be discarded.
        let sent = vec![text(&chat(B, "Second"))];
        assert_eq!(patch(root, &mut held, sent, &[A]).unwrap_err(), NEEDS_WHOLE);
        // One named twice would be saved twice.
        assert_eq!(
            patch(root, &mut held, vec![], &[A, A]).unwrap_err(),
            NEEDS_WHOLE
        );
        // A refusal leaves what is saved as it was.
        assert_eq!(saved(root), whole(&[chat(A, "First")]));
        patch(root, &mut held, vec![], &[A]).unwrap();
        assert_eq!(saved(root), whole(&[chat(A, "First")]));
    }

    #[test]
    fn rejects_what_is_not_a_workspace() {
        let folder = tempfile::tempdir().unwrap();
        let (root, mut held) = (folder.path(), Held::default());
        save_whole(root, &mut held, whole(&[chat(A, "First")])).unwrap();
        for index in [
            json!([]),
            json!({"preferences": {}}),
            json!({"version": 2, "preferences": {}}),
            json!({"version": 3}),
        ] {
            let order = [A.to_string()];
            assert_eq!(
                save_patch(root, &mut held, index, vec![], &order, None).unwrap_err(),
                INVALID
            );
        }
        let sent = vec![raw(r#"{"title":"No id"}"#)];
        assert_eq!(patch(root, &mut held, sent, &[A]).unwrap_err(), INVALID);
        assert_eq!(save_whole(root, &mut held, index()).unwrap_err(), INVALID);
        assert_eq!(saved(root), whole(&[chat(A, "First")]));
    }

    #[test]
    fn a_workspace_that_holds_its_conversations_becomes_a_list_with_its_first_save() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let other = chat(B, "Second").to_string();
        let file = format!(
            r#"{{"version":3,"conversations":[{ODD},{other}],"preferences":{{"x":1}},"fleet":{{"computers":[]}}}}"#
        );
        before(root, &file);
        // A save before a window opened it has nothing to complete from, and leaves it.
        let mut held = Held::default();
        assert_eq!(
            patch(root, &mut held, vec![], &["odd", B]).unwrap_err(),
            NEEDS_WHOLE
        );
        assert_eq!(list(root), file);
        let (rest, chats, number, lost) = parts_of(root, &mut held);
        assert_eq!(
            rest,
            json!({"version": 3, "preferences": {"x": 1}, "fleet": {"computers": []}})
        );
        assert_eq!(
            chats,
            vec![("odd".to_string(), ODD.len()), (B.to_string(), other.len())]
        );
        assert_eq!(lost, 0);
        assert_eq!(
            read(root, &held, number, &[B]).unwrap(),
            format!("[{other}]")
        );
        assert_eq!(
            read(root, &held, number, &["odd", B]).unwrap(),
            format!("[{ODD},{other}]")
        );
        // The first save after a start sends what the start changed.
        let sent = vec![text(&chat(B, "Renamed"))];
        patch(root, &mut held, sent, &[B, "odd"]).unwrap();
        assert!(!WORKSPACE.is_whole(root));
        assert_eq!(WORKSPACE.find(root, "odd").unwrap().unwrap(), ODD);
        assert_eq!(saved(root)["conversations"][0], chat(B, "Renamed"));
        assert_eq!(saved(root)["preferences"], json!({"x": 1}));
        // The workspace it was is kept as it was.
        let backup = root.join("workspace-v3-backup.json");
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), file);
        // A window that opened it before that save starts again.
        assert_eq!(read(root, &held, number, &[B]).unwrap_err(), MOVED);
        let (_, chats, number, _) = parts_of(root, &mut held);
        assert_eq!(chats.len(), 2);
        assert_eq!(chats[1], ("odd".to_string(), ODD.len()));
        assert_eq!(
            read(root, &held, number, &["odd"]).unwrap(),
            format!("[{ODD}]")
        );
        // So does one that names a conversation that is not saved.
        assert_eq!(read(root, &held, number, &[C]).unwrap_err(), MOVED);
        // Saves after it touch neither that conversation nor the backup.
        let kept = files(root);
        patch(root, &mut held, vec![text(&chat(B, "Again"))], &[B, "odd"]).unwrap();
        assert_eq!(files(root)[1], kept[1]);
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), file);
    }

    #[test]
    fn a_window_reads_on_through_what_the_sync_saves_of_the_chats_it_reads() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let mut held = Held::default();
        let index = index().as_object().unwrap().clone();
        let (a, b) = (text(&chat(A, "First")), text(&chat(B, "Second")));
        save(root, &mut held, &index, &[(A, Some(&*a)), (B, Some(&*b))]).unwrap();
        let (_, _, number, _) = parts_of(root, &mut held);
        // The sync takes in a change of a chat the window reads, and one it adds.
        let renamed = text(&chat(A, "Renamed"));
        let added = text(&chat(C, "Added"));
        let chats = [(A, Some(&*renamed)), (B, None), (C, Some(&*added))];
        save_keeping_reads(root, &mut held, &index, &chats).unwrap();
        assert_eq!(
            read(root, &held, number, &[A, B]).unwrap(),
            format!("[{},{}]", renamed.get(), b.get())
        );
        // One that removes a chat the window reads starts it again.
        save_keeping_reads(root, &mut held, &index, &[(A, None), (C, None)]).unwrap();
        assert_eq!(read(root, &held, number, &[A]).unwrap_err(), MOVED);
    }

    #[test]
    fn a_first_save_that_fails_leaves_the_workspace_and_the_next_one_works() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let file = whole(&[chat(A, "First"), chat(B, "Second")]).to_string();
        before(root, &file);
        let mut held = Held::default();
        let (_, _, number, _) = parts_of(root, &mut held);
        // A file where the conversations' folder should be.
        std::fs::write(root.join("chats"), "").unwrap();
        let sent = || vec![text(&chat(A, "Renamed"))];
        let error = patch(root, &mut held, sent(), &[A, B]).unwrap_err();
        assert!(error.starts_with("Cannot write the workspace"), "{error}");
        assert_eq!(list(root), file);
        // The window reads on.
        assert!(read(root, &held, number, &[A, B]).is_ok());
        std::fs::remove_file(root.join("chats")).unwrap();
        patch(root, &mut held, sent(), &[A, B]).unwrap();
        assert_eq!(saved(root), whole(&[chat(A, "Renamed"), chat(B, "Second")]));
    }

    #[test]
    fn reads_whole_what_it_cannot_take_apart() {
        let folder = tempfile::tempdir().unwrap();
        let (root, mut held) = (folder.path(), Held::default());
        // No file: nothing to read.
        assert!(matches!(
            open(root, &mut held).unwrap(),
            Some(Opened::Fresh { light: true })
        ));
        assert!(read_whole(root, &mut held).unwrap().is_none());
        for text in [
            // Earlier versions, which the window migrates.
            r#"{"version":2,"conversations":[],"preferences":{}}"#,
            r#"{"version":1,"agents":[],"conversations":[]}"#,
            // Conversations that cannot be told apart.
            r#"{"version":3,"conversations":[{"title":"x"}],"preferences":{}}"#,
            r#"{"version":3,"conversations":[{"id":"a"},{"id":"a"}],"preferences":{}}"#,
            // An image saved inline, which reading the file whole moves into the store.
            r#"{"version":3,"conversations":[{"id":"a","messages":[{"images":[{"data":"AAAA"}]}]}],"preferences":{}}"#,
            // A workspace of a later release.
            r#"{"version":5,"chats":[],"rest":{}}"#,
            // Not a workspace at all: the whole read says so.
            r#"{"version":3"#,
            r#"[]"#,
        ] {
            before(root, text);
            assert!(open(root, &mut held).unwrap().is_none(), "{text}");
            assert!(held.opened.is_none(), "{text}");
            match serde_json::from_str::<Value>(text) {
                Ok(value) => assert_eq!(read_whole(root, &mut held).unwrap(), Some(value)),
                Err(_) => assert_eq!(read_whole(root, &mut held).unwrap_err(), UNREADABLE),
            }
            assert_eq!(list(root), text);
        }
        // The word alone, in what a conversation says, is no image.
        before(
            root,
            r#"{"version":3,"conversations":[{"id":"a","messages":[{"content":"\"data\":","data":"x","images":[{"hash":"h"}]}]}],"preferences":{}}"#,
        );
        assert!(open(root, &mut held).unwrap().is_some());
        // Conversations that cannot be told apart are saved whole, and read whole again.
        let twice = whole(&[
            chat("a", "One"),
            chat("a", "Two"),
            json!({"title": "No id"}),
        ]);
        save_whole(root, &mut held, twice.clone()).unwrap();
        assert!(open(root, &mut held).unwrap().is_none());
        assert_eq!(saved(root), twice);
        // A list that was cut short.
        let text = list(root);
        before(root, &text[..text.len() - 1]);
        assert_eq!(open(root, &mut held).err().unwrap(), UNREADABLE);
        assert_eq!(read_whole(root, &mut held).unwrap_err(), UNREADABLE);
    }

    #[test]
    fn a_save_of_many_conversations_sends_them_ahead() {
        let folder = tempfile::tempdir().unwrap();
        let (root, mut held) = (folder.path(), Held::default());
        let ahead = |save: &str, chats: &[&str]| Ahead {
            save: save.into(),
            upsert: chats
                .iter()
                .map(|id| whole_change(&text(&chat(id, id)), &[]))
                .collect(),
        };
        let order = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
        held.staged.add(ahead("one", &["a", "b"])).unwrap();
        held.staged.add(ahead("one", &["c"])).unwrap();
        // Nothing was saved before: everything the order names was sent, ahead or with the call.
        let sent = vec![text(&chat("d", "d"))];
        let named = order(&["d", "c", "b", "a"]);
        save_patch(root, &mut held, index(), sent, &named, Some("one")).unwrap();
        assert_eq!(
            saved(root),
            whole(&[
                chat("d", "d"),
                chat("c", "c"),
                chat("b", "b"),
                chat("a", "a")
            ])
        );
        // One sent ahead and left out of the order would be silently dropped.
        held.staged.add(ahead("two", &["e"])).unwrap();
        let named = order(&["a"]);
        for _ in 0..2 {
            // And what was sent ahead is gone once its save was refused.
            assert_eq!(
                save_patch(root, &mut held, index(), vec![], &named, Some("two")).unwrap_err(),
                NEEDS_WHOLE
            );
        }
        assert_eq!(saved(root)["conversations"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn backs_up_a_workspace_of_an_earlier_version_once() {
        let folder = tempfile::tempdir().unwrap();
        let (root, mut held) = (folder.path(), Held::default());
        let old = r#"{"version":2,"conversations":[{"id":"a"}]}"#;
        before(root, old);
        save_whole(root, &mut held, whole(&[chat("a", "A")])).unwrap();
        let backup = root.join("workspace-v2-backup.json");
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), old);
        // A current one is never backed up.
        std::fs::remove_file(&backup).unwrap();
        save_whole(root, &mut held, whole(&[])).unwrap();
        let backups = std::fs::read_dir(root)
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().contains("backup"));
        assert_eq!(backups.count(), 0);
        // The first of a version stays.
        std::fs::write(&backup, "first").unwrap();
        before(root, old);
        save_whole(root, &mut held, whole(&[])).unwrap();
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), "first");
    }

    /// A workspace of three conversations with the files of two gone, and a checkpoint that has one
    /// of those two.
    fn damaged(root: &Path, before: bool) {
        let chats = [chat(A, "a"), chat(B, "b"), chat(C, "c")];
        save_whole(root, &mut Held::default(), whole(&chats)).unwrap();
        for file in [0, 2] {
            std::fs::remove_file(root.join("chats").join(&files(root)[file])).unwrap();
        }
        let checkpoint = json!({
            "url": "u", "base": {"conversations": [chat(A, "Synced"), chat(B, "Synced")]}
        });
        if before {
            std::fs::write(root.join("sync-state.json"), checkpoint.to_string()).unwrap();
        } else {
            let sent = Sent::Plain(json!({"value": checkpoint}));
            sync_state::save(root, sent, &mut Default::default()).unwrap();
        }
    }

    #[test]
    fn a_lost_conversation_comes_back_from_the_sync_checkpoint() {
        for before in [true, false] {
            let folder = tempfile::tempdir().unwrap();
            let (root, mut held) = (folder.path(), Held::default());
            damaged(root, before);
            let (rest, chats, number, lost) = parts_of(root, &mut held);
            assert_eq!(rest, index());
            let ids: Vec<_> = chats.iter().map(|(id, _)| id.as_str()).collect();
            assert_eq!(ids, [A, B]);
            assert_eq!(lost, 1);
            assert_eq!(
                read(root, &held, number, &[A, B]).unwrap(),
                format!("[{},{}]", chat(A, "Synced"), chat(B, "b"))
            );
            // And it was saved so.
            let (_, _, _, lost) = parts_of(root, &mut held);
            assert_eq!(lost, 0);
            assert_eq!(saved(root), whole(&[chat(A, "Synced"), chat(B, "b")]));
        }
        // Without a checkpoint there is nothing it could be deleted from.
        let folder = tempfile::tempdir().unwrap();
        let (root, mut held) = (folder.path(), Held::default());
        damaged(root, true);
        std::fs::remove_file(root.join("sync-state.json")).unwrap();
        let (_, chats, _, lost) = parts_of(root, &mut held);
        assert_eq!((chats.len(), lost), (1, 2));
    }

    #[test]
    fn a_list_put_back_from_before_finds_what_was_saved_since() {
        let folder = tempfile::tempdir().unwrap();
        let (root, mut held) = (folder.path(), Held::default());
        save_whole(root, &mut held, whole(&[chat(A, "a"), chat(B, "b")])).unwrap();
        let first = list(root);
        patch(root, &mut held, vec![text(&chat(A, "Later"))], &[A, B]).unwrap();
        before(root, &first);
        let (_, chats, number, lost) = parts_of(root, &mut held);
        assert_eq!((chats.len(), lost), (2, 0));
        assert_eq!(
            read(root, &held, number, &[A]).unwrap(),
            format!("[{}]", chat(A, "Later"))
        );
        assert_eq!(saved(root), whole(&[chat(A, "Later"), chat(B, "b")]));
    }

    #[test]
    fn a_lost_conversation_the_checkpoint_may_have_is_never_let_go() {
        let folder = tempfile::tempdir().unwrap();
        let (root, mut held) = (folder.path(), Held::default());
        damaged(root, false);
        let checkpoint = root.join("sync-state.json");
        let text = std::fs::read_to_string(&checkpoint).unwrap();
        std::fs::write(&checkpoint, &text[..text.len() - 2]).unwrap();
        let workspace = list(root);
        assert!(open(root, &mut held).is_err());
        assert_eq!(list(root), workspace);
        // Whole again, it gives the conversation back.
        std::fs::write(&checkpoint, &text).unwrap();
        assert_eq!(parts_of(root, &mut held).1.len(), 2);
        assert!(matches!(CHECKPOINT.read(root).unwrap(), Found::Listed(_)));
    }

    #[test]
    fn chats_without_their_list_are_kept_and_never_taken_for_none() {
        let folder = tempfile::tempdir().unwrap();
        let (root, mut held) = (folder.path(), Held::default());
        save_whole(root, &mut held, whole(&[chat(A, "a")])).unwrap();
        let kept = files(root);
        std::fs::remove_file(root.join("workspace.json")).unwrap();
        assert_eq!(open(root, &mut held).err().unwrap(), LIST_GONE);
        assert!(root.join("chats").join(&kept[0]).exists());
    }

    #[test]
    fn opening_removes_what_earlier_saves_left() {
        let folder = tempfile::tempdir().unwrap();
        let (root, mut held) = (folder.path(), Held::default());
        let age = |name: &str, days: u64| {
            let file = std::fs::File::options()
                .write(true)
                .create(true)
                .truncate(false)
                .open(root.join(name))
                .unwrap();
            let age = Duration::from_secs(days * 24 * 60 * 60);
            file.set_modified(SystemTime::now() - age).unwrap();
        };
        before(root, &whole(&[chat(A, "a")]).to_string());
        parts_of(root, &mut held);
        patch(root, &mut held, vec![], &[A]).unwrap();
        for (name, days) in [
            (".tmp601sAl", 2),
            (".tmpkScS8n", 0),
            (".tmp", 2),
            (".tmp601sAl.json", 2),
            ("xtmp601sAl", 2),
            ("drafts.json", 90),
            ("workspace-v2-backup.json", 90),
            ("workspace-v3-backup.json", 29),
        ] {
            age(name, days);
        }
        std::fs::create_dir(root.join(".tmpfolder")).unwrap();
        parts_of(root, &mut held);
        assert!(!root.join(".tmp601sAl").exists());
        for name in [
            ".tmpkScS8n",
            ".tmp",
            ".tmp601sAl.json",
            ".tmpfolder",
            "xtmp601sAl",
            "drafts.json",
            "workspace-v2-backup.json",
            "workspace-v3-backup.json",
        ] {
            assert!(root.join(name).exists(), "{name}");
        }
        age("workspace-v3-backup.json", 31);
        parts_of(root, &mut held);
        assert!(!root.join("workspace-v3-backup.json").exists());
        assert_eq!(saved(root), whole(&[chat(A, "a")]));
    }

    #[test]
    fn images_a_saved_conversation_holds_move_into_the_store_as_it_is_read() {
        let data = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
        let folder = tempfile::tempdir().unwrap();
        let (root, mut held) = (folder.path(), Held::default());
        let inline = json!({"id": A, "messages": [{"images": [
            {"id": "i", "name": "x.png", "mediaType": "image/png", "data": data}
        ]}]});
        save_whole(root, &mut held, whole(&[inline])).unwrap();
        let (_, _, number, _) = parts_of(root, &mut held);
        let chats: Value = serde_json::from_str(&read(root, &held, number, &[A]).unwrap()).unwrap();
        let image = &chats[0]["messages"][0]["images"][0];
        assert!(image["data"].is_null());
        let hash = image["hash"].as_str().unwrap();
        assert!(root.join("images").join(hash).is_file());
    }

    #[test]
    fn changes_one_conversation() {
        let folder = tempfile::tempdir().unwrap();
        let (root, mut held) = (folder.path(), Held::default());
        assert!(change(root, &mut held, A, |_| {}).is_err());
        before(
            root,
            &whole(&[chat(A, "First"), chat(B, "Second")]).to_string(),
        );
        // As it was saved by a release up to 1.5.0, and then by this one.
        for title in ["Once", "Twice"] {
            let (_, _, number, _) = parts_of(root, &mut held);
            change(root, &mut held, B, |chat| chat["title"] = title.into()).unwrap();
            let now = whole(&[chat(A, "First"), chat(B, title)]);
            assert_eq!(saved(root), now);
            // A window reading it starts again, and its next save completes from it.
            assert_eq!(read(root, &held, number, &[A]).unwrap_err(), MOVED);
            patch(root, &mut held, vec![], &[A, B]).unwrap();
            assert_eq!(saved(root), now);
        }
        change(root, &mut held, C, |_| panic!("no such chat")).unwrap();
    }

    #[test]
    fn accounts_are_found_without_reading_the_file_once_it_was_saved_or_opened() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let file = root.join("workspace.json");
        let find = || {
            saved::fleet(root, "missing", "unreadable")
                .map(|fleet| fleet["computers"][0]["name"].clone())
        };
        let write = |name: &str| {
            let index = json!({
                "version": 3, "preferences": {}, "fleet": {"computers": [{"name": name}]}
            });
            let order = [A.to_string()];
            let sent = vec![text(&chat(A, "First"))];
            save_patch(root, &mut Held::default(), index, sent, &order, None).unwrap();
        };
        // Takes the file's contents away, and leaves nothing else that tells.
        let empty = || {
            let contents = std::fs::read(&file).unwrap();
            let written = std::fs::metadata(&file).unwrap().modified().unwrap();
            std::fs::write(&file, vec![b' '; contents.len()]).unwrap();
            let emptied = std::fs::File::options().write(true).open(&file).unwrap();
            emptied.set_modified(written).unwrap();
            contents
        };
        write("First");
        let contents = empty();
        assert_eq!(find(), Ok("First".into()));
        // Each save brings the accounts up to date.
        std::fs::write(&file, &contents).unwrap();
        write("Later");
        let contents = empty();
        assert_eq!(find(), Ok("Later".into()));
        // So does a window that opens the file, as after a start.
        std::fs::write(&file, &contents).unwrap();
        assert!(open(root, &mut Held::default()).unwrap().is_some());
        empty();
        assert_eq!(find(), Ok("Later".into()));
    }

    #[test]
    fn refuses_text_a_value_parse_refuses() {
        for (conversation, accepted) in [
            (r#"{"id":"a","text":"\ud83d\ude00 \u00e9"}"#, true),
            (r#"{"id":"a","text":"\ud83d"}"#, false),
            (r#"{"id":"a","text":"\ude00"}"#, false),
            (r#"{"id":"a","\ud800":1}"#, false),
            (r#"{"id":"a","n":1e400}"#, false),
            (r#"{"id":"a","n":[1,-2,3.5,true,null,{}]}"#, true),
        ] {
            assert_eq!(
                serde_json::from_str::<Value>(conversation).is_ok(),
                accepted,
                "{conversation}"
            );
            assert_eq!(
                readable(&raw(conversation)).is_ok(),
                accepted,
                "{conversation}"
            );
        }
    }
}
