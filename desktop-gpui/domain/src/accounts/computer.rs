//! Editing an installation's display computer never changes an environment,
//! login, execution host or native conversation identity. Keep saved locations
//! usable when the old and new computer IDs differ.
use super::*;
use crate::{Computer, Location, Properties, Store};
use std::collections::HashMap;

const STALE: &str = "This computer changed. Reopen Manage computer.";

#[derive(Debug, Clone, PartialEq)]
pub struct ComputerEdit {
    pub environment: String,
    pub computer: Computer,
    members: Vec<Environment>,
}
impl ComputerEdit {
    pub fn new(fleet: &Fleet, local: &str) -> Result<Self, String> {
        let environment = fleet
            .environment(local)
            .filter(|e| !e.id.is_empty() && e.string("discoveredOn").is_empty())
            .ok_or("This computer is unavailable.")?;
        let computer = fleet
            .computers
            .iter()
            .find(|c| c.id == environment.computer_id)
            .ok_or(STALE)?;
        let members = fleet
            .environments
            .iter()
            .filter(|e| e.id == local || (e.string("discoveredOn") == local && e.platform == "wsl"))
            .cloned()
            .collect::<Vec<_>>();
        if members.iter().any(|e| e.computer_id != computer.id) {
            return Err(STALE.into());
        }
        Ok(Self {
            environment: local.into(),
            computer: computer.clone(),
            members,
        })
    }
    pub fn includes(&self, id: &str) -> bool {
        self.members.iter().any(|e| e.id == id)
    }
    pub fn apply(
        &self,
        store: &mut Store,
        local: &str,
        name: &str,
        target: &Computer,
        at: &str,
    ) -> Result<ComputerChange, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Enter a computer name.".into());
        }
        let f = &store.meta.fleet;
        if local != self.environment
            || Self::new(f, local)? != *self
            || !f.computers.iter().any(|c| c == target)
        {
            return Err(STALE.into());
        }
        let mut change = ComputerChange {
            before: self.clone(),
            name: name.into(),
            target: target.id.clone(),
            affected: HashSet::new(),
            dropped: vec![],
            comparisons: HashMap::new(),
            ranks: HashSet::new(),
            at: at.into(),
        };
        let from = &self.computer.id;
        if from != &target.id {
            for chat in store.chats() {
                if chat.running().is_some_and(|m| {
                    m.settings
                        .as_ref()
                        .unwrap_or(&chat.settings)
                        .connection_id
                        .as_deref()
                        .and_then(|id| f.connection(id))
                        .is_some_and(|c| self.includes(&c.environment_id))
                }) {
                    return Err("Finish this computer’s running replies first.".into());
                }
                if chat
                    .location
                    .as_ref()
                    .is_some_and(|l| change.matches(l, from))
                {
                    if chat.running().is_some() {
                        return Err("Finish this computer’s running replies first.".into());
                    }
                    change.affected.insert(chat.id.clone());
                }
            }
            change.dropped = change.duplicates(store);
        }
        let meta = store.meta_mut();
        let f = &mut meta.fleet;
        f.computers
            .iter_mut()
            .find(|c| c.id == *from)
            .ok_or(STALE)?
            .name = name.into();
        if from != &target.id {
            for (index, _) in change.dropped.iter().rev() {
                f.environments.remove(*index);
            }
            for e in &mut f.environments {
                if self.includes(&e.id) {
                    e.computer_id.clone_from(&target.id);
                }
            }
            change.route(store, false);
        }
        Ok(change)
    }
}

#[derive(Debug)]
pub struct ComputerChange {
    before: ComputerEdit,
    name: String,
    target: String,
    affected: HashSet<String>,
    dropped: Vec<(usize, Environment)>,
    comparisons: HashMap<String, Value>,
    ranks: HashSet<String>,
    at: String,
}

