//! The order of the sidebar's chats and folders (src/lib/sidebar-order.ts). Each list keeps a rank per
//! item its user moved. A chat without one was never placed and comes first, the one used last atop, so
//! a new chat shows at the top until it is placed. A folder keeps its place whatever its chats do
//! (requested 2026-12-26: "I want their position to be consistent"): one without a rank stands after
//! those with one, by when it was first used, so that a new folder comes last and moves no other. Ranks
//! are fractions written in base 62, so a move writes only the moved item and the items of its list that
//! had none, and two devices merge their moves item by item.
use crate::{
    format::{self, Millis},
    model::settings::{SidebarOrder, list_of},
};
use gpui_kit::SharedString;
use serde_json::{Map, Value, json};
use std::collections::HashMap;

/// The lists the sidebar orders: a folder's chats (the same order in Active and in every History
/// session), the pinned chats and the folders, whichever computer they are on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Space {
    Chats,
    Pinned,
    Folders,
}

impl Space {
    fn name(self) -> &'static str {
        match self {
            Self::Chats => "chats",
            Self::Pinned => "pinned",
            Self::Folders => "folders",
        }
    }
}

/// Digits in the order of their bytes, so that ranks compare as text.
const DIGITS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// A list's ranks, by item.
pub type Ranks = HashMap<SharedString, SharedString>;

/// Where a folder stands among those never placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Came {
    /// The chats without a project folder follow the projects.
    pub standalone: bool,
    /// It holds no more than unsent drafts: it comes after those in use, as it will once one is sent.
    pub unsent: bool,
    /// When its first chat began.
    pub at: Millis,
}

/// Each list's ranks, so that a sidebar of many chats looks each one up at once.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Order {
    pub chats: Ranks,
    pub pinned: Ranks,
    pub folders: Ranks,
    /// Where each folder stands without a rank, by its id.
    pub came: HashMap<SharedString, Came>,
}

impl Order {
    pub fn new(order: &SidebarOrder) -> Self {
        let index = |ranks: &[crate::model::settings::Rank]| -> Ranks {
            let ranks = ranks.iter();
            ranks
                .map(|rank| (rank.id.clone(), rank.rank.clone()))
                .collect()
        };
        Self {
            chats: index(&order.chats),
            pinned: index(&order.pinned),
            folders: index(&order.folders),
            came: HashMap::new(),
        }
    }

    /// Puts folders as every list has them: those their user placed first, in the order given, and after
    /// them the others as they came.
    pub fn settle<T>(&self, folders: &mut [T], id: impl Fn(&T) -> &SharedString) {
        folders.sort_by(|a, b| self.place(id(a)).cmp(&self.place(id(b))));
    }

    fn place<'a>(&'a self, folder: &'a SharedString) -> impl Ord + 'a {
        let rank = self.folders.get(folder);
        let came = self.came.get(folder).filter(|_| rank.is_none());
        // Two of one rank stand by their ids, so that every device shows the same.
        (rank.is_none(), rank, came.is_none(), came, folder)
    }
}

/// Puts chats as the sidebar lists them: those without a rank first, in the order given, then the
/// ranked ones by rank, items of equal rank by id, so that every device shows the same.
pub fn arrange<T>(items: &mut [T], ranks: &Ranks, id: impl Fn(&T) -> &SharedString) {
    if ranks.is_empty() {
        return;
    }
    items.sort_by(|a, b| {
        let (a, b) = (id(a), id(b));
        match (ranks.get(a), ranks.get(b)) {
            (Some(one), Some(other)) => one.cmp(other).then_with(|| a.cmp(b)),
            (one, other) => one.is_some().cmp(&other.is_some()),
        }
    });
}

fn digit(text: &str) -> usize {
    let first = text.as_bytes().first();
    first.map_or(0, |first| {
        DIGITS
            .iter()
            .position(|digit| digit == first)
            .unwrap_or_default()
    })
}

fn letter(at: usize) -> String {
    char::from(DIGITS[at]).to_string()
}

