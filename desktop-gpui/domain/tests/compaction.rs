use serde_json::json;
use std::sync::Arc;
use studio_domain::{
    Chat, Drafts, Fields, Message, Meta, Provider, Scratch, Settings, Status, compaction::*, iso,
    new_id,
};

const AT: u64 = 1_800_000_000_000;
fn sample() -> Chat {
    let settings = Settings {
        provider: Provider::Claude,
        connection_id: Some(new_id()),
        ..Default::default()
    };
    let mut chat = Chat::new(settings.clone(), None, AT);
    let mut reply = Message::reply(settings, AT - 20_000);
    reply.finish(Status::Complete, None, Some(10_000));
    reply.extra.insert(
        "usage".into(),
        json!({"cache":{"at":iso(AT),"ttl":3600},"contextInput":200000}),
    );
    chat.messages.push(Arc::new(reply));
    chat
}
fn edit(chat: &mut Chat) -> &mut Message {
    Arc::make_mut(chat.messages.last_mut().unwrap())
}

#[test]
fn exact_start_and_end_times_come_from_requests_and_move_with_the_parked_cli() {
    let chat = sample();
    let plan = idle(&chat, 200000, OwnTurns::default()).unwrap();
    assert_eq!(plan.reply, chat.messages[0].id);
    assert!(!plan.ready(AT + 54 * 60_000 - 1));
    assert!(plan.ready(AT + 54 * 60_000));
    assert!(plan.ready(AT + 57 * 60_000 - 1));
    assert!(!plan.ready(AT + 57 * 60_000));
    let later = AT + 40 * 60_000;
    let own = OwnTurns::read(&json!({"requested":iso(later),"running":false}));
    let plan2 = idle(&chat, 200000, own).unwrap();
    assert_eq!(plan2.due, later + 54 * 60_000);
    assert!(!plan2.ready(plan.due));
    assert!(
        idle(
            &chat,
            200000,
            OwnTurns {
                running: true,
                ..own
            }
        )
        .is_none()
    );
    assert!(
        idle(
            &chat,
            200000,
            OwnTurns {
                compacted: true,
                ..own
            }
        )
        .is_none()
    );
    assert!(
        cache(
            &chat,
            OwnTurns {
                compacted: true,
                ..own
            }
        )
        .is_none()
    );
    assert_eq!(
        cache(
            &chat,
            OwnTurns {
                compacted: true,
                ttl: Some(300),
                ..own
            }
        )
        .unwrap()
        .expires(),
        later + 300000
    );
    assert!(
        idle(
            &chat,
            200000,
            OwnTurns {
                ttl: Some(300),
                ..own
            }
        )
        .is_none()
    );
    assert_eq!(
        idle(
            &chat,
            200000,
            OwnTurns {
                requested_at: Some(AT - 1),
                ttl: Some(300),
                ..own
            }
        ),
        Some(plan)
    );
}

