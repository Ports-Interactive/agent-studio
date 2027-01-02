//! What a running reply adds to its chat, in a file beside the chat's own.
//!
//! A chat's file is never written over (chat_files.rs), so each save of a running reply wrote its
//! whole chat: 1,027 MB in four minutes for the 0.07 MB that were new, with eight chats of up to
//! 23 MB at work, most of it to note how long a command had been running (2027-01-01,
//! docs/decisions/a-file-for-each-chat.md). Such a save now adds a line to the end of a file beside
//! the chat's, which says what changed in the reply's message since the save before, and the chat is
//! written whole as the reply ends. Until then a chat is what its own file holds with these changes
//! made in it, and chat_files.rs gives whoever reads it both as one. Its own file stays as it was, so
//! an app that knows nothing of the other opens it, as 1.x up to 1.5.11 does.
//!
//! Each line is JSON that stands by itself, and is on the disk before the save is done. So one that a
//! crash cut short is the last of its file, and counts for nothing. Nothing is ever written behind one
//! that does: the chat is written whole then. scripts/chat-additions.ts reads them as this does, which
//! cases.json holds the two to.
use crate::{light, reply_record};
use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, io};

/// A step on the way to a value: into a field, or to a place in a list.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Step {
    Place(usize),
    Field(String),
}

/// A change of a value within a message, with the way that leads to it. As JSON it is the list of its
/// parts, whose number tells the kinds apart.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// The field is gone, or the list ends before this place.
    Ends(Vec<Step>),
    /// This is the value now, there already or not: a new field, or the next place of a list.
    Is(Vec<Step>, Value),
    /// The text goes on with this one after so many of its bytes.
    GoesOn(Vec<Step>, usize, String),
}

impl Serialize for Change {
    fn serialize<S: Serializer>(&self, json: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Ends(way) => (way,).serialize(json),
            Self::Is(way, value) => (way, value).serialize(json),
            Self::GoesOn(way, after, text) => (way, after, text).serialize(json),
        }
    }
}

impl<'de> Deserialize<'de> for Change {
    fn deserialize<D: Deserializer<'de>>(json: D) -> Result<Self, D::Error> {
        struct Read;
        impl<'de> de::Visitor<'de> for Read {
            type Value = Change;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a change of a message")
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut parts: A) -> Result<Change, A::Error> {
                let none = || de::Error::invalid_length(0, &"a way");
                let way = parts.next_element()?.ok_or_else(none)?;
                let Some(value) = parts.next_element::<Value>()? else {
                    return Ok(Change::Ends(way));
                };
                let Some(text) = parts.next_element()? else {
                    return Ok(Change::Is(way, value));
                };
                let after = value.as_u64().and_then(|after| after.try_into().ok());
                let after = after.ok_or_else(|| de::Error::custom("a text goes on after bytes"))?;
                Ok(Change::GoesOn(way, after, text))
            }
        }
        json.deserialize_seq(Read)
    }
}

/// The way `differ` came to a value: its last step, and the way before that.
enum Way<'a> {
    Message,
    Place(&'a Way<'a>, usize),
    Field(&'a Way<'a>, &'a str),
}

impl Way<'_> {
    fn steps(&self) -> Vec<Step> {
        let (mut way, mut steps) = (self, Vec::new());
        loop {
            way = match way {
                Self::Message => break,
                Self::Place(before, place) => {
                    steps.push(Step::Place(*place));
                    before
                }
                Self::Field(before, name) => {
                    steps.push(Step::Field((*name).to_owned()));
                    before
                }
            };
        }
        steps.reverse();
        steps
    }
}

/// How many bytes of a text have to stay for the rest alone to be named: fewer save nothing.
const STAYS: usize = 32;
/// How many changes a value has before it is looked whether it would be shorter itself.
const MANY: usize = 32;

/// What changed from one state of a message to the next: made in the one (`make`), it gives the other.
pub fn differ(before: &Map<String, Value>, now: &Map<String, Value>) -> Vec<Change> {
    let mut changes = Vec::new();
    fields(before, now, &Way::Message, &mut changes);
    at_most_whole(&mut changes, 0, &Way::Message, now, || {
        Value::Object(now.clone())
    });
    changes
}

