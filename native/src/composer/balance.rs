//! Balancing (src/lib/account-balance.ts): where Settings turned it on, a new chat starts on the
//! account of its agent, on its computer, that has the most room for it, until one is chosen for
//! it. Which has the most is the core's to say, as it is for workflows (workflows/usage.rs); here
//! is when a new chat's account may move.
use crate::{
    format::{self, Millis},
    model::{
        ChatSettings, HasModel, Location, Scratch,
        accounts::{UsageKey, UsageSnapshot},
        balance, limits,
    },
};
use agent_studio_core::workflows::usage::{Candidate, balanced};
use gpui_kit::{App, SharedString};
use std::collections::{HashMap, HashSet};

/// What the composer says of the new chat it writes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Draft {
    /// The Agent picker is open: its list stays as it is under the pointer.
    pub picking: bool,
    pub filled: bool,
    /// It names something chosen under its account.
    pub mentions: bool,
}

#[derive(Default)]
pub struct Balance {
    /// New chats whose account was chosen with a reading of every account in hand. Such a choice
    /// stays while no other is better by more than the tolerance, and while a draft waits under it.
    settled: HashSet<SharedString>,
    /// The new chat whose account was chosen from what was known as it opened.
    chosen: SharedString,
    /// The chat and the accounts whose readings were last asked for.
    asked: String,
    /// The new chat last weighed, and the computer it was on.
    at: Option<(SharedString, SharedString)>,
}

/// An account a new chat may start on, as far as it is known.
struct Known {
    connection: SharedString,
    account: SharedString,
    snapshot: Option<UsageSnapshot>,
    readable: bool,
    /// Its check or its first reading is still under way.
    waiting: bool,
}

/// The accounts a new chat of `settings` at `location` is balanced between: every one that can be
/// chosen while their checks run, then those reported ready.
fn candidates(settings: &ChatSettings, location: &Location, cx: &App) -> Vec<Known> {
    let model = cx.model();
    let (workspace, accounts) = (model.workspace.read(cx), model.accounts.read(cx));
    let (fleet, preferences) = (
        &workspace.settings().fleet,
        &workspace.settings().preferences,
    );
    let left_out = balance::excluded(preferences, fleet);
    let provider = settings.provider;
    let there = fleet.connections_at(location, Some(provider)).into_iter();
    let takes_part = there.filter(|connection| balance::takes_part(&connection.id, &left_out, cx));
    let known = takes_part.map(|connection| {
        let key = UsageKey {
            provider,
            connection: Some(connection.id.clone()),
            ..UsageKey::default()
        };
        let usage = accounts.usage(&key);
        let checked = accounts.status(&connection.id, cx).is_some();
        let readable = accounts.can_ask(provider, Some(&connection.id), cx);
        let unread = usage.value.is_none() && usage.error.is_none();
        Known {
            connection: connection.id.clone(),
            account: connection.account_id.clone(),
            snapshot: usage.value,
            readable,
            waiting: !checked || readable && (usage.loading || unread),
        }
    });
    let known: Vec<Known> = known.collect();
    let all_checked = known
        .iter()
        .all(|known| accounts.status(&known.connection, cx).is_some());
    let ready = known.iter().any(|known| known.readable);
    known
        .into_iter()
        .filter(|known| !(all_checked && ready) || known.readable)
        .collect()
}

/// The replies running on each account now, and when one last started there: each chat counts for
/// the account that answered it last (`accountActivity`).
fn activity(cx: &App) -> HashMap<SharedString, (u64, Millis)> {
    let workspace = cx.model().workspace.read(cx);
    let fleet = &workspace.settings().fleet;
    let mut activity: HashMap<SharedString, (u64, Millis)> = HashMap::new();
    for row in workspace.rows() {
        let mut replies = row.tail().rev().filter(|message| message.is_reply());
        let found = replies.find_map(|reply| {
            let connection = reply.settings.as_ref()?.connection_id.as_ref()?;
            Some((reply, fleet.connection(connection)?.account_id.clone()))
        });
        let Some((reply, account)) = found else {
            continue;
        };
        let (running, last) = activity.entry(account).or_default();
        *running += u64::from(reply.is_running());
        *last = (*last).max(format::parse(&reply.created_at).unwrap_or(0));
    }
    activity
}

