// Reuse the upstream scripted Codex executable. Every callback and page
// stays in memory. No system browser or provider is required.
#[tokio::test]
async fn codex_completion_retires_only_the_selected_loan_and_only_on_success() {
    use crate::{
        authority::{Loan, Permit},
        lending,
        profiles::{self, Profile},
    };
    let profile = || Profile {
        provider: "codex".into(),
        id: uuid::Uuid::new_v4().to_string(),
        isolated: true,
        permit: Permit::test_account(),
        ..Default::default()
    };
    let owner = profile();
    let adjacent = profile();
    lending::fixture::lend(&owner, "primary");
    lending::fixture::lend(&adjacent, "other");
    let pending = Loan::capture(&owner);
    let unaffected = Loan::capture(&adjacent);
    let signs = SignIns::default();

    for (outcome, expected) in [
        ("fail", Phase::Failed),
        ("never", Phase::Cancelled),
        ("success", Phase::Connected),
    ] {
        let (exe, dir) = codex_cli(outcome);
        let (notify, views) = recorder();
        let (open, _) = browser(true);
        let mut start = request(exe, dir.path(), &owner.id);
        // A loan starts on the guest and signs in on its Windows owner.
        start.connection_id = Some(uuid::Uuid::new_v4().to_string());
        let view = profiles::scope(owner.clone(), signs.start(start, notify, open))
            .await
            .unwrap();
        if outcome == "never" {
            assert_eq!(lending::lent_account(&owner).as_deref(), Some("primary"));
            signs.cancel(&view.id);
        }
        assert_eq!(end_of(&views, &view.id).await.phase, expected);
        let switched = outcome == "success";
        assert_eq!(
            lending::lent_account(&owner).as_deref(),
            (!switched).then_some("primary")
        );
        assert_eq!(pending.check().is_err(), switched);
        assert_eq!(lending::lent_account(&adjacent).as_deref(), Some("other"));
        unaffected.check().unwrap();
    }

    let mut markers = std::collections::HashMap::new();
    assert!(pending.insert(&mut markers, "late").is_err());
    let next = Loan::capture(&owner);
    next.insert(&mut markers, "next").unwrap();
    assert_eq!(next.get(&markers), Some(&"next"));
    assert!(pending.get(&markers).is_none());
    lending::fixture::lend(&owner, "new");
    assert_eq!(lending::lent_account(&owner).as_deref(), Some("new"));
    for account in [owner, adjacent] {
        lending::retire_lender(&account.id, account.permit.login());
    }
}
