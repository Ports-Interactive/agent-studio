use super::{
    Arc, Entry, Evidence, Fits, Fleet, HashMap, IndexMap, IndexSet, Limit, LimitPart, LimitUse,
    LimitUseEstimate, Provider, ReplyRecord, UsageSnapshot, account_key, add, attribution_reset_ms,
    climbs::Sample,
};
use serde_json::Value;

struct Account<'a> {
    name: String,
    provider: Provider,
    entries: Vec<Entry<'a>>,
    samples: IndexMap<&'a str, Vec<Sample<'a>>>,
}

fn model_line(model: &str) -> &str {
    model
        .split(|c: char| !c.is_ascii_lowercase())
        .find(|s| {
            matches!(
                *s,
                "opus"
                    | "sonnet"
                    | "fable"
                    | "haiku"
                    | "mythos"
                    | "astra"
                    | "sol"
                    | "luna"
                    | "terra"
            )
        })
        .unwrap_or(model)
}

fn display_label(label: &str) -> String {
    if let Some((line, rest)) = label.split_once(" · ") {
        if rest.to_lowercase().contains(&line.to_lowercase()) {
            return rest.to_owned();
        }
    } else if let Some(minutes) = label
        .strip_suffix("-minute")
        .filter(|n| n.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|s| s.parse::<u64>().ok())
        && minutes >= 1440
        && minutes.is_multiple_of(1440)
    {
        return format!("{}-day", minutes / 1440);
    }
    label.to_owned()
}

impl<'a> Account<'a> {
    fn sample(
        &mut self,
        time: f64,
        id: &'a str,
        label: &'a str,
        used: Option<f64>,
        reset: &Value,
        model: Option<&'a str>,
    ) {
        let Some(pct) = used.filter(|p| p.is_finite()) else {
            return;
        };
        self.samples.entry(id).or_default().push(Sample {
            time,
            pct,
            reset: attribution_reset_ms(reset),
            label,
            model,
        });
    }

    fn read(mut self, account: String, limits: &mut Vec<Limit<'a>>) {
        self.entries
            .sort_by(|a, b| a.record.start.total_cmp(&b.record.start));
        for (id, mut samples) in self.samples {
            samples.sort_by(|a, b| a.time.total_cmp(&b.time).then(a.pct.total_cmp(&b.pct)));
            let Some(last) = samples.last() else {
                continue;
            };
            let model = last
                .model
                .or_else(|| last.label.split_once(" · ").map(|(line, _)| line))
                .filter(|m| !m.is_empty())
                .map(str::to_lowercase);
            let mut limit = Limit {
                key: format!("{} {id}", self.provider.id()),
                account: account.clone(),
                account_name: self.name.clone(),
                id: id.to_owned(),
                label: display_label(last.label),
                windows: 0,
                climbs: Vec::new(),
                pending: None,
            };
            limit.trace(&self.entries, &samples, model.as_deref());
            limits.push(limit);
        }
    }
}

impl Fits {
    pub fn calculate(
        &mut self,
        records: &[Arc<ReplyRecord>],
        fleet: &Fleet,
        live: &[UsageSnapshot],
        now_ms: u64,
        mut parts: Option<&mut Vec<LimitPart>>,
    ) -> LimitUseEstimate {
        let mut holders = IndexMap::<&str, IndexSet<&str>>::new();
        let mut accounts = IndexMap::new();
        let mut lines = HashMap::new();
        for record in records {
            let chats = holders.entry(&record.run).or_default();
            let first = chats.is_empty();
            chats.insert(&record.conversation_id);
            if !first {
                continue;
            }
            let key = account_key(
                fleet,
                record.connection_id.as_deref(),
                record.provider,
                record.account_label.as_deref(),
            );
            let account = accounts.entry(key.key).or_insert_with(|| Account {
                name: key.name,
                provider: record.provider,
                entries: Vec::new(),
                samples: IndexMap::new(),
            });
            let line = lines
                .entry(record.model.as_str())
                .or_insert_with(|| model_line(&record.model));
            let end = record
                .start
                .max(record.end.unwrap_or(now_ms as f64 / 1000.));
            let worked = record.worked_seconds(end, record.start, end);
            account.entries.push(Entry {
                record,
                end,
                line,
                worked,
            });
            for point in record.before.iter().chain(record.after.iter()) {
                for w in &point.windows {
                    account.sample(
                        w.checked_at.unwrap_or(point.checked_at),
                        &w.id,
                        &w.label,
                        w.used_percent,
                        &w.resets_at,
                        w.model.as_deref(),
                    );
                }
            }
        }
        for reading in live {
            let key = account_key(
                fleet,
                reading.connection_id.as_deref(),
                reading.provider,
                None,
            );
            if let Some(account) = accounts.get_mut(&key.key) {
                for w in &reading.windows {
                    account.sample(
                        w.checked_at.unwrap_or(reading.checked_at) as f64,
                        &w.id,
                        &w.label,
                        w.used_percent,
                        &w.resets_at,
                        w.model.as_deref(),
                    );
                }
            }
        }
        let mut limits = Vec::new();
        for (key, account) in accounts {
            account.read(key, &mut limits);
        }
        let mut same = IndexMap::<&str, Vec<_>>::new();
        for limit in &limits {
            same.entry(&limit.key).or_default().push(limit);
        }
        self.0.retain(|id, _| same.contains_key(id.as_str()));
        let mut estimate = LimitUseEstimate::default();
        for (id, list) in same {
            let evidence = Evidence::read(&list);
            let weights =
                if let Some((_, weights)) = self.0.get(id).filter(|(old, _)| *old == evidence) {
                    weights.clone()
                } else {
                    let weights = evidence.weights();
                    self.0.insert(id.to_owned(), (evidence, weights.clone()));
                    weights
                };
            if let Some(weights) = weights {
                estimate.weights.insert(id.to_owned(), weights);
            }
        }
        for limit in limits {
            limit.split(
                estimate.weights.get(&limit.key),
                |share, climb, percent, alone| {
                    let record = share.entry.record;
                    add(
                        &mut estimate.by_run,
                        &record.run,
                        &LimitUse {
                            account: limit.account.clone(),
                            account_name: limit.account_name.clone(),
                            window: limit.id.clone(),
                            label: limit.label.clone(),
                            reset: climb.reset,
                            percent,
                            alone: if alone { percent } else { 0. },
                            left: percent * climb.left,
                        },
                    );
                    if let Some(parts) = parts.as_mut() {
                        parts.push(LimitPart {
                            record: record.clone(),
                            window: limit.id.clone(),
                            label: limit.label.clone(),
                            from: climb.start,
                            to: climb.end,
                            percent,
                            cost: climb.priced.then_some(share.cost),
                        });
                    }
                },
            );
        }
        for (run, uses) in &estimate.by_run {
            if let Some(chats) = holders.get(run.as_str()) {
                for chat in chats {
                    for item in uses.iter() {
                        add(&mut estimate.by_chat, chat, item);
                    }
                }
            }
        }
        estimate
    }
}
