use super::{
    Conversation, Document, Edition, Key, LOCAL, Message, Opens, PUBLISHED, Pane, Properties, Rc,
    Revision, Value, Viewers, change, current, domain, json,
};
use std::sync::Arc;

const HOSTED: &str = "47fe63c2-351e-4c26-b5c3-e6245afb9ad4";
const PROFILE: &str = "d589262f-6686-42ea-bec5-212f1894b791";
const PUBLISHED_URL: &str = "https://claude.ai/artifact/123456789ABCDEFGHJKLMN";

fn fleet() -> domain::Fleet {
    serde_json::from_value(json!({"computers":[],"environments":[],
        "connections":[{"id":"link","environmentId":"env","profile":"private","accountId":PROFILE}],
        "accounts":[{"id":PROFILE,"name":"Isolated","provider":"claude","purpose":"chat"}]
    }))
    .unwrap()
}
fn message(reply: &str, field: &str, item: Value) -> Arc<Message> {
    let settings = domain::Settings {
        connection_id: Some("link".into()),
        ..Default::default()
    };
    let mut m = Message::reply(settings, 1);
    m.id = reply.into();
    m.extra.insert(field.into(), json!([item]));
    Arc::new(m)
}
fn chat(messages: Vec<Arc<Message>>) -> Conversation {
    Conversation {
        id: "chat".into(),
        title: "Fixture".into(),
        settings: Default::default(),
        created_at: String::new(),
        updated_at: String::new(),
        location: None,
        messages,
        extra: Default::default(),
    }
}
fn hosted(reply: &str, revision: u64) -> Arc<Message> {
    message(
        reply,
        PUBLISHED,
        json!({"id":HOSTED,"title":format!("Report {revision}"),"revision":revision,"url":PUBLISHED_URL}),
    )
}
fn local(id: &str, revision: u64) -> Arc<Message> {
    message(
        "turn",
        LOCAL,
        json!({"id":id,"title":format!("{id} {revision}"),"revision":revision,"language":"svg","source":format!("<svg>{id} {revision}</svg>")}),
    )
}
fn view(m: Arc<Message>, field: &'static str) -> Rc<Document> {
    let edition = Edition::read(field, &m, &m.list(field)[0]).unwrap();
    current(&fleet(), &chat(vec![m]), &edition).unwrap()
}
fn page(id: &str, n: u64) -> Rc<Document> {
    view(local(id, n), LOCAL)
}

#[test]
fn revision_hides_and_on_failure_restores_a_source_tab_and_its_waiting_visual() {
    let mut viewers = Viewers::default();
    let mut modal = Pane::new(page("notes", 2), false);
    modal.source = true;
    let visual = view(
        message(
            "turn",
            super::VISUAL,
            json!({"id":"chart","title":"Chart","source":"<b>Data</b>","revision":1}),
        ),
        super::VISUAL,
    );
    viewers.modal = Some(modal);
    viewers
        .panes
        .insert("chat".into(), Pane::new(visual.clone(), false));
    let hidden = viewers.hide_for_revision("chat");
    assert!(viewers.modal.is_none());
    assert!(viewers.panes.is_empty());
    viewers.restore_for_revision("chat", true, hidden);
    assert!(viewers.modal.as_ref().unwrap().source);
    assert!(Rc::ptr_eq(&viewers.panes["chat"].doc, &visual));
    let hidden = viewers.hide_for_revision("chat");
    let replacement = page("different", 1);
    viewers
        .panes
        .insert("chat".into(), Pane::new(replacement.clone(), false));
    viewers.restore_for_revision("chat", false, hidden);
    assert!(viewers.modal.is_none());
    assert!(Rc::ptr_eq(&viewers.panes["chat"].doc, &replacement));
}

#[test]
fn held_pages_are_ignored_until_a_new_revision_and_suppression_follows_one_key() {
    let mut ledger = Opens::default();
    let counter = Key::new("chat", "counter");
    let clock = Key::new("chat", "clock");
    assert!(!ledger.admit(&counter, "reply", 2, 3));
    assert!(!ledger.admit(&counter, "reply", 3, 3));
    assert!(ledger.admit(&counter, "reply", 4, 3));
    ledger.put_away(&counter, "reply");
    assert!(!ledger.admit(&counter, "reply", 5, 4));
    assert!(ledger.admit(&clock, "reply", 1, 0));
    ledger.reopen(&counter);
    assert!(!ledger.admit(&counter, "reply", 5, 0));
    assert!(ledger.admit(&counter, "reply", 6, 0));
    ledger.put_away(&clock, "reply");
    ledger.wrote("chat");
    assert!(!ledger.admit(&clock, "reply", 1, 0));
    assert!(ledger.admit(&clock, "reply", 2, 0));
    ledger.put_away(&clock, "reply");
    assert!(ledger.admit(&clock, "next", 1, 0));
    ledger.forget("chat");
    assert!(ledger.admit(&clock, "next", 1, 0));
}

