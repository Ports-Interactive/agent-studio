//! Chats whose work and pages are named instead of carried (src/lib/pieces.ts and relay/pieces.ts, whose
//! rules these follow one by one; docs/decisions/work-goes-over-once.md).
//!
//! Almost all of a chat is what its replies recorded as they worked and the pages they showed, and hardly
//! any of it changes once it is there. A relay that knows of pieces keeps each of them once, under the
//! SHA-256 of its JSON, and a chat names it: among the blocks of a message for a run of its work, among the
//! edits of its file changes for a run of those, and as the source of a page. What is not named is there
//! itself, as all of it is in this computer's files.
//!
//! The sync cuts this computer's chats the same way, compares and merges them by their names, and keeps its
//! checkpoint so. Two copies of a message that hold the same have the same names, whoever cut them and by
//! whichever rule, since one is cut as the other is where it can be (`cut`).
use super::json::{compare, id, list, same, text};
use serde_json::{Map, Number, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

/// A run of blocks or edits is closed once its JSON has this many bytes, so that a reply which goes on sends
/// its last piece alone. The open end of a running one stays in its message, which changes anyway.
const CLOSES: usize = 64 * 1024;
/// What is shorter stays in its chat: a name is some 100 bytes long itself.
const LEAST: usize = 512;

/// What pieces hold, by their names.
#[derive(Default)]
pub(super) struct Pieces(HashMap<String, Value>);

impl Pieces {
    pub fn has(&self, hash: &str) -> bool {
        self.0.contains_key(hash)
    }
    pub fn get(&self, hash: &str) -> Option<&Value> {
        self.0.get(hash)
    }
    pub fn insert(&mut self, hash: String, piece: Value) {
        self.0.insert(hash, piece);
    }
}

/// A piece as its chat names it: its hash, how many blocks or edits it stands for, and the bytes of its JSON.
#[derive(Clone, PartialEq)]
struct Name {
    hash: String,
    count: usize,
    bytes: usize,
}

impl Name {
    fn read(value: &Value) -> Option<Self> {
        let number = |key: &str| value.get(key)?.as_u64().map(|n| n as usize);
        Some(Self {
            hash: hash_of(value)?.to_owned(),
            count: number("count")?,
            bytes: number("bytes")?,
        })
    }
    fn written(&self) -> Value {
        serde_json::json!({"piece": self.hash, "count": self.count, "bytes": self.bytes})
    }
}

/// The hash a name gives, or nothing for anything else.
pub(super) fn hash_of(value: &Value) -> Option<&str> {
    value.as_object()?.get("piece")?.as_str()
}
fn is_name(value: &Value) -> bool {
    hash_of(value).is_some()
}

/// Every message of a chat, those a rewind took out of it included.
fn messages_of(chat: &Value) -> impl Iterator<Item = &Value> {
    let removed = chat.get("rewind").map_or(&[][..], |r| list(r, "removed"));
    list(chat, "messages").iter().chain(removed)
}
fn names_in(message: &Value) -> impl Iterator<Item = &Value> {
    work_in(message).chain(pages_in(message))
}
/// What a message names of its work, and of the pages it showed.
fn work_in(message: &Value) -> impl Iterator<Item = &Value> {
    let edits = message
        .get("fileChanges")
        .map_or(&[][..], |c| list(c, "edits"));
    let work = list(message, "blocks").iter().chain(edits);
    work.filter(|value| is_name(value))
}
fn pages_in(message: &Value) -> impl Iterator<Item = &Value> {
    let pages = list(message, "artifacts").iter();
    let sources = pages.filter_map(|page| page.get("source"));
    sources.filter(|source| is_name(source))
}
/// The bytes a name gives.
fn bytes_of(name: &Value) -> usize {
    name.get("bytes").and_then(Value::as_u64).unwrap_or(0) as usize
}
/// The hashes a chat names, each with the bytes of its piece.
pub(super) fn names(chat: &Value) -> HashMap<&str, usize> {
    let names = messages_of(chat).flat_map(names_in);
    let all = names.filter_map(|name| Some((hash_of(name)?, bytes_of(name))));
    all.collect()
}

/// JSON that is the same text for the same data, whoever writes it, as `canonical` in relay/pieces.ts writes
/// it: the fields of an object by their names, and each number as JavaScript has it.
fn canonical(value: &Value, out: &mut impl FnMut(&[u8])) {
    match value {
        Value::Null => out(b"null"),
        Value::Bool(true) => out(b"true"),
        Value::Bool(false) => out(b"false"),
        Value::Number(number) => out(written(number).as_bytes()),
        Value::String(text) => quoted(text, out),
        Value::Array(items) => {
            out(b"[");
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out(b",");
                }
                canonical(item, out);
            }
            out(b"]");
        }
        Value::Object(fields) => {
            let mut fields: Vec<(&String, &Value)> = fields.iter().collect();
            fields.sort_unstable_by(|(a, _), (b, _)| compare(a, b));
            out(b"{");
            for (index, (name, value)) in fields.into_iter().enumerate() {
                if index > 0 {
                    out(b",");
                }
                quoted(name, out);
                out(b":");
                canonical(value, out);
            }
            out(b"}");
        }
    }
}