#[test]
fn reject_stale_model_account_budget_work_archive_rewind_and_cache_misses() {
    let initial = sample();
    assert!(manual(&initial));
    let plan = |chat: &Chat| idle(chat, 200000, OwnTurns::default()).is_some();
    assert!(plan(&initial));
    assert!(idle(&initial, 200001, OwnTurns::default()).is_none());
    let mut stopped = initial.clone();
    edit(&mut stopped).status = Status::Cancelled;
    assert!(plan(&stopped));
    for key in [
        "autoCompactTokens",
        "maxThinkingTokens",
        "fastMode",
        "planMode",
        "other",
    ] {
        let mut before = initial.clone();
        before.settings.extra.insert(key.into(), json!(1));
        assert!(!plan(&before));
    }
    let mut model = initial.clone();
    model.settings.model = "other".into();
    assert!(!plan(&model));
    assert!(manual(&model));
    let mut account = initial.clone();
    account.settings.connection_id = Some(new_id());
    assert!(!manual(&account) && !plan(&account));
    for status in [Status::Running, Status::Error] {
        let mut chat = initial.clone();
        edit(&mut chat).status = status;
        assert!(!plan(&chat));
    }
    let mut archived = initial.clone();
    archived.extra.insert("archived".into(), true.into());
    assert!(!plan(&archived));
    let mut rewind = initial.clone();
    rewind.extra.insert("rewind".into(), json!({}));
    assert!(!plan(&rewind) && !manual(&rewind));
    let mut compact = initial.clone();
    edit(&mut compact)
        .extra
        .insert("compact".into(), true.into());
    assert!(!plan(&compact));
    assert!(cache(&compact, OwnTurns::default()).is_none());
    for value in [
        json!(null),
        json!({"at":iso(AT),"ttl":300}),
        json!({"at":"?","ttl":3600}),
    ] {
        let mut chat = initial.clone();
        edit(&mut chat).extra.get_mut("usage").unwrap()["cache"] = value;
        assert!(!plan(&chat));
    }
    let mut next = initial.clone();
    next.messages
        .push(Arc::new(Message::user("Next".into(), AT + 1)));
    assert!(!plan(&next));
    assert_eq!(cache(&next, OwnTurns::default()).unwrap().at, AT);
}

#[test]
fn private_idle_and_shared_defaults_do_not_override_explicit_drafts_or_existing_chats() {
    let mut meta = Meta::default();
    set_idle(&mut meta, Some(300000));
    assert_eq!(idle_size(&meta), Some(300000));
    assert!(!meta.shared().to_string().contains("idleCompactTokens"));
    set_default(&mut meta, Provider::Claude, Some(500000));
    set_default(&mut meta, Provider::Codex, Some(2_400_001));
    let existing = meta.defaults_for(Provider::Claude);
    assert_eq!(selected(&existing), Some(500000));
    let mut drafts = Drafts::default();
    let mut keys = Vec::new();
    for (provider, size) in [
        (Provider::Claude, 500000),
        (Provider::Claude, 200001),
        (Provider::Codex, 500000),
    ] {
        let key = format!("scratch:{}", new_id());
        let mut settings = meta.defaults_for(provider);
        set(&mut settings, Some(size));
        let mut extra = Fields::new();
        extra.insert("mentionScope".into(), "local".into());
        extra.insert(
            "mentions".into(),
            json!([{"kind":"file","name":"a","token":"@a","path":"a"}]),
        );
        drafts.set_with_details(
            &key,
            "@a".into(),
            Some(Scratch {
                settings: Some(settings),
                ..Default::default()
            }),
            extra,
            AT,
        );
        keys.push(key);
    }
    let update = Update {
        provider: Provider::Claude,
        previous: Some(500000),
        next: None,
    };
    set_default(&mut meta, update.provider, update.next);
    update.apply(&mut drafts, AT + 100);
    assert_eq!(selected(&existing), Some(500000));
    assert_eq!(selected(&meta.defaults_for(Provider::Claude)), None);
    assert_eq!(
        selected(&meta.defaults_for(Provider::Codex)),
        Some(2_400_001)
    );
    assert_eq!(selected(&meta.defaults_for(Provider::Gemini)), None);
    let sizes = keys
        .iter()
        .map(|k| {
            let row = drafts.get(k).unwrap();
            assert_eq!(row.text, "@a");
            assert_eq!(row.extra["mentionScope"], "local");
            selected(row.scratch.as_ref().unwrap().settings.as_ref().unwrap())
        })
        .collect::<Vec<_>>();
    assert_eq!(sizes, [None, Some(200001), Some(500000)]);
    set_default(&mut meta, Provider::Codex, None);
    assert_eq!(meta.shared()["autoCompactDefaults"], json!({}));
    set_idle(&mut meta, None);
    assert!(meta.preferences.get("idleCompactTokens").is_none());
    assert_eq!(options(AUTO_SIZES.to_vec(), Some(200000)), AUTO_SIZES);
    assert_eq!(
        options(IDLE_SIZES.to_vec(), Some(111111)),
        [100000, 111111, 200000, 300000]
    );
}
