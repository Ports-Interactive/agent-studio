//! Administering a relay's private workspaces, over a relay that is played here.
use crate::{
    kit,
    model::{HasModel, Model, Place, staged::Staged},
    testing::{choose, click, keys, place, settle, stage, told_now},
};
use gpui_kit::{IntoElement, TestAppContext, VisualTestContext, px, size};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

const KEY: &str = "a-new-key-of-more-than-thirty-two-letters";

/// A relay's workspaces, of which `own` is this computer's.
#[derive(Clone)]
struct Relay(Arc<Mutex<Vec<Value>>>);

impl Relay {
    fn answer(&self, own: &str, asked: &Value) -> Value {
        let mut held = self.0.lock().unwrap();
        let path = asked["path"].as_str().unwrap();
        let rest = path.strip_prefix("v1/workspace-admin").unwrap();
        let ok = |body: Value| json!({ "status": 200, "body": body });
        if rest.is_empty() {
            let mut known = held.iter();
            let role = &known.find(|it| it["id"] == own).unwrap()["role"];
            return ok(json!({ "role": role, "workspaceId": own, "workspaces": *held }));
        }
        let mut parts = rest
            .trim_start_matches("/workspaces")
            .trim_start_matches('/')
            .split('/');
        let (id, act) = (parts.next().unwrap_or_default(), parts.next());
        if id.is_empty() {
            let made = json!({ "id": "new", "name": asked["body"]["name"],
                "role": asked["body"]["role"], "enabled": true });
            held.push(made.clone());
            return ok(json!({ "workspace": made, "token": KEY }));
        }
        let hands = asked["body"]["role"] == "admin";
        for other in held.iter_mut().filter(|it| hands && it["id"] != id) {
            other["role"] = "member".into();
        }
        let one = held.iter_mut().find(|it| it["id"] == id).unwrap();
        match act {
            Some("rotate") => {
                one["enabled"] = true.into();
                return ok(json!({ "workspace": one, "token": KEY }));
            }
            Some(_) => one["enabled"] = false.into(),
            None => {
                one["name"] = asked["body"]["name"].clone();
                one["role"] = asked["body"]["role"].clone();
            }
        }
        ok(json!({ "workspace": one }))
    }
}

/// The settings page's card over a relay with the owner's workspace and Ana's.
fn staged<'a>(
    own: &'static str,
    cx: &'a mut TestAppContext,
) -> (Staged, &'a mut VisualTestContext) {
    let workspace = |id: &str, name: &str, role: &str| json!({ "id": id, "name": name, "role": role, "enabled": true });
    let relay = Relay(Arc::new(Mutex::new(vec![
        workspace("ana", "Ana", "member"),
        workspace("owner", "Owner", "admin"),
    ])));
    let app = json!({
        "answers": { "relay_resume": "https://relay.example", "relay_sync": {},
            "relay_disconnect": null, "relay_request": { "status": 503, "body": {} } },
    });
    let staged = cx.update(|cx| Model::stage(app, 0, cx));
    staged.answers("relay_request", move |asked| Ok(relay.answer(own, asked)));
    let nav = cx.update(|cx| cx.model().nav.clone());
    nav.update(cx, |nav, cx| nav.go(Place::Settings, cx));
    cx.run_until_parked();
    let (_, cx) = stage(cx, |window, cx| {
        let nav = cx.model().nav.read(cx);
        let over: Vec<_> = nav.over().map(|(_, view)| view.clone()).collect();
        let shown = *nav.place() == Place::Settings;
        let card =
            shown.then(|| window.use_keyed_state("administration", cx, super::Administration::new));
        let card = card.filter(|card| card.read(cx).shows());
        let page = card
            .into_iter()
            .fold(kit::page(cx), |page, card| page.put(card));
        let page = over.into_iter().fold(page, |page, view| page.put(view));
        page.into_any_element()
    });
    cx.simulate_resize(size(px(1000.), px(900.)));
    settle(cx);
    (staged, cx)
}

/// What the relay was asked to change, by method and path, with what it was sent.
fn changes(staged: &Staged) -> Vec<(String, Value)> {
    let asked = staged.asked("relay_request").into_iter();
    let asked = asked.filter(|asked| asked["method"] != "GET");
    asked
        .map(|asked| {
            let text = |name: &str| asked[name].as_str().unwrap().to_owned();
            let path = text("path").replace("v1/workspace-admin/workspaces", "");
            (format!("{} {path}", text("method")), asked["body"].clone())
        })
        .collect()
}

fn write(text: &str, cx: &mut VisualTestContext) {
    click("administration/name", cx);
    crate::testing::choose_all(cx);
    cx.simulate_input(text);
    settle(cx);
}

fn is_shown(name: &str, cx: &mut VisualTestContext) -> bool {
    place(name, cx).is_some()
}

#[gpui_kit::test]
fn a_member_sees_nothing_of_it(cx: &mut TestAppContext) {
    let (staged, cx) = staged("ana", cx);
    assert!(!staged.asked("relay_request").is_empty());
    assert!(!is_shown("administration/create", cx) && !is_shown("administration/owner/manage", cx));
}

