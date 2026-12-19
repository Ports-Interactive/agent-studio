use super::*;
use uuid::Uuid;

fn id() -> String {
    Uuid::new_v4().to_string()
}

fn row(name: &str) -> Value {
    json!({
        "id":id(), "title":name, "createdAt":"2026-12-10T10:00:00.000Z",
        "updatedAt":"2026-12-10T10:00:01.000Z",
        "settings":{"provider":"codex","model":"synthetic","reasoning":"high","instructions":""},
        "messages":[{"id":id(),"role":"assistant","status":"complete",
            "createdAt":"2026-12-10T10:00:01.000Z",
            "blocks":[{"type":"markdown","text":"Previously saved"}]}]
    })
}

fn viewer(live: &[Value]) -> Replica {
    let meta = Arc::new(wire::empty());
    let rows = live
        .iter()
        .map(|item| {
            let chat = Arc::new(item.clone());
            (
                wire::id(item).unwrap().to_owned(),
                Row {
                    base: Some(chat.clone()),
                    local: Some(chat),
                    revision: Some(7),
                },
            )
        })
        .collect();
    Replica {
        editor: Arc::new(()),
        binding: Binding {
            origin: "http://127.0.0.1:7777".into(),
            workspace_id: "owner".into(),
            instance_id: id(),
        },
        base_meta: meta.clone(),
        meta,
        meta_revision: Some(3),
        meta_dirty: false,
        rows,
        changed: BTreeSet::new(),
        revision: Some(7),
        remote_remaining: 0,
        held: Default::default(),
        fleet_conflict: false,
        drafts: Default::default(),
        unsaved: Default::default(),
        notices: Default::default(),
        dead: BTreeSet::new(),
        uploaded: HashSet::new(),
        light: true,
        visible: None,
        pages: true,
        legacy: false,
        pace: BTreeMap::new(),
        delayed: BTreeMap::new(),
        #[cfg(target_family = "wasm")]
        generation: "test".into(),
        #[cfg(target_family = "wasm")]
        cache_stamp: None,
        #[cfg(target_family = "wasm")]
        cache_origin: Default::default(),
        #[cfg(target_family = "wasm")]
        inline: BTreeSet::new(),
    }
}

#[test]
fn a_visible_body_is_transient_and_only_for_the_current_projected_snapshot() {
    let mut v = viewer(&[]);
    let mut one = row("Visible");
    let id = one["id"].as_str().unwrap().to_owned();
    let peer = Uuid::new_v4().to_string();
    one["messages"][0]["artifacts"] = json!([{"source":"offline"}]);
    let all = [id.clone(), peer.clone()];
    assert!(v.page_request(&all).get("full").is_none());
    v.viewing(id.clone());
    assert_eq!(v.page_request(&all)["full"], json!([id]));
    assert!(
        v.page_request(std::slice::from_ref(&peer))
            .get("full")
            .is_none()
    );
    for mode in ["edit", "visit", "accept"] {
        v.viewing(id.clone());
        let short = v.project_received(&id, Arc::new(one.clone()));
        assert!(short["messages"][0].get("artifacts").is_none());
        let mut local = short.clone();
        if mode == "edit" {
            Arc::make_mut(&mut local)["title"] = json!("Changed");
        }
        if mode == "visit" {
            v.viewing(peer.clone());
        }
        v.rows.insert(
            id.clone(),
            Row {
                base: Some(short),
                local: Some(local),
                revision: Some(8),
            },
        );
        v.notices.changed.insert(id.clone());
        let changes = v.drain_changes();
        assert_eq!(changes.upsert.len(), 1);
        assert!(changes.upsert[0]["messages"][0].get("artifacts").is_none());
        assert_eq!(
            changes.display.as_deref(),
            (mode == "accept").then_some(&one)
        );
        assert!(v.drain_changes().display.is_none());
        assert_eq!(
            v.chat_handle(&id).unwrap()["messages"][0]["artifacts"],
            Value::Null
        );
    }
}

