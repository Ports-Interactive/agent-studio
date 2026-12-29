//! The chats as the lists hold them, side by side in the workspace's order. The window goes over all of them each time
//! one changes, which is many times a second while agents work: so they lie in one stretch of memory, with what is asked
//! of every one noted beside it, and each says when it changed last.
use crate::model::{Row, limits};
use gpui_kit::SharedString;
use rustc_hash::FxHashMap;
use std::cell::Cell;

/// A chat, and what is asked of all of them.
struct Noted {
    row: Row,
    /// The number of its last change.
    changed: u64,
    archived: bool,
    /// An agent started it, whether it stands apart or not.
    started: bool,
    /// A usage limit holds it, or did when its last reply ended.
    limited: bool,
    /// A reply of it runs.
    runs: bool,
}

impl Noted {
    fn new(row: Row) -> Self {
        // No two changes have the same number, whichever workspace they are of.
        thread_local!(static CHANGES: Cell<u64> = const { Cell::new(0) });
        let changed = CHANGES.get() + 1;
        CHANGES.set(changed);
        Self {
            changed,
            archived: row.archived,
            started: row.started_by.is_some(),
            limited: limits::limited_until(&row).is_some() || limits::held_until(&row).is_some(),
            runs: row.running().is_some(),
            row,
        }
    }
}

#[derive(Default)]
pub struct Rows {
    /// The last of the workspace first: a new chat comes first in that, and moves none here.
    all: Vec<Noted>,
    at: FxHashMap<SharedString, usize>,
    /// The number of the last change.
    last: u64,
}

impl Rows {
    /// These chats, in the workspace's order.
    pub fn of(rows: Vec<Row>) -> Self {
        let mut own = Self::default();
        own.add(rows);
        own
    }