/// A text as `JSON.stringify` writes it.
fn quoted(text: &str, out: &mut impl FnMut(&[u8])) {
    let bytes = text.as_bytes();
    let mut from = 0;
    out(b"\"");
    for (at, byte) in bytes.iter().enumerate() {
        let short: &[u8] = match byte {
            b'"' => b"\\\"",
            b'\\' => b"\\\\",
            0x08 => b"\\b",
            b'\t' => b"\\t",
            b'\n' => b"\\n",
            0x0c => b"\\f",
            b'\r' => b"\\r",
            0..0x20 => b"",
            _ => continue,
        };
        out(&bytes[from..at]);
        if short.is_empty() {
            out(format!("\\u{byte:04x}").as_bytes());
        } else {
            out(short);
        }
        from = at + 1;
    }
    out(&bytes[from..]);
    out(b"\"");
}

/// A number as JavaScript writes the one it reads, which has the precision of an `f64`.
fn written(number: &Number) -> String {
    const EXACT: u64 = 1 << 53;
    if let Some(whole) = number.as_i64().filter(|n| n.unsigned_abs() <= EXACT) {
        return whole.to_string();
    }
    let number = number.as_f64().unwrap_or(0.0);
    if number == 0.0 {
        return "0".into();
    }
    // Rust gives the shortest digits that tell the number from every other, as JavaScript does.
    let shortest = format!("{:e}", number.abs());
    let (digits, exponent) = shortest.split_once('e').unwrap_or((&shortest, "0"));
    let digits = digits.replace('.', "");
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let count = digits.len() as i32;
    let point = exponent + 1;
    let text = if (count..=21).contains(&point) {
        format!("{digits}{}", "0".repeat((point - count) as usize))
    } else if (1..=21).contains(&point) {
        let (whole, rest) = digits.split_at(point as usize);
        format!("{whole}.{rest}")
    } else if (-5..=0).contains(&point) {
        format!("0.{}{digits}", "0".repeat(-point as usize))
    } else {
        let (first, rest) = digits.split_at(1);
        let point = if rest.is_empty() { "" } else { "." };
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{first}{point}{rest}e{sign}{}", exponent.abs())
    };
    format!("{}{text}", if number < 0.0 { "-" } else { "" })
}

/// The JSON of a piece, as it goes to the relay.
pub(super) fn json(piece: &Value) -> String {
    let mut out = Vec::new();
    canonical(piece, &mut |bytes| out.extend_from_slice(bytes));
    String::from_utf8(out).unwrap_or_default()
}

/// The hash of a piece, by which chats name it.
pub(super) fn hash(piece: &Value) -> String {
    name_page(piece).hash
}

/// What of the JSON of a piece has been written, for its name.
#[derive(Default)]
struct Sum {
    hash: Sha256,
    bytes: usize,
}