#[test]
fn a_modal_or_narrow_panel_keeps_the_latest_waiting_page_until_dismissal() {
    for modal in [true, false] {
        let mut views = Viewers::default();
        let doc = page("counter", 1);
        let shown = Pane::new(doc.clone(), false);
        if modal {
            views.modal = Some(shown)
        } else {
            views.panes.insert("chat".into(), shown);
        }
        views.open_reported(page("first", 1), !modal, true);
        views.open_reported(page("second", 1), !modal, true);
        let Some(closed) = views.take_open(&doc.key) else {
            panic!("Replaced the reader")
        };
        assert!(Rc::ptr_eq(&closed.doc, &doc));
        assert_eq!(closed.behind.as_ref().unwrap().doc.title, "second 1");
        views.reveal(closed);
        let shown = &views.panes["chat"];
        assert!(shown.automatic && shown.cover_now);
        assert_eq!(shown.doc.title, "second 1");
        assert!(shown.behind.is_none());
    }
    let mut views = Viewers::default();
    views.open_reported(page("counter", 1), true, false);
    views.open_reported(page("clock", 1), true, false);
    assert_eq!(views.panes["chat"].doc.title, "clock 1");
    assert!(views.panes["chat"].behind.is_none());
    views.open_reported(page("clock", 2), true, true);
    assert!(views.panes["chat"].cover_now);
}

#[test]
fn same_url_republishing_reloads_but_a_verified_live_successor_does_not() {
    let shown = Pane::new(view(hosted("first", 7), PUBLISHED), false);
    let fleet = fleet();
    let old = shown.doc.edition.as_ref();
    let updated = chat(vec![hosted("first", 8)]);
    assert!(matches!(
        change(&shown, &fleet, &updated, old, false),
        Revision::Replace { reload: false, .. }
    ));
    assert!(matches!(
        change(&shown, &fleet, &updated, None, false),
        Revision::Replace { reload: true, .. }
    ));
    let stale = view(hosted("first", 5), PUBLISHED);
    assert!(matches!(
        change(&shown, &fleet, &updated, stale.edition.as_ref(), false),
        Revision::Replace { reload: true, .. }
    ));
    let updated = chat(vec![hosted("first", 7), hosted("second", 1)]);
    let Revision::Replace { doc, reload } = change(&shown, &fleet, &updated, None, false) else {
        panic!()
    };
    assert!(reload);
    assert_eq!(doc.title, "Report 1");
    assert_eq!(doc.edition.as_ref().unwrap().reply, "second");
    let mut revoked = fleet;
    revoked.connections.clear();
    assert!(matches!(
        change(&shown, &revoked, &updated, None, false),
        Revision::Retire
    ));
    assert!(matches!(
        change(&shown, &revoked, &updated, None, true),
        Revision::Retire
    ));
}

#[test]
fn a_checkpoint_can_overtake_the_event_and_a_projection_cannot_erase_the_source() {
    let mut views = Viewers::default();
    let shown = page("atlas", 1);
    let mut pane = Pane::new(shown.clone(), false);
    pane.source = true;
    views.panes.insert("chat".into(), pane);
    views.refresh_pages(&fleet(), &chat(vec![local("atlas", 4)]), None, false);
    let current = &views.panes["chat"];
    assert!(current.source);
    assert_eq!(current.doc.title, "atlas 4");
    assert_eq!(
        &*current.doc.page.as_ref().unwrap().source,
        "<svg>atlas 4</svg>"
    );
    views.refresh_pages(&fleet(), &chat(vec![local("atlas", 2)]), None, false);
    assert_eq!(views.panes["chat"].doc.title, "atlas 4");
    let mut projected = local("atlas", 4);
    Arc::make_mut(&mut projected).extra.remove(LOCAL);
    views.refresh_pages(&fleet(), &chat(vec![projected.clone()]), None, true);
    assert_eq!(views.panes["chat"].doc.title, "atlas 4");
    views.refresh_pages(&fleet(), &chat(vec![projected]), None, false);
    assert!(views.panes.is_empty());
}
