//! How full a chat's context was while it went on, and with what (asked for on 2026-12-28: "Could you unify
//! the context and the memory tab on the chat? Also can you unify the "this reply" with the "whole chat"?
//! Also it's currently just a wall of text, I would like it to be more visual").
//!
//! It is told by the record the chat's CLI keeps of its session, so that chats and replies of before are
//! told of too, and nothing more is written with each request. A record can be hundreds of megabytes: it
//! is read once, in a second or two for the largest, and from where that ended as it grows. Its words are
//! measured and let go of; what is kept is the name of each piece, its kind and its size (held.rs).
//!
//! A session that was forked after a compaction leaves out what came before: that is read from the record
//! of the one it came from, up to the line the next goes on from (sources.rs).
mod claude;
mod codex;
mod held;
mod names;
mod sources;
#[cfg(test)]
mod tests;

use crate::{context_files::Where, providers::sessions};
use held::{within, Held, Kind, Name, Own, Piece, Told, Whose, KINDS};
use serde::{Deserialize, Serialize};
use sources::{tell, Provider};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

/// About how many points the picture of a chat goes through, which are as many as a wide one has pixels, and
/// how many a reply has at least, where it asked its model as often.
const PICTURE: f64 = 1_600.;
const POINTS: usize = 24;
/// By how much a reply that its session began by itself may come after what it answers.
const EARLY: i64 = 1_500;

/// Tokens by kind, in the order of `Kind`.
type Kinds = [u64; KINDS];

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct History {
    /// The window of its model, where its record says that.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<u64>,
    pub replies: Vec<Reply>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub one: Option<One>,
}

/// What the context held along a reply.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    pub requests: usize,
    /// How far into its requests from 0 to 1, how many milliseconds into the reply, and what was there.
    pub points: Vec<(f64, i64, Kinds)>,
    pub cuts: Vec<Compacted>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Compacted {
    /// How far into the requests of its reply.
    pub at: f64,
    pub from: u64,
    /// None until something is asked after it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<u64>,
}

/// What the context is made of as a reply left it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct One {
    /// What was there before the first word, or since the last compaction.
    pub begins: Vec<Part>,
    /// What each reply before it left there, by its place in the question.
    pub before: Vec<(usize, Kinds)>,
    /// What the reply itself brought.
    pub parts: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    /// Its place in the order of `Kind`.
    pub kind: usize,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub size: u64,
    /// How many of its name there were.
    pub count: usize,
    /// How far into the reply the first of them came, in milliseconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
}

/// What is asked of a chat's record.
#[derive(Clone, Debug, Default)]
struct Question {
    replies: Vec<Own>,
    /// What the record calls what is of none of them, as far as that is known.
    others: HashSet<Name>,
    /// The one all is to be told of as it was left.
    one: Option<usize>,
    /// What the record tells of after the last of them it has is none of the chat any more.
    is_over: bool,
    /// What it calls the chat's folder, where that led to worktrees chats have by turns
    /// (worktrees/names.rs).
    names: Option<std::sync::Arc<crate::worktrees::names::Worked>>,
}

/// What an id of a record or of a chat is as a name.
fn id_of(text: &str) -> Option<Name> {
    Some(uuid::Uuid::parse_str(text).ok()?.as_u128())
}

// ── What it answers ─────────────────────────────────────────────────────

fn whole(held: Held) -> Kinds {
    held.map(|size| size.round() as u64)
}

/// A share as short as it is told. Nothing but what came after all of it is at the end.
fn short(share: f64) -> f64 {
    let most = if share < 1. { 0.9999 } else { 1. };
    ((share * 1e4).round() / 1e4).min(most)
}

/// The pieces of one name as one, in the order in which they came.
fn parts<'a>(pieces: impl Iterator<Item = (&'a Piece, f64)>, from: Option<i64>) -> Vec<Part> {
    let mut all: Vec<(Part, f64)> = Vec::new();
    let mut places = HashMap::new();
    for (piece, size) in pieces {
        let key = (piece.kind, &piece.name, &piece.path);
        let at = *places.entry(key).or_insert(all.len());
        if at == all.len() {
            let part = Part {
                kind: piece.kind as usize,
                name: piece.name.to_string(),
                path: piece.path.as_deref().map(str::to_owned),
                size: 0,
                count: 0,
                at: from.map(|from| piece.time.saturating_sub(from).max(0)),
            };
            all.push((part, 0.));
        }
        all[at].0.count += 1;
        all[at].1 += size;
    }
    let sized = all.into_iter().map(|(part, size)| Part {
        size: size.round() as u64,
        ..part
    });
    sized.filter(|part| part.size > 0).collect()
}

