//! Conversations without the work their replies recorded.
//!
//! Almost all of a saved workspace is that work: each reply's tool calls, reasoning and file diffs
//! were 851 of 878 MB on 2026-12-07, in 1,147 conversations of History out of 1,154. The window
//! held all of it, several times over, and reached the 4 GB a page's JavaScript can hold
//! (docs/decisions/a-file-for-each-chat.md). So the window reads conversations light, as the Viewer
//! does (src/lib/light-chats.ts): a message keeps its text and every other field and leaves out its
//! blocks that are not Markdown, its file changes and what it recorded of the memories it knew,
//! which holds the lines of those a command wrote. The files keep everything. A window reads a
//! conversation whole when it shows it, and a save that sends a message light names it, so the
//! work the file holds for it stays (`restore`).
//!
//! Texts are taken apart only as far as that needs: a conversation's fields, its messages, a
//! message's fields and its blocks, each kept as the text it was saved as, in its order.
use serde::Deserialize;
use serde_json::value::RawValue;
use std::{borrow::Cow, collections::HashMap, collections::HashSet, fmt::Write};

/// Told when a save names work to keep that the file does not hold as the save expects, so the
/// window sends those conversations whole.
pub const NEEDS_WORK: &str = "These chats must be saved whole:";

/// The fields of a message that are its reply's recorded work, beside its blocks.
const WORK: [&str; 2] = ["fileChanges", "memory"];

/// A JSON object's fields, in their order, each value as its text.
pub(crate) type Fields<'a> = Vec<(String, &'a RawValue)>;

pub(crate) fn fields(text: &str) -> Option<Fields<'_>> {
    struct Read<'a>(std::marker::PhantomData<&'a ()>);
    impl<'de: 'a, 'a> serde::de::Visitor<'de> for Read<'a> {
        type Value = Fields<'a>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("an object")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut map: A,
        ) -> Result<Fields<'a>, A::Error> {
            let mut fields = Vec::new();
            while let Some(field) = map.next_entry::<String, &'de RawValue>()? {
                fields.push(field);
            }
            Ok(fields)
        }
    }
    let mut json = serde_json::Deserializer::from_str(text);
    let fields = serde::Deserializer::deserialize_map(&mut json, Read(std::marker::PhantomData));
    fields.ok().filter(|_| json.end().is_ok())
}

pub(crate) fn list(text: &str) -> Option<Vec<&RawValue>> {
    serde_json::from_str(text).ok()
}

/// Writes an object of these fields.
pub(crate) fn object<'a>(out: &mut String, fields: impl Iterator<Item = (&'a str, &'a str)>) {
    out.push('{');
    for (index, (name, value)) in fields.enumerate() {
        if index > 0 {
            out.push(',');
        }
        // A key is written as JSON writes a string.
        let _ = write!(out, "{}:", serde_json::Value::from(name));
        out.push_str(value);
    }
    out.push('}');
}

/// Writes a list of these texts.
pub(crate) fn array<'a>(out: &mut String, items: impl Iterator<Item = &'a str>) {
    out.push('[');
    for (index, item) in items.enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(item);
    }
    out.push(']');
}

/// What a block is, and the text of a Markdown one.
#[derive(Deserialize)]
struct Block<'a> {
    #[serde(rename = "type", borrow)]
    kind: Cow<'a, str>,
    #[serde(default, borrow)]
    text: Option<Cow<'a, str>>,
}

fn block(text: &str) -> Option<Block<'_>> {
    serde_json::from_str(text).ok()
}

fn markdown(block: &Block) -> bool {
    block.kind == "markdown"
}

pub(crate) fn id(fields: &Fields) -> Option<String> {
    let text = fields.iter().find(|(name, _)| name == "id")?.1.get();
    serde_json::from_str(text).ok()
}

pub(crate) fn field<'a>(fields: &Fields<'a>, name: &str) -> Option<&'a RawValue> {
    fields.iter().find(|(field, _)| field == name).map(|f| f.1)
}

/// The page of an artifact that comes without it.
const NO_PAGE: &str = r#""""#;