impl Sum {
    fn add(&mut self, value: &Value) -> usize {
        let before = self.bytes;
        canonical(value, &mut |bytes| self.put(bytes));
        self.bytes - before
    }
    fn put(&mut self, bytes: &[u8]) {
        self.hash.update(bytes);
        self.bytes += bytes.len();
    }
    fn name(self, count: usize) -> Name {
        let hash = self.hash.finalize();
        let hash = hash.iter().map(|b| format!("{b:02x}")).collect();
        let bytes = self.bytes;
        Name { hash, count, bytes }
    }
}
/// The name of a run of blocks or edits.
fn name_run(run: &[Value]) -> Name {
    let mut sum = Sum::default();
    sum.put(b"[");
    for (index, item) in run.iter().enumerate() {
        if index > 0 {
            sum.put(b",");
        }
        sum.add(item);
    }
    sum.put(b"]");
    sum.name(run.len())
}
fn name_page(source: &Value) -> Name {
    let mut sum = Sum::default();
    sum.add(source);
    sum.name(1)
}

fn works(block: &Value) -> bool {
    text(block, "type") != Some("markdown")
}

/// The names of runs of one list, by where each begins and how long it is: a list is compared with a copy
/// first and then cut by it.
#[derive(Default)]
struct Named(HashMap<(usize, usize), Name>);

impl Named {
    fn run(&mut self, items: &[Value], at: usize, count: usize) -> &Name {
        let name = || name_run(&items[at..at + count]);
        self.0.entry((at, count)).or_insert_with(name)
    }
}

/// What becomes of a list as it is cut, from its beginning on: a run that is named, or an item that stays.
type Plan = Vec<Option<Name>>;

/// How `items` are named in `copy`, where that holds the same (`sameRun`).
fn same_run(items: &[Value], copy: &[Value], known: &mut Named) -> Option<Plan> {
    let mut plan = Plan::new();
    let mut at = 0;
    for one in copy {
        let item = items.get(at)?;
        match Name::read(one).filter(|_| !is_name(item)) {
            Some(name) => {
                let run = items.get(at..at.checked_add(name.count)?)?;
                if run.iter().any(is_name) || *known.run(items, at, name.count) != name {
                    return None;
                }
                at += name.count;
                plan.push(Some(name));
            }
            None if same(item, one) => {
                at += 1;
                plan.push(None);
            }
            None => return None,
        }
    }
    (at == items.len()).then_some(plan)
}

/// How `items` are cut: as far as one of `copies` goes its pieces are taken over, and one in which something
/// changed is cut in the same place, so those after it still stand. `open` leaves the end of a running reply
/// as it is (`cutRun`).
fn plan_run(
    items: &[Value],
    copies: &[&[Value]],
    works: impl Fn(&Value) -> bool,
    open: bool,
    known: &mut Named,
) -> Plan {
    let mut plan = Plan::new();
    let mut at = 0;
    let named = copies.iter().find(|copy| copy.iter().any(is_name));
    for one in named.copied().unwrap_or(&[]) {
        let Some(item) = items.get(at) else {
            break;
        };
        match Name::read(one).filter(|_| !is_name(item)) {
            Some(name) => {
                let run = at.checked_add(name.count).and_then(|to| items.get(at..to));
                if !run.is_some_and(|run| run.iter().all(|i| !is_name(i) && works(i))) {
                    break;
                }
                plan.push(Some(known.run(items, at, name.count).clone()));
                at += name.count;
            }
            None if (is_name(one) || !works(one)) && same(item, one) => {
                plan.push(None);
                at += 1;
            }
            None => break,
        }
    }
    let mut run = Run::begins(at);
    for (index, item) in items.iter().enumerate().skip(at) {
        if is_name(item) || !works(item) {
            run.ends(index, false, &mut plan);
            // It stays itself, and the next run begins after it.
            plan.push(None);
            run = Run::begins(index + 1);
            continue;
        }
        run.add(item);
        if run.size >= CLOSES {
            run.ends(index + 1, false, &mut plan);
        }
    }
    run.ends(items.len(), open, &mut plan);
    plan
}

