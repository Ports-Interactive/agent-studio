use serde_json::{Value, json};
#[path = "core/jobs.rs"]
mod jobs;
use studio_screens::{Computer, Edit, Effect, Item, Kind, Library, Ticket};

const DESK: &str = "11111111-1111-4111-8111-111111111111";
const WSL: &str = "22222222-2222-4222-8222-222222222222";
const REMOTE: &str = "33333333-3333-4333-8333-333333333333";

fn id(n: u32) -> String {
    format!("{n:08x}-0000-4000-8000-000000000000")
}

fn group(n: u32, name: &str, parent: Option<u32>, environment: &str) -> Value {
    json!({"id":id(n),"environmentId":environment,"name":name,"parent":parent.map(id),"createdAt":"2026-11-24T00:00:00.000Z"})
}

fn screen(n: u32, title: &str, parent: Option<u32>, environment: &str) -> Value {
    json!({"id":id(n),"revision":1,"title":title,"description":"","environmentId":environment,
        "project":"","folder":"C:\\work","conversationId":id(5000),"createdAt":"","updatedAt":"",
        "commands":0,"group":parent.map(id)})
}

fn fixture() -> Value {
    json!({"groups":[
        group(1,"Unreal editors",None,DESK),group(2,"Edvisor",None,DESK),
        group(3,"Linear",Some(2),DESK),group(4,"archive",Some(2),DESK),group(5,"Empty",None,DESK),
        group(6,"Ubuntu",None,WSL)],
        "screens":[
        screen(101,"NationGame editor",Some(1),DESK),screen(102,"Bluevox editor",Some(1),DESK),
        screen(103,"Ticket queue",Some(3),DESK),screen(104,"Daily work log",Some(3),DESK),
        screen(105,"Edvisor PR ranking",Some(2),DESK),screen(106,"Scratch",None,DESK),
        screen(107,"Builds",Some(6),WSL)]})
}

fn desk() -> Computer {
    let mut host = Computer::new("desktop", "Desktop", DESK);
    host.places.push(WSL.into());
    host
}

fn host() -> Library {
    let mut app = Library::default();
    app.set_computers(vec![desk()]).unwrap();
    app
}

fn requests(app: &mut Library) -> Vec<(Ticket, String, Value)> {
    app.effects()
        .into_iter()
        .filter_map(|e| match e {
            Effect::Request {
                ticket,
                environment,
                request,
            } => Some((ticket, environment, request)),
            _ => None,
        })
        .collect()
}

fn take(app: &mut Library) -> (Ticket, String, Value) {
    let mut pending = requests(app);
    assert_eq!(pending.len(), 1, "{pending:?}");
    pending.pop().unwrap()
}

fn loaded() -> Library {
    let mut app = host();
    app.refresh();
    let (ticket, environment, request) = take(&mut app);
    assert_eq!(environment, DESK);
    assert_eq!(request, json!({"op":"list"}));
    assert!(app.complete(ticket, Ok(fixture()), 0));
    app
}

fn names(app: &Library, search: &str) -> Vec<String> {
    app.tree(search).into_iter().map(|r| r.title).collect()
}

