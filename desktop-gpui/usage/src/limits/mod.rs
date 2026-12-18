//! Attribute the movement of each account's limit to its active conversations.
//! A copied run counts once across the workspace, and in every chat holding it.
mod climbs;
mod fit;
mod map;
mod totals;
use crate::{LimitWindow, ReplyRecord, UsageSnapshot, replies::ReplyReader, windows::date_ms};
use fit::Evidence;
use indexmap::{IndexMap, IndexSet};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashMap, sync::Arc};
use studio_domain::{Chat, Fleet, Provider};
pub use totals::*;

const SAME_RESET_MS: u64 = 5 * 60_000;
const RATE_POINTS: f64 = 2.;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitUse {
    pub account: String,
    pub account_name: String,
    pub window: String,
    pub label: String,
    pub reset: Option<u64>,
    pub percent: f64,
    pub alone: f64,
    pub left: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LimitPart {
    pub record: Arc<ReplyRecord>,
    pub window: String,
    pub label: String,
    pub from: f64,
    pub to: f64,
    pub percent: f64,
    pub cost: Option<f64>,
}

pub type LimitUses = Arc<Vec<LimitUse>>;
pub type LimitMap = IndexMap<String, LimitUses>;
pub type LineWeights = IndexMap<String, f64>;
pub type LimitWeights = IndexMap<String, LineWeights>;
type Differences = Vec<(String, Option<LimitUses>)>;

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitUseEstimate {
    pub by_run: LimitMap,
    pub by_chat: LimitMap,
    pub weights: LimitWeights,
}
impl LimitUseEstimate {
    pub fn run(&self, id: &str) -> &[LimitUse] {
        self.by_run.get(id).map_or(&[], |u| u.as_slice())
    }
    pub fn chat(&self, id: &str) -> &[LimitUse] {
        self.by_chat.get(id).map_or(&[], |u| u.as_slice())
    }
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LimitChanges {
    pub runs: Differences,
    pub chats: Differences,
    pub weights: LimitWeights,
}
impl LimitChanges {
    pub fn apply(self, estimate: &mut LimitUseEstimate) {
        for (map, changes) in [
            (&mut estimate.by_run, self.runs),
            (&mut estimate.by_chat, self.chats),
        ] {
            for (id, uses) in changes {
                if let Some(uses) = uses {
                    map.insert(id, uses);
                } else {
                    map.swap_remove(&id);
                }
            }
        }
        estimate.weights = self.weights;
    }
}

/// Accept both the second-based provider clock and historical millisecond
/// records here. The main live account window wire protocol still uses seconds.
pub fn attribution_reset_ms(value: &Value) -> Option<u64> {
    match value {
        Value::String(s) => date_ms(s),
        Value::Number(n) => n.as_f64().map(|t| {
            if t < 1e12 {
                (t * 1000.).round() as u64
            } else {
                t.round() as u64
            }
        }),
        _ => None,
    }
    .filter(|ms| *ms > 0)
}
fn same_reset(a: Option<u64>, b: Option<u64>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => a.abs_diff(b) <= SAME_RESET_MS,
        _ => false,
    }
}

pub fn window_share(uses: &[LimitUse], account: &str, window: &LimitWindow) -> f64 {
    let Some(reset) = attribution_reset_ms(&window.resets_at) else {
        return 0.;
    };
    uses.iter()
        .filter(|u| {
            u.account == account && u.window == window.id && same_reset(u.reset, Some(reset))
        })
        .map(|u| u.left)
        .sum()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountKey {
    pub key: String,
    pub name: String,
}

pub fn account_key(
    fleet: &Fleet,
    connection: Option<&str>,
    provider: Provider,
    label: Option<&str>,
) -> AccountKey {
    let owner = connection
        .filter(|s| !s.is_empty())
        .and_then(|id| fleet.owner(id));
    let named = |provider: Provider, name: &str| AccountKey {
        key: format!("{}:{}", provider.id(), name.trim().to_lowercase()),
        name: name.to_owned(),
    };
    if let Some(owner) = owner {
        named(owner.provider, &owner.name)
    } else if let Some(label) = label.filter(|s| !s.trim().is_empty()) {
        named(provider, label)
    } else {
        AccountKey {
            key: format!("{}:{}", provider.id(), connection.unwrap_or("default")),
            name: String::new(),
        }
    }
}

fn add(map: &mut LimitMap, id: &str, item: &LimitUse) {
    let uses = if let Some(list) = map.get_mut(id) {
        list
    } else {
        map.insert(id.to_owned(), Arc::new(vec![item.clone()]));
        return;
    };
    let list = Arc::make_mut(uses);
    if let Some(row) = list.iter_mut().find(|u| {
        u.account == item.account && u.window == item.window && same_reset(u.reset, item.reset)
    }) {
        row.percent += item.percent;
        row.alone += item.alone;
        row.left += item.left;
    } else {
        list.push(item.clone());
    }
}

fn same_use(a: &LimitUse, b: &LimitUse) -> bool {
    a.account == b.account
        && a.account_name == b.account_name
        && a.window == b.window
        && a.label == b.label
        && a.reset == b.reset
        && (a.percent - b.percent).abs() < 1e-9
        && (a.alone - b.alone).abs() < 1e-9
        && (a.left - b.left).abs() < 1e-9
}

fn differences(was: &LimitMap, now: &mut LimitMap) -> Differences {
    let mut changes = Vec::new();
    for (id, uses) in now.iter_mut() {
        if let Some(old) = was.get(id).filter(|old| {
            old.len() == uses.len() && old.iter().zip(uses.iter()).all(|(a, b)| same_use(a, b))
        }) {
            *uses = old.clone();
        } else {
            changes.push((id.clone(), Some(uses.clone())));
        }
    }
    changes.extend(
        was.keys()
            .filter(|id| !now.contains_key(*id))
            .map(|id| (id.clone(), None)),
    );
    changes
}

#[derive(Default)]
pub(crate) struct Fits(HashMap<String, (Evidence, Option<LineWeights>)>);

/// Stateful worker-side cache. Supply only changed chats and retain their full
/// display order for deterministic selection among conflict copies and forks.
#[derive(Default)]
pub struct LimitEstimator {
    chats: HashMap<String, ReplyReader>,
    current: LimitUseEstimate,
    fits: Fits,
}
impl LimitEstimator {
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    pub fn put(&mut self, chat: &Chat) -> bool {
        self.chats.entry(chat.id.clone()).or_default().put(chat)
    }
    pub fn remove(&mut self, id: &str) -> bool {
        self.chats.remove(id).is_some()
    }
    pub(crate) fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        self.chats.retain(|id, _| keep(id));
    }
    pub(crate) fn has_open(&self) -> bool {
        self.chats
            .values()
            .any(|chat| chat.records.iter().any(|record| record.end.is_none()))
    }
    pub(crate) fn cost_facts(
        &mut self,
        order: &[String],
        fleet: &Fleet,
        live: &[UsageSnapshot],
        now_ms: u64,
    ) -> crate::CostFacts {
        let records = self.records(order);
        let mut parts = Vec::new();
        // Reuse the verified model weights learned in estimate(). The hourly
        // allocation is materialized only when the cost page is requested.
        self.fits
            .calculate(&records, fleet, live, now_ms, Some(&mut parts));
        crate::CostFacts::from_parts(
            &records,
            fleet,
            now_ms,
            &crate::CostCalendar::default(),
            &parts,
        )
    }
    pub fn current(&self) -> &LimitUseEstimate {
        &self.current
    }
    pub fn records(&self, order: &[String]) -> Vec<Arc<ReplyRecord>> {
        order
            .iter()
            .filter_map(|id| self.chats.get(id))
            .flat_map(|chat| chat.records.iter().cloned())
            .collect()
    }
    pub fn estimate(
        &mut self,
        order: &[String],
        fleet: &Fleet,
        live: &[UsageSnapshot],
        now_ms: u64,
    ) -> LimitChanges {
        let records = self.records(order);
        let mut next = self.fits.calculate(&records, fleet, live, now_ms, None);
        let changes = LimitChanges {
            runs: differences(&self.current.by_run, &mut next.by_run),
            chats: differences(&self.current.by_chat, &mut next.by_chat),
            weights: next.weights.clone(),
        };
        self.current = next;
        changes
    }
}

pub fn estimate_limit_use(
    records: &[Arc<ReplyRecord>],
    fleet: &Fleet,
    live: &[UsageSnapshot],
    now_ms: u64,
    parts: Option<&mut Vec<LimitPart>>,
) -> LimitUseEstimate {
    Fits::default().calculate(records, fleet, live, now_ms, parts)
}

#[derive(Clone, Copy)]
struct Entry<'a> {
    record: &'a Arc<ReplyRecord>,
    end: f64,
    line: &'a str,
    worked: f64,
}
struct Share<'a> {
    entry: Entry<'a>,
    cost: f64,
}
struct Climb<'a> {
    points: f64,
    left: f64,
    reset: Option<u64>,
    window: usize,
    start: f64,
    end: f64,
    shared: Vec<Share<'a>>,
    priced: bool,
}
struct Limit<'a> {
    key: String,
    account: String,
    account_name: String,
    id: String,
    label: String,
    windows: usize,
    climbs: Vec<Climb<'a>>,
    pending: Option<Climb<'a>>,
}