/// A run of work as a list is gone through: where it begins, its JSON so far, and the bytes of its items.
struct Run {
    from: usize,
    sum: Sum,
    size: usize,
}
impl Run {
    fn begins(from: usize) -> Self {
        Self {
            from,
            sum: Sum::default(),
            size: 0,
        }
    }
    fn add(&mut self, item: &Value) {
        self.sum.put(if self.size == 0 { b"[" } else { b"," });
        self.size += self.sum.add(item);
    }
    /// Ends it before the item at `to`, where the next one begins. It is named unless it is short, or the
    /// `open` end of a running reply.
    fn ends(&mut self, to: usize, open: bool, plan: &mut Plan) {
        let mut run = std::mem::replace(self, Self::begins(to));
        if run.size >= LEAST && !open {
            run.sum.put(b"]");
            plan.push(Some(run.sum.name(to - run.from)));
        } else {
            plan.extend((run.from..to).map(|_| None));
        }
    }
}

/// Cuts a list as planned, with what its names stand for going to `held`.
fn carry_out(plan: Plan, items: Vec<Value>, held: &mut Pieces) -> Vec<Value> {
    let mut items = items.into_iter();
    let mut out = Vec::with_capacity(plan.len());
    for name in plan {
        match name {
            Some(name) => {
                let run = items.by_ref().take(name.count).collect();
                out.push(name.written());
                held.insert(name.hash, Value::Array(run));
            }
            None => out.extend(items.next()),
        }
    }
    out
}

/// How a message is cut: its blocks, its edits, and the source of each page it showed.
struct Cut {
    blocks: Plan,
    edits: Option<Plan>,
    pages: Vec<Option<Name>>,
}

/// What a message names of itself and what it says apart from that.
struct Parts<'a> {
    blocks: &'a [Value],
    edits: Option<&'a [Value]>,
    pages: &'a [Value],
}
impl<'a> Parts<'a> {
    fn of(message: &'a Value) -> Self {
        let edits = |changes: &'a Value| changes.get("edits")?.as_array().map(Vec::as_slice);
        Self {
            blocks: list(message, "blocks"),
            edits: message.get("fileChanges").and_then(edits),
            pages: list(message, "artifacts"),
        }
    }
}

/// Whether two objects are the same but for the fields of these names.
fn same_but(a: Option<&Value>, b: Option<&Value>, names: &[&str]) -> bool {
    let (Some(a), Some(b)) = (a.and_then(Value::as_object), b.and_then(Value::as_object)) else {
        return a.is_none() && b.is_none();
    };
    let counts = |fields: &Map<String, Value>| {
        let left = fields.keys().filter(|name| names.contains(&name.as_str()));
        fields.len() - left.count()
    };
    counts(a) == counts(b)
        && a.iter()
            .filter(|(name, _)| !names.contains(&name.as_str()))
            .all(|(name, value)| b.get(name).is_some_and(|other| same(value, other)))
}

/// How a message is named in `copy`, where that holds the same (`sameMessage`).
fn cut_as(
    message: &Value,
    copy: &Value,
    blocks: &mut Named,
    edits: &mut Named,
    pages: &[Option<Name>],
) -> Option<Cut> {
    let (own, its) = (Parts::of(message), Parts::of(copy));
    let there = |name: &str| message.get(name).is_some() == copy.get(name).is_some();
    if !same_but(
        Some(message),
        Some(copy),
        &["blocks", "fileChanges", "artifacts"],
    ) || !there("fileChanges")
        || !there("artifacts")
        || own.pages.len() != its.pages.len()
        || !same_but(
            message.get("fileChanges"),
            copy.get("fileChanges"),
            &["edits"],
        )
    {
        return None;
    }
    let mut sources = Vec::with_capacity(pages.len());
    for ((page, its_page), name) in own.pages.iter().zip(its.pages).zip(pages) {
        if !same_but(Some(page), Some(its_page), &["source"]) {
            return None;
        }
        let (source, its_source) = (page.get("source")?, its_page.get("source")?);
        let named = Name::read(its_source).filter(|_| !is_name(source));
        match named {
            Some(named) if name.as_ref() == Some(&named) => sources.push(Some(named)),
            None if same(source, its_source) => sources.push(None),
            _ => return None,
        }
    }
    let edits = match (own.edits, its.edits) {
        (Some(own), Some(its)) => Some(same_run(own, its, edits)?),
        (None, None) => None,
        _ => return None,
    };
    Some(Cut {
        blocks: same_run(own.blocks, its.blocks, blocks)?,
        edits,
        pages: sources,
    })
}