impl ComputerChange {
    fn matches(&self, loc: &Location, from: &str) -> bool {
        loc.computer_id == from
            && self.before.includes(&loc.environment_id)
            && self.before.includes(loc.target())
    }
    pub fn location(&self, loc: &mut Location) -> bool {
        if self.target == self.before.computer.id || !self.matches(loc, &self.before.computer.id) {
            return false;
        }
        loc.computer_id.clone_from(&self.target);
        true
    }
    /// The display computer on a standalone draft follows the account. A WSL
    /// draft may already use the distribution's own display ID, which stays put.
    pub fn scratch(&self, draft: &mut crate::Scratch, fleet: &Fleet) -> bool {
        if self.before.computer.id == self.target {
            return false;
        }
        let applies = if let Some(loc) = draft.location.as_mut() {
            self.location(loc)
        } else {
            draft
                .settings
                .as_ref()
                .and_then(|s| s.connection_id.as_deref())
                .and_then(|id| fleet.connection(id))
                .is_some_and(|c| self.before.includes(&c.environment_id))
        };
        if !applies {
            return false;
        }
        if draft.computer_id == self.before.computer.id {
            draft.computer_id.clone_from(&self.target);
            return true;
        }
        draft.location.is_some()
    }

    /// Save the changed draft bodies with their existing mention and attachment
    /// fields. Leave drafts attached to another computer exactly as they were.
    pub fn drafts(&self, drafts: &mut crate::Drafts, fleet: &Fleet, now: u64) {
        if self.before.computer.id == self.target {
            return;
        }
        let edits = drafts
            .scratches()
            .filter_map(|draft| {
                let mut scratch = draft.scratch.clone()?;
                self.scratch(&mut scratch, fleet)
                    .then(|| (draft.key.clone(), draft.text.clone(), scratch))
            })
            .collect::<Vec<_>>();
        for (key, text, scratch) in edits {
            drafts.set(&key, text, Some(scratch), now);
        }
    }

    pub fn worktrees(&self, prefs: &mut Value) -> bool {
        self.move_keys(prefs, &self.before.computer.id, &self.target)
    }

