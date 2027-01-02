//! The sync checkpoint: the relay's copy of the workspace as this device last agreed with it, which
//! the next start of the app merges against. `sync-state.json` lists its conversations and holds
//! everything else of it, and a folder holds each conversation in a file of its own
//! (chat_files.rs).
//!
//! The window used to send all of it for each write: 86 MB of text written in the page and parsed
//! on this process's window thread once a minute while replies ran, with the page blocked for half
//! a second or more each time (docs/standards/performance.md). A write now carries the
//! conversations that changed since the last one, as bytes (sent.rs), and names every conversation
//! in order; the rest stay as they are. A conversation neither sent nor saved fails the write with
//! `NEEDS_WHOLE`, and the window then sends everything, as it does the first time.
//!
//! Neither does the window read or send all of it as one text any more (parts.rs): it opens
//! the checkpoint and reads its conversations a few megabytes at a time, and a write of many
//! conversations sends them ahead in calls of that size, which its last call names.
use crate::chat_files::{Found, Listed, Reading, Saved, Unsaved, CHECKPOINT};
use crate::parts::{self, Chats, Opened, Split, Staged};
use crate::sent::Sent;
use serde::{de, Deserialize, Deserializer};
use serde_json::{value::RawValue, Map, Value};
use std::{
    collections::{HashMap, HashSet},
    io,
    path::Path,
};

/// Told when a write names a conversation that it does not send and that is not saved, so the
/// window sends everything.
pub const NEEDS_WHOLE: &str = "The whole sync checkpoint is needed to save this change.";
const INVALID: &str = "Invalid sync checkpoint";
const CANNOT_READ: &str = "Cannot read sync checkpoint";
const UNREADABLE: &str = "Sync checkpoint is unreadable";
const FILE: &str = "sync-state.json";

/// What the app holds of the checkpoint between a window's calls.
#[derive(Default)]
pub struct Held {
    /// The conversations of the checkpoint a window opened, under the number its reads name, until
    /// it has read them or another window opens it.
    opened: Option<(u64, Reading)>,
    opens: u64,
    /// The conversations a write sent ahead of its last call.
    pub staged: Staged,
}

impl Held {
    /// Some of the conversations of the checkpoint opened as `read`, as the bytes of their JSON
    /// list.
    pub fn read(&self, root: &Path, read: u64, ids: &[String]) -> Result<Vec<u8>, String> {
        match &self.opened {
            Some((number, reading)) if *number == read => {
                reading.list(&CHECKPOINT, root, ids, |text| text)
            }
            _ => Err(parts::MOVED.into()),
        }
    }

    /// Some of the conversations of the checkpoint opened as `read`, each without the work of its
    /// replies (light.rs), as the bytes of their JSON list.
    pub fn read_light(&self, root: &Path, read: u64, ids: &[String]) -> Result<Vec<u8>, String> {
        match &self.opened {
            Some((number, reading)) if *number == read => {
                reading.list(&CHECKPOINT, root, ids, |text| {
                    crate::light::light(text).text
                })
            }
            _ => Err(parts::MOVED.into()),
        }
    }

    /// The window that opened the checkpoint as `read` is done with it.
    pub fn close(&mut self, read: u64) {
        if self
            .opened
            .as_ref()
            .is_some_and(|(number, _)| *number == read)
        {
            self.opened = None;
        }
    }
}

/// A checkpoint that holds its conversations itself, with them taken out of its baseline.
struct File {
    rest: Map<String, Value>,
    base: Split,
}

impl<'de> Deserialize<'de> for File {
    fn deserialize<D: Deserializer<'de>>(json: D) -> Result<Self, D::Error> {
        struct Read;
        impl<'de> de::Visitor<'de> for Read {
            type Value = File;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a sync checkpoint")
            }
            fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<File, A::Error> {
                let mut rest = Map::new();
                let mut base = None;
                while let Some(name) = map.next_key::<String>()? {
                    if name != "base" {
                        rest.insert(name, map.next_value()?);
                    } else if base.is_some() {
                        return Err(de::Error::duplicate_field("base"));
                    } else {
                        base = Some(map.next_value()?);
                    }
                }
                let base = base.ok_or_else(|| de::Error::missing_field("base"))?;
                Ok(File { rest, base })
            }
        }
        json.deserialize_map(Read)
    }
}

