use super::{Comparison, ComparisonView, Prompt, RunLabel};
use serde_json::json;
use std::sync::Arc;
use studio_domain::{Chat, Fleet, Message, Provider, Settings, Status, iso, new_id};

#[test]
fn compare_uses_first_settings_last_state_and_connection_scoped_repeat_numbers() {
    let original = Settings {
        model: "Original".into(),
        reasoning: "xhigh".into(),
        connection_id: Some(new_id()),
        ..Settings::default()
    };
    let changed = Settings {
        model: "Later".into(),
        ..original.clone()
    };
    let mut chat = Chat::new(changed.clone(), None, 10);
    let mut first = Message::reply(original.clone(), 11);
    first.finish(Status::Complete, None, Some(700));
    let mut last = Message::reply(changed, 820);
    last.finish(Status::Cancelled, None, Some(120));
    chat.messages = vec![
        Arc::new(Message::user("Question".into(), 10)),
        Arc::new(first),
        Arc::new(last),
    ];
    let mut other = chat.clone();
    other.id = new_id();
    other.settings.connection_id = Some(new_id());
    let mut repeat = chat.clone();
    repeat.id = new_id();
    let mut waiting = Chat::new(Settings::default(), None, 25);
    waiting
        .messages
        .push(Arc::new(Message::user("Question".into(), 25)));
    let shown = [chat, other, repeat, waiting];
    let comparison=Comparison::read(&json!({
        "id":new_id(),"at":iso(1000),"createdAt":iso(10),"isolation":"standalone",
        "runs":shown.iter().map(|chat|json!({"conversationId":chat.id})).chain(std::iter::once(json!({"conversationId":new_id()}))).collect::<Vec<_>>()
    })).unwrap();
    let fleet = Fleet::default();
    let mut view = ComparisonView::new(&comparison, &fleet, None, |id| {
        shown.iter().find(|c| c.id == id)
    })
    .names(&[], |settings, reply| {
        if reply.is_some() {
            format!("{} reply", settings.model)
        } else {
            settings.model.clone()
        }
    });
    view.repeats();
    let columns = view.columns;
    assert_eq!(columns[0].label.label, "Original reply · Extra high");
    assert_eq!(columns[0].status, Some(Status::Cancelled));
    assert_eq!(
        columns.iter().map(|r| r.repeat).collect::<Vec<_>>(),
        [Some(1), None, Some(2), None, None]
    );
    assert_eq!(columns[3].status, None);
    assert_eq!(columns[4].label.label, "Deleted run");
    assert!(columns[4].chat.is_none());
}

#[test]
fn run_labels_include_persistence_speed_and_account_identity() {
    let id = new_id();
    let connection = new_id();
    let fleet:Fleet=serde_json::from_value(json!({
        "computers":[],"environments":[],
        "accounts":[{"id":id,"provider":"claude","name":"Project","purpose":"personal"}],
        "connections":[{"id":connection,"accountId":id,"environmentId":new_id(),"profile":"isolated"}]
    })).unwrap();
    let mut settings = Settings {
        connection_id: Some(connection),
        provider: Provider::Claude,
        ..Settings::default()
    };
    settings.toggle("fastMode");
    settings.toggle("persistent");
    let label = RunLabel::with_fleet(
        &settings,
        "Opus",
        &fleet,
        &[json!({"accountId":id,"color":"blue"})],
    );
    assert_eq!(label.label, "Opus · Persistent · Fast");
    assert_eq!(label.account, Some(("Project".into(), "blue".into())));
}

#[test]
fn prompt_remains_complete_when_collapsed_and_counts_attachments() {
    let mut message = Message::user("Orchard".repeat(90), 10);
    message.extra.insert("images".into(), json!([{}, {}]));
    let prompt = Prompt::new(&Arc::new(message));
    assert!(prompt.toggle);
    assert_eq!(
        prompt.text.as_ref(),
        format!("{} · 2 images", "Orchard".repeat(90))
    );
    let mut image = Message::user(String::new(), 15);
    image.extra.insert("images".into(), json!([{}]));
    assert_eq!(Prompt::new(&Arc::new(image)).text.as_ref(), "1 image");
}
