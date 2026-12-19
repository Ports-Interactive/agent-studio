use super::{ENABLED, EXCLUDE, Edit, Toggle};
use serde_json::{Value, json};
use studio_domain as domain;

fn meta(prefs: Value) -> domain::Meta {
    let connections=[("a","one","desktop"),("b","two","desktop"),("c","one","laptop"),("d","three","desktop")]
        .map(|(id,account,env)|json!({"id":id,"accountId":account,"environmentId":env,"profile":"isolated"}));
    let mut meta = domain::Meta {
        preferences: prefs,
        ..Default::default()
    };
    meta.fleet.connections = serde_json::from_value(json!(connections)).unwrap();
    meta
}
fn include(id: &str) -> Toggle {
    Toggle::Include(id.into())
}

#[test]
fn legacy_account_exclusions_become_per_connection_without_crossing_computers() {
    let mut m =
        meta(json!({"balanceExcluded":["one","removed"],"balanceAccounts":true,"other":42}));
    let edit = Edit::new(&m, &include("c")).unwrap();
    edit.write(&mut m.preferences, false);
    assert_eq!(
        m.preferences,
        json!({"balanceAccounts":true,"balanceExcludedConnections":["a"],"other":42})
    );
    assert!(edit.current(&m.preferences));
    let next = Edit::new(&m, &include("a")).unwrap();
    next.write(&mut m.preferences, false);
    assert_eq!(m.preferences, json!({"balanceAccounts":true,"other":42}));
    assert!(!edit.current(&m.preferences));
}
#[test]
fn failed_save_rolls_back_only_touched_fields_and_detects_newer_remote_values() {
    let prefs = json!({"balanceExcluded":["one"],"other":"old"});
    let mut m = meta(prefs.clone());
    let edit = Edit::new(&m, &include("d")).unwrap();
    edit.write(&mut m.preferences, false);
    assert_eq!(m.preferences[EXCLUDE], json!(["a", "c", "d"]));
    m.preferences["other"] = json!("new");
    assert!(edit.current(&m.preferences));
    edit.write(&mut m.preferences, true);
    assert_eq!(
        m.preferences,
        json!({"balanceExcluded":["one"],"other":"new"})
    );
    edit.write(&mut m.preferences, false);
    m.preferences[EXCLUDE] = json!(["b"]);
    assert!(!edit.current(&m.preferences));
}
#[test]
fn explicit_empty_list_wins_and_disabling_keeps_selections() {
    let mut m = meta(json!({"balanceExcluded":["one"],"balanceExcludedConnections":[]}));
    let pick = Edit::new(&m, &include("d")).unwrap();
    pick.write(&mut m.preferences, false);
    assert_eq!(m.preferences, json!({"balanceExcludedConnections":["d"]}));
    let on = Edit::new(&m, &Toggle::Enabled).unwrap();
    on.write(&mut m.preferences, false);
    assert_eq!(m.preferences[ENABLED], true);
    let off = Edit::new(&m, &Toggle::Enabled).unwrap();
    off.write(&mut m.preferences, false);
    assert_eq!(m.preferences, json!({"balanceExcludedConnections":["d"]}));
    assert!(!on.current(&m.preferences));
}
#[test]
fn removed_and_duplicate_ids_are_cleaned_in_existing_order_and_stale_actions_fail() {
    let mut m = meta(json!({"balanceExcludedConnections":["d","a","removed","d"]}));
    assert!(Edit::new(&m, &include("removed")).is_none());
    let edit = Edit::new(&m, &include("b")).unwrap();
    edit.write(&mut m.preferences, false);
    assert_eq!(m.preferences[EXCLUDE], json!(["d", "a", "b"]));
    assert!(Edit::new(&meta(json!("invalid")), &Toggle::Enabled).is_none());
}