#[test]
fn a_rejected_delivery_can_only_cross_the_same_editor_correction() {
    let initial = row("Inbox");
    let id = wire::id(&initial).unwrap().to_owned();
    let mut v = viewer(std::slice::from_ref(&initial));
    v.viewing(id.clone());
    let prior = v.chat_handle(&id);
    let mut incoming = initial.clone();
    incoming["messages"][0]["artifacts"] = json!([{"source":"remote"}]);
    let short = v.project_received(&id, Arc::new(incoming));
    let stored = v.rows.get_mut(&id).unwrap();
    stored.base = Some(short.clone());
    stored.local = Some(short.clone());
    v.notices.project(&v.editor, &id, prior);
    let mut delivery = v.drain_changes();
    assert!(delivery.display.is_some());
    let mark = delivery.display_source.unwrap();

    let mut edit = initial;
    edit["title"] = json!("Changed on phone");
    v.publish_editor(edit, delivery.previous.remove(&id), false)
        .unwrap();
    let correction = v.drain_changes();
    assert!(correction.display.is_none());
    let retry = correction.display_source.unwrap();
    assert!(mark.matches(&id, &retry));
    assert!(!mark.matches("another", &retry));
    assert!(v.drain_changes().display_source.is_none());
    // The relay can replace work without changing even one byte of Markdown.
    v.rows.get_mut(&id).unwrap().base = Some(Arc::new(short.as_ref().clone()));
    let next = v.display_source(&id).unwrap();
    assert!(!mark.matches(&id, &next));
    assert!(
        v.chat(&id).unwrap()["messages"][0]
            .get("artifacts")
            .is_none()
    );
}

fn previous(v: &Replica, base: &[Value]) -> String {
    json!({
        "url":v.binding.origin,"instanceId":v.binding.instance_id,
        "base":{"fleet":wire::empty()["fleet"],"conversations":base},
        "revisions":{"revision":7}
    })
    .to_string()
}
fn index(v: &Replica, base: &[Value], local: &[Value]) -> Source {
    let ids: Vec<_> = local.iter().map(|r| r["id"].clone()).collect();
    Source {
        index: Some(
            json!({"version":3,"fleet":wire::empty()["fleet"],"chats":ids,
            "unpublished":{"chats":ids,"meta":false},"pages":true})
            .to_string(),
        ),
        previous: Some(previous(v, base)),
        rows: local
            .iter()
            .map(|item| (wire::id(item).unwrap().to_owned(), item.to_string()))
            .collect(),
        ..Default::default()
    }
}

#[test]
fn review_compares_relay_references_to_old_bytes_without_converting_the_source() {
    use crate::images::image_hash;
    use base64::{Engine, engine::general_purpose::STANDARD};
    let data = b"\x89PNG\r\n\x1a\nreview";
    let mut prior = row("Earlier");
    let image =
        json!({"id":id(),"name":"saved.png","mediaType":"image/png","data":STANDARD.encode(data)});
    prior["messages"][0]["role"] = "user".into();
    prior["messages"][0]["images"] = json!([image]);
    let mut current = prior.clone();
    current["messages"][0]["images"][0] = json!({"id":image["id"],"name":"saved.png",
        "mediaType":"image/png","hash":image_hash(data),"bytes":data.len()});
    let v = viewer(&[current.clone()]);
    let mut edited = prior.clone();
    edited["title"] = "Edited in 1.x".into();
    let source = index(
        &v,
        std::slice::from_ref(&prior),
        std::slice::from_ref(&edited),
    );
    let before = source.stamp();
    let plan = Plan::collect(&source, &v).unwrap();
    assert_eq!(plan.items[0].kind, ImportKind::UpdateChat);
    let key = wire::id(&edited).unwrap();
    assert_eq!(plan.chats[key], edited);
    assert_eq!(v.chat(key), Some(&current));
    assert_eq!(source.stamp(), before);
    let mut different = edited.clone();
    for data in [
        STANDARD.encode(b"\x89PNG\r\n\x1a\nother"),
        "not an image".into(),
    ] {
        different["messages"][0]["images"][0]["data"] = data.into();
        let source = index(
            &v,
            std::slice::from_ref(&prior),
            std::slice::from_ref(&different),
        );
        let plan = Plan::collect(&source, &v).unwrap();
        assert_eq!(plan.items[0].kind, ImportKind::Skipped);
        assert!(plan.chats.is_empty());
    }
}

