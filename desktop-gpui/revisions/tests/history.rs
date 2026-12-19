use serde_json::{Value, json};
use std::sync::Arc;
use studio_domain::{
    Chat, Input, Location, Message, Properties, Provider, Settings, Status, new_id,
};
use studio_revisions::{
    Composer, FileAction, FileDialog, FileTarget, Placement, fork, fork_point, prompts, revise,
};

fn settings() -> Settings {
    Settings {
        provider: Provider::Claude,
        model: "opus".into(),
        connection_id: Some(new_id()),
        ..Settings::default()
    }
}
fn chat() -> Chat {
    let location = Location {
        computer_id: new_id(),
        environment_id: new_id(),
        path: "/project".into(),
        ..Location::default()
    };
    let mut chat = Chat::new(settings(), Some(location), 100);
    chat.extra.insert("archived".into(), json!(true));
    chat.extra.insert(
        "worktree".into(),
        json!({"path":"/project","branch":"pine"}),
    );
    chat.title = "Fruit list".into();
    for text in ["First", "Second", "Third"] {
        let user = Message::user(text.into(), 200);
        let mut reply = Message::reply(settings(), 300);
        reply.finish(Status::Complete, None, Some(122));
        reply.extra.insert(
            "fileChanges".into(),
            json!({"edits":[{"path":"fruit.txt"}]}),
        );
        chat.messages.extend([Arc::new(user), Arc::new(reply)]);
    }
    chat
}

#[test]
fn fork_uses_current_settings_or_the_chosen_reply_and_stops_at_first_live_turn() {
    let mut source = chat();
    assert!(fork(&source, Some(&source.messages[0].id), 800).is_err());
    Arc::make_mut(&mut source.messages[3]).status = Status::Running;
    assert_eq!(fork_point(&source, None), Some(1));
    assert!(fork_point(&source, Some(&source.messages[5].id)).is_none());
    let last = fork(&source, None, 800).unwrap();
    assert_eq!(last.messages.len(), 2);
    assert_eq!(last.settings, source.settings);
    assert!(!last.archived());
    assert_eq!(last.get("worktree"), source.get("worktree"));
    assert_eq!(last.location, source.location);
    assert_eq!(last.title, "Fruit list (fork)");
    assert_ne!(last.id, source.id);
    assert_eq!(last.get("forkedFrom"), &json!([source.id]));
    let early = fork(&last, Some(&last.messages[1].id), 900).unwrap();
    assert_eq!(Some(&early.settings), source.messages[1].settings.as_ref());
    assert_eq!(early.get("forkedFrom"), &json!([last.id, source.id]));
    for (copy, original) in early.messages.iter().zip(&source.messages) {
        assert_ne!(copy.id, original.id);
        assert_eq!(copy.run_id, original.run_id);
        assert_eq!(copy.text(), original.text());
    }
    Arc::make_mut(&mut source.messages[1]).status = Status::Running;
    assert!(fork_point(&source, None).is_none());
}

#[test]
fn fork_preserves_historical_usage_but_revokes_live_receipts_and_relinks_takeovers() {
    let mut source = chat();
    let old = source.messages[1].id.clone();
    let reply = Arc::make_mut(&mut source.messages[3]);
    reply.extra.extend([
        ("tookOver".into(), json!(old)),
        ("autoContinue".into(), json!(true)),
        ("usage".into(), json!({"input":900,"cache":{"tokens":69}})),
        ("questions".into(), json!([{"status":"pending","revision":1,"response":"draft"},{"status":"answered","revision":2,"response":"yes"}])),
        ("elicitations".into(), json!([{"status":"pending","revision":5,"runId":reply.run_id}])),
    ]);
    Arc::make_mut(&mut source.messages[5])
        .extra
        .insert("tookOver".into(), json!(new_id()));
    let copy = fork(&source, None, 900).unwrap();
    let turn = &copy.messages[3];
    assert_eq!(turn.get("tookOver"), &copy.messages[1].id);
    assert_ne!(turn.get("tookOver"), &old);
    assert!(copy.messages[5].get("tookOver").is_null());
    assert!(turn.get("autoContinue").is_null());
    assert_eq!(turn.get("usage"), &json!({"input":900}));
    assert_eq!(
        turn.get("questions")[0],
        json!({"status":"cancelled","revision":3})
    );
    assert_eq!(turn.get("questions")[1]["response"], "yes");
    assert_eq!(turn.get("elicitations")[0]["revision"], 6);
    assert_eq!(turn.get("elicitations")[0]["status"], "cancelled");
    assert_eq!(source.messages[3].get("questions")[0]["response"], "draft");
    assert!(source.messages[3].flag("autoContinue"));
}