/// Which of `known` has the most room for `settings`, where that is no other better than the one they
/// go with by more than the tolerance while `settled`.
fn most_room(
    known: &[Known],
    settings: &ChatSettings,
    settled: bool,
    cx: &App,
) -> Option<SharedString> {
    let activity = activity(cx);
    let candidates: Vec<Candidate> = known
        .iter()
        .map(|known| {
            let (running, last_used) = activity.get(&known.account).copied().unwrap_or((0, 0));
            Candidate {
                connection: known.connection.to_string(),
                reading: known.snapshot.as_ref().map(limits::reading),
                running,
                last_used,
            }
        })
        .collect();
    let choice = balanced(
        &candidates,
        settings.provider.id(),
        &settings.model,
        format::now(),
        settings.connection_id.as_deref().filter(|_| settled),
    );
    choice.map(|choice| choice.to_owned().into())
}

/// The account with the most room now for a chat of `settings` at `location`.
pub fn least(settings: &ChatSettings, location: &Location, cx: &App) -> Option<SharedString> {
    most_room(&candidates(settings, location, cx), settings, false, cx)
}

impl Balance {
    /// Moves the new chat being written to the account with the most room, where it may move, and
    /// has the accounts read whose readings that needs.
    pub fn weigh(&mut self, draft: Draft, cx: &mut App) {
        let model = cx.model().clone();
        let next = model.next.read(cx);
        let scratch = match next.chat(cx) {
            None => next.scratch().cloned(),
            Some(_) => None,
        };
        let Some(scratch) = scratch else { return };
        // Another computer has accounts of its own to balance the chat between, and one that
        // follows balancing again compares them from the start.
        let at = (scratch.id.clone(), scratch.computer.clone());
        let before = self.at.replace(at.clone());
        let moved = before.is_some_and(|before| before.0 == at.0 && before.1 != at.1);
        let follows = scratch.balanced;
        if moved || !follows {
            self.afresh(&scratch.id);
        }
        if !follows {
            return;
        }
        let Some(location) = &scratch.location else {
            return;
        };
        let known = candidates(&scratch.settings, location, cx);
        if known.is_empty() {
            return;
        }
        // Asked once as the chat opens, and again as its accounts' checks make them readable.
        let readable = known.iter().filter(|known| known.readable);
        let readable: Vec<&SharedString> = readable.map(|known| &known.connection).collect();
        let asked = format!("{} {readable:?}", scratch.id);
        if asked != self.asked {
            self.asked = asked;
            model.accounts.update(cx, |accounts, cx| {
                for connection in readable {
                    let key = UsageKey {
                        provider: scratch.settings.provider,
                        connection: Some(connection.clone()),
                        ..UsageKey::default()
                    };
                    accounts.read_usage(&key, false, cx);
                }
            });
        }
        let settled = self.settled.contains(&scratch.id);
        // A settled choice moves only in an empty draft; the first one also applies to a draft
        // carried into the chat, short of mentions chosen under its account.
        if draft.picking
            || if settled {
                draft.filled
            } else {
                draft.mentions
            }
        {
            return;
        }
        let current = scratch.settings.connection_id.clone();
        let waiting = known.iter().any(|known| known.waiting);
        let first = self.chosen != scratch.id && known.iter().any(|it| it.snapshot.is_some());
        // Chosen already, or nothing is known of the accounts yet, as when the app starts: the
        // readings under way decide, all of them together.
        let holds = known
            .iter()
            .any(|known| Some(&known.connection) == current.as_ref());
        if waiting && (settled || !first) && holds {
            return;
        }
        let choice = most_room(&known, &scratch.settings, settled, cx);
        if waiting {
            self.chosen = scratch.id.clone();
        } else {
            self.settled.insert(scratch.id.clone());
        }
        let Some(choice) = choice.filter(|choice| Some(choice) != current.as_ref()) else {
            return;
        };
        model.next.update(cx, |next, cx| {
            let change = |scratch: &mut Scratch| scratch.settings.connection_id = Some(choice);
            next.change_scratch(&scratch.id, change, cx);
        });
    }

    /// Has the accounts of the new chat read again as it is next weighed.
    pub fn read_again(&mut self) {
        self.asked.clear();
    }

    /// The new chat `id` compares its accounts from the start.
    fn afresh(&mut self, id: &str) {
        self.settled.remove(id);
        if self.chosen == id {
            self.chosen = SharedString::default();
        }
    }
}

#[cfg(test)]
mod tests;