/// A rank between `low` and `high`, an empty `low` standing for zero and no `high` for one: the
/// middle of the digits they differ in, one digit longer only when they are adjacent (David
/// Greenspan's fractional indexing).
fn between(low: &str, high: Option<&str>) -> String {
    if let Some(high) = high {
        // The digits both share stay; a missing digit of `low` reads as zero.
        let low_at = |at: usize| low.as_bytes().get(at).copied().unwrap_or(b'0');
        let digits = high.bytes().enumerate();
        let shared = digits
            .take_while(|(at, digit)| low_at(*at) == *digit)
            .count();
        if shared > 0 {
            let rest = low.get(shared..).unwrap_or("");
            return format!(
                "{}{}",
                &high[..shared],
                between(rest, Some(&high[shared..]))
            );
        }
    }
    let first = digit(low);
    let last = high.map_or(DIGITS.len(), digit);
    // Beside an end, a step of one digit rather than half the room left, so that items moved to the
    // top or the bottom again and again lengthen their ranks by a digit every thirty moves.
    match high {
        None if !low.is_empty() && first + 1 < last => return letter(first + 1),
        Some(_) if low.is_empty() && last > 1 => return letter(last - 1),
        _ => {}
    }
    if last - first > 1 {
        return letter((first + last).div_ceil(2));
    }
    if let Some(high) = high.filter(|high| high.len() > 1) {
        return high[..1].to_owned();
    }
    format!(
        "{}{}",
        letter(first),
        between(low.get(1..).unwrap_or(""), None)
    )
}

/// `count` ascending ranks between `low` and `high`, spread so that later moves stay short.
pub fn ranks_between(low: Option<&str>, high: Option<&str>, count: usize) -> Vec<String> {
    if count == 0 {
        return Vec::new();
    }
    let middle = between(low.unwrap_or(""), high);
    let before = (count - 1) / 2;
    let mut ranks = ranks_between(low, Some(middle.as_str()), before);
    let after = ranks_between(Some(middle.as_str()), high, count - 1 - before);
    ranks.push(middle);
    ranks.extend(after);
    ranks
}

/// The ranks a move of `id` to position `to` of a list the sidebar shows as `ids` gives, by item,
/// `to` counting the positions of the list without it; none where nothing moves (`withMove`). The
/// moved item takes a rank between its new neighbours, and every other item of the list without
/// one takes one around them, so that the list keeps the order it now shows wherever its items are
/// listed. A list whose ranks are out of order, as moves of one list on two devices at once can
/// leave it, is ranked again whole.
fn moved(
    ranks: &Ranks,
    ids: &[SharedString],
    id: &str,
    to: usize,
) -> Option<Vec<(SharedString, String)>> {
    let from = ids.iter().position(|item| item == id)?;
    let mut shown = ids.to_vec();
    let item = shown.remove(from);
    let target = to.min(shown.len());
    if target == from {
        return None;
    }
    shown.insert(target, item);
    let kept = |item: &SharedString| ranks.get(item).filter(|_| *item != id);
    let held: Vec<&SharedString> = shown.iter().filter_map(kept).collect();
    let mut placed = Vec::new();
    if !held.is_sorted_by(|a, b| a < b) {
        let whole = ranks_between(None, None, shown.len());
        return Some(shown.into_iter().zip(whole).collect());
    }
    let mut start = 0;
    while start < shown.len() {
        if kept(&shown[start]).is_some() {
            start += 1;
            continue;
        }
        // A run of items without a rank of their own takes ranks between the ranked items around it.
        let run = shown[start..]
            .iter()
            .take_while(|item| kept(item).is_none());
        let end = start + run.count();
        let low = start.checked_sub(1).and_then(|at| kept(&shown[at]));
        let high = shown.get(end).and_then(kept);
        let new = ranks_between(
            low.map(|low| low.as_ref()),
            high.map(|high| high.as_ref()),
            end - start,
        );
        placed.extend(shown[start..end].iter().cloned().zip(new));
        start = end;
    }
    Some(placed)
}