#[test]
fn groups_and_screens_follow_the_original_search_and_folding_rules() {
    let mut app = loaded();
    assert_eq!(
        names(&app, ""),
        [
            "Desktop",
            "Edvisor",
            "archive",
            "Linear",
            "Ticket queue",
            "Daily work log",
            "Edvisor PR ranking",
            "Empty",
            "Ubuntu",
            "Builds",
            "Unreal editors",
            "NationGame editor",
            "Bluevox editor",
            "Scratch"
        ]
    );
    assert_eq!(
        names(&app, "ticket"),
        ["Desktop", "Edvisor", "Linear", "Ticket queue"]
    );
    assert_eq!(
        names(&app, " unreal "),
        [
            "Desktop",
            "Unreal editors",
            "NationGame editor",
            "Bluevox editor"
        ]
    );
    assert_eq!(
        names(&app, "LINEAR"),
        [
            "Desktop",
            "Edvisor",
            "Linear",
            "Ticket queue",
            "Daily work log"
        ]
    );
    assert!(names(&app, "missing").is_empty());
    app.toggle("desktop", Some(&id(2)));
    assert!(app.folded().contains(&format!("screens/desktop/{}", id(2))));
    assert!(!names(&app, "").contains(&"Linear".to_string()));
    assert!(names(&app, "ticket").contains(&"Linear".to_string()));
    app.toggle("desktop", None);
    assert_eq!(names(&app, ""), ["Desktop"]);
    app.reveal("desktop", Some(&id(3)));
    assert!(app.folded().is_empty());
    let list = app.tree("");
    assert_eq!(list[4].depth, 3);
    assert_eq!(list[4].kind, Kind::Screen);
    assert_eq!(list[4].item(), Some(Item::Screen(id(103))));
    assert_eq!(
        app.shelf("desktop")
            .unwrap()
            .path(Some(&id(3)))
            .iter()
            .map(|g| g.name.as_str())
            .collect::<Vec<_>>(),
        ["Edvisor", "Linear"]
    );
}

#[test]
fn cycles_orphans_and_removed_places_never_hide_other_screens() {
    let mut app = host();
    app.refresh();
    let (ticket, _, _) = take(&mut app);
    app.complete(ticket,Ok(json!({
        "groups":[group(1,"B",Some(2),DESK),group(2,"A",Some(1),DESK),group(3,"Other",Some(2),WSL),
            group(4,"Gone",None,REMOTE),group(5,"Nested",Some(1),DESK),group(6,"Missing",Some(999),DESK)],
        "screens":[screen(10,"Crossed",Some(3),DESK),screen(11,"Above",Some(999),DESK),
            screen(12,"Local",Some(5),DESK),screen(13,"Hidden",None,REMOTE)]
    })),0);
    assert_eq!(
        names(&app, ""),
        [
            "Desktop", "A", "B", "Nested", "Local", "Missing", "Other", "Crossed", "Above"
        ]
    );
    let shelf = app.shelf("desktop").unwrap();
    assert!(shelf.screen(&id(10)).unwrap().group.is_none());
    assert!(shelf.group(&id(1)).unwrap().parent.is_none());
    assert!(shelf.group(&id(3)).unwrap().parent.is_none());
    assert!(app.open_at("desktop", REMOTE, &id(13)).is_err());
    assert!(app.open_at("desktop", WSL, &id(10)).is_err());
}

#[test]
fn a_deep_tree_and_arbitrary_size_numeric_names_need_no_recursion() {
    let mut app = host();
    app.refresh();
    let (ticket, _, _) = take(&mut app);
    let mut groups: Vec<_> = (1..=5000)
        .map(|i| group(i, &format!("Tool {i}"), (i > 1).then_some(i - 1), DESK))
        .collect();
    groups.push(group(5001, "Tóol 100000000000000000000000", None, DESK));
    groups.push(group(5002, "Tool 9", None, DESK));
    groups.push(group(5003, "Tool 12", None, DESK));
    app.complete(
        ticket,
        Ok(json!({"screens":[screen(9999,"Bottom",Some(5000),DESK)],"groups":groups})),
        0,
    );
    let rows = app.tree("");
    assert_eq!(rows[5001].title, "Bottom");
    assert_eq!(rows[5001].depth, 5001);
    assert_eq!(rows[5002].title, "Tool 9");
    assert_eq!(rows[5003].title, "Tool 12");
    assert_eq!(rows[5004].title, "Tóol 100000000000000000000000");
    assert_eq!(app.tree("bottom").len(), 5002);
}