fn fields(
    before: &Map<String, Value>,
    now: &Map<String, Value>,
    way: &Way,
    changes: &mut Vec<Change>,
) {
    for name in before.keys().filter(|name| !now.contains_key(*name)) {
        changes.push(Change::Ends(Way::Field(way, name).steps()));
    }
    for (name, value) in now {
        let way = Way::Field(way, name);
        match before.get(name) {
            Some(was) => values(was, value, &way, changes),
            None => changes.push(Change::Is(way.steps(), value.clone())),
        }
    }
}

fn values(before: &Value, now: &Value, way: &Way, changes: &mut Vec<Change>) {
    let first = changes.len();
    match (before, now) {
        (Value::Object(was), Value::Object(is)) => fields(was, is, way, changes),
        (Value::Array(was), Value::Array(is)) => {
            for (place, value) in is.iter().enumerate() {
                let way = Way::Place(way, place);
                match was.get(place) {
                    Some(was) => values(was, value, &way, changes),
                    None => changes.push(Change::Is(way.steps(), value.clone())),
                }
            }
            if was.len() > is.len() {
                changes.push(Change::Ends(Way::Place(way, is.len()).steps()));
            }
        }
        (Value::String(was), Value::String(is)) => {
            if was == is {
                return;
            }
            let after = alike(was, is);
            changes.push(if after < STAYS {
                Change::Is(way.steps(), now.clone())
            } else {
                Change::GoesOn(way.steps(), after, is[after..].to_owned())
            });
        }
        _ if before == now => {}
        _ => changes.push(Change::Is(way.steps(), now.clone())),
    }
    at_most_whole(changes, first, way, now, || now.clone());
}

/// How many bytes two texts begin with alike, up to where a letter of both begins.
fn alike(one: &str, other: &str) -> usize {
    let same = |(a, b): &(u8, u8)| a == b;
    let mut bytes = one.bytes().zip(other.bytes()).take_while(same).count();
    while !other.is_char_boundary(bytes) || !one.is_char_boundary(bytes) {
        bytes -= 1;
    }
    bytes
}

/// Names a value whole where its changes from `first` on would be longer than itself, as where every
/// item of a list moved on by one.
fn at_most_whole(
    changes: &mut Vec<Change>,
    first: usize,
    way: &Way,
    now: &impl Serialize,
    whole: impl FnOnce() -> Value,
) {
    if changes.len() - first > MANY && length(&changes[first..]) > length(now) {
        changes.truncate(first);
        changes.push(Change::Is(way.steps(), whole()));
    }
}

/// How many bytes a value has as JSON.
fn length(value: &(impl Serialize + ?Sized)) -> usize {
    struct Counted(usize);
    impl io::Write for Counted {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut counted = Counted(0);
    let _ = serde_json::to_writer(&mut counted, value);
    counted.0
}

/// Makes these changes in a message. `None` where one of them is none of this message's.
fn make(message: &mut Value, changes: &[Change]) -> Option<()> {
    fn at<'a>(value: &'a mut Value, way: &[Step]) -> Option<&'a mut Value> {
        way.iter().try_fold(value, |value, step| match step {
            Step::Place(place) => value.as_array_mut()?.get_mut(*place),
            Step::Field(name) => value.as_object_mut()?.get_mut(name),
        })
    }
    for change in changes {
        match change {
            Change::GoesOn(way, after, text) => {
                let Value::String(held) = at(message, way)? else {
                    return None;
                };
                if !held.is_char_boundary(*after) {
                    return None;
                }
                held.truncate(*after);
                held.push_str(text);
            }
            Change::Is(way, value) => {
                let Some((last, way)) = way.split_last() else {
                    *message = value.clone();
                    continue;
                };
                match (at(message, way)?, last) {
                    (Value::Object(fields), Step::Field(name)) => {
                        fields.insert(name.clone(), value.clone());
                    }
                    (Value::Array(list), Step::Place(place)) if *place < list.len() => {
                        list[*place] = value.clone();
                    }
                    (Value::Array(list), Step::Place(place)) if *place == list.len() => {
                        list.push(value.clone());
                    }
                    _ => return None,
                }
            }
            Change::Ends(way) => {
                let (last, way) = way.split_last()?;
                match (at(message, way)?, last) {
                    (Value::Object(fields), Step::Field(name)) => drop(fields.remove(name)?),
                    (Value::Array(list), Step::Place(place)) if *place < list.len() => {
                        list.truncate(*place);
                    }
                    _ => return None,
                }
            }
        }
    }
    Some(())
}