/// Artifacts with the page `page` gives each in place of its own, or `None` when it gives none or
/// they cannot be read.
fn with_pages<'a>(
    artifacts: &'a str,
    page: impl Fn(&Fields<'a>, &str) -> Option<&'a str>,
) -> Option<String> {
    let mut changed = false;
    let artifacts: Vec<String> = list(artifacts)?
        .iter()
        .map(|artifact| {
            let artifact = fields(artifact.get())?;
            let mut out = String::new();
            let own = artifact.iter().map(|(name, value)| {
                let page = (name == "source").then(|| page(&artifact, value.get()));
                changed |= page.flatten().is_some();
                (name.as_str(), page.flatten().unwrap_or(value.get()))
            });
            object(&mut out, own);
            Some(out)
        })
        .collect::<Option<_>>()?;
    changed.then(|| {
        let mut out = String::new();
        array(&mut out, artifacts.iter().map(String::as_str));
        out
    })
}

/// Artifacts without their pages, or `None` when they hold none or cannot be read.
fn without_pages(artifacts: &str) -> Option<String> {
    with_pages(artifacts, |_, page| (page != NO_PAGE).then_some(NO_PAGE))
}

/// A message without its recorded work, nor the pages of its artifacts where it is `listed`, and
/// whether it held any work. `None` when there is nothing to leave out or it cannot be read.
fn light_message(text: &str, listed: bool) -> Option<(String, bool)> {
    let message = fields(text)?;
    let blocks = list(field(&message, "blocks")?.get())?;
    let kept: Vec<&RawValue> = blocks
        .iter()
        .copied()
        .filter(|text| block(text.get()).is_some_and(|block| markdown(&block)))
        .collect();
    let works = kept.len() < blocks.len() || records(&message);
    let artifacts = field(&message, "artifacts").filter(|_| listed);
    let artifacts = artifacts.and_then(|artifacts| without_pages(artifacts.get()));
    if !works && artifacts.is_none() {
        return None;
    }
    let mut written = String::new();
    array(&mut written, kept.iter().map(|block| block.get()));
    let mut out = String::with_capacity(text.len() / 8);
    object(
        &mut out,
        message
            .iter()
            .filter(|(name, _)| !WORK.contains(&name.as_str()))
            .map(|(name, value)| match name.as_str() {
                "blocks" => (name.as_str(), written.as_str()),
                "artifacts" => (name.as_str(), artifacts.as_deref().unwrap_or(value.get())),
                _ => (name.as_str(), value.get()),
            }),
    );
    Some((out, works))
}

/// The messages of a list without their work, and the ids of those that held some. `None` when
/// none did or the list cannot be read.
fn light_messages(text: &str, listed: bool, kept: &mut Vec<String>) -> Option<String> {
    let messages = list(text)?;
    let mut changed = false;
    let light: Vec<Cow<str>> = messages
        .iter()
        .map(|message| match light_message(message.get(), listed) {
            Some((light, works)) => {
                changed = true;
                if works {
                    kept.extend(fields(message.get()).and_then(|fields| id(&fields)));
                }
                Cow::Owned(light)
            }
            None => Cow::Borrowed(message.get()),
        })
        .collect();
    changed.then(|| {
        let mut out = String::new();
        array(&mut out, light.iter().map(|message| &**message));
        out
    })
}

/// A conversation as the window holds it.
pub struct Light {
    /// Its text without the work of its replies, those a rewind removed included.
    pub text: String,
    /// The ids of the messages whose work was left out, which the file keeps.
    pub kept: Vec<String>,
}

/// The conversation light. One that cannot be taken apart comes as it is, as does one that holds
/// no work.
pub fn light(text: String) -> Light {
    without_work(text, false)
}

/// The conversation as a list shows it: light, and without the pages of its artifacts, which were
/// 554 of the 600 MB that 2,188 light conversations came to on 2026-12-23. Never for whoever saves
/// what they read.
pub fn listed(text: String) -> Light {
    without_work(text, true)
}