/// The requests of `range` the picture goes through: all of them where they are `most`, and otherwise the first and
/// the largest of each stretch of them, with the last. No stretch goes over one of the `cuts`, each of which is before
/// a request: what was largest after a compaction may be less than what was there right before it.
fn seen(told: &Told, range: &Range<usize>, most: usize, cuts: &[usize]) -> Vec<usize> {
    let count = range.len();
    if count <= most {
        return range.clone().collect();
    }
    let some = most.div_ceil(2);
    let each = (0..some).flat_map(|at| {
        let from = range.start + at * count / some;
        let to = range.start + (at + 1) * count / some;
        let size = |own: &usize| told.requests[*own].size;
        let largest = move |part: Range<usize>| {
            let mut part = part;
            let first = part.next()?;
            Some(part.fold(first, |a, b| if size(&b) > size(&a) { b } else { a }))
        };
        let within = cuts
            .iter()
            .copied()
            .filter(|cut| (from + 1..to).contains(cut));
        let mut ends: Vec<usize> = within.chain([from, to]).collect();
        ends.sort_unstable();
        let parts: Vec<Range<usize>> = ends.windows(2).map(|own| own[0]..own[1]).collect();
        let largest = parts.into_iter().filter_map(largest);
        largest.chain([from]).collect::<Vec<_>>()
    });
    each.chain(range.clone().next_back()).collect()
}

/// What `told` says of what was asked, with nothing where none of it is of a reply.
fn answer(told: &Told, asked: &Question) -> Option<History> {
    let whose = Whose {
        replies: &asked.replies,
        others: &asked.others,
        early: EARLY,
    };
    let begin = told.begin(&whose);
    // Which reply something told at a place is of, none before the first.
    let of = |place: u32| begin.partition_point(|from| *from <= place).checked_sub(1);
    let until = match asked.is_over {
        true => told.over(&whose),
        false => u32::MAX,
    };
    let requests = &told.requests[..told.requests.partition_point(|own| own.order < until)];
    let mut ranges: Vec<Range<usize>> = vec![0..0; begin.len()];
    for (at, request) in requests.iter().enumerate() {
        if let Some(own) = of(request.order) {
            let range = &mut ranges[own];
            if range.start == range.end {
                range.start = at;
            }
            range.end = at + 1;
        }
    }
    if ranges.iter().all(Range::is_empty) {
        return None;
    }
    let mut cuts: Vec<Vec<(usize, Compacted)>> = vec![Vec::new(); begin.len()];
    for cut in told.between(requests.len()) {
        let own = of(cut.order).filter(|_| cut.order < until);
        if let (Some(own), Some(from)) = (own, cut.from) {
            let compacted = Compacted {
                at: short(within(cut.after, &ranges[own])),
                from: from as u64,
                to: cut.to.map(|to| to as u64),
            };
            cuts[own].push((cut.after, compacted));
        }
    }
    let root = |range: &Range<usize>| (range.len() as f64).sqrt();
    let roots: f64 = ranges.iter().map(root).sum();
    let along = |at: usize| {
        let (range, cuts) = (&ranges[at], &cuts[at]);
        let most = (PICTURE * root(range) / roots) as usize;
        let places: Vec<usize> = cuts.iter().map(|(after, _)| *after).collect();
        let mut points = seen(told, range, most.max(POINTS), &places);
        for after in places {
            points.extend([after.saturating_sub(1), after]);
        }
        points.retain(|own| range.contains(own));
        points.sort_unstable();
        points.dedup();
        let point = |own: usize| {
            let request = &requests[own];
            let far = ((own - range.start) as f64 + 0.5) / range.len() as f64;
            let since = request.time.saturating_sub(asked.replies[at].began).max(0);
            (short(far), since, whole(told.held(request)))
        };
        Reply {
            requests: range.len(),
            points: points.into_iter().map(point).collect(),
            cuts: cuts.iter().map(|(_, cut)| cut.clone()).collect(),
        }
    };
    let one = asked.one.filter(|own| *own < ranges.len());
    let one = one.and_then(|own| {
        // Of a reply that asked nothing it is what the one before it left, and nobody knows what where that was compacted.
        let mut upto = ranges[..=own].iter().enumerate().rev();
        let (last, range) = upto.find(|(_, range)| !range.is_empty())?;
        let is_past = |(after, _): &(usize, Compacted)| *after >= range.end;
        if last < own && cuts[last..=own].iter().flatten().any(is_past) {
            return None;
        }
        let carried = told.carried(&requests[range.end - 1]);
        // What came before the first reply was there from its beginning.
        let (came, more): (Vec<_>, Vec<_>) = carried
            .came
            .iter()
            .copied()
            .partition(|(piece, _)| of(piece.order).is_some());
        let place = |piece: &Piece| of(piece.order).unwrap_or(0);
        let mut before: Vec<(usize, Held)> = Vec::new();
        for (piece, size) in came.iter().filter(|(piece, _)| place(piece) != own) {
            let at = place(piece);
            if before.last().is_none_or(|(last, _)| *last != at) {
                before.push((at, Held::default()));
            }
            let held = &mut before.last_mut().expect("the reply it came with").1;
            held[piece.kind as usize] += size;
        }
        let mut begins = parts(carried.begins.iter().copied().chain(more), None);
        let named = begins.iter().any(|part| part.name == "System prompt");
        let name = if named {
            "Added by the provider"
        } else {
            "System prompt and tools"
        };
        if carried.base >= 1. {
            let agent = Part {
                kind: Kind::Agent as usize,
                name: name.into(),
                path: None,
                size: carried.base.round() as u64,
                count: 1,
                at: None,
            };
            begins.insert(0, agent);
        }
        let mine = came.into_iter().filter(|(piece, _)| place(piece) == own);
        Some(One {
            begins,
            before: before
                .into_iter()
                .map(|(at, held)| (at, whole(held)))
                .collect(),
            parts: parts(mine, Some(asked.replies[own].began)),
        })
    });
    Some(History {
        window: told.window,
        replies: (0..ranges.len()).map(along).collect(),
        one,
    })
}

