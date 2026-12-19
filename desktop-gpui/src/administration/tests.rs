use super::*;

fn row(id: &str, enabled: bool) -> Workspace {
    Workspace {
        id: id.into(),
        name: format!("Name {id}"),
        role: if id == "owner" {
            Role::Admin
        } else {
            Role::Member
        },
        enabled,
        created_at: None,
    }
}
fn list() -> Vec<Workspace> {
    vec![
        row("owner", true),
        row("live", true),
        row("disabled", false),
    ]
}
fn ready() -> Administration {
    let mut ui = Administration::default();
    assert!(ui.read().is_none());
    assert!(ui.bind(Some("owner")));
    let (first, _) = ui.read().unwrap();
    assert!(ui.read().is_none());
    assert!(!ui.complete(first, Ok(Answer::List(list()))));
    assert!(ui.can_edit());
    ui
}
#[test]
fn read_and_mutation_results_expire_on_switch_or_reopen() {
    let mut ui = ready();
    let (stale, _) = ui.read().unwrap();
    ui.open(None);
    ui.name = "Chat with QA".into();
    let (create, request) = ui.save().unwrap();
    assert!(matches!(request, Request::Create { .. }));
    assert!(ui.busy);
    assert!(ui.read().is_none() && ui.save().is_none());
    assert!(!ui.complete(stale, Ok(Answer::Hidden)));
    assert!(ui.busy);
    ui.bind(None);
    ui.bind(Some("owner"));
    let (read, _) = ui.read().unwrap();
    assert!(!ui.complete(
        create,
        Ok(Answer::Changed {
            workspace: row("new", true),
            key: None
        })
    ));
    assert!(ui.refreshing);
    ui.bind(Some("other"));
    assert!(!ui.complete(read, Ok(Answer::List(list()))));
    assert!(!ui.has_access() && ui.dialog == Dialog::Closed && ui.name.is_empty());
}

#[test]
fn protect_owner_and_require_an_explicit_transfer_then_forget_every_name() {
    let mut ui = ready();
    ui.open(Some("owner"));
    assert!(!ui.can_transfer() && ui.protected());
    ui.confirm(Dialog::Disable);
    ui.confirm(Dialog::Rotate);
    ui.choose(Role::Member);
    assert_eq!(ui.dialog, Dialog::Manage);
    assert_eq!(ui.role, Some(Role::Admin));
    ui.close();
    ui.open(Some("live"));
    ui.choose(Role::Admin);
    assert!(ui.save().is_none());
    assert_eq!(ui.dialog, Dialog::Transfer);
    ui.close();
    assert_eq!(ui.dialog, Dialog::Manage);
    assert!(ui.save().is_none());
    let (ticket, request) = ui.save().unwrap();
    assert!(matches!(request,Request::Update{ref id,role:Role::Admin,..} if id=="live"));
    ui.close();
    assert_eq!(ui.dialog, Dialog::Transfer);
    let mut promoted = row("live", true);
    promoted.role = Role::Admin;
    ui.complete(
        ticket,
        Ok(Answer::Changed {
            workspace: promoted,
            key: None,
        }),
    );
    assert!(ui.rows.is_empty() && ui.name.is_empty() && !ui.feedback.is_empty());
    assert_eq!(ui.dialog, Dialog::Closed);
    assert!(ui.selected().is_none());
    assert!(!ui.verified);
}
#[test]
fn a_disabled_workspace_can_only_regain_access_by_a_confirmed_rotation() {
    let mut ui = ready();
    ui.open(Some("disabled"));
    assert!(!ui.can_transfer());
    ui.choose(Role::Admin);
    assert_eq!(ui.role, Some(Role::Member));
    ui.confirm(Dialog::Disable);
    assert_eq!(ui.dialog, Dialog::Manage);
    ui.confirm(Dialog::Rotate);
    assert_eq!(ui.dialog, Dialog::Rotate);
    let (ticket, request) = ui.save().unwrap();
    assert!(matches!(request,Request::Rotate{ref id} if id=="disabled"));
    ui.complete(ticket, Err(Failure::AccessLost));
    assert!(!ui.has_access() && !ui.busy);
    assert_eq!(ui.dialog, Dialog::Closed);
}
#[test]
fn a_failed_refresh_blocks_saves_until_rechecked_and_a_changed_row_invalidates_the_form() {
    let mut ui = ready();
    ui.open(Some("live"));
    ui.name = "Edited here".into();
    let (ticket, _) = ui.read().unwrap();
    ui.complete(ticket, Err(Failure::Unavailable));
    assert!(!ui.can_edit() && ui.has_access() && ui.unavailable);
    assert!(ui.save().is_none());
    let (ticket, _) = ui.read().unwrap();
    ui.complete(ticket, Ok(Answer::List(list())));
    assert!(ui.can_edit() && !ui.unavailable);
    let (ticket, request) = ui.save().unwrap();
    assert!(matches!(request,Request::Update{ref name,..} if name=="Edited here"));
    ui.complete(ticket, Err(Failure::DuplicateName));
    assert!(ui.can_edit() && !ui.error.is_empty());
    let mut changed = list();
    changed[1].name = "Another writer".into();
    let (ticket, _) = ui.read().unwrap();
    ui.complete(ticket, Ok(Answer::List(changed)));
    assert_eq!(ui.dialog, Dialog::Closed);
    assert!(!ui.feedback.is_empty());
    let (ticket, _) = ui.read().unwrap();
    ui.complete(ticket, Ok(Answer::Hidden));
    assert!(!ui.has_access() && ui.rows.is_empty() && ui.feedback.is_empty());
}