fn without_work(text: String, listed: bool) -> Light {
    let mut kept = Vec::new();
    let Some(conversation) = fields(&text) else {
        return Light { text, kept };
    };
    let messages = field(&conversation, "messages")
        .and_then(|messages| light_messages(messages.get(), listed, &mut kept));
    let rewind = field(&conversation, "rewind").and_then(|rewind| {
        let rewind = fields(rewind.get())?;
        let removed = light_messages(field(&rewind, "removed")?.get(), listed, &mut kept)?;
        let mut out = String::new();
        object(
            &mut out,
            rewind.iter().map(|(name, value)| match name.as_str() {
                "removed" => (name.as_str(), removed.as_str()),
                _ => (name.as_str(), value.get()),
            }),
        );
        Some(out)
    });
    if messages.is_none() && rewind.is_none() {
        return Light { text, kept };
    }
    let mut out = String::with_capacity(text.len() / 8);
    object(
        &mut out,
        conversation
            .iter()
            .map(|(name, value)| match name.as_str() {
                "messages" => (name.as_str(), messages.as_deref().unwrap_or(value.get())),
                "rewind" => (name.as_str(), rewind.as_deref().unwrap_or(value.get())),
                _ => (name.as_str(), value.get()),
            }),
    );
    Light { text: out, kept }
}

/// The Markdown a message's blocks hold, in order.
fn texts(blocks: &[&RawValue]) -> Option<Vec<String>> {
    blocks
        .iter()
        .map(|text| block(text.get()))
        .filter(|block| block.as_ref().is_none_or(markdown))
        .map(|block| Some(block?.text.unwrap_or_default().into_owned()))
        .collect()
}

/// Every message of a conversation by id, those a rewind removed included.
pub(crate) fn messages<'a>(conversation: &Fields<'a>) -> Option<HashMap<String, &'a RawValue>> {
    let mut found = HashMap::new();
    let mut add = |text: &'a RawValue| -> Option<()> {
        for message in list(text.get())? {
            if let Some(id) = fields(message.get()).and_then(|fields| id(&fields)) {
                found.entry(id).or_insert(message);
            }
        }
        Some(())
    };
    add(field(conversation, "messages")?)?;
    if let Some(rewind) = field(conversation, "rewind").and_then(|rewind| fields(rewind.get())) {
        if let Some(removed) = field(&rewind, "removed") {
            add(removed)?;
        }
    }
    Some(found)
}

/// A message sent light with the work `saved` holds for it. `None` when the two do not belong
/// together: the message sent holds work of its own, or text other than what was saved.
pub(crate) fn restored(sent: &str, saved: &str) -> Option<String> {
    let message = fields(sent)?;
    let before = fields(saved)?;
    let blocks = list(field(&message, "blocks")?.get())?;
    let kept = field(&before, "blocks")?;
    let light = blocks
        .iter()
        .all(|text| block(text.get()).is_some_and(|block| markdown(&block)));
    if !light || records(&message) || texts(&blocks)? != texts(&list(kept.get())?)? {
        return None;
    }
    // In the order of the saved copy's fields, so a message sent as it is saved is the same text,
    // and then the fields only the message sent has.
    let mut out = String::with_capacity(sent.len() + saved.len());
    object(
        &mut out,
        before
            .iter()
            .filter_map(|(name, value)| match name.as_str() {
                name if name == "blocks" || WORK.contains(&name) => Some((name, value.get())),
                name => field(&message, name).map(|sent| (name, sent.get())),
            })
            .chain(
                message
                    .iter()
                    .filter(|(name, _)| field(&before, name).is_none())
                    .map(|(name, value)| (name.as_str(), value.get())),
            ),
    );
    Some(out)
}

/// A list of messages sent with the work `saved` holds for those `ids` names, which were sent
/// light. `None` when one of them is not saved, or is saved otherwise than it was sent.
pub(crate) fn restored_list(
    text: &str,
    saved: &HashMap<String, &RawValue>,
    ids: &HashSet<&str>,
) -> Option<String> {
    let mut out = Vec::new();
    for message in list(text)? {
        let named = fields(message.get())
            .and_then(|fields| id(&fields))
            .filter(|id| ids.contains(id.as_str()));
        out.push(match named {
            Some(id) => Cow::Owned(restored(message.get(), saved.get(&id)?.get())?),
            None => Cow::Borrowed(message.get()),
        });
    }
    let mut written = String::new();
    array(&mut written, out.iter().map(|message| &**message));
    Some(written)
}