// ── Whose it is ─────────────────────────────────────────────────────────

/// What a saved chat says of its replies: all else of it is passed over.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Chat {
    history_revision: Option<u64>,
    /// The chats it was copied from, the nearest first.
    forked_from: Option<Vec<String>>,
    settings: Settings,
    location: Option<Location>,
    messages: Option<Vec<Message>>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Settings {
    provider: String,
    connection_id: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Location {
    environment_id: Option<String>,
    path: String,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Message {
    role: Option<String>,
    created_at: Option<String>,
    duration_ms: Option<f64>,
    settings: Option<Settings>,
    status: Option<String>,
    run_id: Option<String>,
    steering: Vec<Steer>,
    /// It did nothing but compact the chat.
    compact: Option<bool>,
}

/// Something its user told a reply while it ran.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Steer {
    id: String,
}

impl Message {
    fn began(&self) -> Option<i64> {
        crate::workflows::js::parse_date(self.created_at.as_deref()?)
    }

    fn ended(&self) -> Option<i64> {
        let took = self.duration_ms?.max(0.) as i64;
        Some(self.began()?.saturating_add(took))
    }
}

impl Chat {
    /// Its replies, the last first.
    fn replies(&self) -> impl Iterator<Item = &Message> {
        let all = self.messages.iter().flatten().rev();
        all.filter(|own| own.role.as_deref() == Some("assistant"))
    }

    /// Who ran the last of its replies: another account may be chosen for the next.
    fn ran(&self) -> &Settings {
        let mut ran = self.replies().filter_map(|own| own.settings.as_ref());
        ran.next().unwrap_or(&self.settings)
    }

    /// Its replies that `began` then, each with what a record of `provider` calls it, and what that calls others: a message
    /// Claude Code is given has an id of the app's, its reply's run, and Codex says which turns it began for a run.
    fn own(
        &self,
        began: &[i64],
        provider: Provider,
        bound: &[sessions::Bound],
    ) -> (Vec<Own>, HashSet<Name>) {
        let mut turns: HashMap<&str, Vec<Name>> = HashMap::new();
        for (run, turn) in bound.iter().flat_map(|own| &own.turns) {
            let turns = turns.entry(run).or_default();
            turns.extend(id_of(turn).filter(|turn| !turns.contains(turn)));
        }
        let reports = bound.iter().flat_map(|own| &own.reports);
        let mut others: HashSet<Name> = match provider {
            Provider::Claude => reports.filter_map(|own| id_of(own)).collect(),
            Provider::Codex => turns.values().flatten().copied().collect(),
        };
        // One that is not saved yet has nothing but its time.
        let plain = began.iter().map(|began| Own {
            began: *began,
            is_new: true,
            ..Own::default()
        });
        let mut own: Vec<Own> = plain.collect();
        let all = self.messages.iter().flatten();
        let mut next = 0;
        for message in all.filter(|own| own.role.as_deref() == Some("assistant")) {
            let run = message.run_id.as_deref();
            let steers = message.steering.iter().map(|own| own.id.as_str());
            let names: Vec<Name> = match provider {
                Provider::Claude => run.into_iter().chain(steers).filter_map(id_of).collect(),
                Provider::Codex => run.and_then(|run| turns.remove(run)).unwrap_or_default(),
            };
            let is_asked = |own: &Own| message.began() == Some(own.began);
            let place = own[next..].iter().position(is_asked);
            if let Some(place) = place {
                next += place + 1;
                let own = &mut own[next - 1];
                (own.names, own.ended, own.is_new) = (names, message.ended(), false);
                own.runs = message.status.as_deref() == Some("running");
                own.steers = message.steering.len();
            } else if let (Some(true), Some(before)) = (message.compact, next.checked_sub(1)) {
                // What compacted the chat stands at the end of the reply before that.
                let own = &mut own[before];
                own.names.extend(names);
                own.ended = message.ended();
                own.steers += 1;
            }
        }
        for name in own.iter().flat_map(|own| &own.names) {
            others.remove(name);
        }
        (own, others)
    }

    /// Whether the chat went back since its session, which knows it by the revision `heard`, heard of it: what came after
    /// its last reply is in the record until the next message goes.
    fn is_back(&self, heard: u64) -> bool {
        self.history_revision.unwrap_or(0) > heard
    }
}

/// What the context of the chat `conversation` held along the replies that began at `replies`, in
/// milliseconds since 1970, and all there is of it as the reply at `one` left it. Nothing where its CLI
/// keeps no record, or that is gone, or says nothing of these.
pub async fn read(
    place: &Where,
    conversation: &str,
    replies: Vec<i64>,
    one: Option<usize>,
) -> Result<Option<History>, String> {
    uuid::Uuid::parse_str(conversation).map_err(|_| "Invalid conversation id")?;
    let (app, root, id) = (&place.app, place.data.clone(), conversation.to_owned());
    // Neither is small, and both are read again with each request of a reply that runs.
    let saved = crate::panics::spawn_blocking(move || {
        let bound = sessions::bound(&root, &id)?;
        let chat = crate::saved::read::<Chat>(&root, &id)?;
        // What became of the chats it was copied from is said by theirs.
        let from = chat.forked_from.iter().flatten();
        let from = from.filter_map(|id| sessions::bound(&root, id));
        let bound: Vec<_> = std::iter::once(bound).chain(from).collect();
        let place = chat.location.as_ref();
        let names = place.and_then(|own| {
            let environment = own.environment_id.as_deref()?;
            crate::worktrees::chats::worked(&root, environment, &own.path)
        });
        Some((bound, chat, names))
    });
    let Some((mut bound, chat, names)) = saved.await.map_err(|error| error.to_string())? else {
        return Ok(None);
    };
    let ran = chat.ran();
    let Some(provider) = Provider::named(&ran.provider) else {
        return Ok(None);
    };
    let (replies, others) = chat.own(&replies, provider, &bound);
    let asked = Question {
        replies,
        others,
        is_over: chat.is_back(bound[0].revision),
        one,
        names: names.map(std::sync::Arc::new),
    };
    let sessions = bound.swap_remove(0).sessions;
    let (app, wsl) = (app.clone(), place.wsl.clone());
    // Which account that is stands in files as well.
    let profile = crate::panics::spawn_blocking(move || {
        let connection = chat.ran().connection_id.as_deref();
        let own = crate::profiles::resolve(&app, provider.name(), connection).ok();
        // Where that account is gone, the terminal's own has what those wrote that shared its folders.
        let mut own = match own.filter(|own| own.distribution == wsl) {
            Some(own) => own,
            None => crate::profiles::Profile {
                distribution: wsl,
                ..crate::profiles::resolve(&app, provider.name(), None)?
            },
        };
        let environment = chat.location.as_ref();
        let environment = environment.and_then(|own| own.environment_id.as_deref());
        let distribution = environment.map(|id| crate::folders::environment_distribution(&app, id));
        own.folder_distribution = distribution.transpose()?.flatten();
        Ok::<_, String>(own)
    });
    let profile = profile.await.map_err(|error| error.to_string())??;
    crate::profiles::scope(profile, async move {
        // Its records are read where its CLI is not installed any more, too.
        let config = crate::context::profile_store(provider.name()).await?;
        let read =
            crate::panics::spawn_blocking(move || tell(&config, provider, &sessions, &asked));
        let read = read.await.map_err(|error| error.to_string())?;
        read.map_err(|_| "The record of this chat could not be read.".into())
    })
    .await
}
