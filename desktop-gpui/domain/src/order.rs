//! Device-mergeable sidebar positions. Unplaced items keep their natural order.
//! Only moved and unplaced entries get new timestamps, except when concurrent
//! edits left duplicate or reversed anchors.
use crate::{Meta, Properties, Store, iso};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OrderSpace {
    Chats,
    Pinned,
    Folders,
    Computers,
}
impl OrderSpace {
    pub fn key(self) -> &'static str {
        match self {
            Self::Chats => "chats",
            Self::Pinned => "pinned",
            Self::Folders => "folders",
            Self::Computers => "computers",
        }
    }
    fn list(self, meta: &Meta) -> &[Value] {
        meta.get("sidebarOrder")[self.key()]
            .as_array()
            .map_or(&[], Vec::as_slice)
    }
}

const DIGITS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
fn valid(s: &str) -> bool {
    !s.is_empty() && !s.ends_with('0') && s.bytes().all(|b| b.is_ascii_alphanumeric())
}
fn digit(b: u8) -> usize {
    DIGITS
        .iter()
        .position(|&d| d == b)
        .expect("validated base 62")
}

/// Fractional indexing as in sidebar-order.ts. Use a loop so arbitrarily long
/// common prefixes from remote moves cannot consume call-stack space.
fn between(mut low: &str, mut high: Option<&str>) -> String {
    let mut out = String::new();
    if let Some(hi) = high {
        let n = hi
            .bytes()
            .zip(low.bytes().chain(std::iter::repeat(b'0')))
            .take_while(|(a, b)| a == b)
            .count();
        out.push_str(&hi[..n]);
        low = &low[n.min(low.len())..];
        high = Some(&hi[n..]);
    }
    loop {
        let first = low.bytes().next().map_or(0, digit);
        let last = high.map_or(DIGITS.len(), |s| digit(s.as_bytes()[0]));
        let chosen = if high.is_none() && !low.is_empty() && first + 1 < last {
            first + 1
        } else if high.is_some() && low.is_empty() && last > 1 {
            last - 1
        } else if last - first > 1 {
            (first + last).div_ceil(2)
        } else if high.is_some_and(|s| s.len() > 1) {
            last
        } else {
            out.push(char::from(DIGITS[first]));
            low = low.get(1..).unwrap_or_default();
            high = None;
            continue;
        };
        out.push(char::from(DIGITS[chosen]));
        return out;
    }
}
fn distribute(low: &str, high: Option<&str>, ranks: &mut [String]) {
    if ranks.is_empty() {
        return;
    }
    let (left, rest) = ranks.split_at_mut((ranks.len() - 1) / 2);
    let (middle, right) = rest.split_first_mut().unwrap();
    *middle = between(low, high);
    distribute(low, Some(middle), left);
    distribute(middle, high, right);
}

#[derive(Default)]
pub struct OrderIndex<'a> {
    ranks: HashMap<&'a str, &'a str>,
}
impl<'a> OrderIndex<'a> {
    pub fn new(meta: &'a Meta, space: OrderSpace) -> Self {
        let ranks = space
            .list(meta)
            .iter()
            .filter_map(|r| {
                let rank = r["rank"].as_str()?;
                if !valid(rank) {
                    return None;
                }
                Some((r["id"].as_str()?, rank))
            })
            .collect();
        Self { ranks }
    }
    pub fn rank(&self, id: &str) -> Option<&'a str> {
        self.ranks.get(id).copied()
    }
    /// A stable sort keeps the current most-recent-first ordering among unplaced rows.
    pub fn arrange<T>(
        &self,
        items: &mut [T],
        key: impl Fn(&T) -> &str,
        drafts_only: impl Fn(&T) -> bool,
    ) {
        if self.ranks.is_empty() {
            return;
        }
        items.sort_by(|a, b| {
            let order = |item: &T| match self.rank(key(item)) {
                Some(rank) => (1, rank),
                None if drafts_only(item) => (2, ""),
                None => (0, ""),
            };
            let first = order(a);
            first.cmp(&order(b)).then_with(|| {
                if first.0 == 1 {
                    key(a).cmp(key(b))
                } else {
                    std::cmp::Ordering::Equal
                }
            })
        })
    }
}