#[test]
fn destinations_and_drops_exclude_wrong_computers_places_cycles_and_noops() {
    let mut app = loaded();
    let item = Item::Group(id(2));
    let all = app.destinations("desktop", &Item::Screen(id(106)));
    assert_eq!(
        all.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(),
        [
            "Desktop",
            "Edvisor",
            "archive",
            "Linear",
            "Empty",
            "Unreal editors"
        ]
    );
    assert_eq!(all[3].depth, 2);
    assert!(all[0].current);
    assert_eq!(
        app.destinations("desktop", &item)
            .iter()
            .map(|d| d.name.as_str())
            .collect::<Vec<_>>(),
        ["Desktop", "Empty", "Unreal editors"]
    );
    for parent in [Some(id(2)), Some(id(3)), Some(id(6)), Some(id(999)), None] {
        assert!(!app.accepts("desktop", &item, "desktop", parent.as_deref()));
        assert!(
            app.change(
                "desktop",
                Edit::Move {
                    item: item.clone(),
                    parent
                }
            )
            .is_err()
        );
    }
    assert!(app.accepts("desktop", &item, "desktop", Some(&id(1))));
    assert!(!app.accepts("desktop", &item, "other", Some(&id(1))));
    assert!(!app.accepts("desktop", &Item::Screen(id(107)), "desktop", Some(&id(1))));
    assert!(requests(&mut app).is_empty());
}

#[test]
fn the_owner_alone_receives_edits_and_authoritative_group_changes() {
    let mut app = loaded();
    app.change(
        "desktop",
        Edit::Move {
            item: Item::Screen(id(106)),
            parent: Some(id(3)),
        },
    )
    .unwrap();
    let (ticket, environment, request) = take(&mut app);
    assert_eq!(environment, DESK);
    assert_eq!(
        request,
        json!({"op":"moveScreen","id":id(106),"group":id(3)})
    );
    assert_eq!(
        app.shelf("desktop")
            .unwrap()
            .screen(&id(106))
            .unwrap()
            .group,
        Some(id(3))
    );
    app.refresh();
    assert!(requests(&mut app).is_empty());
    assert!(
        app.change("desktop", Edit::new_group("wait", None))
            .is_err()
    );
    app.complete(ticket, Err("Error: Host refused".into()), 1);
    assert_eq!(
        app.shelf("desktop")
            .unwrap()
            .screen(&id(106))
            .unwrap()
            .group,
        None
    );
    assert_eq!(
        app.shelf("desktop").unwrap().error.as_deref(),
        Some("Host refused")
    );
    let (refresh, _, _) = take(&mut app);
    app.change(
        "desktop",
        Edit::Rename {
            group: id(6),
            name: "  WSL\nTools\u{202e}  ".into(),
        },
    )
    .unwrap();
    let (ticket, place, request) = take(&mut app);
    assert_eq!(place, WSL);
    assert_eq!(
        request,
        json!({"op":"renameGroup","group":id(6),"name":"WSL Tools"})
    );
    assert_eq!(
        app.shelf("desktop").unwrap().group(&id(6)).unwrap().name,
        "WSL Tools"
    );
    assert!(!app.complete(refresh, Ok(fixture()), 2));
    app.complete(
        ticket,
        Ok(json!({"groups":[group(6,"WSL Tools",None,WSL)],"members":{(id(107)):id(6)}})),
        3,
    );
    let shelf = app.shelf("desktop").unwrap();
    assert_eq!(shelf.groups.len(), 1);
    assert_eq!(shelf.screen(&id(101)).unwrap().group, None);
    assert_eq!(shelf.screen(&id(107)).unwrap().group, Some(id(6)));
    assert_eq!(take(&mut app).2, json!({"op":"list"}));
}