/// The same move among all folders that were placed, of which a list shows some: `ids` with those out
/// of sight, and the position there, beside the one `id` was moved past last. So a folder nobody sees
/// changes places with none.
fn among_all(
    ranks: &Ranks,
    ids: &[SharedString],
    id: &str,
    to: usize,
) -> Option<(Vec<SharedString>, usize)> {
    let from = ids.iter().position(|item| item == id)?;
    let others: Vec<&SharedString> = ids.iter().filter(|item| *item != id).collect();
    let to = to.min(others.len());
    if to == from {
        return None;
    }
    let mut placed: Vec<(&SharedString, &SharedString)> =
        ranks.iter().map(|(item, rank)| (rank, item)).collect();
    placed.sort_unstable();
    // Those never placed stand after all that were.
    let new = ids.iter().filter(|item| !ranks.contains_key(*item));
    let all: Vec<SharedString> = placed
        .into_iter()
        .map(|(_, item)| item)
        .chain(new)
        .cloned()
        .collect();
    let down = usize::from(to > from);
    let beside = others[to - down];
    let at = all
        .iter()
        .filter(|item| *item != id)
        .position(|item| item == beside)?;
    Some((all, at + down))
}

/// The list `space` of the order as it is saved.
fn saved(raw: &mut Map<String, Value>, space: Space) -> &mut Vec<Value> {
    let order = raw.entry("sidebarOrder").or_insert_with(|| json!({}));
    if !order.is_object() {
        *order = json!({});
    }
    let order = order.as_object_mut().expect("it was made an object");
    list_of(order, space.name())
}

/// Moves `id` to position `to` of a list the sidebar shows as `ids`, in the settings as they are
/// saved. Answers whether it moved.
pub fn put(
    raw: &mut Map<String, Value>,
    space: Space,
    ids: &[SharedString],
    id: &str,
    to: usize,
    now: Millis,
) -> bool {
    let known = saved(raw, space).iter().filter_map(|rank| {
        let text = |name: &str| rank[name].as_str().map(|text| text.to_owned().into());
        Some((text("id")?, text("rank")?))
    });
    let ranks: Ranks = known.collect();
    let placed = match space {
        Space::Folders => {
            among_all(&ranks, ids, id, to).and_then(|(all, to)| moved(&ranks, &all, id, to))
        }
        _ => moved(&ranks, ids, id, to),
    };
    let Some(placed) = placed else {
        return false;
    };
    let list = saved(raw, space);
    list.retain(|rank| !placed.iter().any(|(id, _)| rank["id"] == id.as_ref()));
    let at = format::iso(now);
    list.extend(
        placed
            .into_iter()
            .map(|(id, rank)| json!({ "id": id, "rank": rank, "at": at })),
    );
    // The order every device stores them in, by item.
    list.sort_by(|a, b| {
        let id = |rank: &Value| rank["id"].as_str().map(str::to_owned);
        id(a).cmp(&id(b))
    });
    true
}

/// Forgets the places of `ids` in the list `space`: a deleted chat's, or a chat's among the pinned
/// ones once it is pinned again or unpinned, so that a chat pinned anew leads them.
pub fn forget(raw: &mut Map<String, Value>, space: Space, ids: &[SharedString]) {
    let holds = raw
        .get("sidebarOrder")
        .and_then(|order| order[space.name()].as_array())
        .is_some_and(|list| list.iter().any(|rank| names(rank, ids)));
    if holds {
        saved(raw, space).retain(|rank| !names(rank, ids));
    }
}