#[test]
fn explicit_marks_only_select_changes_with_the_exact_ancestor() {
    let mut a = row("A");
    let b = row("B");
    let c = row("C");
    let old = vec![a.clone(), b.clone()];
    let v = viewer(&old);
    a["title"] = "Rename A".into();
    a["transient"] = "ignore".into();
    let mut source = index(&v, &old, &[a, b, c.clone()]);
    let original_stamp = source.stamp();
    source.rows.remove(wire::id(&old[1]).unwrap());
    assert_ne!(source.stamp(), original_stamp);
    let plan = Plan::collect(&source, &v).unwrap();
    assert_eq!(plan.chats.len(), 2);
    assert_eq!(plan.items.len(), 3);
    assert_eq!(plan.chats[wire::id(&old[0]).unwrap()]["title"], "Rename A");
    assert!(
        plan.chats[wire::id(&old[0]).unwrap()]
            .get("transient")
            .is_none()
    );
    assert_eq!(plan.chats[wire::id(&c).unwrap()], c);
    assert_eq!(v.chats().count(), 2);
    assert!(!v.pending());
}

#[test]
fn neither_old_conflicts_nor_unpublished_removals_or_running_chats_revive() {
    let mut gone = row("Gone");
    let mut conflicted = row("Remote changed");
    let mut active = row("Unfinished");
    let new = row("Unproven local chat");
    let mut removed = row("Message removed");
    let mut live = conflicted.clone();
    live["title"] = "Other device".into();
    let mut v = viewer(&[live, removed.clone()]);
    v.revision = Some(8);
    let old = vec![gone.clone(), conflicted.clone(), removed.clone()];
    gone["title"] = "Previously deleted".into();
    conflicted["title"] = "Competing edit".into();
    active["messages"][0]["status"] = "running".into();
    removed["messages"] = json!([]);
    let mut source = index(&v, &old, &[gone, conflicted, active, new, removed]);
    let mut index: Value = parsed(source.index.as_deref().unwrap()).unwrap();
    index["unpublished"]["chats"]
        .as_array_mut()
        .unwrap()
        .push(id().into());
    source.index = Some(index.to_string());
    let plan = Plan::collect(&source, &v).unwrap();
    assert_eq!(plan.items.len(), 6);
    assert!(
        plan.items
            .iter()
            .all(|item| item.kind == ImportKind::Skipped)
    );
    assert!(plan.chats.is_empty());
    v.revision = Some(7);
    let fresh = Plan::collect(&source, &v).unwrap();
    assert_eq!(fresh.chats.len(), 1);
    assert_eq!(
        fresh.chats.values().next().unwrap()["title"],
        "Unproven local chat"
    );
}

#[test]
fn finished_replies_with_ongoing_work_are_skipped_even_on_an_aligned_server() {
    let mut waiting = row("Background");
    waiting["messages"][0]["backgroundWait"] = 123.into();
    let mut resumed = row("Usage pause");
    resumed["messages"][0]["autoContinue"] = json!({"at":456});
    let mut off = row("Canceled continuation");
    off["messages"][0]["autoContinue"] = json!({"at":456,"off":true});
    let mut queued = row("Queued on the current device");
    let mut v = viewer(std::slice::from_ref(&queued));
    Arc::make_mut(&mut v.meta)["queuedMessages"] =
        json!([{"conversationId":queued["id"],"text":"Pending"}]);
    let original = [queued.clone()];
    queued["title"] = "Rename queued chat".into();
    let source = index(&v, &original, &[waiting, resumed, off.clone(), queued]);
    let plan = Plan::collect(&source, &v).unwrap();
    assert_eq!(plan.items.len(), 4);
    assert_eq!(plan.chats.len(), 1);
    assert_eq!(plan.chats[wire::id(&off).unwrap()], off);
}