/// The message with its work and pages named, as one of its `copies` has it where that holds the same. What
/// it held of them goes to `held` (`cutMessage`).
fn cut_message(message: Value, copies: &[&Value], held: &mut Pieces) -> Value {
    let parts = Parts::of(&message);
    let heavy = !parts.blocks.iter().all(|block| !works(block))
        || parts.edits.is_some_and(|edits| !edits.is_empty())
        || !parts.pages.is_empty();
    if !heavy {
        return message;
    }
    let (mut blocks, mut edits) = (Named::default(), Named::default());
    let named = |page: &Value| {
        let source = page.get("source").filter(|source| !is_name(source));
        source.map(name_page)
    };
    let pages: Vec<Option<Name>> = parts.pages.iter().map(named).collect();
    let same = copies
        .iter()
        .find_map(|copy| cut_as(&message, copy, &mut blocks, &mut edits, &pages));
    let cut = same.unwrap_or_else(|| {
        let open = text(&message, "status") == Some("running");
        let of: Vec<Parts> = copies.iter().map(|copy| Parts::of(copy)).collect();
        let its_blocks: Vec<&[Value]> = of.iter().map(|copy| copy.blocks).collect();
        let its_edits: Vec<&[Value]> = of.iter().filter_map(|copy| copy.edits).collect();
        Cut {
            blocks: plan_run(parts.blocks, &its_blocks, works, open, &mut blocks),
            edits: parts
                .edits
                .map(|own| plan_run(own, &its_edits, |_| true, open, &mut edits)),
            pages: pages
                .into_iter()
                .map(|name| name.filter(|name| name.bytes >= LEAST))
                .collect(),
        }
    });
    let Value::Object(mut fields) = message else {
        return message;
    };
    if let Some(Value::Array(items)) = fields.get_mut("blocks") {
        *items = carry_out(cut.blocks, std::mem::take(items), held);
    }
    if let (Some(plan), Some(Value::Array(items))) = (
        cut.edits,
        fields
            .get_mut("fileChanges")
            .and_then(|changes| changes.get_mut("edits")),
    ) {
        *items = carry_out(plan, std::mem::take(items), held);
    }
    if let Some(Value::Array(items)) = fields.get_mut("artifacts") {
        for (page, name) in items.iter_mut().zip(cut.pages) {
            if let (Some(name), Some(source)) = (name, page.get_mut("source")) {
                let source = std::mem::replace(source, name.written());
                held.insert(name.hash, source);
            }
        }
    }
    Value::Object(fields)
}

/// The chat with `change` made to each of its messages, those a rewind took out included.
fn each_message(mut chat: Value, mut change: impl FnMut(Value) -> Value) -> Value {
    let mut all = |items: Option<&mut Value>| {
        if let Some(Value::Array(items)) = items {
            *items = std::mem::take(items).into_iter().map(&mut change).collect();
        }
    };
    all(chat.get_mut("messages"));
    all(chat
        .get_mut("rewind")
        .and_then(|rewind| rewind.get_mut("removed")));
    chat
}

/// The messages of a chat by their ids, the last of each.
fn by_id(chat: &Value) -> HashMap<&str, &Value> {
    let named = |message| Some((id(message)?, message));
    messages_of(chat).filter_map(named).collect()
}

/// The chat with the work and the pages of its messages named, and what they stand for in `held`. A message
/// that holds what one of `copies` has of it is named as there: so the same data always has the same names,
/// and two devices never send them back and forth (`cutChat`).
pub(super) fn cut(chat: Value, copies: &[Option<&Value>], held: &mut Pieces) -> Value {
    let copies: Vec<HashMap<&str, &Value>> =
        copies.iter().flatten().map(|copy| by_id(copy)).collect();
    each_message(chat, |message| {
        let its: Vec<&Value> = copies
            .iter()
            .filter_map(|copy| copy.get(id(&message)?).copied())
            .collect();
        cut_message(message, &its, held)
    })
}