fn names(rank: &Value, ids: &[SharedString]) -> bool {
    let id = rank["id"].as_str();
    id.is_some_and(|id| ids.iter().any(|gone| gone == id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(names: &[&str]) -> Vec<SharedString> {
        names.iter().map(|name| (*name).to_owned().into()).collect()
    }

    fn shown(raw: &Map<String, Value>, list: &[SharedString]) -> Vec<SharedString> {
        let order = raw.get("sidebarOrder").cloned().unwrap_or_default();
        let order: SidebarOrder = serde_json::from_value(order).unwrap_or_default();
        let mut list = list.to_vec();
        arrange(&mut list, &Order::new(&order).chats, |id| id);
        list
    }

    fn is_rank(rank: &str) -> bool {
        rank.bytes().all(|digit| DIGITS.contains(&digit))
            && !rank.ends_with('0')
            && !rank.is_empty()
    }

    #[test]
    fn ranks_spread_between_any_two() {
        let ends = [
            (None, None),
            (None, Some("V")),
            (Some("V"), None),
            (Some("1"), Some("2")),
            (Some("V"), Some("V1")),
            (Some("0V"), Some("1")),
            (Some("zz"), None),
            (None, Some("01")),
        ];
        for (low, high) in ends {
            for count in [1, 2, 3, 10, 61, 200] {
                let ranks = ranks_between(low, high, count);
                assert_eq!(ranks.len(), count);
                assert!(ranks.is_sorted_by(|a, b| a < b), "{ranks:?}");
                assert!(ranks.iter().all(|rank| is_rank(rank)), "{ranks:?}");
                assert!(low.is_none_or(|low| ranks[0].as_str() > low));
                assert!(high.is_none_or(|high| ranks[count - 1].as_str() < high));
            }
        }
        // Placed first, or last, again and again, an item's rank grows slowly.
        let mut first = ranks_between(None, None, 1).remove(0);
        let mut last = first.clone();
        for _ in 0..300 {
            first = ranks_between(None, Some(first.as_str()), 1).remove(0);
            last = ranks_between(Some(last.as_str()), None, 1).remove(0);
        }
        assert!(first.len() < 15 && last.len() < 15, "{first} {last}");
    }

    #[test]
    fn folders_stand_as_they_were_placed_and_then_as_they_came() {
        let came = |at: Millis| Came {
            standalone: false,
            unsent: false,
            at,
        };
        let draft = Came {
            unsent: true,
            ..came(2)
        };
        let alone = Came {
            standalone: true,
            ..came(0)
        };
        let all = [
            ("old", came(1)),
            ("new", came(9)),
            ("draft", draft),
            ("standalone", alone),
            ("placed", came(5)),
            ("first", came(7)),
            ("twin", came(1)),
        ];
        let ranks = |ranks: &[(&str, &str)]| -> Ranks {
            let own = |(id, rank): &(&str, &str)| (ids(&[id]).remove(0), ids(&[rank]).remove(0));
            ranks.iter().map(own).collect()
        };
        let mut order = Order {
            folders: ranks(&[("placed", "V"), ("first", "G")]),
            came: all
                .into_iter()
                .map(|(id, came)| (id.into(), came))
                .collect(),
            ..Order::default()
        };
        let list = ids(&[
            "unknown",
            "old",
            "new",
            "draft",
            "standalone",
            "placed",
            "first",
            "twin",
        ]);
        let settled = |order: &Order, mut list: Vec<SharedString>| {
            order.settle(&mut list, |id| id);
            list
        };
        let expected = ids(&[
            "first",
            "placed",
            "old",
            "twin",
            "new",
            "draft",
            "standalone",
            "unknown",
        ]);
        assert_eq!(settled(&order, list.clone()), expected);
        let turned = list.iter().rev().cloned().collect();
        assert_eq!(settled(&order, turned), expected);
        // Those of one rank stand by their ids, whenever they came.
        order.folders.extend(ranks(&[("old", "V"), ("new", "V")]));
        let tied = settled(&order, list);
        assert_eq!(tied[..4], ids(&["first", "new", "old", "placed"]));
    }

    #[test]
    fn a_folder_that_is_moved_changes_the_place_of_no_other() {
        let mut seed: u64 = 11;
        let mut next = move |below: usize| {
            seed = (seed * 1_103_515_245 + 12_345) % (1 << 31);
            (seed as f64 / (1u64 << 31) as f64 * below as f64) as usize
        };
        let mut raw = Map::new();
        let mut came: HashMap<SharedString, Came> = HashMap::new();
        let order_of = |raw: &Map<String, Value>, came: &HashMap<SharedString, Came>| {
            let order = raw.get("sidebarOrder").cloned().unwrap_or_default();
            let order: SidebarOrder = serde_json::from_value(order).unwrap_or_default();
            Order {
                came: came.clone(),
                ..Order::new(&order)
            }
        };
        let list = |raw: &Map<String, Value>, came: &HashMap<SharedString, Came>| {
            let mut all: Vec<SharedString> = came.keys().cloned().collect();
            order_of(raw, came).settle(&mut all, |id| id);
            all
        };
        for step in 0..600usize {
            // From time to time another folder is used for the first time, or two devices placed two alike.
            if step % 20 == 0 {
                let own = Came {
                    standalone: step % 60 == 0,
                    unsent: false,
                    at: step as Millis,
                };
                came.insert(format!("folder-{step}").into(), own);
            }
            let ranks = raw
                .get_mut("sidebarOrder")
                .and_then(|order| order["folders"].as_array_mut());
            if let Some([one, other, ..]) = ranks.filter(|_| step % 97 == 50).map(Vec::as_mut_slice)
            {
                other["rank"] = one["rank"].clone();
            }
            let (before, placed) = (list(&raw, &came), order_of(&raw, &came).folders);
            // A tab shows those that hold chats there now.
            let shown: Vec<_> = before.iter().filter(|_| next(10) < 4).cloned().collect();
            if shown.is_empty() {
                continue;
            }
            let (from, to) = (next(shown.len()), next(shown.len()));
            let id = shown[from].clone();
            let moved = put(&mut raw, Space::Folders, &shown, &id, to, 0);
            assert_eq!(moved, from != to, "step {step}");
            let mut expected = shown.clone();
            let item = expected.remove(from);
            expected.insert(to, item);
            let after = list(&raw, &came);
            let of = |list: &[SharedString], which: &dyn Fn(&SharedString) -> bool| {
                let own = list.iter().filter(|id| which(id));
                own.cloned().collect::<Vec<_>>()
            };
            let in_sight = |own: &SharedString| shown.contains(own);
            assert_eq!(of(&after, &in_sight), expected, "step {step}");
            // Those placed before stay as they were, and so do the new ones out of sight, behind them.
            let others = |own: &SharedString| *own != id && placed.contains_key(own);
            let new = |own: &SharedString| !placed.contains_key(own) && !shown.contains(own);
            for which in [&others as &dyn Fn(&SharedString) -> bool, &new] {
                assert_eq!(of(&after, which), of(&before, which), "step {step}");
            }
            if moved {
                let ranks = order_of(&raw, &came).folders;
                assert!(shown.iter().all(|own| ranks.contains_key(own)));
                let apart: std::collections::HashSet<_> = ranks.values().collect();
                assert_eq!(apart.len(), ranks.len(), "step {step}");
            }
        }
        let ranks = raw["sidebarOrder"]["folders"].as_array().unwrap().iter();
        let lengths = ranks.map(|rank| rank["rank"].as_str().unwrap().len());
        let lengths: Vec<usize> = lengths.collect();
        assert!(lengths.len() > 20 && lengths.iter().all(|length| *length < 40));
    }

    #[test]
    fn chats_without_a_rank_come_first() {
        let ranks: Ranks = [("c", "V"), ("a", "G"), ("d", "V")]
            .map(|(id, rank)| (id.into(), rank.into()))
            .into();
        let mut list = ids(&["a", "x", "c", "y", "d"]);
        arrange(&mut list, &ranks, |id| id);
        assert_eq!(list, ids(&["x", "y", "a", "c", "d"]));
    }

    #[test]
    fn a_move_keeps_the_order_it_shows() {
        let mut raw = Map::new();
        let list = ids(&["a", "b", "c", "d"]);
        assert!(!put(&mut raw, Space::Chats, &list, "b", 1, 0));
        assert!(!put(&mut raw, Space::Chats, &list, "missing", 0, 0));
        // The first move ranks the whole list as it now shows.
        assert!(put(&mut raw, Space::Chats, &list, "d", 0, 0));
        assert_eq!(shown(&raw, &list), ids(&["d", "a", "b", "c"]));
        let ranks = raw["sidebarOrder"]["chats"].as_array().unwrap().clone();
        let order: Vec<_> = ranks.iter().map(|rank| rank["id"].clone()).collect();
        assert_eq!(order, ["a", "b", "c", "d"]);
        // A new item comes first; moving another ranks it too, where it shows, and nothing else.
        let more = ids(&["e", "a", "b", "c", "d"]);
        let now = shown(&raw, &more);
        assert_eq!(now, ids(&["e", "d", "a", "b", "c"]));
        assert!(put(&mut raw, Space::Chats, &now, "b", 4, 1000));
        assert_eq!(shown(&raw, &more), ids(&["e", "d", "a", "c", "b"]));
        let changed: Vec<_> = raw["sidebarOrder"]["chats"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|rank| !ranks.contains(rank))
            .map(|rank| rank["id"].clone())
            .collect();
        assert_eq!(changed, ["b", "e"]);
        forget(&mut raw, Space::Chats, &ids(&["d"]));
        assert_eq!(shown(&raw, &more), ids(&["d", "e", "a", "c", "b"]));
        let before = raw.clone();
        forget(&mut raw, Space::Pinned, &ids(&["d"]));
        assert_eq!(raw, before);
    }

    #[test]
    fn ranks_out_of_order_are_given_again() {
        let tied = |id: &str, rank: &str| json!({ "id": id, "rank": rank, "at": "x" });
        let mut raw = Map::new();
        let chats = [("a", "V"), ("b", "V"), ("c", "V"), ("elsewhere", "G")];
        let chats: Vec<Value> = chats.iter().map(|(id, rank)| tied(id, rank)).collect();
        raw.insert("sidebarOrder".into(), json!({ "chats": chats }));
        let list = ids(&["a", "b", "c"]);
        assert!(put(&mut raw, Space::Chats, &list, "c", 1, 0));
        assert_eq!(shown(&raw, &list), ids(&["a", "c", "b"]));
        // An item listed elsewhere keeps its place.
        let ranks = raw["sidebarOrder"]["chats"].as_array().unwrap();
        assert!(ranks.contains(&tied("elsewhere", "G")));
    }

    #[test]
    fn every_move_shows_as_it_was_made() {
        let mut seed: u64 = 7;
        let mut next = move |below: usize| {
            seed = (seed * 1_103_515_245 + 12_345) % (1 << 31);
            (seed as f64 / (1u64 << 31) as f64 * below as f64) as usize
        };
        let mut raw = Map::new();
        let mut all: Vec<SharedString> = (0..8).map(|at| format!("chat-{at}").into()).collect();
        for step in 0..600 {
            // From time to time a new chat arrives without a rank, or one goes.
            if step % 37 == 5 {
                all.insert(0, format!("new-{step}").into());
            }
            if step % 53 == 11 {
                let gone = all.remove(next(all.len()));
                forget(&mut raw, Space::Chats, &[gone]);
            }
            let mut list = shown(&raw, &all);
            let (from, to) = (next(list.len()), next(list.len()));
            put(&mut raw, Space::Chats, &list, &list[from].clone(), to, 0);
            let item = list.remove(from);
            list.insert(to, item);
            assert_eq!(shown(&raw, &all), list, "step {step}");
        }
        let ranks = raw["sidebarOrder"]["chats"].as_array().unwrap().iter();
        let longest = ranks.map(|rank| rank["rank"].as_str().unwrap().len()).max();
        assert!(longest.unwrap() < 40);
    }
}