/// Opens the checkpoint for a window to read: everything but its conversations, which it then
/// reads a few at a time. `None` for one to read whole: one that cannot be taken apart, or that
/// holds images to move into the image store.
pub fn open(root: &Path, held: &mut Held) -> Result<Option<Opened>, String> {
    // Whatever an earlier window was reading, it reads no more.
    held.opened = None;
    let (found, lost) = CHECKPOINT.open(root).map_err(unreadable)?;
    let (rest, chats, reading) = match found {
        Found::Nothing => return Ok(Some(Opened::Whole(None))),

        Found::Listed(mut listed) => {
            forget(&mut listed, &lost);
            let chats = listed
                .chats
                .iter()
                .map(|chat| (chat.id.clone(), chat.size() as usize))
                .collect();
            (listed.rest, chats, Reading::files(listed.chats))
        }
        Found::Whole => {
            let Some(File { mut rest, base }) = whole(root)? else {
                return Ok(None);
            };
            if base
                .conversations
                .iter()
                .any(|conversation| crate::chat_images::holds_inline(conversation.get()))
            {
                return Ok(None);
            }
            let Some((chats, texts)) = parts::named(base.conversations) else {
                return Ok(None);
            };
            rest.insert("base".into(), Value::Object(base.rest));
            (rest, chats, Reading::Texts(texts))
        }
    };
    held.opens += 1;
    held.opened = Some((held.opens, reading));
    Ok(Some(Opened::Parts {
        rest: Value::Object(rest),
        chats,
        read: held.opens,
        lost: 0,
        light: true,
    }))
}

/// Takes conversations whose files are gone out of the baseline, with the relay's revisions of
/// them. A sync takes what its baseline lacks for new, and so reads them from the relay again and
/// deletes nothing; the revision it is at, an earlier one than the relay's, has it look.
fn forget(listed: &mut Listed, lost: &HashSet<String>) {
    if lost.is_empty() {
        return;
    }
    listed.chats.retain(|chat| !lost.contains(&chat.id));
    if let Some(Value::Object(revisions)) = listed.rest.get_mut("revisions") {
        revisions.insert("revision".into(), 0.into());
        if let Some(Value::Object(chats)) = revisions.get_mut("chats") {
            chats.retain(|id, _| !lost.contains(id));
        }
    }
}

/// A checkpoint that holds its conversations itself, or `None` for one that cannot be taken apart.
fn whole(root: &Path) -> Result<Option<File>, String> {
    let bytes = std::fs::read(root.join(FILE)).map_err(|_| CANNOT_READ)?;
    Ok(serde_json::from_slice(&bytes).ok())
}

/// The whole checkpoint as one value.
pub fn read_whole(root: &Path, held: &Held) -> Result<Option<Value>, String> {
    match CHECKPOINT.read(root).map_err(unreadable)? {
        Found::Nothing => Ok(None),
        Found::Listed(listed) => {
            let mut conversations = Vec::with_capacity(listed.chats.len());
            for chat in &listed.chats {
                let text = CHECKPOINT.text(root, chat).map_err(unreadable)?;
                conversations.push(serde_json::from_str::<Value>(&text).map_err(|_| UNREADABLE)?);
            }
            let mut value = Value::Object(listed.rest);
            value["base"]["conversations"] = Value::Array(conversations);
            Ok(Some(value))
        }
        Found::Whole => {
            let bytes = std::fs::read(root.join(FILE)).map_err(|_| CANNOT_READ)?;
            let mut value: Value = serde_json::from_slice(&bytes).map_err(|_| UNREADABLE)?;
            // Its baseline holds images inline if it was written before the image store.
            let moved = value
                .get_mut("base")
                .and_then(|base| base.get_mut("conversations"))
                .is_some_and(|conversations| {
                    crate::chat_images::store_inline(&root.join("images"), conversations)
                });
            if moved {
                write(root, held, value.clone())?;
            }
            Ok(Some(value))
        }
    }
}

