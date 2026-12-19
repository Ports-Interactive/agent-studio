//! A separate WSL Codex account may borrow its matching local account.
//! Keep the choice of account and the process-local lifetime here. Only the
//! existing provider broker handles the CLI response.
use super::{identity, profiles::Profile, Permit, Scope, UsageLogin, CHANGED};
use serde_json::Value;
use std::collections::HashMap;

const BLOCKED: &str =
    "Cannot use the Windows login for this WSL account. Check the Windows account in Connections.";

pub(crate) fn managed_lender(
    fleet: &Value,
    id: &str,
    requester: &Permit,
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
    let mut lender = resolve(owner).map_err(|_| BLOCKED.to_owned())?;
    // Redirected sign-in, status and title calls run in the Windows
    // profile's scope. Keep them bound to the requesting guest as well.
    lender.permit.borrower = requester.process.clone();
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

impl Scope {
    pub(crate) fn signed_in(&self, account: &str) {
        // The first permit is the selected profile, ahead of any shared
        // context source. For a redirected sign-in this is the lender.
        if let Some(owner) = self.0.first().filter(|_| self.current()) {
            crate::lending::retire_lender(account, owner.login());
        }
    }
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
    owner: UsageLogin,
    revision: u64,
    key: String,
}

impl Loan {
    pub(crate) fn capture(lender: &Profile) -> Self {
        let mut scope = Scope::capture();
        scope.add(lender);
        let owner = lender.permit.login().clone();
        Self {
            scope,
            key: owner.lender_key(&lender.id),
            revision: owner.loan_revision(),
            owner,
        }
    }

    pub(crate) fn check(&self) -> Result<(), String> {
        (self.scope.current() && self.owner.loan_revision() == self.revision)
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