/// What one save of a running reply added to its chat.
#[derive(Debug, Deserialize, Serialize)]
pub struct Addition {
    /// The reply, by its run.
    pub run: String,
    /// Where its message begins and ends in the chat's file.
    pub at: (usize, usize),
    /// What stands there (`digest`). It is for no other text, as a folder that somebody put back from
    /// before can have one in a file of the same name.
    pub of: String,
    pub changes: Vec<Change>,
}

impl Addition {
    pub fn line(&self) -> serde_json::Result<Vec<u8>> {
        let mut line = serde_json::to_vec(self)?;
        line.push(b'\n');
        Ok(line)
    }
}

/// What tells the text of a message from any other.
pub fn digest(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    let digest = digest.iter().take(8);
    digest.map(|byte| format!("{byte:02x}")).collect()
}

/// The additions that these lines hold, and how many bytes of the lines they are. What follows was cut
/// short, or is damaged.
pub fn read(lines: &[u8]) -> (Vec<Addition>, u64) {
    let (mut additions, mut whole) = (Vec::new(), 0);
    for line in lines.split_inclusive(|byte| *byte == b'\n') {
        let addition = line.strip_suffix(b"\n").map(serde_json::from_slice);
        let Some(Ok(addition)) = addition else {
            break;
        };
        additions.push(addition);
        whole += line.len() as u64;
    }
    (additions, whole)
}

/// Where the message of the reply `run` begins and ends in a chat's text.
pub fn place(chat: &str, run: &str) -> Option<(usize, usize)> {
    let fields = light::fields(chat)?;
    let messages = light::list(light::field(&fields, "messages")?.get())?;
    let message = messages[reply_record::reply_at(&messages, run)?].get();
    // It is a part of the chat's text itself.
    let begins = message.as_ptr() as usize - chat.as_ptr() as usize;
    Some((begins, begins + message.len()))
}

/// The message that stands as `text` in its chat's file, by its digest `of`, with what was added to it
/// since, and whether that is all of it. One that is none of this message's counts as little as one that
/// was cut short, and with it all that builds on it.
pub fn message<'a>(
    text: &str,
    of: &str,
    additions: impl Iterator<Item = &'a Addition> + Clone,
) -> Option<(Value, bool)> {
    let mut good = usize::MAX;
    loop {
        let mut message = serde_json::from_str(text).ok()?;
        let mut made = additions.clone().take(good);
        let none_of_it = |addition: &Addition| {
            addition.of != of || make(&mut message, &addition.changes).is_none()
        };
        match made.position(none_of_it) {
            Some(at) => good = at,
            None => return Some((message, good == usize::MAX)),
        }
    }
}

/// A chat's text with what was added to it, and whether that is all of it, as with a `message`.
pub fn with(chat: String, additions: &[Addition]) -> (String, bool) {
    let mut messages: BTreeMap<(usize, usize), Vec<&Addition>> = BTreeMap::new();
    for addition in additions {
        messages.entry(addition.at).or_default().push(addition);
    }
    let (mut out, mut done, mut all) = (String::new(), 0, true);
    for ((begins, ends), additions) in messages {
        let now = chat.get(begins..ends).and_then(|own| {
            let of = digest(own);
            if begins < done || additions[0].of != of {
                return None;
            }
            let (now, whole) = message(own, &of, additions.iter().copied())?;
            Some((serde_json::to_string(&now).ok()?, whole))
        });
        let Some((now, whole)) = now else {
            all = false;
            continue;
        };
        all &= whole;
        out.reserve(chat.len() - done + now.len());
        out.push_str(&chat[done..begins]);
        out.push_str(&now);
        done = ends;
    }
    if done == 0 {
        return (chat, all);
    }
    out.push_str(&chat[done..]);
    (out, all)
}

#[cfg(test)]
mod tests;