#[test]
fn nested_rewinds_restore_every_message_with_original_images_and_foreign_keys() {
    let mut source = chat();
    let image = new_id();
    let sent = Arc::make_mut(&mut source.messages[2]);
    sent.extra
        .insert("images".into(), json!([{"id":image,"hash":"a".repeat(64)}]));
    sent.extra
        .insert("mentions".into(), json!([{"token":"@skill"}]));
    let before = json!(source);
    let (first, _) = revise(&source, Some(&source.messages[4].id), 400).unwrap();
    let (second, item) = revise(&first, Some(&first.messages[2].id), 500).unwrap();
    let item = item.unwrap();
    assert_eq!(item.text, "Second");
    assert_ne!(item.images[0]["id"], image);
    assert_eq!(
        item.mention_connection_id,
        source.messages[3].settings.as_ref().unwrap().connection_id
    );
    assert_eq!(item.mentions[0]["token"], "@skill");
    assert_eq!(second.messages.len(), 2);
    assert_eq!(
        second.get("rewind")["removed"],
        json!(&source.messages[2..])
    );
    assert_eq!(second.get("historyRevision"), 2);
    let reloaded: Chat = serde_json::from_value(json!(second)).unwrap();
    let (restored, item) = revise(&reloaded, None, 600).unwrap();
    assert!(item.is_none());
    assert_eq!(restored.get("historyRevision"), 3);
    assert_eq!(json!(restored.messages), before["messages"]);
    assert!(restored.get("rewind").is_null());
    assert_eq!(json!(source), before);
}

#[test]
fn invalid_or_incomplete_rewinds_never_replace_history() {
    let mut source = chat();
    assert!(revise(&source, None, 300).is_err());
    assert!(revise(&source, Some(&source.messages[1].id), 300).is_err());
    for (index, key) in [(0, "fromChat"), (4, "fromWork")] {
        Arc::make_mut(&mut source.messages[index])
            .extra
            .insert(key.into(), json!({"id":new_id()}));
        assert!(revise(&source, Some(&source.messages[index].id), 300).is_err());
    }
    let options = prompts(&source);
    assert_eq!(options.len(), 1);
    assert_eq!(options[0].title, "1. Second");
    assert_eq!(options[0].count, 4);
    Arc::make_mut(&mut source.messages[5]).status = Status::Running;
    assert!(revise(&source, Some(&source.messages[2].id), 300).is_err());
    Arc::make_mut(&mut source.messages[5]).status = Status::Complete;
    source
        .extra
        .insert("historyRevision".into(), json!(u64::MAX));
    assert!(revise(&source, Some(&source.messages[2].id), 300).is_err());
    source.extra.remove("historyRevision");
    for value in [
        json!({}),
        json!({"removed":[{}]}),
        json!({"removed":[source.messages[0]]}),
    ] {
        source.extra.insert("rewind".into(), value);
        assert!(revise(&source, None, 300).is_err());
    }
}

fn draft() -> Composer {
    Composer {
        text: "  still editing  ".into(),
        images: vec![json!({"id":"local"})],
        mentions: vec![json!({"token":"@local"})],
        stale: vec!["@stale".into()],
        scope: "scope".into(),
    }
}
fn submission() -> Input {
    Input {
        text: " earlier ".into(),
        images: vec![json!({"id":"old"})],
        mentions: vec![json!({"token":"@old"})],
        mention_connection_id: Some("account".into()),
        ..Input::default()
    }
}