impl Meta {
    pub fn remove_rank(&mut self, space: OrderSpace, id: &str) {
        if let Some(list) = self
            .extra
            .get_mut("sidebarOrder")
            .and_then(|v| v.get_mut(space.key()))
            .and_then(Value::as_array_mut)
        {
            list.retain(|item| item["id"] != id)
        }
    }
}
impl Store {
    /// 'to' counts positions after removing the source. Ignore obsolete and
    /// invalid lists instead of changing a different group.
    pub fn sidebar_move(
        &mut self,
        space: OrderSpace,
        ids: &[String],
        id: &str,
        to: usize,
        now: u64,
    ) -> bool {
        let Some(from) = ids.iter().position(|s| s == id) else {
            return false;
        };
        let to = to.min(ids.len() - 1);
        if from == to {
            return false;
        }
        let mut seen = HashSet::with_capacity(ids.len());
        if ids.iter().any(|s| s.is_empty() || !seen.insert(s)) {
            return false;
        }
        let mut shown: Vec<_> = ids.iter().map(String::as_str).collect();
        let moved = shown.remove(from);
        shown.insert(to, moved);
        let order = OrderIndex::new(&self.meta, space);
        let mut anchors: Vec<_> = shown
            .iter()
            .map(|&s| if s == moved { None } else { order.rank(s) })
            .collect();
        let mut ranks = anchors.iter().flatten();
        if let Some(mut last) = ranks.next()
            && ranks.any(|r| {
                let crossed = last >= r;
                last = r;
                crossed
            })
        {
            anchors.fill(None);
        }
        let mut entries = space
            .list(&self.meta)
            .iter()
            .filter_map(|v| Some((v["id"].as_str()?.to_string(), v.clone())))
            .collect::<std::collections::BTreeMap<_, _>>();
        let at = iso(now);
        let mut i = 0;
        while i < anchors.len() {
            if anchors[i].is_some() {
                i += 1;
                continue;
            }
            let start = i;
            while i < anchors.len() && anchors[i].is_none() {
                i += 1
            }
            let low = start
                .checked_sub(1)
                .and_then(|idx| anchors[idx])
                .unwrap_or_default();
            let high = anchors.get(i).copied().flatten();
            let mut ranks = vec![String::new(); i - start];
            distribute(low, high, &mut ranks);
            for (&key, rank) in shown[start..i].iter().zip(ranks) {
                entries.insert(key.to_string(), json!({"id":key,"rank":rank,"at":at}));
            }
        }
        let value = self
            .meta_mut()
            .extra
            .entry("sidebarOrder")
            .or_insert_with(|| json!({}));
        if !value.is_object() {
            *value = json!({})
        }
        value[space.key()] = Value::Array(entries.into_values().collect());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_untouched_ranks_and_handles_colliding_anchors() {
        let mut store = Store::default();
        let mut ids = ["a", "b", "c", "d"].map(String::from);
        let space = OrderSpace::Chats;
        assert!(!store.sidebar_move(space, &ids, "c", 2, 1));
        assert!(!store.sidebar_move(space, &ids, "gone", 0, 1));
        assert!(store.sidebar_move(space, &ids, "c", 0, 1));
        OrderIndex::new(&store.meta, space).arrange(&mut ids, String::as_str, |_| false);
        assert_eq!(ids, ["c", "a", "b", "d"]);
        let before = space.list(&store.meta).to_vec();
        assert!(store.sidebar_move(space, &ids, "c", 3, 2));
        let after = space.list(&store.meta);
        assert_eq!(before[0], after[0]);
        assert_ne!(before[2], after[2]);
        let mut ids = ["d", "a", "b", "c"].map(String::from);
        assert!(store.sidebar_move(space, &ids, "c", 0, 4));
        OrderIndex::new(&store.meta, space).arrange(&mut ids, String::as_str, |_| false);
        assert_eq!(ids, ["c", "d", "a", "b"]);
        assert!(space.list(&store.meta).iter().all(|v| v["at"] == iso(4)));
        store.meta_mut().remove_rank(space, "a");
        assert_eq!(space.list(&store.meta).len(), 3);
    }
    #[test]
    fn very_close_moves_and_new_drafts_do_not_require_global_renumbering() {
        let prefix = "z".repeat(100_000);
        let next = between(&prefix, None);
        assert!(valid(&next) && next > prefix);
        let mut values = vec![String::new(); 5000];
        distribute("b", Some("b0001"), &mut values);
        assert!(
            values
                .iter()
                .all(|s| valid(s) && s.as_str() > "b" && s.as_str() < "b0001")
        );
        assert!(values.windows(2).all(|p| p[0] < p[1]));
        let mut items = ["draft", "placed", "new", "other"];
        let order = OrderIndex {
            ranks: HashMap::from([("placed", "Q")]),
        };
        order.arrange(&mut items, |id| id, |&id| id == "draft");
        assert_eq!(items, ["new", "other", "placed", "draft"]);
    }
}