/// The conversations the checkpoint has, each with the save of this computer's that held it as both sides
/// had it, where that is known (`Entry::mark`).
pub fn agreed(root: &Path) -> Result<Agreed, String> {
    Ok(match CHECKPOINT.read(root).map_err(unreadable)? {
        Found::Nothing => Agreed::new(),
        Found::Listed(listed) => {
            let marks = listed.rest.get("agreed");
            let of = |id: &str| save_of(marks?.get(id)?);
            let chats = listed.chats.iter();
            chats.map(|chat| (chat.id.clone(), of(&chat.id))).collect()
        }
        Found::Whole => {
            let held = whole(root)?.map_or(Vec::new(), |file| file.base.conversations);
            let ids = held.iter().filter_map(|copy| parts::id(copy));
            ids.map(|id| (id, None)).collect()
        }
    })
}
pub type Agreed = HashMap<String, Option<Saved>>;

/// The save that a mark is of (`Entry::mark`).
pub(crate) fn save_of(mark: &Value) -> Option<Saved> {
    let part = |at: usize| mark.get(at)?.as_u64();
    Some((part(0)?, part(2).unwrap_or(0)))
}

/// The checkpoint's copies of these conversations, of those it has.
pub fn copies(root: &Path, ids: &HashSet<&str>) -> Result<Chats, String> {
    let mut copies = Chats::new();
    if ids.is_empty() {
        return Ok(copies);
    }
    match CHECKPOINT.read(root).map_err(unreadable)? {
        Found::Nothing => {}
        Found::Listed(listed) => {
            for chat in listed.chats {
                if !ids.contains(chat.id.as_str()) {
                    continue;
                }
                match CHECKPOINT.text(root, &chat).map(RawValue::from_string) {
                    // One that names its work is no copy to go by: the relay has that.
                    Ok(Ok(copy)) if crate::relay_sync::names_pieces(copy.get()) => {}
                    Ok(Ok(copy)) => drop(copies.insert(chat.id, copy)),
                    Ok(Err(_)) => {}
                    Err(error) => match error.kind() {
                        // Gone too, so it leaves the baseline as a window opens it.
                        io::ErrorKind::NotFound | io::ErrorKind::InvalidData => {}
                        _ => return Err(unreadable(error)),
                    },
                }
            }
        }
        Found::Whole => {
            for copy in whole(root)?.map_or(Vec::new(), |file| file.base.conversations) {
                if let Some(id) = parts::id(&copy).filter(|id| ids.contains(id.as_str())) {
                    copies.insert(id, copy);
                }
            }
        }
    }
    Ok(copies)
}

/// Gives a checkpoint that holds its conversations itself, as releases up to 1.5.0 wrote it, a
/// file for each, as its next write would. One that a window must read whole stays as it is.
pub fn settle(root: &Path) -> Result<(), String> {
    if !CHECKPOINT.is_whole(root) {
        return Ok(());
    }
    let Some(File { mut rest, base }) = whole(root)? else {
        return Ok(());
    };
    if base
        .conversations
        .iter()
        .any(|conversation| crate::chat_images::holds_inline(conversation.get()))
    {
        return Ok(());
    }
    let Some((chats, texts)) = parts::named(base.conversations) else {
        return Ok(());
    };
    rest.insert("base".into(), Value::Object(base.rest));
    let chats: Vec<_> = chats.iter().map(|(id, _)| (id.as_str(), None)).collect();
    store(root, &Held::default(), &rest, &chats, &texts)
}

/// The checkpoint's copies of these conversations, whole, as the bytes of a JSON list that holds
/// each, or `null` for one it does not have. A window that holds its baseline light reads the
/// conversations a sync looks at so.
pub fn read_copies(root: &Path, ids: &[String]) -> Result<Vec<u8>, String> {
    let wanted: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let found = copies(root, &wanted)?;
    let texts = ids
        .iter()
        .map(|id| found.get(id).map_or("null", |text| text.get()));
    Ok(parts::joined(texts))
}

