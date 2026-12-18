use serde_json::{Value, json};
use std::sync::Arc;
use studio_domain::{
    Chat, Fleet, Location, Message, Meta, Properties, Role, Scratch, Settings, Status, new_id,
};
use studio_repositories::*;

const COMPUTER: &str = "11111111-1111-4111-8111-111111111111";
const ENV: &str = "22222222-2222-4222-8222-222222222222";
const WSL: &str = "33333333-3333-4333-8333-333333333333";
const CONNECTION: &str = "44444444-4444-4444-8444-444444444444";
const ACCOUNT: &str = "55555555-5555-4555-8555-555555555555";

fn fleet() -> Fleet {
    serde_json::from_value(json!({
        "computers":[{"id":COMPUTER,"name":"Lab"}],
        "environments":[
            {"id":ENV,"computerId":COMPUTER,"name":"Local","platform":"windows"},
            {"id":WSL,"computerId":COMPUTER,"name":"Linux","platform":"wsl","discoveredOn":ENV}],
        "accounts":[{"id":ACCOUNT,"name":"QA","provider":"codex","purpose":"personal"}],
        "connections":[{"id":CONNECTION,"accountId":ACCOUNT,"environmentId":ENV,"profile":"isolated"}]
    })).unwrap()
}

fn location() -> Location {
    Location {
        computer_id: COMPUTER.into(),
        environment_id: ENV.into(),
        path: r"C:\Orchard\app".into(),
        ..Location::default()
    }
}

fn folder() -> Folder {
    Folder::from_fleet(&fleet(), &location(), Some(ENV), |_| false).unwrap()
}

fn settings() -> Settings {
    Settings {
        connection_id: Some(CONNECTION.into()),
        model: "GPT-6".into(),
        reasoning: "high".into(),
        ..Settings::default()
    }
}

fn scope() -> Scope {
    Scope::new("draft", settings()).with_folder(folder(), &json!({}))
}

fn reply(controller: &mut Controller, command: &str) -> (Ticket, Value) {
    match controller.event().unwrap() {
        Event::Request {
            ticket,
            args,
            command: name,
            environment,
        } => {
            assert_eq!(name, command);
            if command == "manage_repository" {
                assert_eq!(environment.as_deref(), args["environmentId"].as_str());
            } else {
                assert!(environment.is_none())
            }
            (ticket, args)
        }
        other => panic!("expected {command}, got {other:?}"),
    }
}

fn request(controller: &mut Controller, op: &str) -> (Ticket, Value) {
    let (ticket, args) = reply(controller, "manage_repository");
    assert_eq!(args["request"]["op"], op);
    (ticket, args["request"].clone())
}

fn prepared(controller: &mut Controller) -> Arc<Plan> {
    match controller.event().unwrap() {
        Event::Prepared { plan, .. } => plan,
        event => panic!("expected prepared, got {event:?}"),
    }
}

fn branches() -> Value {
    json!({"repository":true,"current":"main","default":"stable","branches":[
        {"name":"feature"},{"name":"other","worktree":"C:/other/app"},{"name":"stable"},
        {"name":"main"},{"name":"remote","remote":"origin"}
    ]})
}

fn loaded() -> Controller {
    let mut ctrl = Controller::default();
    ctrl.refresh(&folder());
    let (ticket, req) = request(&mut ctrl, "branches");
    assert_eq!(req["path"], location().path);
    assert!(ctrl.complete(ticket, Ok(branches())));
    ctrl
}

fn start_create(ctrl: &mut Controller) -> (Ticket, String) {
    let mut s = scope();
    s.choice.worktree = Some(true);
    let start = Start::new(&s, "Pêra on the shelf");
    let id = start.id.clone();
    ctrl.prepare(start).unwrap();
    let (ticket, args) = request(ctrl, "create");
    assert_eq!(
        args,
        json!({"op":"create","name":"pera-on-the-shelf","id":id,"path":location().path})
    );
    (ticket, id)
}

fn made() -> Value {
    json!({"path":"C:/QA/tree/app","branch":"agent-studio/pera","base":"main"})
}

fn created() -> Chat {
    let mut ctrl = loaded();
    let (ticket, _) = start_create(&mut ctrl);
    ctrl.complete(ticket, Ok(made()));
    request(&mut ctrl, "branches");
    prepared(&mut ctrl).chats[0].chat(0)
}