/// The conversation a save sent, with the work `saved` holds for the messages `ids` names, which
/// it sent light. `None` when one of them is not saved, or is saved otherwise than it was sent:
/// the window then sends the conversation whole.
pub fn restore(sent: &str, saved: &str, ids: &HashSet<&str>) -> Option<String> {
    let conversation = fields(sent)?;
    let before = fields(saved)?;
    let saved = messages(&before)?;
    let messages = restored_list(field(&conversation, "messages")?.get(), &saved, ids)?;
    let rewind = match field(&conversation, "rewind").and_then(|rewind| fields(rewind.get())) {
        Some(rewind) if field(&rewind, "removed").is_some() => {
            let removed = restored_list(field(&rewind, "removed")?.get(), &saved, ids)?;
            let mut out = String::new();
            object(
                &mut out,
                rewind.iter().map(|(name, value)| match name.as_str() {
                    "removed" => (name.as_str(), removed.as_str()),
                    _ => (name.as_str(), value.get()),
                }),
            );
            Some(out)
        }
        _ => None,
    };
    let mut out = String::with_capacity(sent.len() + saved.len());
    object(
        &mut out,
        conversation
            .iter()
            .map(|(name, value)| match name.as_str() {
                "messages" => (name.as_str(), messages.as_str()),
                "rewind" => (name.as_str(), rewind.as_deref().unwrap_or(value.get())),
                _ => (name.as_str(), value.get()),
            }),
    );
    Some(out)
}

/// Whether a message records work beside its blocks.
fn records(message: &Fields) -> bool {
    WORK.iter().any(|name| field(message, name).is_some())
}

/// Whether a message records work in its blocks.
fn works(message: &Fields) -> bool {
    let blocks = field(message, "blocks").and_then(|blocks| list(blocks.get()));
    let mut blocks = blocks.into_iter().flatten();
    blocks.any(|text| !block(text.get()).is_some_and(|block| markdown(&block)))
}

/// A message with the work and the pages `saved` holds of it where it comes without them, or `None`
/// when it lacks nothing.
fn filled(sent: &str, saved: &str) -> Option<String> {
    let (message, before) = (fields(sent)?, fields(saved)?);
    let own = |name: &str| field(&message, name).map(RawValue::get);
    let kept = |name: &str| field(&before, name).map(RawValue::get);
    let blocks = kept("blocks").filter(|_| works(&before) && !works(&message));
    let work = |name: &str| kept(name).filter(|_| WORK.contains(&name) && own(name).is_none());
    let artifacts = kept("artifacts").and_then(list).unwrap_or_default();
    let artifacts: Vec<Fields> = artifacts.iter().filter_map(|a| fields(a.get())).collect();
    let pages = own("artifacts").and_then(|sent| {
        with_pages(sent, |artifact, page| {
            let mut kept = artifacts.iter().filter(|kept| id(kept) == id(artifact));
            let kept = field(kept.next().filter(|_| page == NO_PAGE)?, "source")?.get();
            (kept != NO_PAGE).then_some(kept)
        })
    });
    if blocks.is_none() && WORK.iter().all(|name| work(name).is_none()) && pages.is_none() {
        return None;
    }
    // In the order of the saved copy's fields, as `restored` writes one.
    let mut out = String::with_capacity(sent.len() + saved.len());
    let value = |name: &str| match name {
        "blocks" => blocks.or(own(name)),
        "artifacts" => pages.as_deref().or(own(name)),
        _ => work(name).or(own(name)),
    };
    let more = message.iter().map(|(name, _)| name.as_str());
    let more = more.filter(|name| field(&before, name).is_none());
    let names = before.iter().map(|(name, _)| name.as_str()).chain(more);
    object(
        &mut out,
        names.filter_map(|name| Some((name, value(name)?))),
    );
    Some(out)
}