#[gpui_kit::test]
fn a_new_workspaces_key_shows_once(cx: &mut TestAppContext) {
    let (staged, cx) = staged("owner", cx);
    assert!(
        is_shown("administration/ana/manage", cx) && is_shown("administration/owner/manage", cx)
    );
    click("administration/create", cx);
    assert!(
        !is_shown("administration/role", cx),
        "a new one is a member"
    );
    click("administration/save", cx);
    assert!(changes(&staged).is_empty(), "it has no name yet");
    write("Guest", cx);
    keys("enter", cx);
    let wants = json!({ "name": "Guest", "role": "member" });
    assert_eq!(changes(&staged), [("POST ".to_owned(), wants)]);
    assert!(is_shown("administration/key", cx));
    click("administration/copy", cx);
    let copied = cx.read_from_clipboard().and_then(|copied| copied.text());
    assert_eq!(copied.as_deref(), Some(KEY));
    click("administration/done", cx);
    assert!(!is_shown("workspace-administration", cx));
    assert!(is_shown("administration/new/manage", cx));
    click("administration/new/manage", cx);
    assert!(!is_shown("administration/key", cx));
    // Another key is asked for, and confirmed.
    click("administration/rotate", cx);
    assert_eq!(changes(&staged).len(), 1);
    keys("escape", cx);
    assert!(is_shown("administration/name", cx), "it goes back a step");
    click("administration/rotate", cx);
    click("administration/confirm", cx);
    assert_eq!(changes(&staged)[1].0, "POST /new/rotate");
    assert!(is_shown("administration/key", cx));
}

#[gpui_kit::test]
fn a_workspace_is_renamed_and_closed(cx: &mut TestAppContext) {
    let (staged, cx) = staged("owner", cx);
    click("administration/ana/manage", cx);
    write("Ana Maria", cx);
    click("administration/save", cx);
    let wants = json!({ "name": "Ana Maria", "role": "member" });
    assert_eq!(changes(&staged), [("PUT /ana".to_owned(), wants)]);
    assert_eq!(told_now(cx).as_deref(), Some("Saved."));
    click("administration/ana/manage", cx);
    click("administration/may-sign-in", cx);
    click("administration/confirm", cx);
    assert_eq!(changes(&staged)[1].0, "POST /ana/disable");
    // One that is closed opens again with another key alone.
    click("administration/ana/manage", cx);
    click("administration/may-sign-in", cx);
    click("administration/confirm", cx);
    assert_eq!(changes(&staged)[2].0, "POST /ana/rotate");
    click("administration/done", cx);
    // This computer's own keeps its key.
    click("administration/owner/manage", cx);
    click("administration/rotate", cx);
    assert!(is_shown("administration/name", cx));
    assert!(!is_shown("administration/may-sign-in", cx));
    assert_eq!(changes(&staged).len(), 3);
}

#[gpui_kit::test]
fn handing_the_administration_over_is_confirmed_and_ends_it_here(cx: &mut TestAppContext) {
    let (staged, cx) = staged("owner", cx);
    click("administration/ana/manage", cx);
    choose("administration/role", "Administrator", cx);
    click("administration/save", cx);
    assert!(changes(&staged).is_empty(), "it asks first");
    click("administration/confirm", cx);
    let wants = json!({ "name": "Ana", "role": "admin" });
    assert_eq!(changes(&staged), [("PUT /ana".to_owned(), wants)]);
    assert!(
        !is_shown("workspace-administration", cx) && !is_shown("administration/ana/manage", cx)
    );
    assert!(
        is_shown("administration/feedback", cx),
        "it says what became of it"
    );
}

#[gpui_kit::test]
fn a_key_that_comes_after_this_relay_was_left_shows_nowhere(cx: &mut TestAppContext) {
    let (staged, cx) = staged("owner", cx);
    click("administration/create", cx);
    write("Late", cx);
    staged.holds("relay_request");
    click("administration/save", cx);
    let link = cx.update(|_, cx| cx.model().link.clone());
    link.update(cx, |link, cx| link.disconnect(cx).detach());
    settle(cx);
    assert!(
        !is_shown("workspace-administration", cx) && !is_shown("administration/ana/manage", cx)
    );
    let made = json!({ "id": "late", "name": "Late", "role": "member", "enabled": true });
    let answer = json!({ "status": 201, "body": { "workspace": made, "token": KEY } });
    staged.release("relay_request", Ok(answer));
    settle(cx);
    assert!(!is_shown("administration/key", cx) && !is_shown("administration/late/manage", cx));
}

#[gpui_kit::test]
fn nothing_changes_while_the_access_is_not_confirmed(cx: &mut TestAppContext) {
    let (staged, cx) = staged("owner", cx);
    staged.answers(
        "relay_request",
        |_| Err("The relay does not answer.".into()),
    );
    // It looks again by itself every quarter of a minute.
    cx.executor().advance_clock(Duration::from_secs(16));
    settle(cx);
    assert!(is_shown("administration/warning", cx));
    click("administration/create", cx);
    assert!(!is_shown("workspace-administration", cx));
    staged.answers("relay_request", |_| {
        Ok(json!({ "status": 403, "body": {} }))
    });
    click("administration/verify", cx);
    assert!(!is_shown("administration/ana/manage", cx));
}

#[gpui_kit::test]
fn the_dialog_goes_with_the_page(cx: &mut TestAppContext) {
    let (_, cx) = staged("owner", cx);
    click("administration/ana/manage", cx);
    assert!(is_shown("workspace-administration", cx));
    let nav = cx.update(|_, cx| cx.model().nav.clone());
    nav.update(cx, |nav, cx| nav.go(Place::NewChat, cx));
    settle(cx);
    assert!(!is_shown("workspace-administration", cx));
}
