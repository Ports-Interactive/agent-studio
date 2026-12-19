//! A separate WSL Codex account may borrow its matching local account.
//! Keep the choice of account and the process-local lifetime here. Only the
//! existing provider broker handles the CLI response.
use super::{identity, profiles::Profile, Scope, UsageLogin, CHANGED};
use serde_json::Value;
use std::collections::HashMap;

const BLOCKED: &str =
    "Cannot use the Windows login for this WSL account. Check the Windows account in Connections.";

pub(crate) fn managed_lender(
    fleet: &Value,
    id: &str,
    candidate: Option<&str>,
    resolve: impl FnOnce(&str) -> Result<Profile, String>,
) -> Result<Option<Box<Profile>>, String> {
    let Some((owner, profile)) = identity(fleet, id).ok_or(BLOCKED)?.lender else {
        // A standalone account uses its WSL login. A grant to use a terminal
        // login on the host does not include permission to lend it to WSL.
        return Ok(None);
    };
    if candidate != Some(owner) {
        return Err(BLOCKED.into());
    }
    let lender = resolve(owner).map_err(|_| BLOCKED.to_owned())?;
    if lender.id != owner
        || lender.provider != "codex"
        || lender.distribution.is_some()
        || lender.terminal.is_some()
        || lender.isolated != (profile == "isolated")
        || !lender.permit.current()
    {
        return Err(BLOCKED.into());
    }
    Ok(Some(Box::new(lender)))
}

impl UsageLogin {
    pub(crate) fn lender_key(&self, id: &str) -> String {
        format!("{id}:{}", self.epoch(""))
    }
}

/// Capture both endpoints before waiting for another login request. The
/// broker may temporarily switch the current task to the Windows profile.
pub(crate) struct Loan {
    scope: Scope,
    key: String,
}

impl Loan {
    pub(crate) fn capture(lender: &Profile) -> Self {
        let mut scope = Scope::capture();
        scope.add(lender);
        Self {
            scope,
            key: lender.permit.login().lender_key(&lender.id),
        }
    }

    pub(crate) fn check(&self) -> Result<(), String> {
        self.scope
            .current()
            .then_some(())
            .ok_or_else(|| CHANGED.to_owned())
    }

    // Cache callers acquire the broker's lock before checking the generation.
    // A concurrent revocation therefore runs either before this write (which
    // then fails), or afterwards (and drops the old entry).
    pub(crate) fn get<'a, T>(&self, cache: &'a HashMap<String, T>) -> Option<&'a T> {
        self.check().ok()?;
        cache.get(&self.key)
    }

    pub(crate) fn insert<T>(&self, cache: &mut HashMap<String, T>, value: T) -> Result<(), String> {
        self.check()?;
        cache.insert(self.key.clone(), value);
        Ok(())
    }
}