/// What stands where a message names a piece.
enum Put<'a> {
    Piece(&'a Value),
    Name,
    Nothing,
}

/// The message with what `put` gives for the hash of each piece it names.
fn with_pieces<'a>(mut message: Value, put: &dyn Fn(&str) -> Put<'a>) -> Value {
    if names_in(&message).next().is_none() {
        return message;
    }
    let run = |items: Option<&mut Value>| {
        let Some(Value::Array(items)) = items else {
            return;
        };
        for item in std::mem::take(items) {
            match hash_of(&item).map(put) {
                Some(Put::Piece(Value::Array(run))) => items.extend(run.iter().cloned()),
                // A piece that is no list is none of these, which a check of the chat finds.
                Some(Put::Piece(other)) => items.push(other.clone()),
                Some(Put::Nothing) => {}
                Some(Put::Name) | None => items.push(item),
            }
        }
    };
    run(message.get_mut("blocks"));
    run(message
        .get_mut("fileChanges")
        .and_then(|changes| changes.get_mut("edits")));
    if let Some(Value::Array(pages)) = message.get_mut("artifacts") {
        for source in pages.iter_mut().filter_map(|page| page.get_mut("source")) {
            match hash_of(source).map(put) {
                Some(Put::Piece(piece)) => *source = piece.clone(),
                // A page is none without a source: its hash stands for it.
                Some(Put::Nothing) => *source = hash_of(source).unwrap_or_default().into(),
                Some(Put::Name) | None => {}
            }
        }
    }
    message
}

/// The chat whole. The hash of a piece that `held` lacks otherwise.
pub(super) fn whole(chat: &Value, held: &Pieces) -> Result<Value, String> {
    if let Some(lacks) = names(chat).into_keys().find(|hash| !held.has(hash)) {
        return Err(lacks.to_owned());
    }
    let put = |hash: &str| held.get(hash).map_or(Put::Name, Put::Piece);
    let message = |message| with_pieces(message, &put);
    Ok(each_message(chat.clone(), message))
}

/// A copy of a chat without names, for a relay that knows of none, by what `others` of it hold: each is cut as
/// it is. What none of them holds is left out. They all have that message otherwise by now, and a merge asks
/// no more of this copy than whether they do.
pub(super) fn whole_by(copy: &Value, others: &[Option<&Value>]) -> Value {
    let mut held = Pieces::default();
    for other in others.iter().flatten() {
        cut((*other).clone(), &[Some(copy)], &mut held);
    }
    checked(copy, &|_| true, &held)
}

/// The chat to check that it can be read: with the pieces of it that are `new` here in it, and without the
/// others, which were checked before. So it is a chat as any other (`readNaming`).
pub(super) fn checked(chat: &Value, new: &dyn Fn(&str) -> bool, held: &Pieces) -> Value {
    let put = |hash: &str| {
        let piece = held.get(hash).filter(|_| new(hash));
        piece.map_or(Put::Nothing, Put::Piece)
    };
    each_message(chat.clone(), |message| with_pieces(message, &put))
}

/// The ids of the messages that this computer and the relay both have, and have otherwise.
fn differing<'a>(
    ours: &HashMap<&str, &'a Value>,
    theirs: &HashMap<&'a str, &Value>,
) -> HashSet<&'a str> {
    let other = |(key, message): (&&'a str, &&Value)| {
        let own = ours.get(*key)?;
        (!same(own, message)).then_some(*key)
    };
    theirs.iter().filter_map(other).collect()
}