#[test]
fn new_group_with_screen_waits_for_assigned_id_and_keeps_group_if_filing_fails() {
    let mut app = loaded();
    assert!(
        app.change("desktop", Edit::new_group("\u{202e}", None))
            .is_err()
    );
    app.change("desktop", Edit::group_with("Tools", id(103)))
        .unwrap();
    let (create, _, request) = take(&mut app);
    assert_eq!(
        request,
        json!({"op":"createGroup","environmentId":DESK,"name":"Tools","parent":id(3)})
    );
    let made = group(9, "Tools", Some(3), DESK);
    app.complete(
        create,
        Ok(
            json!({"group":made,"groups":[group(3,"Linear",None,DESK),made],
        "members":{(id(103)):id(3)}}),
        ),
        1,
    );
    let (move_ticket, _, request) = take(&mut app);
    assert_eq!(
        request,
        json!({"op":"moveScreen","group":id(9),"id":id(103)})
    );
    app.complete(move_ticket, Err("Not saved".into()), 2);
    let shelf = app.shelf("desktop").unwrap();
    assert!(shelf.group(&id(9)).is_some());
    assert_eq!(shelf.screen(&id(103)).unwrap().group, Some(id(3)));
    app.change("desktop", Edit::Ungroup { group: id(9) })
        .unwrap();
    let (remove, _, request) = take(&mut app);
    assert_eq!(request, json!({"op":"deleteGroup","group":id(9)}));
    app.complete(
        remove,
        Ok(json!({"groups":[group(3,"Linear",None,DESK)],"members":{}})),
        3,
    );
    assert!(app.shelf("desktop").unwrap().group(&id(9)).is_none());
}

#[test]
fn screen_open_is_scoped_and_does_not_reopen_after_deletion() {
    let mut app = loaded();
    app.open("desktop", &id(106)).unwrap();
    let (old, _, _) = take(&mut app);
    app.open("desktop", &id(107)).unwrap();
    assert!(!app.complete(old, Ok(json!({})), 1));
    let (read, place, request) = take(&mut app);
    assert_eq!(place, WSL);
    assert_eq!(request, json!({"op":"read","id":id(107)}));
    let detail = json!({"id":id(107),"environmentId":WSL,"title":"Builds","revision":1,"html":"<div>Jobs</div>","actions":[]});
    app.complete(read, Ok(detail.clone()), 2);
    let (load, _, _) = take(&mut app);
    app.complete(load, Ok(json!({"values":{"key":42}})), 3);
    assert!(
        matches!(&app.effects()[..],[Effect::Open{detail:body,values,..}] if body==&detail && values["key"]==42)
    );
    app.open("desktop", &id(107)).unwrap();
    let (read, _, _) = take(&mut app);
    app.complete(read, Ok(detail), 4);
    let (late, _, _) = take(&mut app);
    app.change("desktop", Edit::Delete { screen: id(107) })
        .unwrap();
    let (remove, _, _) = take(&mut app);
    app.complete(remove, Ok(json!({})), 5);
    assert!(!app.complete(late, Ok(json!({"values":{}})), 6));
    assert!(matches!(&app.effects()[..],[Effect::Deleted{id:screen,..}] if screen==&id(107)));
}

#[test]
fn shelf_replacement_rolls_back_pending_edits_and_prevents_cross_device_results() {
    let mut app = loaded();
    app.change(
        "desktop",
        Edit::Rename {
            group: id(2),
            name: "Pending".into(),
        },
    )
    .unwrap();
    let (late, _, _) = take(&mut app);
    let mut offline = desk();
    offline.online = false;
    app.set_computers(vec![offline]).unwrap();
    assert!(!app.complete(late, Ok(json!({"groups":[],"members":{}})), 0));
    assert_eq!(
        app.shelf("desktop").unwrap().group(&id(2)).unwrap().name,
        "Edvisor"
    );
    assert!(app.open("desktop", &id(106)).is_err());
    app.refresh();
    assert!(requests(&mut app).is_empty());
    let replacement = Computer::new("desktop", "Changed", REMOTE);
    app.set_computers(vec![replacement]).unwrap();
    assert!(app.tree("").is_empty());
    app.refresh();
    let (ticket, place, _) = take(&mut app);
    assert_eq!(place, REMOTE);
    app.complete(
        ticket,
        Ok(json!({"screens":[screen(106,"Legacy",None,REMOTE)]})),
        0,
    );
    assert!(!app.shelf("desktop").unwrap().groupable);
    assert!(
        app.change("desktop", Edit::new_group("Group", None))
            .is_err()
    );
    assert!(
        app.set_computers(vec![desk(), Computer::new("other", "Other", WSL)])
            .is_err()
    );
    assert_eq!(names(&app, ""), ["Changed", "Legacy"]);
}
