use super::*;
use crate::{Chat, Settings};
const PC: &str = "00000000-0000-4000-a000-000000000001";
const GROUP: &str = "00000000-0000-4000-a000-000000000002";
const OTHER: &str = "00000000-0000-4000-a000-000000000003";
const WIN: &str = "00000000-0000-4000-a000-000000000004";
const WSL: &str = "00000000-0000-4000-a000-000000000005";
const EMPTY: &str = "00000000-0000-4000-a000-000000000006";
const ALONE: &str = "00000000-0000-4000-a000-000000000007";
const PEER: &str = "00000000-0000-4000-a000-000000000008";
const LINK: &str = "00000000-0000-4000-a000-000000000009";
const LABEL: &str = "00000000-0000-4000-a000-000000000010";
const CHAT: &str = "00000000-0000-4000-a000-000000000011";
fn arranged() -> Store {
    let fleet=serde_json::from_value(json!({
            "computers":[{"id":PC,"name":"Desktop"},{"id":GROUP,"name":"Computer"},{"id":OTHER,"name":"Other"}],
            "environments":[
                {"id":WIN,"name":"Windows","platform":"windows","computerId":PC},
                {"id":WSL,"name":"Ubuntu","distribution":"Ubuntu","platform":"wsl","discoveredOn":WIN,"computerId":PC},
                {"id":EMPTY,"name":"Debian","distribution":"Debian","platform":"wsl","discoveredOn":WIN,"computerId":PC},
                {"id":ALONE,"name":"Other","distribution":"debian","platform":"wsl","computerId":GROUP},
                {"id":PEER,"name":"Other","platform":"linux","computerId":PC}
            ],
            "accounts":[{"id":LABEL,"name":"Day","provider":"codex","purpose":"personal"}],
            "connections":[{"id":LINK,"accountId":LABEL,"environmentId":WIN,"profile":"isolated"}]
        })).unwrap();
    let mut meta = Meta {
        fleet,
        ..Meta::default()
    };
    let place =
        json!({"computerId":PC,"environmentId":WSL,"executionEnvironmentId":WIN,"path":"/code"});
    meta.preferences["recentLocations"] = json!([place]);
    meta.preferences["worktreeFolders"] = json!([
        format!("{PC}/{WIN}/{WSL}//code"),
        format!("{PC}/{PEER}/{PEER}//code")
    ]);
    meta.extra.insert(
        "comparisons".into(),
        json!([{"id":"a","location":place,"at":"old"},{"id":"b"}]),
    );
    meta.extra.insert(
        "sidebarOrder".into(),
        json!({"folders":[{"id":format!("{PC}/{WIN}/{WSL}//code"),"rank":"G","at":"old"}]}),
    );
    let mut store = Store::from_meta(meta).unwrap();
    let project = serde_json::from_value(place).unwrap();
    let mut chat = Chat::new(
        Settings {
            connection_id: Some(LINK.into()),
            ..Settings::default()
        },
        Some(project),
        1,
    );
    chat.id = CHAT.into();
    store.load(chat, vec!["light".into()]).unwrap();
    store
}
#[test]
fn display_group_preserves_exact_locations_and_rolls_back_without_resetting_content() {
    let mut store = arranged();
    let old = json!(store.meta);
    let edit = ComputerEdit::new(&store.meta.fleet, WIN).unwrap();
    let target = store.meta.fleet.computers[1].clone();
    let change = edit
        .apply(&mut store, WIN, "  Laptop  ", &target, "now")
        .unwrap();
    assert!(change.current(&store.meta.fleet));
    let mut drafts = crate::Drafts::default();
    let draft = crate::Scratch {
        computer_id: PC.into(),
        settings: Some(store.get(CHAT).unwrap().settings.clone()),
        ..Default::default()
    };
    let key = format!("scratch:{CHAT}");
    drafts.set(&key, "reopen me".into(), Some(draft), 2);
    change.drafts(&mut drafts, &store.meta.fleet, 3);
    let saved = drafts.get(&key).unwrap();
    assert_eq!(saved.scratch.as_ref().unwrap().computer_id, GROUP);
    assert_eq!(saved.text, "reopen me");
    let mut detached = crate::Scratch {
        computer_id: PC.into(),
        ..Default::default()
    };
    assert!(!change.scratch(&mut detached, &store.meta.fleet));
    assert_eq!(detached.computer_id, PC);
    assert_eq!(store.meta.fleet.computers[0].name, "Laptop");
    assert_eq!(
        store.meta.fleet.environment(WSL).unwrap().computer_id,
        GROUP
    );
    assert_eq!(store.meta.fleet.environment(PEER).unwrap().computer_id, PC);
    assert!(store.meta.fleet.environment(EMPTY).is_none());
    assert!(store.is_light(CHAT));
    let row = store.get(CHAT).unwrap();
    assert!(
        store
            .meta
            .fleet
            .validate_selection(&row.settings, row.location.as_ref())
            .is_ok()
    );
    assert_eq!(
        store.meta.preferences["recentLocations"][0]["computerId"],
        GROUP
    );
    assert_eq!(
        store.meta.preferences["worktreeFolders"],
        json!([
            format!("{GROUP}/{WIN}/{WSL}//code"),
            format!("{PC}/{PEER}/{PEER}//code")
        ])
    );
    assert_eq!(
        store.meta.extra["comparisons"][0]["location"]["computerId"],
        GROUP
    );
    assert_eq!(
        store.meta.extra["sidebarOrder"]["folders"][0]["id"],
        format!("{GROUP}/{WIN}/{WSL}//code")
    );
    store.edit(CHAT).unwrap().title = "new".into();
    change.rollback(&mut store);
    assert_eq!(store.get(CHAT).unwrap().title, "new");
    assert_eq!(
        store
            .get(CHAT)
            .unwrap()
            .location
            .as_ref()
            .unwrap()
            .computer_id,
        PC
    );
    assert_eq!(json!(store.meta), old);
}
#[test]
fn cross_device_changes_to_group_or_target_cannot_be_overwritten() {
    let mut store = arranged();
    let edit = ComputerEdit::new(&store.meta.fleet, WIN).unwrap();
    let target = store.meta.fleet.computers[1].clone();
    assert!(
        edit.apply(&mut store, PEER, "Name", &target, "now")
            .is_err()
    );
    assert!(edit.apply(&mut store, WIN, "", &target, "now").is_err());
    assert!(ComputerEdit::new(&store.meta.fleet, WSL).is_err());
    store.meta_mut().fleet.computers[1].name = "Renamed".into();
    assert!(edit.apply(&mut store, WIN, "Name", &target, "now").is_err());
    let target = store.meta.fleet.computers[1].clone();
    let change = edit.apply(&mut store, WIN, "Name", &target, "now").unwrap();
    let f = &mut store.meta_mut().fleet;
    f.computers[0].name = "Elsewhere".into();
    f.environments[0].computer_id = OTHER.into();
    assert!(!change.current(f));
    change.rollback(&mut store);
    assert_eq!(store.meta.fleet.computers[0].name, "Elsewhere");
    assert_eq!(
        store.meta.fleet.environment(WIN).unwrap().computer_id,
        OTHER
    );
}