/// The ids of the messages a chat's rewind took out of it.
pub(crate) fn taken_out(chat: &Fields) -> HashSet<String> {
    let rewind = field(chat, "rewind").and_then(|rewind| fields(rewind.get()));
    let removed = rewind.as_ref().and_then(|rewind| field(rewind, "removed"));
    let removed = removed.and_then(|removed| list(removed.get()));
    let ids = removed.into_iter().flatten().filter_map(|message| {
        let message = fields(message.get())?;
        id(&message)
    });
    ids.collect()
}

/// The conversation `sent` with the work and the pages `saved` holds of the messages a rewind took
/// out of it, or that come back into it, and that come without them: an interface may hold such a
/// chat light, or without its pages as well (`listed`), and a change of a rewound chat never saves
/// less of it than is saved, whoever asks and whatever they say they left out. `None` when it lacks
/// nothing.
pub(crate) fn whole_rewind(sent: &str, saved: &str) -> Option<String> {
    if !may_be_rewound(sent) && !may_be_rewound(saved) {
        return None;
    }
    let (conversation, before) = (fields(sent)?, fields(saved)?);
    let (held, out) = (messages(&before)?, taken_out(&before));
    let fill = |messages: &RawValue, which: &dyn Fn(&str) -> bool| -> Option<String> {
        let mut changed = false;
        let whole: Vec<Cow<str>> = list(messages.get())?
            .into_iter()
            .map(|message| {
                let id = fields(message.get()).and_then(|fields| id(&fields));
                let saved = id.filter(|id| which(id)).and_then(|id| held.get(&id));
                let whole = saved.and_then(|saved| filled(message.get(), saved.get()));
                changed |= whole.is_some();
                whole.map_or(Cow::Borrowed(message.get()), Cow::Owned)
            })
            .collect();
        changed.then(|| {
            let mut written = String::new();
            array(&mut written, whole.iter().map(|message| &**message));
            written
        })
    };
    let returned =
        field(&conversation, "messages").and_then(|all| fill(all, &|id| out.contains(id)));
    let rewind = field(&conversation, "rewind").and_then(|rewind| {
        let rewind = fields(rewind.get())?;
        let removed = fill(field(&rewind, "removed")?, &|_| true)?;
        let mut out = String::new();
        let own = rewind.iter().map(|(name, value)| match name.as_str() {
            "removed" => (name.as_str(), removed.as_str()),
            _ => (name.as_str(), value.get()),
        });
        object(&mut out, own);
        Some(out)
    });
    if returned.is_none() && rewind.is_none() {
        return None;
    }
    let mut out = String::with_capacity(sent.len() + saved.len());
    let own = conversation.iter().map(|(name, value)| {
        let whole = match name.as_str() {
            "messages" => returned.as_deref(),
            "rewind" => rewind.as_deref(),
            _ => None,
        };
        (name.as_str(), whole.unwrap_or(value.get()))
    });
    object(&mut out, own);
    Some(out)
}

/// Whether a conversation's text may tell of a rewind: most hold none, which is told without taking
/// them apart.
pub(crate) fn may_be_rewound(conversation: &str) -> bool {
    conversation.contains("\"rewind\"")
}

/// Whether two texts hold the same JSON, whatever the order of their objects' fields.
pub fn same(a: &str, b: &str) -> bool {
    a == b
        || matches!(
            (
                serde_json::from_str::<serde_json::Value>(a),
                serde_json::from_str::<serde_json::Value>(b),
            ),
            (Ok(a), Ok(b)) if a == b
        )
}