    /// In the workspace's order, as everything here.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Row> + Clone {
        self.all.iter().rev().map(|own| &own.row)
    }

    pub fn ids(&self) -> Vec<SharedString> {
        self.iter().map(|row| row.id.clone()).collect()
    }

    /// Those that are not in History.
    pub fn in_use(&self) -> impl Iterator<Item = &Row> + Clone {
        self.which(|own| !own.archived)
    }

    /// Those an agent started, whether they stand apart or not.
    pub fn started(&self) -> impl Iterator<Item = &Row> + Clone {
        self.which(|own| own.started)
    }

    /// Those a usage limit holds back, or that go on or wait for their user since: none else has a time at which it
    /// changes by itself.
    pub fn limited(&self) -> impl Iterator<Item = &Row> + Clone {
        self.which(|own| own.limited)
    }

    /// The number of the last change, for who asks what changed since (`changed_since`).
    pub fn changes(&self) -> u64 {
        self.last
    }

    /// Those that came or changed after the change `number`, and those with a reply that runs.
    pub fn at_work_or_changed_since(&self, number: u64) -> impl Iterator<Item = &Row> + Clone {
        self.which(move |own| own.runs || own.changed > number)
    }

    /// Those that came or changed after the change `number`.
    pub fn changed_since(&self, number: u64) -> impl Iterator<Item = &Row> + Clone {
        self.which(move |own| own.changed > number)
    }

    fn which<'a>(
        &'a self,
        is: impl Fn(&Noted) -> bool + Clone + 'a,
    ) -> impl Iterator<Item = &'a Row> + Clone {
        let all = self.all.iter().rev();
        all.filter(move |own| is(own)).map(|own| &own.row)
    }

    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn holds(&self, id: &str) -> bool {
        self.at.contains_key(id)
    }

    pub fn get(&self, id: &str) -> Option<&Row> {
        Some(&self.all[*self.at.get(id)?].row)
    }

    fn note(&mut self, row: Row) -> Noted {
        let own = Noted::new(row);
        self.last = own.changed;
        own
    }

    /// Has `row` in the place of the chat it is of, or first, where that is new: answers whether it is.
    pub fn insert(&mut self, row: Row) -> bool {
        match self.at.get(&row.id).copied() {
            Some(at) => {
                self.all[at] = self.note(row);
                false
            }
            None => {
                self.add(vec![row]);
                true
            }
        }
    }

    /// Adds `rows` first, in this order, but for those that are there: each of them takes its place.
    pub fn add(&mut self, rows: Vec<Row>) {
        for row in rows.into_iter().rev() {
            match self.at.get(&row.id).copied() {
                Some(at) => self.all[at] = self.note(row),
                None => {
                    self.at.insert(row.id.clone(), self.all.len());
                    let own = self.note(row);
                    self.all.push(own);
                }
            }
        }
    }

    /// Lets go of these chats, and answers which of them it had.
    pub fn remove(&mut self, ids: &[SharedString]) -> Vec<SharedString> {
        let gone = ids.iter().filter(|id| self.at.remove(*id).is_some());
        let gone: Vec<SharedString> = gone.cloned().collect();
        if !gone.is_empty() {
            self.all.retain(|own| self.at.contains_key(&own.row.id));
            for (at, own) in self.all.iter().enumerate() {
                if let Some(known) = self.at.get_mut(&own.row.id) {
                    *known = at;
                }
            }
        }
        gone
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(id: &str, more: serde_json::Value) -> Row {
        let mut head = json!({ "id": id, "title": id });
        let head = head.as_object_mut().unwrap();
        head.extend(more.as_object().unwrap().clone());
        Row::of_head(head.clone())
    }

    fn plain(id: &str) -> Row {
        row(id, json!({}))
    }

    fn named<'a>(rows: impl Iterator<Item = &'a Row>) -> String {
        rows.map(|row| row.id.to_string()).collect()
    }

    /// Each chat is found where it stands.
    fn is_whole(rows: &Rows) -> bool {
        let known = |row: &Row| rows.get(&row.id).is_some_and(|own| own.is(row));
        rows.iter().all(known) && rows.at.len() == rows.len()
    }

    #[test]
    fn a_new_chat_comes_first_and_one_that_changed_stays_where_it_was() {
        let mut rows = Rows::of(["a", "b", "c"].map(plain).into());
        assert_eq!(named(rows.iter()), "abc");
        assert!(rows.insert(plain("d")));
        assert!(!rows.insert(row("b", json!({ "title": "B" }))));
        rows.add(vec![plain("e"), plain("f")]);
        assert_eq!(named(rows.iter()), "efdabc");
        assert_eq!(rows.get("b").unwrap().title, "B");
        assert_eq!(named(rows.iter().rev()), "cbadfe");
        assert_eq!(rows.ids().len(), 6);
        assert!(is_whole(&rows));
        // Two of one name are one chat.
        rows.add(vec![plain("g"), plain("a"), plain("g")]);
        assert_eq!(named(rows.iter()), "gefdabc");
        assert!(is_whole(&rows));
    }

    #[test]
    fn chats_go_together_and_the_others_keep_their_order() {
        let mut rows = Rows::of(["a", "b", "c", "d", "e"].map(plain).into());
        let gone = rows.remove(&["b".into(), "x".into(), "d".into(), "b".into()]);
        assert_eq!(gone, ["b", "d"]);
        assert_eq!(named(rows.iter()), "ace");
        assert!(is_whole(&rows) && !rows.holds("b"));
        assert!(rows.remove(&["b".into()]).is_empty());
        rows.insert(plain("b"));
        assert_eq!(named(rows.iter()), "bace");
        assert!(is_whole(&rows));
    }

    #[test]
    fn what_changed_since_is_told_by_the_number_of_the_change() {
        let mut rows = Rows::of(["a", "b", "c"].map(plain).into());
        assert_eq!(named(rows.changed_since(0)), "abc");
        let since = rows.changes();
        assert_eq!(named(rows.changed_since(since)), "");
        rows.insert(rows.get("b").unwrap().clone());
        rows.insert(plain("d"));
        assert_eq!(named(rows.changed_since(since)), "db");
        let since = rows.changes();
        rows.remove(&["a".into()]);
        assert_eq!(named(rows.changed_since(since)), "");
        // To whoever followed another workspace, all of this one is new.
        let others = Rows::of(vec![plain("z")]);
        assert_eq!(named(others.changed_since(rows.changes())), "z");
    }

    #[test]
    fn what_is_asked_of_all_chats_goes_by_each_as_it_is_now() {
        let limited = json!({ "archived": true, "messages": [{
            "id": "r", "role": "assistant", "status": "error", "errorKind": "limit",
            "autoContinue": { "state": "waiting", "at": "2026-12-28T10:00:00Z", "held": true },
        }] });
        let read = |id: &str, chat: &serde_json::Value| {
            let mut chat = chat.clone();
            chat["id"] = id.into();
            Row::read(serde_json::from_str(&chat.to_string()).unwrap())
        };
        let started = json!({ "startedBy": { "chatId": "a" } });
        let mut rows = Rows::of(vec![
            plain("a"),
            row("b", started),
            row("c", json!({ "archived": true })),
            read("d", &limited),
        ]);
        assert_eq!(named(rows.in_use()), "ab");
        assert_eq!(named(rows.started()), "b");
        let ends = |row: &Row| limits::limited_until(row).or(limits::held_until(row));
        let told: String = named(rows.iter().filter(|row| ends(row).is_some()));
        assert_eq!(named(rows.limited()), told);
        rows.insert(row("a", json!({ "archived": true })));
        rows.insert(plain("b"));
        assert_eq!(
            (named(rows.in_use()), named(rows.started())),
            ("b".into(), "".into())
        );
        let running =
            json!({ "messages": [{ "id": "r", "role": "assistant", "status": "running" }] });
        rows.insert(read("c", &running));
        let since = rows.changes();
        assert_eq!(named(rows.at_work_or_changed_since(since)), "c");
    }
}