/// The pieces it takes to merge the relay's copy of a chat with this computer's, and to save what comes of
/// it, of those that `held` lacks, each with its bytes: those of messages that are otherwise there than
/// here. What is the same here is here already. Where the relay's copy has not `moved` since both agreed on
/// it, the pages in this computer's stand, and those in the other are asked for nothing (`retained` in
/// chats.rs).
pub(super) fn lacking(
    local: Option<&Value>,
    remote: &Value,
    held: &Pieces,
    moved: bool,
) -> Vec<(String, usize)> {
    let own = local.map(by_id).unwrap_or_default();
    let here = |message: &&Value| {
        let own = id(message).and_then(|key| own.get(key));
        own.is_some_and(|own| same(own, message))
    };
    let names = messages_of(remote)
        .filter(|message| !here(message))
        .flat_map(|message| work_in(message).chain(pages_in(message).filter(move |_| moved)))
        .filter_map(|name| Some((hash_of(name)?, bytes_of(name))));
    let lacks: HashMap<&str, usize> = names.filter(|(hash, _)| !held.has(hash)).collect();
    let owned = |(hash, bytes): (&str, usize)| (hash.to_owned(), bytes);
    lacks.into_iter().map(owned).collect()
}

/// The copies of a chat that a merge compares: the one both sides last agreed on, this computer's and the
/// relay's. A merge looks into the messages that the two have otherwise, so those come whole, as far as
/// `held` has them (`lacking`). Every other goes through it as it is named, which tells whether it is the
/// same. One that is still as it was there or here in the baseline comes as it does in that copy.
///
/// Of one that only one side has the merge asks whether it changed since both had it. Where it has other names,
/// both copies come whole: a relay that was another in between can name the same otherwise, or not at all.
pub(super) fn opened(copies: [Option<&Value>; 3], held: &Pieces) -> [Option<Value>; 3] {
    let put = |hash: &str| held.get(hash).map_or(Put::Name, Put::Piece);
    let [base, Some(ours), Some(theirs)] = copies else {
        let [base, ours, theirs] = copies;
        let side = ours.or(theirs);
        let Some((was, now)) = base.zip(side).filter(|(was, now)| !same(was, now)) else {
            return copies.map(|copy| copy.cloned());
        };
        let now = each_message(now.clone(), |message| with_pieces(message, &put));
        let was = whole_by(was, &[Some(&now)]);
        let here = ours.is_some();
        return [Some(was), here.then(|| now.clone()), (!here).then_some(now)];
    };
    let (own, its) = (by_id(ours), by_id(theirs));
    let differing = differing(&own, &its);
    if differing.is_empty() {
        return copies.map(|copy| copy.cloned());
    }
    let open = |message: Value| match id(&message) {
        Some(key) if differing.contains(key) => with_pieces(message, &put),
        _ => message,
    };
    let base = base.map(|base| {
        each_message(base.clone(), |message| {
            let as_in = |copy: &HashMap<&str, &Value>| {
                let other = id(&message).and_then(|key| copy.get(key));
                other.is_some_and(|other| same(other, &message))
            };
            if as_in(&own) || as_in(&its) {
                open(message)
            } else {
                message
            }
        })
    });
    let all = |chat: &Value| Some(each_message(chat.clone(), open));
    [base, all(ours), all(theirs)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn uuid(n: usize) -> String {
        format!("a0000000-0000-4000-8000-{n:012}")
    }
    fn letters(count: usize, from: usize) -> String {
        let letter = |i| char::from(b'a' + ((from + i) % 26) as u8);
        (0..count).map(letter).collect()
    }
    /// A chat with a reply as a case describes it (`reply` in src/lib/relay-pieces.test.ts).
    fn made(case: &Value) -> Value {
        let size = |value: &Value| value.as_u64().unwrap() as usize;
        let blocks = list(case, "blocks").iter().enumerate();
        let blocks: Vec<Value> = blocks
            .map(|(index, block)| match block {
                Value::String(said) => json!({"type": "markdown", "text": said}),
                of => json!({"type": "activity", "text": letters(size(of), index), "order": index}),
            })
            .collect();
        let status = text(case, "status").unwrap_or("complete");
        let mut reply = json!({
            "id": uuid(2), "role": "assistant", "blocks": blocks, "status": status,
            "createdAt": "2027-01-01T12:00:00.000Z",
        });
        if case.get("edits").is_some() {
            let edits = list(case, "edits").iter().enumerate().map(|(index, of)| {
                let file = json!({"path": letters(size(of), index), "kind": "modified"});
                json!({"id": format!("edit-{index}"), "files": [file]})
            });
            reply["fileChanges"] = json!({"revision": 1, "edits": edits.collect::<Vec<_>>()});
        }
        if case.get("pages").is_some() {
            let pages = list(case, "pages").iter().enumerate().map(|(index, of)| {
                json!({
                    "id": format!("page-{index}"), "revision": 1, "title": "A page",
                    "language": "html", "source": letters(size(of), index),
                })
            });
            reply["artifacts"] = pages.collect();
        }
        json!({"id": uuid(0), "title": "A chat", "messages": [
            {"id": uuid(1), "role": "user", "blocks": [{"type": "markdown", "text": "Go on."}]},
            reply,
        ]})
    }
    /// Which of a list are names, and which are there themselves.
    fn named(items: &[Value]) -> Value {
        let name = |item: &Value| {
            if is_name(item) {
                item.clone()
            } else {
                Value::Null
            }
        };
        items.iter().map(name).collect()
    }

    /// The chats of a relay that cut them itself, from its data folder: made whole they are cut the same here.
    /// `RELAY_PIECES_REAL=<a copy of it> cargo test -p agent-studio-core real_chats_are_cut -- --ignored`.
    #[test]
    #[ignore = "reads a copy of a relay's data from RELAY_PIECES_REAL"]
    fn real_chats_are_cut_as_their_relay_cut_them() {
        let Ok(root) = std::env::var("RELAY_PIECES_REAL") else {
            return;
        };
        let root = std::path::Path::new(&root);
        let read = |path: &std::path::Path| -> Value {
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
        };
        let files: Vec<_> = std::fs::read_dir(root.join("chats"))
            .unwrap()
            .flatten()
            .collect();
        let wrong = crate::light::each(&files, |file| {
            let named = read(&file.path())["conversation"].take();
            let mut held = Pieces::default();
            for (hash, _) in names(&named) {
                let piece = read(&root.join("pieces").join(&hash[..2]).join(hash));
                held.insert(hash.to_owned(), piece);
            }
            let whole = whole(&named, &held).unwrap();
            let all = names(&named).len();
            (!same(&cut(whole, &[], &mut held), &named), all)
        });
        let pieces: usize = wrong.iter().map(|(_, all)| all).sum();
        let other = wrong.iter().filter(|(wrong, _)| *wrong).count();
        eprintln!(
            "{} chats with {pieces} pieces, {other} cut otherwise",
            files.len()
        );
        assert!(other == 0 && pieces > 0);
    }

    /// The page cuts by the same rules, and wrote down what it makes of these.
    #[test]
    fn chats_are_cut_as_the_relay_cuts_them() {
        let cases: Value = serde_json::from_str(include_str!("pieces.cases.json")).unwrap();
        for case in list(&cases, "texts") {
            let value: Value = serde_json::from_str(text(case, "text").unwrap()).unwrap();
            assert_eq!(Some(json(&value).as_str()), text(case, "canonical"));
            assert_eq!(Some(name_page(&value).hash.as_str()), text(case, "hash"));
        }
        for steps in list(&cases, "chats") {
            let mut copy: Option<Value> = None;
            for step in steps.as_array().unwrap() {
                let whole_chat = made(step);
                let mut held = Pieces::default();
                let cut = cut(whole_chat.clone(), &[copy.as_ref()], &mut held);
                let reply = &list(&cut, "messages")[1];
                let edits = reply
                    .get("fileChanges")
                    .map_or(&[][..], |c| list(c, "edits"));
                let pages = list(reply, "artifacts").iter();
                let sources: Vec<Value> = pages.map(|page| page["source"].clone()).collect();
                let as_written = json!({
                    "blocks": named(list(reply, "blocks")),
                    "edits": named(edits),
                    "pages": named(&sources),
                });
                assert!(same(&as_written, &step["named"]), "{step}\n{as_written}");
                assert!(whole(&cut, &held).is_ok_and(|chat| chat == whole_chat));
                for (hash, bytes) in names(&cut) {
                    assert_eq!(json(held.get(hash).unwrap()).len(), bytes);
                }
                copy = Some(cut);
            }
        }
    }
}
