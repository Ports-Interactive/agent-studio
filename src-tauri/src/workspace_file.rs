//! The workspace saved on this computer: `workspace.json`, which lists its conversations, and a file
//! for each of them (chat_files.rs). A window opens it, reads its conversations a few megabytes at a
//! time (parts.rs), and saves what changed.
use crate::{
    chat_files::{Found, Listed, Reading, Unsaved, WORKSPACE},
    chat_images,
    parts::{self, Chats, Opened, Split, Staged},
    saved, sync_state,
};
use serde::Deserialize;
use serde_json::{value::RawValue, Map, Value};
use std::{
    collections::HashSet,
    io,
    path::Path,
    time::{Duration, SystemTime},
};

/// Told when a save names a conversation that it does not send and that is not saved, so the page
/// sends everything.
pub const NEEDS_WHOLE: &str = "The whole workspace is needed to save this change.";
const CANNOT_READ: &str = "Cannot read the saved workspace. Check your app data permissions.";
const UNREADABLE: &str = "Saved workspace is unreadable. Your existing file has been preserved.";
const LIST_GONE: &str = "workspace.json is missing, and the chats it listed are still there.";
const INVALID: &str = "Invalid workspace";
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
        Found::Nothing => return Ok(Some(Opened::Whole(None))),
        Found::Whole => return open_whole(root, held),
        Found::Listed(listed) if missing.is_empty() => (listed, 0),
        Found::Listed(listed) => recover(root, listed, &missing)?,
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
        .map(|chat| (chat.id.clone(), chat.bytes as usize))
        .collect();
    held.opened = Some(Reading::files(listed.chats));
    Ok(Some(Opened::Parts {
        rest: Value::Object(listed.rest),
        chats,
        read: held.saves,
        lost,
    }))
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
    }))
}

/// Brings conversations whose files are gone back, from other files of theirs or from the sync
/// checkpoint, which has the relay's copy of each, and counts those that are lost. One that the
/// checkpoint has and this computer does not was deleted here as far as a sync can tell, and would
/// be deleted everywhere.
fn recover(
    root: &Path,
    listed: Listed,
    missing: &HashSet<String>,
) -> Result<(Listed, usize), String> {
    let mut copies = Chats::new();
    let mut gone = HashSet::new();
    for id in missing {
        match WORKSPACE.newest(root, id) {
            Some(copy) => drop(copies.insert(id.clone(), copy)),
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

/// Saves the conversations that changed. `order` names every conversation the workspace holds, so
/// additions, removals and reordering all arrive; one that is neither sent, with this call or ahead
/// of it under the name `staged` gives, nor saved fails with `NEEDS_WHOLE` rather than be dropped.
pub fn save_patch(
    root: &Path,
    held: &mut Held,
    index: Value,
    upsert: Vec<Box<RawValue>>,
    order: &[String],
    staged: Option<&str>,
) -> Result<(), String> {
    // Sent ahead by this save, or by one that never finished and is forgotten here.
    let mut sent = held.staged.take(staged).ok_or(NEEDS_WHOLE)?;
    let index = index_of(index)?;
    for conversation in upsert {
        let id = parts::id(&conversation).ok_or(INVALID)?;
        sent.insert(id, conversation);
    }
    // One named twice would be saved twice, and one sent but not named would be silently discarded.
    let named: HashSet<&str> = order.iter().map(String::as_str).collect();
    if named.len() != order.len() || sent.keys().any(|id| !named.contains(id.as_str())) {
        return Err(NEEDS_WHOLE.into());
    }
    let chats: Vec<_> = order
        .iter()
        .map(|id| (id.as_str(), sent.get(id).map(|text| &**text)))
        .collect();
    save(root, held, &index, &chats)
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

fn save(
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

/// Everything a workspace holds but its conversations, checked as a version 3 workspace.
fn index_of(index: Value) -> Result<Map<String, Value>, String> {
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
        listed.chats.into_iter().map(|chat| chat.file).collect()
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
            Some(Opened::Whole(None))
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
            Some(Opened::Whole(None))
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
            upsert: chats.iter().map(|id| text(&chat(id, id))).collect(),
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
