//! Keep an uncertain or completed redemption bound to the login which
//! authorized it. Account ids alone can be reused after a disconnect.
use super::{profiles, Scope};

#[derive(Clone, PartialEq, Eq)]
struct Owner {
    epoch: String,
    loan: u64,
    account: u64,
}
impl Owner {
    fn capture(profile: &profiles::Profile) -> Self {
        let login = profile.permit.login();
        Self {
            epoch: login.epoch("").to_owned(),
            loan: login.loan_revision(),
            account: login.account_revision(),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ResetOwner {
    connection: String,
    owner: Owner,
    lender: Option<Owner>,
}

const CHANGED: &str =
    "This account changed. Check its usage in Connections before requesting a reset.";

impl ResetOwner {
    pub(crate) fn capture() -> Self {
        let profile = profiles::current();
        Self {
            connection: profile.id.clone(),
            owner: Owner::capture(&profile),
            lender: profile.lender.as_deref().map(Owner::capture),
        }
    }
    pub(crate) fn check(&self) -> Result<(), &'static str> {
        if Scope::may_report(&profiles::current()) && *self == Self::capture() {
            Ok(())
        } else {
            Err(CHANGED)
        }
    }
}

pub(crate) struct ResetAttempt {
    owner: ResetOwner,
    outcome: Option<String>,
}

impl ResetAttempt {
    pub(crate) fn new(owner: ResetOwner, outcome: Option<String>) -> Self {
        Self { owner, outcome }
    }
    pub(crate) fn replay(&self, owner: &ResetOwner) -> Result<Option<&str>, &'static str> {
        if &self.owner != owner {
            return Err(CHANGED);
        }
        owner.check()?;
        Ok(self.outcome.as_deref())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        profiles::{scope, Profile},
        ResetAttempt, ResetOwner,
    };
    use crate::authority::Permit;
    use std::sync::atomic::Ordering;

    fn managed(id: &str) -> Profile {
        Profile {
            id: id.to_owned(),
            permit: Permit::test_account(),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn a_lost_or_settled_reset_is_private_to_that_login() {
        let first = managed("same-id");
        let owner = scope(first.clone(), async { ResetOwner::capture() }).await;
        let pending = ResetAttempt::new(owner.clone(), None);
        let settled = ResetAttempt::new(owner.clone(), Some("alreadyRedeemed".into()));
        scope(first.clone(), async {
            assert_eq!(settled.replay(&owner), Ok(Some("alreadyRedeemed")));
            assert_eq!(pending.replay(&owner), Ok(None));
        })
        .await;
        scope(managed("same-id"), async {
            let replacement = ResetOwner::capture();
            assert!(owner.check().is_err());
            assert!(settled.replay(&replacement).is_err());
            assert!(pending.replay(&replacement).is_err());
            assert!(pending.replay(&owner).is_err());
        })
        .await;
        scope(first.clone(), async {
            first.permit.login().account_changed();
            let changed = ResetOwner::capture();
            assert!(owner.check().is_err());
            assert!(settled.replay(&changed).is_err());
            assert!(pending.replay(&changed).is_err());
            assert!(changed.check().is_ok());
        })
        .await;
    }

    #[tokio::test]
    async fn an_inflight_reset_checks_the_loan_and_the_authority_again_before_delivery() {
        let lender = managed("windows");
        let guest = Profile {
            lender: Some(Box::new(lender.clone())),
            ..managed("guest")
        };
        scope(guest.clone(), async {
            let owner = ResetOwner::capture();
            assert!(owner.check().is_ok());
            lender.permit.login().retire_loan();
            assert!(owner.check().is_err());
            let owner = ResetOwner::capture();
            assert!(owner.check().is_ok());
            lender.permit.login().account_changed();
            assert!(owner.check().is_err());
            let owner = ResetOwner::capture();
            assert!(owner.check().is_ok());
            guest
                .permit
                .process
                .as_ref()
                .unwrap()
                .store(false, Ordering::Release);
            assert!(owner.check().is_err());
        })
        .await;
    }
}