#[test]
fn a_distribution_routes_through_windows_without_changing_the_requested_environment() {
    let mut loc = location();
    loc.environment_id = WSL.into();
    loc.execution_environment_id = Some(ENV.into());
    loc.path = "/home/qa/project".into();
    let remote = Folder::from_fleet(&fleet(), &loc, None, |id| id == ENV).unwrap();
    assert!(!remote.local && remote.available);
    assert_eq!(remote.host, ENV);
    assert_eq!(remote.key, format!("{COMPUTER}/{ENV}/{WSL}/{}", loc.path));
    let mut ctrl = Controller::default();
    ctrl.refresh(&remote);
    let (_, args) = reply(&mut ctrl, "manage_repository");
    assert_eq!(args["environmentId"], WSL);
    assert_eq!(args["request"]["path"], loc.path);
    let hidden = Folder::from_fleet(&fleet(), &loc, None, |_| false).unwrap();
    assert_eq!(ctrl.refresh(&hidden), None);
    let local = Folder::from_fleet(&fleet(), &loc, Some(ENV), |_| false).unwrap();
    assert!(local.local && local.available);
    let mut s = Scope::new("wsl", settings()).with_folder(local, &json!({}));
    s.validate(&fleet(), |_| Ok(())).unwrap();
    s.runs = Some(Runs::new(&settings()));
    assert!(
        s.validate(&fleet(), |_| Ok(()))
            .unwrap_err()
            .contains("another")
    );
    s.runs.as_mut().unwrap().add(&settings());
    s.validate(&fleet(), |_| Ok(())).unwrap();
    s.folder = Some(remote);
    assert!(s.validate(&fleet(), |_| Ok(())).is_err());
    loc.computer_id = new_id();
    assert!(Folder::from_fleet(&fleet(), &loc, Some(ENV), |_| true).is_err());
}

#[test]
fn preferences_and_scratch_choices_are_independent_of_comparison_choices() {
    let loc = location();
    let choice = BranchChoice {
        branch: Some("feature".into()),
        worktree: Some(true),
    };
    let mut scratch = Scratch::default();
    scratch.extra.insert("other".into(), json!(1));
    choice.write(&mut scratch);
    assert_eq!(
        BranchChoice::read(&scratch).json(),
        json!({"branch":"feature","worktree":true})
    );
    let mut preferences = json!({"worktreeFolders":["elsewhere"]});
    choice.remember(&loc, &mut preferences);
    choice.remember(&loc, &mut preferences);
    assert_eq!(
        preferences["worktreeFolders"],
        json!(["elsewhere", location_key(&loc)])
    );
    let mut restored = Scope::new("draft", settings()).with_folder(folder(), &preferences);
    assert!(restored.apart());
    restored.runs = Some(Runs::new(&settings()));
    assert!(restored.start_folder().is_none() && !restored.apart());
    let off = BranchChoice {
        worktree: Some(false),
        branch: None,
    };
    off.write(&mut scratch);
    assert_eq!(scratch.extra.get("other"), Some(&json!(1)));
    assert_eq!(BranchChoice::read(&scratch), off);
    off.remember(&loc, &mut preferences);
    assert_eq!(preferences["worktreeFolders"], json!(["elsewhere"]));
}

#[test]
fn concurrent_reads_are_shared_and_retired_reads_cannot_enter_the_next_workspace() {
    let mut ctrl = Controller::default();
    let old = ctrl.refresh(&folder()).unwrap();
    assert_eq!(ctrl.refresh(&folder()), Some(old));
    request(&mut ctrl, "branches");
    assert!(ctrl.event().is_none());
    ctrl.clear();
    let at = ctrl.refresh(&folder()).unwrap();
    assert_ne!(at, old);
    assert!(!ctrl.complete(old, Ok(branches())));
    assert!(ctrl.at(&folder()).is_none());
    request(&mut ctrl, "branches");
    ctrl.complete(at, Ok(branches()));
    let repo = ctrl.at(&folder()).unwrap().clone();
    assert_eq!(
        repo.branches
            .iter()
            .map(|b| b.name.as_str())
            .collect::<Vec<_>>(),
        ["main", "stable", "feature", "other", "remote"]
    );
    assert_eq!(
        repo.branches
            .iter()
            .map(|b| b.note(&repo))
            .collect::<Vec<_>>(),
        ["Current", "", "", "Worktree", "origin"]
    );
    assert_eq!(repo.tip(&BranchChoice::default(), false), "Branch · main");
    assert_eq!(
        repo.tip(&BranchChoice::default(), true),
        "Worktree from main"
    );
    let retry = ctrl.refresh(&folder()).unwrap();
    ctrl.complete(retry, Err("offline".into()));
    assert!(Arc::ptr_eq(&repo, ctrl.at(&folder()).unwrap()));
}