#[test]
fn index_and_old_whole_copy_keep_unchanged_work_light_and_ignore_execution_state() {
    let a = row("A");
    let mut heavy = a.clone();
    heavy["messages"][0]["blocks"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"activity","text":"Tool"}));
    let v = viewer(std::slice::from_ref(&a));
    let mut new = heavy.clone();
    new["title"] = "Previous browser".into();
    let mut legacy = json!({"version":3,"conversations":[new.clone()],
        "fleet":wire::empty()["fleet"],"codexInstructions":"Reviewed",
        "localPreference":"unrelated", "queuedMessages":[{"id":id(),"text":"Do not submit"}]});
    let mut old = index(&v, std::slice::from_ref(&heavy), &[new]);
    let whole = Source {
        previous: old.previous.clone(),
        whole: Some(legacy.to_string()),
        ..Default::default()
    };
    legacy.as_object_mut().unwrap().remove("conversations");
    legacy["chats"] = json!([a["id"]]);
    old.index = Some(legacy.to_string());
    for source in [whole, old] {
        let plan = Plan::collect(&source, &v).unwrap();
        let row = &plan.chats[wire::id(&a).unwrap()];
        assert_eq!(row["messages"], a["messages"]);
        let meta = plan.meta.unwrap();
        assert_eq!(meta["codexInstructions"], "Reviewed");
        assert!(meta.get("queuedMessages").is_none());
        assert!(meta.get("localPreference").is_none());
        assert!(
            plan.items
                .iter()
                .any(|i| i.kind == ImportKind::Skipped && i.label == "Queued messages")
        );
    }
}

#[test]
fn private_scope_and_corrupt_row_identity_are_refused() {
    let a = row("A");
    let mut v = viewer(std::slice::from_ref(&a));
    let mut source = index(&v, std::slice::from_ref(&a), std::slice::from_ref(&a));
    let binding = v.binding.clone();
    v.binding.instance_id = id();
    assert!(matches!(
        Plan::collect(&source, &v),
        Err(Error::WorkspaceChanged)
    ));
    v.binding = binding;
    let old = source.previous.clone();
    let mut state: Value = parsed(source.previous.as_deref().unwrap()).unwrap();
    state["workspaceId"] = id().into();
    source.previous = Some(state.to_string());
    assert!(matches!(
        Plan::collect(&source, &v),
        Err(Error::WorkspaceChanged)
    ));
    source.previous = old;
    source
        .rows
        .insert(wire::id(&a).unwrap().to_owned(), row("B").to_string());
    assert!(matches!(Plan::collect(&source, &v), Err(Error::Storage)));
    source.index = Some(json!({"chats":[],"unpublished":{"chats":[],"meta":false}}).to_string());
    source.previous = None;
    assert!(Plan::collect(&source, &v).unwrap().items.is_empty());
}

#[test]
fn draft_handoff_refuses_existing_newer_cleared_and_already_shared_rows() {
    let a = row("A");
    let mut v = viewer(std::slice::from_ref(&a));
    let key = format!("chat:{}", wire::id(&a).unwrap());
    let cleared = format!("scratch:{}", id());
    let present = format!("scratch:{}", id());
    let shared = format!("scratch:{}", id());
    let missing = format!("chat:{}", id());
    v.drafts.put(&cleared, "", &Value::Null).unwrap();
    v.drafts.put(&present, "Newer", &Value::Null).unwrap();
    let source = Source {
        drafts: Some(
            json!({"version":1,"drafts":[
                {"key":key,"text":"Recover","updatedAt":8},
                {"key":present,"text":"Older","updatedAt":10},
                {"key":cleared,"text":"Discarded","updatedAt":12},
                {"key":missing,"text":"Unlinked","updatedAt":14},
                {"key":shared,"text":"Published","updatedAt":16,"shared":16}
            ]})
            .to_string(),
        ),
        ..Default::default()
    };
    let plan = Plan::collect(&source, &v).unwrap();
    assert_eq!(plan.drafts.len(), 1);
    assert_eq!(plan.drafts[0]["key"], key);
    assert_eq!(plan.drafts[0]["text"], "Recover");
    assert_eq!(plan.items.len(), 4);
    assert_eq!(v.drafts.save(&cleared).unwrap()["cleared"], true);
}
