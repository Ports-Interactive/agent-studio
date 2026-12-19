//! A login can outlive an individual CLI. The nonce is local to this
//! process and identifies the same stream of usage updates until the login
//! owner changes. It is independent of names, tools and context settings.
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

#[derive(Clone, Debug, Default)]
pub(crate) struct UsageLogin(Option<Arc<Login>>);

#[derive(Debug)]
struct Login {
    epoch: String,
    active: AtomicBool,
}

impl UsageLogin {
    pub(super) fn new() -> Self {
        Self(Some(Arc::new(Login {
            epoch: uuid::Uuid::new_v4().to_string(),
            active: AtomicBool::new(true),
        })))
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
