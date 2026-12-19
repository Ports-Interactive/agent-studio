//! A login can outlive an individual CLI. The nonce is local to this
//! process and identifies the same stream of usage updates until the login
//! owner changes. It is independent of names, tools and context settings.
use super::{profiles::Profile, Scope};
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex,
};

impl Scope {
    // Changing shared context retains the login's existing readings. The
    // retired process may no longer change them, even from its last callback.
    pub(crate) fn may_report(profile: &Profile) -> bool {
        profile.permit.current()
            && profile.permit.login().current()
            && [profile.lender.as_deref(), profile.shared_source.as_deref()]
                .into_iter()
                .flatten()
                .all(Self::may_report)
    }
}

#[derive(Default)]
pub(crate) struct BorrowedLogins(Mutex<HashMap<String, Borrowed>>);

struct Borrowed {
    login: UsageLogin,
    account: Option<String>,
}

impl BorrowedLogins {
    // A fresh assignment of an existing connection id has no preceding
    // sign-in. Its first login announcement may arrive *after* its limits.
    // Under an unchanged assignment a sign-out or changed loan is real.
    pub(crate) fn own_sign_in(&self, profile: &Profile, account: Option<String>) -> bool {
        let Ok(mut seen) = self.0.lock() else {
            return false;
        };
        if !Scope::may_report(profile) {
            return true;
        }
        let login = profile.permit.login();
        let own = account.is_some()
            && seen.get(&profile.id).is_none_or(|last| {
                last.login.epoch("") != login.epoch("") || last.account == account
            });
        seen.insert(
            profile.id.clone(),
            Borrowed {
                login: login.clone(),
                account,
            },
        );
        own
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct UsageLogin(Option<Arc<Login>>);

#[derive(Debug)]
struct Login {
    epoch: String,
    active: AtomicBool,
    // Renew only the broker's loan after successful sign-in. The account's
    // historical meter and the login epoch are independent of this counter.
    loan: AtomicU64,
    // A live account/updated also retires pending reset authorizations.
    account: AtomicU64,
}

impl UsageLogin {
    pub(super) fn new() -> Self {
        Self(Some(Arc::new(Login {
            epoch: uuid::Uuid::new_v4().to_string(),
            active: AtomicBool::new(true),
            loan: AtomicU64::new(0),
            account: AtomicU64::new(0),
        })))
    }
    pub(super) fn account_revision(&self) -> u64 {
        self.0
            .as_ref()
            .map_or(0, |login| login.account.load(Ordering::Acquire))
    }
    pub(crate) fn account_changed(&self) {
        if let Some(login) = &self.0 {
            login.account.fetch_add(1, Ordering::AcqRel);
        }
    }
    pub(super) fn loan_revision(&self) -> u64 {
        self.0
            .as_ref()
            .map_or(0, |login| login.loan.load(Ordering::Acquire))
    }
    pub(crate) fn retire_loan(&self) {
        if let Some(login) = &self.0 {
            login.loan.fetch_add(1, Ordering::AcqRel);
        }
    }
    pub(super) fn retire(&self) {
        if let Some(login) = &self.0 {
            login.active.store(false, Ordering::Release);
        }
    }
    pub(crate) fn current(&self) -> bool {
        self.0
            .as_ref()
            .is_none_or(|v| v.active.load(Ordering::Acquire))
    }
    pub(crate) fn check(&self) -> Result<(), String> {
        self.current()
            .then_some(())
            .ok_or_else(|| super::CHANGED.into())
    }
    // Inherited unit tests have no active profile. Preserve their collector's
    // existing epoch in that case. Real logins each have a private generation.
    pub(crate) fn epoch<'a>(&'a self, fallback: &'a str) -> &'a str {
        self.0.as_ref().map_or(fallback, |v| v.epoch.as_str())
    }
    pub(crate) fn cache_key(
        &self,
        connection: &str,
        location: &str,
        provider: &str,
        model: &str,
    ) -> Result<String, String> {
        self.check()?;
        // The native cache's invalidation code relies on this exact prefix.
        Ok(format!(
            "{connection}:{}:{location}:{provider}:{model}",
            self.epoch("")
        ))
    }
}