    // A standalone WSL installation may supersede only an unused discovery.
    // A location in history remains attached to its own exact environment.
    fn duplicates(&self, store: &Store) -> Vec<(usize, Environment)> {
        let f = &store.meta.fleet;
        let mut used: HashSet<&str> = f
            .connections
            .iter()
            .map(|c| c.environment_id.as_str())
            .collect();
        for place in store.chats().filter_map(|c| c.location.as_ref()) {
            used.insert(&place.environment_id);
            used.insert(place.target());
        }
        let comparisons = store
            .meta
            .extra
            .get("comparisons")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|row| &row["location"]);
        let recent = store.meta.preferences["recentLocations"]
            .as_array()
            .into_iter()
            .flatten();
        for item in comparisons.chain(recent) {
            for key in ["environmentId", "executionEnvironmentId"] {
                if let Some(id) = item[key].as_str() {
                    used.insert(id);
                }
            }
        }
        f.environments
            .iter()
            .enumerate()
            .filter_map(|(index, member)| {
                if member.platform != "wsl"
                    || member.string("discoveredOn") != self.before.environment
                    || used.contains(member.id.as_str())
                    || member.string("distribution").is_empty()
                {
                    return None;
                }
                f.environments
                    .iter()
                    .any(|other| {
                        other.platform == "wsl"
                            && other.computer_id == self.target
                            && other.string("discoveredOn").is_empty()
                            && other
                                .string("distribution")
                                .eq_ignore_ascii_case(member.string("distribution"))
                    })
                    .then(|| (index, member.clone()))
            })
            .collect()
    }
    fn move_keys(&self, prefs: &mut Value, from: &str, to: &str) -> bool {
        if from == to {
            return false;
        }
        let Some(keys) = prefs
            .get_mut("worktreeFolders")
            .and_then(Value::as_array_mut)
        else {
            return false;
        };
        let mut changed = false;
        for key in keys {
            if let Some(moved) = key.as_str().and_then(|id| self.key(id, from, to)) {
                *key = Value::String(moved);
                changed = true;
            }
        }
        changed
    }
    fn key(&self, key: &str, from: &str, to: &str) -> Option<String> {
        let rest = key.strip_prefix(from)?.strip_prefix('/')?;
        let mut parts = rest.splitn(3, '/');
        if !self.before.includes(parts.next()?) || !self.before.includes(parts.next()?) {
            return None;
        }
        parts.next()?;
        Some(format!("{to}/{rest}"))
    }
    fn move_value(&self, value: &mut Value, from: &str, to: &str) -> bool {
        let Some(env) = value["environmentId"].as_str() else {
            return false;
        };
        if value["computerId"] != from
            || !self.before.includes(env)
            || !self
                .before
                .includes(value["executionEnvironmentId"].as_str().unwrap_or(env))
        {
            return false;
        }
        value["computerId"] = json!(to);
        true
    }

    fn route(&mut self, store: &mut Store, rollback: bool) {
        let (from, to) = if rollback {
            (&self.target, &self.before.computer.id)
        } else {
            (&self.before.computer.id, &self.target)
        };
        for id in &self.affected {
            if store
                .get(id)
                .and_then(|chat| chat.location.as_ref())
                .is_some_and(|l| self.matches(l, from))
                && let Some(loc) = store.edit(id).and_then(|c| c.location.as_mut())
            {
                loc.computer_id.clone_from(to);
            }
        }
        let meta = store.meta_mut();
        self.move_keys(&mut meta.preferences, from, to);
        if let Some(rows) = meta
            .preferences
            .get_mut("recentLocations")
            .and_then(Value::as_array_mut)
        {
            for row in rows {
                self.move_value(row, from, to);
            }
        }
        if let Some(comparisons) = meta
            .extra
            .get_mut("comparisons")
            .and_then(Value::as_array_mut)
        {
            for row in comparisons {
                let Some(id) = row["id"].as_str().map(str::to_owned) else {
                    continue;
                };
                if rollback && !self.comparisons.contains_key(&id) {
                    continue;
                }
                if let Some(loc) = row.get_mut("location")
                    && self.move_value(loc, from, to)
                {
                    if rollback {
                        if row["at"] == self.at {
                            row["at"] = self.comparisons[&id].clone();
                        }
                    } else {
                        self.comparisons.insert(id, row["at"].take());
                        row["at"] = json!(self.at);
                    }
                }
            }
        }
        if let Some(folders) = meta
            .extra
            .get_mut("sidebarOrder")
            .and_then(|order| order.get_mut("folders"))
            .and_then(Value::as_array_mut)
        {
            let ranks: HashSet<String> = folders
                .iter()
                .filter_map(|rank| rank["id"].as_str().map(str::to_owned))
                .collect();
            for rank in folders {
                if let Some(id) = rank["id"].as_str()
                    && (!rollback || self.ranks.contains(id))
                    && let Some(moved) = self.key(id, from, to)
                    && !ranks.contains(&moved)
                {
                    if !rollback {
                        self.ranks.insert(moved.clone());
                    }
                    rank["id"] = Value::String(moved);
                }
            }
        }
    }

    pub fn current(&self, fleet: &Fleet) -> bool {
        self.before.members.iter().all(|member| {
            if self.dropped.iter().any(|(_, e)| e.id == member.id) {
                return fleet.environment(&member.id).is_none();
            }
            fleet.environment(&member.id).is_some_and(|env| {
                env.computer_id == self.target
                    && env.platform == member.platform
                    && env.string("discoveredOn") == member.string("discoveredOn")
                    && env.string("distribution") == member.string("distribution")
            })
        })
    }
    /// Restore only display ownership and the affected locations. A concurrently
    /// edited account, thread, folder path or comparison choice stays untouched.
    pub fn rollback(mut self, store: &mut Store) {
        let group = self.target != self.before.computer.id && self.current(&store.meta.fleet);
        let fleet = &mut store.meta_mut().fleet;
        if let Some(old) = fleet
            .computers
            .iter_mut()
            .find(|c| c.id == self.before.computer.id && c.name == self.name)
        {
            old.name.clone_from(&self.before.computer.name);
        }
        if !group {
            return;
        }
        for env in &mut fleet.environments {
            if self.before.includes(&env.id) {
                env.computer_id.clone_from(&self.before.computer.id);
            }
        }
        for (index, env) in &self.dropped {
            fleet
                .environments
                .insert((*index).min(fleet.environments.len()), env.clone());
        }
        self.route(store, true);
    }
}
#[cfg(test)]
mod tests;