#[test]
fn only_selected_file_mentions_move_into_the_worktree() {
    let mut mentions = vec![
        json!({"kind":"file","path":"c:/ORCHARD/app/FRUIT.txt"}),
        json!({"kind":"file","path":"C:/Orchard/app-sibling/ignored"}),
        json!({"kind":"app","path":"C:/Orchard/app/dont-move"}),
    ];
    moved_mentions(&mut mentions, r"C:\Orchard\app\", r"C:\tree\app\");
    assert_eq!(mentions[0]["path"], r"C:\tree\app/FRUIT.txt");
    assert_eq!(mentions[1]["path"], "C:/Orchard/app-sibling/ignored");
    assert_eq!(mentions[2]["path"], "C:/Orchard/app/dont-move");
    let mut posix = vec![json!({"kind":"file","path":"/Home/QA/app/main.rs"})];
    moved_mentions(&mut posix, "/home/qa/app", "/tree");
    assert_eq!(posix[0]["path"], "/Home/QA/app/main.rs");
    moved_mentions(&mut posix, "/Home/QA/app", "/tree");
    assert_eq!(posix[0]["path"], "/tree/main.rs");
}

#[test]
fn a_cancelled_creation_cleans_up_only_that_successful_unbound_tree() {
    let mut ctrl = loaded();
    let (late, first) = start_create(&mut ctrl);
    assert!(ctrl.cancel("draft"));
    assert!(matches!(
        ctrl.event(),
        Some(Event::Cancelled { reason: None, .. })
    ));
    let (active, second) = start_create(&mut ctrl);
    assert_ne!(first, second);
    ctrl.complete(late, Ok(made()));
    let (remove, args) = request(&mut ctrl, "remove");
    assert_eq!(
        args,
        json!({"op":"remove","id":first,"discard":true,"forget":true})
    );
    ctrl.complete(remove, Ok(Value::Null));
    assert_eq!(ctrl.preparing("draft").unwrap().id, second);
    ctrl.complete(active, Ok(made()));
    request(&mut ctrl, "branches");
    let plan = prepared(&mut ctrl);
    let chat = plan.chats[0].chat(0);
    assert_eq!(project_location(&chat).unwrap().path, location().path);
    assert_eq!(chat.location.unwrap().path, made()["path"]);
    ctrl.unbound(&plan);
    assert_eq!(request(&mut ctrl, "remove").1["id"], second);
    assert!(!ctrl.complete(active, Ok(made())));
    assert!(ctrl.event().is_none());
}

#[test]
fn a_live_reply_requires_a_switch_decision_and_discard_requires_a_second_click() {
    let mut ctrl = loaded();
    let mut s = scope();
    s.working = 2;
    s.choice.branch = Some("feature".into());
    ctrl.prepare(Start::new(&s, "test")).unwrap();
    let (read, _) = request(&mut ctrl, "branches");
    ctrl.complete(read, Ok(branches()));
    assert!(ctrl.event().is_none());
    assert!(ctrl.act(Action::Switch));
    assert!(!ctrl.dismiss());
    let (switch, args) = request(&mut ctrl, "switch");
    assert_eq!(
        args,
        json!({"op":"switch","path":location().path,"branch":"feature"})
    );
    ctrl.complete(
        switch,
        Ok(json!({"result":"changes","files":3,"additions":4,"deletions":1})),
    );
    assert!(ctrl.act(Action::Discard));
    assert!(ctrl.event().is_none());
    assert!(ctrl.act(Action::Back));
    assert!(ctrl.act(Action::Commit));
    let (commit, args) = request(&mut ctrl, "switch");
    assert_eq!(args["changes"], "commit");
    ctrl.complete(commit, Err("Unfinished merge".into()));
    assert_eq!(
        ctrl.dialog().unwrap().error.as_deref(),
        Some("Unfinished merge")
    );
    assert!(ctrl.act(Action::Discard));
    assert!(ctrl.act(Action::Discard));
    let (discard, args) = request(&mut ctrl, "switch");
    assert_eq!(args["changes"], "discard");
    ctrl.complete(discard, Ok(json!({"result":"done"})));
    request(&mut ctrl, "branches");
    assert!(ctrl.dialog().is_none());
    assert!(prepared(&mut ctrl).chats[0].worktree.is_none());
}

#[test]
fn switch_to_another_worktree_attaches_without_claiming_cleanup_ownership() {
    let mut ctrl = loaded();
    let mut s = scope();
    s.working = 4;
    s.choice.branch = Some("other".into());
    ctrl.prepare(Start::new(&s, "test")).unwrap();
    let (read, _) = request(&mut ctrl, "branches");
    ctrl.complete(read, Ok(branches()));
    let (switch, _) = request(&mut ctrl, "switch");
    let id = new_id();
    ctrl.complete(
        switch,
        Ok(json!({"result":"elsewhere","path":"C:/other/app","id":id})),
    );
    request(&mut ctrl, "branches");
    let plan = prepared(&mut ctrl);
    assert_eq!(
        plan.chats[0].worktree.as_ref().unwrap().id.as_deref(),
        Some(id.as_str())
    );
    ctrl.unbound(&plan);
    assert!(ctrl.event().is_none());
}

#[test]
fn uncommitted_work_can_be_stashed_or_the_switch_abandoned() {
    let mut ctrl = loaded();
    let mut s = scope();
    s.choice.branch = Some("feature".into());
    for abandon in [true, false] {
        ctrl.prepare(Start::new(&s, "test")).unwrap();
        let (ticket, _) = request(&mut ctrl, "branches");
        ctrl.complete(ticket, Ok(branches()));
        let (ticket, _) = request(&mut ctrl, "switch");
        ctrl.complete(
            ticket,
            Ok(json!({"result":"changes","files":1,"additions":0,"deletions":0})),
        );
        if abandon {
            assert!(ctrl.dismiss());
            assert!(matches!(
                ctrl.event(),
                Some(Event::Cancelled { reason: None, .. })
            ));
        } else {
            assert!(ctrl.act(Action::Stash));
            assert_eq!(request(&mut ctrl, "switch").1["changes"], "stash");
        }
    }
}

#[test]
fn all_shared_sessions_release_before_removal_and_changed_work_requires_reinspection() {
    let mut ctrl = Controller::default();
    let mut original = created();
    let mut fork = original.clone();
    fork.id = new_id();
    let mut reply = Message::reply(settings(), 1);
    reply
        .extra
        .insert("usage".into(), json!({"cache":{"ttl":1},"input":4}));
    original.messages.push(Arc::new(reply));
    assert!(!ctrl.inspect(&original, [&original, &fork], true).unwrap());
    assert!(ctrl.inspect(&original, [&original, &fork], false).is_err());
    Arc::make_mut(&mut original.messages[0]).status = Status::Complete;
    assert!(ctrl.inspect(&original, [&original, &fork], false).unwrap());
    let (ticket, _) = request(&mut ctrl, "inspect");
    assert!(!ctrl.act(Action::Confirm));
    ctrl.complete(ticket, Ok(json!({"files":0,"commits":0,"kept":false})));
    assert!(ctrl.act(Action::Confirm));
    let Event::Release { ticket, chats } = ctrl.event().unwrap() else {
        panic!()
    };
    assert_eq!(chats, [original.id.clone(), fork.id.clone()]);
    assert!(clear_prompt_cache(&mut original));
    assert!(!clear_prompt_cache(&mut original));
    assert_eq!(original.messages[0].get("usage"), &json!({"input":4}));
    ctrl.complete(ticket, Ok(Value::Null));
    let (ticket, args) = request(&mut ctrl, "remove");
    assert_eq!(args["discard"], false);
    assert_eq!(args["forget"], false);
    ctrl.complete(ticket, Err("Changed".into()));
    let (ticket, _) = request(&mut ctrl, "inspect");
    ctrl.complete(ticket, Ok(json!({"files":1,"commits":2,"kept":true})));
    let dialog = ctrl.dialog().unwrap();
    assert_eq!(dialog.error.as_deref(), Some("Changed"));
    let DialogKind::Worktree(tree) = &dialog.kind else {
        panic!()
    };
    assert_eq!(
        tree.held.as_ref().unwrap().lost_work(),
        "1 uncommitted file and 2 commits on no branch"
    );
    assert!(ctrl.act(Action::Confirm));
    let Event::Release { ticket, .. } = ctrl.event().unwrap() else {
        panic!()
    };
    ctrl.complete(ticket, Ok(Value::Null));
    let (ticket, args) = request(&mut ctrl, "remove");
    assert_eq!(args["discard"], true);
    ctrl.complete(ticket, Ok(Value::Null));
    assert!(matches!(ctrl.event(), Some(Event::WorktreeRemoved { .. })));
}

#[test]
fn another_devices_deletion_does_not_discard_dirty_work_or_delete_shared_trees() {
    let original = created();
    let mut ctrl = Controller::default();
    ctrl.drop_deleted(&original, [&original], &fleet(), Some(ENV));
    ctrl.drop_deleted(&original, [], &fleet(), None);
    assert!(ctrl.event().is_none());
    ctrl.drop_deleted(&original, [], &fleet(), Some(ENV));
    let (_, args) = request(&mut ctrl, "remove");
    assert_eq!(args["forget"], true);
    assert_eq!(args["discard"], false);
}

fn compare(one: bool) -> Runs {
    let mut other = settings();
    other.toggle("persistent");
    let mut runs = Runs::new(&settings());
    runs.add(&settings());
    runs.add(&other);
    runs.one_at_a_time = one;
    runs
}

#[test]
fn standalone_serial_runs_keep_settings_advance_on_owner_and_show_the_chat_needing_attention() {
    let mut ctrl = Controller::default();
    let mut s = scope();
    s.folder.as_mut().unwrap().location.path.clear();
    s.runs = Some(compare(true));
    let mut checks = 0;
    s.validate(&fleet(), |_| Ok(())).unwrap();
    for _ in s.selections() {
        checks += 1;
    }
    assert_eq!(checks, 2);
    ctrl.prepare_at(Start::new(&s, "test"), 0).unwrap();
    let plan = prepared(&mut ctrl);
    let comparison = plan.comparison.as_ref().unwrap();
    assert_eq!(comparison.isolation, Isolation::Standalone);
    assert_eq!(comparison.created_at, "1970-01-01T00:00:00.000Z");
    assert_eq!(
        plan.chats.iter().map(|chat| chat.start).collect::<Vec<_>>(),
        [true, false, false]
    );
    let mut chats: Vec<_> = plan.chats.iter().map(|c| c.chat(0)).collect();
    assert!(chats[2].settings.flag("persistent"));
    for chat in &mut chats {
        chat.messages
            .push(Arc::new(Message::user("test".into(), 0)))
    }
    let lookup = |id: &str| chats.iter().find(|c| c.id == id);
    assert!(comparison.next(lookup, |_| false).is_none());
    assert_eq!(comparison.next(lookup, |_| true).unwrap().id, chats[0].id);
    let mut reply = Message::reply(settings(), 1);
    reply.status = Status::Complete;
    chats[0].messages.push(Arc::new(reply));
    let lookup = |id: &str| chats.iter().find(|c| c.id == id);
    assert_eq!(comparison.next(lookup, |_| true).unwrap().id, chats[1].id);
    assert_eq!(
        comparison.face(lookup, |c| c.id == chats[2].id).unwrap().id,
        chats[2].id
    );
    chats[1]
        .messages
        .push(Arc::new(Message::reply(settings(), 100)));
    let lookup = |id: &str| chats.iter().find(|c| c.id == id);
    assert!(comparison.next(lookup, |_| true).is_none());
    assert_eq!(comparison.face(lookup, |_| false).unwrap().id, chats[1].id);
    let mut ask = Message::reply(settings(), 101);
    ask.extra
        .insert("questions".into(), json!([{"status":"pending"}]));
    chats[2].messages.push(Arc::new(ask));
    assert_eq!(
        comparison
            .face(|id| chats.iter().find(|c| c.id == id), |_| false)
            .unwrap()
            .id,
        chats[2].id
    );
    assert_eq!(chats[0].messages[0].role, Role::User);
    let mut meta = Meta::default();
    comparison.save(&mut meta).unwrap();
    let index = ComparisonIndex::read(&meta).unwrap();
    assert!(index.listed(&chats[0].id));
    assert!(!index.listed(&chats[2].id));
    assert_eq!(index.lead(&chats[2].id), chats[0].id);
    Comparison::delete(&mut meta, &comparison.id);
    assert_eq!(meta.get("comparisons"), &json!([]));
}

#[test]
fn project_runs_validate_snapshot_before_binding_and_confirm_preview_and_removal_locally() {
    let mut ctrl = Controller::default();
    let mut s = scope();
    s.runs = Some(compare(false));
    ctrl.prepare(Start::new(&s, "test")).unwrap();
    let (ticket, args) = reply(&mut ctrl, "create_comparison_worktrees");
    assert_eq!(args["count"], 3);
    ctrl.complete_at(ticket, Ok(json!({"snapshot":"a","worktrees":[made()]})), 0);
    let (_, args2) = reply(&mut ctrl, "remove_comparison_worktrees");
    assert_eq!(args2["comparisonId"], args["comparisonId"]);
    assert!(matches!(
        ctrl.event(),
        Some(Event::Cancelled {
            reason: Some(_),
            ..
        })
    ));
    ctrl.prepare(Start::new(&s, "test")).unwrap();
    let (ticket, args) = reply(&mut ctrl, "create_comparison_worktrees");
    let trees: Vec<Value> = (0..3)
        .map(|n| json!({"path":format!("tree/{n}"),"branch":format!("qa-{n}")}))
        .collect();
    ctrl.complete_at(ticket, Ok(json!({"snapshot":"b","worktrees":trees})), 0);
    let plan = prepared(&mut ctrl);
    let mut comparison = plan.comparison.clone().unwrap();
    assert_eq!(comparison.id, args["comparisonId"]);
    assert_eq!(comparison.isolation, Isolation::Worktree);
    assert!(plan.chats.iter().all(|c| c.start && c.worktree.is_none()));
    let chat = &plan.chats[2].id;
    assert_eq!(plan.chats[2].location.as_ref().unwrap().path, "tree/2");
    comparison.picked(Some(chat), 1).unwrap();
    assert!(ctrl.comparison(&comparison, &fleet(), None, true).is_err());
    ctrl.comparison(&comparison, &fleet(), Some(ENV), true)
        .unwrap();
    let (ticket, args) = reply(&mut ctrl, "comparison_changes");
    assert_eq!(
        args,
        json!({"comparisonId":comparison.id,"run":2,"apply":false})
    );
    assert!(!ctrl.act(Action::Confirm));
    ctrl.complete(ticket, Ok(json!([{"path":"new.txt","status":"added"}])));
    assert!(ctrl.act(Action::Confirm));
    let (ticket, args) = reply(&mut ctrl, "comparison_changes");
    assert_eq!(args["apply"], true);
    ctrl.complete(ticket, Err("Conflict".into()));
    assert_eq!(ctrl.dialog().unwrap().error.as_deref(), Some("Conflict"));
    assert!(ctrl.act(Action::Confirm));
    let (ticket, _) = reply(&mut ctrl, "comparison_changes");
    ctrl.complete(ticket, Ok(json!([])));
    assert!(matches!(ctrl.event(), Some(Event::Applied { .. })));
    comparison.applied(2);
    ctrl.comparison(&comparison, &fleet(), Some(ENV), false)
        .unwrap();
    assert!(ctrl.act(Action::Confirm));
    let Event::Release { ticket, chats } = ctrl.event().unwrap() else {
        panic!()
    };
    assert_eq!(chats.len(), 3);
    ctrl.complete(ticket, Ok(Value::Null));
    let (ticket, _) = reply(&mut ctrl, "remove_comparison_worktrees");
    ctrl.complete(ticket, Ok(Value::Null));
    assert!(matches!(ctrl.event(), Some(Event::Removed { .. })));
    comparison.removed(3);
    assert!(!comparison.managed_here(&fleet(), Some(ENV)));
}

#[test]
fn a_closed_preview_ignores_a_late_answer_and_setting_failures_keep_the_last_destination() {
    let mut ctrl = Controller::default();
    let original = created();
    assert!(ctrl.inspect(&original, [&original], false).unwrap());
    let (old, _) = request(&mut ctrl, "inspect");
    assert!(ctrl.dismiss());
    ctrl.complete(old, Ok(json!({"files":1,"commits":0,"kept":false})));
    assert!(ctrl.dialog().is_none());
    ctrl.read_folder();
    let (ticket, _) = reply(&mut ctrl, "worktree_folder");
    ctrl.complete(ticket, Ok(json!({"path":"C:/QA/worktrees"})));
    ctrl.choose_folder();
    let Event::ChooseFolder { ticket } = ctrl.event().unwrap() else {
        panic!()
    };
    ctrl.complete(ticket, Ok(json!("D:/Storage")));
    let (ticket, args) = reply(&mut ctrl, "set_worktree_folder");
    assert_eq!(args["folder"], "D:/Storage");
    ctrl.complete(ticket, Err("Missing".into()));
    assert_eq!(ctrl.settings.error.as_deref(), Some("Missing"));
    assert_eq!(ctrl.settings.destination.unwrap().path, "C:/QA/worktrees");
}