/// Does `work` for each of `items` on a few threads, and returns the results in their order.
pub fn each<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let threads = std::thread::available_parallelism()
        .map_or(4, |count| count.get())
        .min(8)
        .min(items.len().max(1));
    let run = || {
        let mut done = Vec::new();
        loop {
            let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let Some(item) = items.get(index) else {
                return done;
            };
            done.push((index, work(item)));
        }
    };
    let mut done: Vec<(usize, R)> = std::thread::scope(|scope| {
        let others: Vec<_> = (1..threads).map(|_| scope.spawn(run)).collect();
        let mut done = run();
        for other in others {
            done.extend(other.join().unwrap_or_default());
        }
        done
    });
    done.sort_by_key(|(index, _)| *index);
    done.into_iter().map(|(_, result)| result).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn chat() -> Value {
        json!({
            "id": "c1",
            "title": "A \"chat\"",
            "messages": [
                {"id": "u1", "role": "user", "blocks": [{"type": "markdown", "text": "Hi"}]},
                {
                    "id": "a1",
                    "role": "assistant",
                    "blocks": [
                        {"type": "reasoning", "id": "r", "text": "think", "revision": 1},
                        {"type": "markdown", "text": "One\n\"two\""},
                        {"type": "activity", "tool": {"id": "t", "revision": 2}},
                        {"type": "markdown", "text": "Three"}
                    ],
                    "fileChanges": {"revision": 1, "files": []},
                    "memory": {"revision": 2, "given": [{"path": "/a/CLAUDE.md"}], "wrote": []},
                    "usage": {"input": 3}
                }
            ],
            "rewind": {
                "at": 1,
                "removed": [
                    {"id": "a0", "role": "assistant", "blocks": [{"type": "activity", "tool": {"id": "x"}}]}
                ]
            },
            "archived": true
        })
    }

    fn parsed(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn a_light_conversation_keeps_its_text_and_every_other_field() {
        let text = chat().to_string();
        let light = light(text);
        assert_eq!(light.kept, ["a1", "a0"]);
        let value = parsed(&light.text);
        assert_eq!(value["title"], "A \"chat\"");
        assert_eq!(value["archived"], true);
        assert_eq!(value["messages"][0], chat()["messages"][0]);
        assert_eq!(
            value["messages"][1],
            json!({
                "id": "a1",
                "role": "assistant",
                "blocks": [
                    {"type": "markdown", "text": "One\n\"two\""},
                    {"type": "markdown", "text": "Three"}
                ],
                "usage": {"input": 3}
            })
        );
        assert_eq!(value["rewind"]["at"], 1);
        assert_eq!(value["rewind"]["removed"][0]["blocks"], json!([]));
    }

    #[test]
    fn a_conversation_without_work_comes_as_it_is() {
        let text = json!({"id": "c", "messages": [{"id": "u", "blocks": [{"type": "markdown", "text": "Hi"}]}]})
            .to_string();
        let light = light(text.clone());
        assert_eq!(light.text, text);
        assert!(light.kept.is_empty());
        // So does text that is no conversation.
        assert_eq!(super::light("[1,2]".into()).text, "[1,2]");
    }

    #[test]
    fn a_listed_conversation_leaves_out_the_pages_too() {
        let page = "<p>As long as pages are</p>";
        let text = json!({ "id": "a", "messages": [
            { "id": "m1", "blocks": [], "artifacts": [
                { "id": "x", "revision": 2, "title": "Report", "source": page },
            ] },
            { "id": "m2", "blocks": [{ "type": "activity", "tool": { "id": "t" } }],
                "artifacts": [{ "id": "y", "title": "Plan", "source": page }] },
        ] })
        .to_string();
        assert_eq!(super::light(text.clone()).text.matches(page).count(), 2);
        let listed = super::listed(text);
        // Only the second held work, which a save would have to name.
        assert_eq!(listed.kept, ["m2"]);
        let chat = parsed(&listed.text);
        assert_eq!(
            chat["messages"][0]["artifacts"][0],
            json!({ "id": "x", "revision": 2, "title": "Report", "source": "" })
        );
        assert_eq!(chat["messages"][1]["artifacts"][0]["source"], "");
        // One without any stays the text it was.
        let plain = r#"{"id":"b","messages":[{"id":"m","blocks":[],"artifacts":[]}]}"#;
        assert_eq!(super::listed(plain.into()).text, plain);
    }

    #[test]
    fn a_save_gets_back_the_work_of_the_messages_it_sent_light() {
        let saved = chat().to_string();
        let mut sent = parsed(&light(saved.clone()).text);
        // What the window changed since goes with the save.
        sent["archived"] = false.into();
        sent["messages"][1]["usage"] = json!({"input": 4});
        let ids = HashSet::from(["a1", "a0"]);
        let whole = parsed(&restore(&sent.to_string(), &saved, &ids).unwrap());
        let mut expected = chat();
        expected["archived"] = false.into();
        expected["messages"][1]["usage"] = json!({"input": 4});
        assert_eq!(whole, expected);
    }

    #[test]
    fn a_message_moved_out_by_a_rewind_keeps_its_work() {
        let saved = chat().to_string();
        let mut sent = parsed(&light(saved.clone()).text);
        let moved = sent["messages"].as_array_mut().unwrap().pop().unwrap();
        sent["rewind"]["removed"]
            .as_array_mut()
            .unwrap()
            .push(moved);
        let ids = HashSet::from(["a1", "a0"]);
        let whole = parsed(&restore(&sent.to_string(), &saved, &ids).unwrap());
        assert_eq!(whole["rewind"]["removed"][1], chat()["messages"][1]);
        assert_eq!(
            whole["rewind"]["removed"][0],
            chat()["rewind"]["removed"][0]
        );
    }

    #[test]
    fn a_save_is_refused_when_the_file_does_not_hold_what_it_names() {
        let saved = chat().to_string();
        let sent = parsed(&light(saved.clone()).text);
        // A message the file does not hold.
        let other = json!({"id": "c1", "messages": []}).to_string();
        assert!(restore(&sent.to_string(), &other, &HashSet::from(["a1"])).is_none());
        // Text that moved on since it was saved.
        let mut moved = sent.clone();
        moved["messages"][1]["blocks"][0]["text"] = "Other".into();
        assert!(restore(&moved.to_string(), &saved, &HashSet::from(["a1"])).is_none());
        // A message that holds work of its own.
        let mut own = sent.clone();
        own["messages"][1]["blocks"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type": "activity", "tool": {"id": "new"}}));
        assert!(restore(&own.to_string(), &saved, &HashSet::from(["a1"])).is_none());
        for name in WORK {
            let mut own = sent.clone();
            own["messages"][1][name] = json!({"revision": 9});
            assert!(restore(&own.to_string(), &saved, &HashSet::from(["a1"])).is_none());
        }
        // A message it does not name stays as it was sent.
        let kept = parsed(&restore(&sent.to_string(), &saved, &HashSet::new()).unwrap());
        assert_eq!(kept, sent);
    }

    #[test]
    fn a_reply_that_recorded_nothing_but_what_it_knew_leaves_that_out_too() {
        let knew = json!({"id": "c", "messages": [{
            "id": "a", "blocks": [{"type": "markdown", "text": "Hi"}],
            "memory": {"revision": 1, "given": [], "wrote": []},
        }]});
        let light = light(knew.to_string());
        assert_eq!(light.kept, ["a"]);
        assert!(!light.text.contains("memory"));
        let ids = HashSet::from(["a"]);
        let whole = restore(&light.text, &knew.to_string(), &ids).unwrap();
        assert_eq!(parsed(&whole), knew);
        // What a rewind took out never loses it, whatever an interface says of what it sends.
        let taken = |message: &Value| {
            json!({"id": "c", "messages": [], "rewind": {"removed": [message]}}).to_string()
        };
        let bare = json!({"id": "a", "blocks": [{"type": "markdown", "text": "Hi"}]});
        let (sent, saved) = (taken(&bare), taken(&knew["messages"][0]));
        assert_eq!(
            parsed(&whole_rewind(&sent, &saved).unwrap()),
            parsed(&saved)
        );
    }

    #[test]
    fn the_same_json_is_told_whatever_its_order() {
        assert!(same(
            r#"{"a":1,"b":[1,{"c":2,"d":3}]}"#,
            r#"{"b":[1,{"d":3,"c":2}],"a":1}"#
        ));
        assert!(!same(r#"{"a":1}"#, r#"{"a":2}"#));
        assert!(!same(r#"{"a":1}"#, "nothing"));
    }

    #[test]
    fn work_is_done_for_every_item_in_order() {
        let items: Vec<usize> = (0..100).collect();
        assert_eq!(
            each(&items, |item| item * 2),
            (0..100).map(|n| n * 2).collect::<Vec<_>>()
        );
        assert!(each(&Vec::<usize>::new(), |item| *item).is_empty());
    }
}