#[test]
fn restored_drafts_anchor_returned_mentions_to_the_reply_and_existing_mentions_to_the_scope() {
    for (account, scope, expected, stale) in [
        ("account", "scope", vec!["@local", "@old"], vec!["@stale"]),
        ("elsewhere", "scope", vec!["@local"], vec!["@stale", "@old"]),
        ("account", "new", vec!["@old"], vec!["@stale", "@local"]),
        ("other", "other", vec![], vec!["@stale", "@local", "@old"]),
    ] {
        let merged = draft().prepend(submission(), Some(account), scope);
        assert_eq!(merged.text, "earlier\n\nstill editing");
        assert_eq!(
            merged.images,
            json!([{"id":"old"},{"id":"local"}])
                .as_array()
                .unwrap()
                .clone()
        );
        assert_eq!(
            merged
                .mentions
                .iter()
                .map(|m| m["token"].as_str().unwrap())
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(merged.stale, stale);
        let roundtrip = Composer::read(
            merged.text.clone(),
            merged.images.clone(),
            Some(&merged.details()),
        );
        assert_eq!(merged.mentions, roundtrip.mentions);
        assert_eq!(merged.stale, roundtrip.stale);
    }
}

#[test]
fn undo_reclaims_a_returned_draft_only_for_the_same_unchanged_local_rewind() {
    let source = chat();
    let (first, _) = revise(&source, Some(&source.messages[4].id), 400).unwrap();
    let (second, _) = revise(&first, Some(&first.messages[2].id), 500).unwrap();
    let after = draft().prepend(submission(), None, "scope");
    let marker = Placement::new(&first, draft(), after.clone()).unwrap();
    assert_eq!(marker.base(&first, &after), &draft());
    assert_eq!(marker.base(&second, &after), &after);
    let mut typed = after.clone();
    typed.text.push('!');
    assert_eq!(marker.base(&first, &typed), &typed);
    let mut reordered = after;
    reordered.images.reverse();
    assert_eq!(marker.base(&first, &reordered), &reordered);
}

#[test]
fn undo_binds_both_chat_and_location_and_requires_explicit_confirmation() {
    let source = chat();
    let target = FileTarget::read(&source, None).unwrap();
    assert_eq!(target.run, source.messages[5].run_id.clone().unwrap());
    let args = target.args(&source, false).unwrap();
    assert_eq!(
        args,
        json!({"conversationId":source.id,"runId":target.run,"commit":false,"connectionId":source.settings.connection_id})
    );
    let mut other = source.clone();
    other.settings.connection_id = Some(new_id());
    assert!(target.args(&other, true).is_err());
    let current = FileTarget::read(&other, Some(&target.run)).unwrap();
    assert_eq!(
        current.args(&other, true).unwrap()["connectionId"],
        json!(other.settings.connection_id)
    );
    other.location.as_mut().unwrap().path = "/different".into();
    assert!(current.check(&other).is_err());
    let mut changed = source.clone();
    changed.extra.insert("historyRevision".into(), json!(5));
    assert!(target.mark(&mut changed, 500).is_err());
    let mut active = source.clone();
    Arc::make_mut(&mut active.messages[5]).status = Status::Running;
    assert!(FileTarget::read(&active, None).is_err());
    assert!(target.check(&active).is_err());
    let mut done = source.clone();
    assert!(target.mark(&mut done, 600).unwrap());
    assert!(!target.mark(&mut done, 700).unwrap());
    assert_eq!(done.get("historyRevision"), 1);
    assert!(done.messages[5].flag("filesUndone"));
    assert!(!source.messages[5].flag("filesUndone"));
    assert!(FileTarget::read(&done, Some(&target.run)).is_err());
    assert_ne!(FileTarget::read(&done, None).unwrap().run, target.run);
    assert!(target.args(&done, true).is_err());
}

fn preview(undone: bool) -> Value {
    json!({"files":["fruit.txt","apple.txt"],"undone":undone})
}

#[test]
fn host_receipts_retry_only_the_save_after_an_irreversible_file_change() {
    let source = chat();
    let mut dialog = FileDialog::new(FileTarget::read(&source, None).unwrap());
    assert!(dialog.can_close());
    assert!(dialog.begin().is_none());
    assert!(dialog.preview(json!({"files":[],"undone":false})).is_err());
    dialog.failed("bad response".into());
    assert_eq!(dialog.begin(), Some(FileAction::Check));
    assert!(!dialog.preview(preview(false)).unwrap());
    assert_eq!(dialog.begin(), Some(FileAction::Apply));
    assert!(!dialog.can_close());
    assert!(dialog.begin().is_none());
    assert!(dialog.preview(preview(true)).unwrap());
    assert_eq!(dialog.pending, Some(FileAction::Save));
    assert!(!dialog.can_close());
    dialog.failed("disk full".into());
    assert_eq!(dialog.begin(), Some(FileAction::Save));
    dialog.saved().unwrap();
    assert!(dialog.can_close());
    let mut reconnect = FileDialog::new(FileTarget::read(&source, None).unwrap());
    assert!(reconnect.preview(preview(true)).unwrap());
    assert_eq!(reconnect.pending, Some(FileAction::Save));
    assert!(reconnect.preview(preview(true)).is_err());
}