/// Writes the checkpoint a window sent: whole, or the conversations that changed with the order
/// of them all, those sent ahead under the name `staged` gives among them.
pub fn save(root: &Path, sent: Sent, held: &mut Held) -> Result<(), String> {
    #[derive(Deserialize)]
    struct Written {
        value: Value,
        order: Option<Vec<String>>,
        #[serde(default)]
        upsert: Vec<Box<RawValue>>,
        #[serde(default)]
        staged: Option<String>,
    }
    let written: Written = match sent {
        Sent::Bytes(bytes) => serde_json::from_slice(&bytes).map_err(|_| INVALID)?,
        plain => plain.read()?,
    };
    // Sent ahead by this write, or by one that never finished and is forgotten here.
    let ahead = held.staged.take(written.staged.as_deref());
    match written.order {
        Some(order) => patch(
            root,
            held,
            written.value,
            &order,
            written.upsert,
            ahead.ok_or(NEEDS_WHOLE)?,
        ),
        None => write(root, held, written.value),
    }
}

/// Writes a whole checkpoint.
fn write(root: &Path, held: &Held, mut value: Value) -> Result<(), String> {
    let conversations = match value
        .get_mut("base")
        .and_then(Value::as_object_mut)
        .and_then(|base| base.remove("conversations"))
    {
        Some(Value::Array(conversations)) => conversations,
        None => Vec::new(),
        Some(_) => return Err(INVALID.into()),
    };
    let Value::Object(rest) = value else {
        return Err(INVALID.into());
    };
    let chats = conversations
        .into_iter()
        .map(|conversation| {
            let id = conversation["id"].as_str().unwrap_or_default().to_owned();
            serde_json::value::to_raw_value(&conversation).map(|text| (id, text))
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| INVALID)?;
    let chats: Vec<_> = chats
        .iter()
        .map(|(id, text)| (id.as_str(), Some(&**text)))
        .collect();
    store(root, held, &rest, &chats, &Chats::new())
}

/// Writes `value`, a checkpoint without its conversations, with the conversations `order` names:
/// each from `upsert` or `sent`, which went ahead, and otherwise as it is saved.
fn patch(
    root: &Path,
    held: &Held,
    value: Value,
    order: &[String],
    upsert: Vec<Box<RawValue>>,
    mut sent: Chats,
) -> Result<(), String> {
    let Value::Object(mut rest) = value else {
        return Err(INVALID.into());
    };
    let Some(Value::Object(base)) = rest.get_mut("base") else {
        return Err(INVALID.into());
    };
    base.remove("conversations");
    for conversation in upsert {
        sent.insert(parts::id(&conversation).ok_or(INVALID)?, conversation);
    }
    // A conversation sent but left out of the order would be silently discarded.
    let named: HashSet<&str> = order.iter().map(String::as_str).collect();
    if sent.keys().any(|id| !named.contains(id.as_str())) {
        return Err(NEEDS_WHOLE.into());
    }
    // A checkpoint that holds its conversations itself completes the write that gives them files.
    let kept = if CHECKPOINT.is_whole(root) && order.iter().any(|id| !sent.contains_key(id)) {
        whole(root)?
            .and_then(|file| parts::named(file.base.conversations))
            .ok_or(NEEDS_WHOLE)?
            .1
    } else {
        Chats::new()
    };
    let chats: Vec<_> = order
        .iter()
        .map(|id| (id.as_str(), sent.get(id).map(|text| &**text)))
        .collect();
    store(root, held, &rest, &chats, &kept)
}

/// Writes the checkpoint the app's sync keeps (relay_sync/poll.rs): `rest`, and the conversations
/// `order` names, each from `texts` or else as it is saved.
pub(crate) fn store_list(
    root: &Path,
    held: &Held,
    rest: &Map<String, Value>,
    order: &[String],
    texts: &std::collections::HashMap<String, std::sync::Arc<String>>,
) -> Result<(), String> {
    let raw: std::collections::HashMap<&str, Box<RawValue>> = texts
        .iter()
        .map(|(id, text)| {
            RawValue::from_string(text.as_str().to_owned()).map(|raw| (id.as_str(), raw))
        })
        .collect::<Result<_, _>>()
        .map_err(|_| INVALID)?;
    let chats: Vec<_> = order
        .iter()
        .map(|id| (id.as_str(), raw.get(id.as_str()).map(|text| &**text)))
        .collect();
    store(root, held, rest, &chats, &Chats::new())
}

fn store(
    root: &Path,
    held: &Held,
    rest: &Map<String, Value>,
    chats: &[(&str, Option<&RawValue>)],
    kept: &Chats,
) -> Result<(), String> {
    // A window reads on what it opened, whatever is written meanwhile.
    let reading = held
        .opened
        .as_ref()
        .map(|(_, reading)| reading.names())
        .unwrap_or_default();
    CHECKPOINT
        .save(root, rest, chats, kept, &reading)
        .map_err(|error| match error {
            Unsaved::Unknown => NEEDS_WHOLE.into(),
            Unsaved::Failed(error) => format!("Cannot save sync checkpoint. {error}"),
        })
}

fn unreadable(error: io::Error) -> String {
    match error.kind() {
        io::ErrorKind::InvalidData => UNREADABLE,
        _ => CANNOT_READ,
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn chat(id: &str, title: &str) -> Value {
        json!({"title": title, "id": id, "messages": [{"id": "m", "blocks": []}]})
    }
    fn checkpoint(chats: Vec<Value>) -> Value {
        json!({
            "url": "https://relay.example",
            "instanceId": "relay",
            "revisions": {"revision": 3, "chats": {}, "metaRevision": 1},
            "base": {"fleet": {"computers": []}, "conversations": chats},
        })
    }
    fn saved(root: &Path) -> Value {
        read_whole(root, &Held::default()).unwrap().unwrap()
    }
    /// Writes a checkpoint as releases up to 1.5.0 did, or as this one does.
    fn begin(root: &Path, value: &Value, before: bool) {
        if before {
            std::fs::write(root.join(FILE), serde_json::to_vec(value).unwrap()).unwrap();
        } else {
            write(root, &Held::default(), value.clone()).unwrap();
        }
    }
    fn send(root: &Path, sent: Sent) -> Result<(), String> {
        save(root, sent, &mut Held::default())
    }
    /// A write that sends `upsert` and names `order`, as the window sends it.
    fn written(value: &Value, order: &[&str], upsert: &[Value]) -> Sent {
        let mut head = value.clone();
        head["base"]
            .as_object_mut()
            .unwrap()
            .remove("conversations");
        Sent::Bytes(
            serde_json::to_vec(&json!({"value": head, "order": order, "upsert": upsert})).unwrap(),
        )
    }
    fn text(held: &Held, root: &Path, read: u64, ids: &[&str]) -> Result<String, String> {
        let ids: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
        held.read(root, read, &ids)
            .map(|bytes| String::from_utf8(bytes).unwrap())
    }
    fn parts_of(root: &Path, held: &mut Held) -> (Value, Vec<(String, usize)>, u64) {
        match open(root, held).unwrap() {
            Some(Opened::Parts {
                rest, chats, read, ..
            }) => (rest, chats, read),
            _ => panic!("read whole"),
        }
    }

    #[test]
    fn writes_a_whole_checkpoint_sent_either_way() {
        let folder = tempfile::tempdir().unwrap();
        let whole = checkpoint(vec![chat("a", "First")]);
        send(folder.path(), Sent::Plain(json!({"value": whole}))).unwrap();
        assert_eq!(saved(folder.path()), whole);
        let other = checkpoint(vec![chat("b", "Second")]);
        let bytes = serde_json::to_vec(&json!({"value": other})).unwrap();
        send(folder.path(), Sent::Bytes(bytes)).unwrap();
        assert_eq!(saved(folder.path()), other);
    }

    #[test]
    fn opens_a_checkpoint_for_reading_a_few_conversations_at_a_time() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let mut held = Held::default();
        // No file: nothing to read.
        assert!(matches!(
            open(root, &mut held).unwrap(),
            Some(Opened::Whole(None))
        ));
        // Text a parser and a writer could change between them.
        let odd = r#"{"id":"a","title":"\u00e9\/","n":1.0000000000000000000001,"messages":[]}"#;
        let other = r#"{"id":"b","messages":[]}"#;
        let file = format!(
            r#"{{"url":"u","base":{{"fleet":{{}},"conversations":[{odd},{other}]}},"revisions":{{"revision":3}}}}"#
        );
        std::fs::write(root.join(FILE), &file).unwrap();
        // As a release up to 1.5.0 left it, and then as this one saved it.
        for before in [true, false] {
            let (rest, chats, read) = parts_of(root, &mut held);
            assert_eq!(
                rest,
                json!({"url": "u", "base": {"fleet": {}}, "revisions": {"revision": 3}})
            );
            assert_eq!(
                chats,
                vec![("a".to_string(), odd.len()), ("b".to_string(), other.len())]
            );
            assert_eq!(
                text(&held, root, read, &["b"]).unwrap(),
                format!("[{other}]")
            );
            // A write meanwhile changes nothing of what the window opened.
            let mut next = rest;
            if before {
                next["base"]["conversations"] = json!([]);
                save(root, written(&next, &["a", "b"], &[]), &mut held).unwrap();
            } else {
                let again = chat("a", "Renamed");
                save(root, written(&next, &["a"], &[again]), &mut held).unwrap();
            }
            assert_eq!(
                text(&held, root, read, &["a", "b"]).unwrap(),
                format!("[{odd},{other}]")
            );
            // Another window's reads never answer from it, nor does a conversation it lacks.
            assert_eq!(
                text(&held, root, read + 1, &["a"]).unwrap_err(),
                parts::MOVED
            );
            assert_eq!(text(&held, root, read, &["c"]).unwrap_err(), parts::MOVED);
            held.close(read + 1);
            assert!(text(&held, root, read, &["a"]).is_ok());
            held.close(read);
            assert_eq!(text(&held, root, read, &["a"]).unwrap_err(), parts::MOVED);
        }
        // Opening again reads it as it is now, under another number.
        let (_, chats, read) = parts_of(root, &mut held);
        assert_eq!(chats.len(), 1);
        assert_eq!(read, 3);
        assert!(text(&held, root, read, &["a"]).unwrap().contains("Renamed"));
    }

    #[test]
    fn reads_whole_a_checkpoint_it_cannot_take_apart() {
        let folder = tempfile::tempdir().unwrap();
        let mut held = Held::default();
        for file in [
            r#"{"url":"u"}"#,
            r#"{"base":{}}"#,
            r#"{"base":{"conversations":[{"title":"x"}]}}"#,
            r#"{"base":{"conversations":[{"id":"a"},{"id":"a"}]}}"#,
            r#"{"base":{"conversations":[{"id":"a","messages":[{"images":[{"data":"AAAA"}]}]}]}}"#,
            r#"{"base":"#,
        ] {
            std::fs::write(folder.path().join(FILE), file).unwrap();
            assert!(open(folder.path(), &mut held).unwrap().is_none(), "{file}");
            assert_eq!(
                held.read(folder.path(), held.opens, &[]).unwrap_err(),
                parts::MOVED
            );
        }
    }

    #[test]
    fn a_write_of_many_conversations_sends_them_ahead() {
        let folder = tempfile::tempdir().unwrap();
        let mut held = Held::default();
        let ahead = |save: &str, chats: &[Value]| parts::Ahead {
            save: save.into(),
            upsert: chats
                .iter()
                .map(|chat| serde_json::value::to_raw_value(chat).unwrap())
                .collect(),
        };
        let named = |value: &Value, order: &[&str], upsert: &[Value], save: &str| {
            let mut head = value.clone();
            head["base"]
                .as_object_mut()
                .unwrap()
                .remove("conversations");
            json!({"value": head, "order": order, "upsert": upsert, "staged": save})
        };
        let next = checkpoint(vec![]);
        // No file yet: every conversation arrives, most of them ahead of the write.
        held.staged
            .add(ahead("one", &[chat("a", "First"), chat("b", "Second")]))
            .unwrap();
        held.staged
            .add(ahead("one", &[chat("c", "Third")]))
            .unwrap();
        let sent = named(&next, &["d", "c", "b", "a"], &[chat("d", "Fourth")], "one");
        save(
            folder.path(),
            Sent::Bytes(serde_json::to_vec(&sent).unwrap()),
            &mut held,
        )
        .unwrap();
        assert_eq!(
            saved(folder.path())["base"]["conversations"],
            json!([
                chat("d", "Fourth"),
                chat("c", "Third"),
                chat("b", "Second"),
                chat("a", "First")
            ])
        );
        // The same as plain arguments, completed from what is saved.
        held.staged
            .add(ahead("two", &[chat("a", "Renamed")]))
            .unwrap();
        save(
            folder.path(),
            Sent::Plain(named(&next, &["a", "b"], &[], "two")),
            &mut held,
        )
        .unwrap();
        assert_eq!(
            saved(folder.path())["base"]["conversations"],
            json!([chat("a", "Renamed"), chat("b", "Second")])
        );
        // A write whose conversations are gone asks for everything, and writes nothing.
        let lost = named(&next, &["a"], &[], "two");
        assert_eq!(
            save(folder.path(), Sent::Plain(lost), &mut held).unwrap_err(),
            NEEDS_WHOLE
        );
        // What one write sent ahead never reaches another.
        held.staged
            .add(ahead("three", &[chat("e", "Fifth")]))
            .unwrap();
        save(folder.path(), written(&next, &["b"], &[]), &mut held).unwrap();
        let late = named(&next, &["b", "e"], &[], "three");
        assert_eq!(
            save(folder.path(), Sent::Plain(late), &mut held).unwrap_err(),
            NEEDS_WHOLE
        );
        assert_eq!(
            saved(folder.path())["base"]["conversations"],
            json!([chat("b", "Second")])
        );
    }

    #[test]
    fn completes_a_write_from_the_checkpoint_before_it() {
        for before in [true, false] {
            let folder = tempfile::tempdir().unwrap();
            let first = checkpoint(vec![
                chat("a", "First"),
                chat("b", "Second"),
                chat("c", "Third"),
            ]);
            begin(folder.path(), &first, before);
            // One conversation changed, one is new, one is gone, and the order moved.
            let mut next = checkpoint(vec![]);
            next["revisions"]["revision"] = json!(4);
            let sent = written(
                &next,
                &["d", "c", "a"],
                &[chat("a", "Renamed"), chat("d", "New")],
            );
            send(folder.path(), sent).unwrap();
            let after = saved(folder.path());
            assert_eq!(after["revisions"]["revision"], 4);
            assert_eq!(after["url"], "https://relay.example");
            assert_eq!(after["base"]["fleet"], json!({"computers": []}));
            assert_eq!(
                after["base"]["conversations"],
                json!([chat("d", "New"), chat("c", "Third"), chat("a", "Renamed")])
            );
            // And again, from what that write left.
            send(folder.path(), written(&next, &["c", "d"], &[])).unwrap();
            assert_eq!(
                saved(folder.path())["base"]["conversations"],
                json!([chat("c", "Third"), chat("d", "New")])
            );
        }
    }

    #[test]
    fn keeps_an_unchanged_conversation_byte_for_byte() {
        let folder = tempfile::tempdir().unwrap();
        // Text a parser and a writer could change between them: escapes, a long number.
        let odd = r#"{"id":"a","title":"\u00e9\/ \ud83d\ude00","n":1.0000000000000000000001,"messages":[]}"#;
        let file = format!(r#"{{"url":"u","base":{{"conversations":[{odd}]}}}}"#);
        std::fs::write(folder.path().join(FILE), &file).unwrap();
        for _ in 0..2 {
            let sent = Sent::Bytes(
                br#"{"value":{"url":"u","base":{}},"order":["b","a"],"upsert":[{"id":"b"}]}"#
                    .to_vec(),
            );
            send(folder.path(), sent).unwrap();
            let copies = copies(folder.path(), &HashSet::from(["a", "b", "c"])).unwrap();
            assert_eq!(copies.len(), 2);
            assert_eq!(copies["a"].get(), odd);
            assert_eq!(copies["b"].get(), r#"{"id":"b"}"#);
        }
    }

    #[test]
    fn writes_without_one_before_when_every_conversation_is_sent() {
        let folder = tempfile::tempdir().unwrap();
        let next = checkpoint(vec![]);
        send(folder.path(), written(&next, &["a"], &[chat("a", "First")])).unwrap();
        assert_eq!(
            saved(folder.path())["base"]["conversations"],
            json!([chat("a", "First")])
        );
        // No conversation at all is a checkpoint too.
        send(folder.path(), written(&next, &[], &[])).unwrap();
        assert_eq!(saved(folder.path())["base"]["conversations"], json!([]));
    }

    #[test]
    fn asks_for_everything_rather_than_dropping_a_conversation() {
        let folder = tempfile::tempdir().unwrap();
        let next = checkpoint(vec![]);
        // Nothing to complete the write from.
        let missing = written(&next, &["a", "b"], &[chat("a", "First")]);
        assert_eq!(send(folder.path(), missing).unwrap_err(), NEEDS_WHOLE);
        assert!(!folder.path().join(FILE).exists());
        for before in [true, false] {
            begin(folder.path(), &checkpoint(vec![chat("a", "First")]), before);
            // A conversation neither sent nor saved.
            let unknown = written(&next, &["a", "b"], &[]);
            assert_eq!(send(folder.path(), unknown).unwrap_err(), NEEDS_WHOLE);
            // A conversation sent but not named in the order.
            let unnamed = written(&next, &["a"], &[chat("b", "Second")]);
            assert_eq!(send(folder.path(), unnamed).unwrap_err(), NEEDS_WHOLE);
            assert_eq!(
                saved(folder.path())["base"]["conversations"],
                json!([chat("a", "First")])
            );
        }
        // A file that is not a checkpoint, and a list cut short.
        let list = std::fs::read(folder.path().join(FILE)).unwrap();
        for broken in [&b"{\"base\":"[..], &list[..list.len() - 2]] {
            std::fs::write(folder.path().join(FILE), broken).unwrap();
            let sent = written(&next, &["a", "b"], &[chat("b", "Second")]);
            assert_eq!(send(folder.path(), sent).unwrap_err(), NEEDS_WHOLE);
            // Each refusal left the file as it was.
            assert_eq!(std::fs::read(folder.path().join(FILE)).unwrap(), broken);
        }
        // Everything, then, takes its place.
        let whole = checkpoint(vec![chat("a", "First"), chat("b", "Second")]);
        send(folder.path(), Sent::Plain(json!({"value": whole}))).unwrap();
        assert_eq!(saved(folder.path()), whole);
    }

    #[test]
    fn refuses_what_is_not_a_checkpoint() {
        let folder = tempfile::tempdir().unwrap();
        for sent in [
            Sent::Bytes(b"{".to_vec()),
            Sent::Bytes(br#"{"value":[]}"#.to_vec()),
            Sent::Bytes(br#"{"value":[],"order":[]}"#.to_vec()),
            Sent::Bytes(br#"{"value":{"base":[]},"order":[]}"#.to_vec()),
            Sent::Bytes(
                br#"{"value":{"base":{}},"order":["a"],"upsert":[{"title":"x"}]}"#.to_vec(),
            ),
        ] {
            assert_eq!(send(folder.path(), sent).unwrap_err(), INVALID);
        }
        assert_eq!(
            send(folder.path(), Sent::Plain(json!({}))).unwrap_err(),
            "Invalid request"
        );
        assert!(!folder.path().join(FILE).exists());
    }

    #[test]
    fn a_conversation_whose_file_is_gone_leaves_the_baseline() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let mut first = checkpoint(vec![chat("a", "First"), chat("b", "Second")]);
        first["revisions"]["chats"] = json!({"a": 2, "b": 3});
        begin(root, &first, false);
        let (rest, chats, _) = parts_of(root, &mut Held::default());
        assert_eq!((&rest["revisions"], chats.len()), (&first["revisions"], 2));
        let has = |id: &str| !copies(root, &HashSet::from([id])).unwrap().is_empty();
        assert!(has("a") && has("b") && !has("c"));
        let Found::Listed(listed) = CHECKPOINT.read(root).unwrap() else {
            panic!()
        };
        std::fs::remove_file(root.join("sync-chats").join(listed.chats[0].file())).unwrap();
        let mut held = Held::default();
        let (rest, chats, read) = parts_of(root, &mut held);
        assert_eq!(chats.len(), 1);
        assert_eq!(chats[0].0, "b");
        // The relay's, whatever its revision, is then newer, and that conversation new.
        assert_eq!(
            rest["revisions"],
            json!({"revision": 0, "chats": {"b": 3}, "metaRevision": 1})
        );
        assert!(text(&held, root, read, &["b"]).is_ok());
        assert!(!has("a") && has("b"));
        // The next write, which names what the window now has, saves it so.
        held.close(read);
        let next = checkpoint(vec![]);
        save(root, written(&next, &["b"], &[]), &mut held).unwrap();
        assert_eq!(
            saved(root)["base"]["conversations"],
            json!([chat("b", "Second")])
        );
    }
}
