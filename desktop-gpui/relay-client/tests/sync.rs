#![cfg(not(target_family = "wasm"))]
mod common;
use common::Fixture;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use studio_relay::BaselineRead;
use studio_relay::{Changes, Error, Relay, Replica, image_reference};
use uuid::Uuid;

fn id() -> String {
    Uuid::new_v4().to_string()
}
fn chat(title: &str) -> Value {
    json!({
        "id":id(),"title":title,"createdAt":"2026-10-10T10:00:00.000Z","updatedAt":"2026-10-10T10:00:00.000Z",
        "settings":{"provider":"codex","model":"example","reasoning":"high","instructions":""},
        "messages":[{"id":id(),"role":"user","status":"complete","createdAt":"2026-10-10T10:00:00.000Z",
            "blocks":[{"type":"markdown","text":"How are things going?"}]}]
    })
}
async fn device(server: &Fixture) -> (Relay, Replica) {
    let relay = Relay::pair(&server.origin, &id(), &server.key, None)
        .await
        .unwrap();
    let replica = Replica::new(&relay);
    (relay, replica)
}
async fn settle(replica: &mut Replica, relay: &Relay) -> Changes {
    let mut changed = Changes::default();
    loop {
        let next = replica.poll(relay).await.unwrap();
        changed.upsert.extend(next.upsert);
        changed.remove.extend(next.remove);
        changed.drafts.extend(next.drafts);
        if next.meta.is_some() {
            changed.meta = next.meta;
        }
        if !next.more {
            return changed;
        }
    }
}
#[tokio::test]
async fn an_unclaimed_remote_job_outlives_a_local_interruption_marker() {
    let mut server = Fixture::start();
    let (host, mut owner) = device(&server).await;
    let (viewer, mut peer) = device(&server).await;
    let (computer, environment, connection, account, run) = (id(), id(), id(), id(), id());
    let mut meta = owner.meta().clone();
    meta["fleet"] = json!({
        "computers":[{"id":computer,"name":"Laptop"}],
        "environments":[{"id":host.environment(),"computerId":computer,"platform":"windows","name":"Local"},
            {"id":environment,"computerId":computer,"platform":"wsl","name":"Distribution","discoveredOn":host.environment()}],
        "connections":[{"id":connection,"environmentId":environment,"accountId":account,"profile":"isolated"}],
        "accounts":[{"id":account,"name":"Example","purpose":"work","provider":"codex"}]
    });
    owner.set_meta(meta).unwrap();
    let mut row = chat("Queued reply");
    let key = row["id"].as_str().unwrap().to_owned();
    row["settings"]["connectionId"] = connection.clone().into();
    let reply = json!({"id":id(),"runId":run,"role":"assistant","status":"cancelled",
        "settings":row["settings"], "createdAt":row["createdAt"], "blocks":[],
        "error":"This response was interrupted when the app closed."});
    row["messages"].as_array_mut().unwrap().push(reply);
    owner.put_chat(row.clone()).unwrap();
    owner.interrupted_here(&host, &key, &run).unwrap();
    settle(&mut owner, &host).await;
    settle(&mut peer, &viewer).await;
    assert_eq!(
        peer.interrupted_here(&viewer, &key, &run),
        Err(Error::WrongHost)
    );
    let request = json!({"connectionId":connection,"request":{"runId":run,"agent":{"connectionId":connection},"messages":[]}});
    host.heartbeat(&json!({"connections":[{"connectionId":connection,"installed":true,"auth":"ready","detail":"Available","version":null}],"queues":true})).await.unwrap();
    viewer
        .submit(&run, host.environment(), "run", &request)
        .await
        .unwrap();
    row["messages"][1].as_object_mut().unwrap().remove("error");
    row["messages"][1]["status"] = "running".into();
    peer.put_chat(row).unwrap();
    settle(&mut peer, &viewer).await;
    server.command("reset");
    settle(&mut owner, &host).await;
    let checks = server.command("counts");
    assert_eq!(checks[format!("GET /v1/jobs/{run}")], 1);
    assert_eq!(
        owner.chat(&key).unwrap()["messages"][1]["status"],
        "running"
    );
    assert_eq!(host.claim().await.unwrap().first().unwrap().id, run);
    server.command("reset");
    settle(&mut owner, &host).await;
    assert!(server.command("counts")[format!("GET /v1/jobs/{run}")].is_null());
}

#[tokio::test]
async fn native_ancestor_supports_partial_reads_stale_indexes_and_separate_unsent_work() {
    let mut server = Fixture::start();
    let (relay, mut local) = device(&server).await;
    let mut first = chat("A");
    let second = chat("B");
    local.put_chat(first.clone()).unwrap();
    local.put_chat(second.clone()).unwrap();
    settle(&mut local, &relay).await;
    let baseline = local.baseline(true).unwrap();
    assert_eq!(baseline.order.len(), 2);
    local.baseline_saved();
    assert!(local.baseline(false).is_none());
    let mut read = BaselineRead::open(&relay, baseline.value.clone()).unwrap();
    for chat in &baseline.upsert {
        read.row(chat.as_ref().clone()).unwrap();
    }
    let mut recovered = read.finish(&relay).unwrap();
    server.command("reset");
    assert!(recovered.poll(&relay).await.unwrap().upsert.is_empty());
    assert_eq!(
        server.command("counts"),
        json!({"GET /v1/state/revision":1,"POST /v1/drafts/read":1})
    );
    first["title"] = "Unsent".into();
    recovered.put_chat(first).unwrap();
    let changed = recovered.baseline(false).unwrap();
    assert_eq!(changed.upsert.len(), 1);
    assert_eq!(changed.upsert[0]["title"], "A");
    let mut bad = baseline.value.clone();
    bad["workspaceId"] = id().into();
    assert!(matches!(
        BaselineRead::open(&relay, bad),
        Err(Error::Replaced)
    ));
    let mut partial = BaselineRead::open(&relay, baseline.value.clone()).unwrap();
    partial.row(second).unwrap();
    let mut partial = partial.finish(&relay).unwrap();
    assert!(partial.revision().is_none());
    assert_eq!(settle(&mut partial, &relay).await.upsert.len(), 1);
    let mut whole = baseline.value;
    whole["base"]["conversations"] = json!(baseline.upsert);
    let complete = BaselineRead::open(&relay, whole)
        .unwrap()
        .finish(&relay)
        .unwrap();
    assert_eq!(complete.chats().count(), 2);
}

#[tokio::test]
async fn first_download_resumes_by_page_then_only_changed_chats_transfer() {
    let mut server = Fixture::start();
    let (one, mut a) = device(&server).await;
    let (two, mut b) = device(&server).await;
    let mut chats: Vec<_> = (0..5).map(|i| chat(&format!("item {i}"))).collect();
    for v in &chats {
        a.put_chat(v.clone()).unwrap();
    }
    let mut meta = a.meta().clone();
    meta["codexInstructions"] = "Keep it concise.".into();
    meta["preferences"] = json!({"lastProvider":"claude"});
    a.set_meta(meta).unwrap();
    assert!(!a.poll(&one).await.unwrap().more);
    assert!(!a.pending());
    server.command("reset");
    let first = b.poll(&two).await.unwrap();
    assert!(first.more);
    assert_eq!(first.upsert.len(), 1);
    assert_eq!(b.remaining(), 4);
    assert_eq!(b.meta()["codexInstructions"], "Keep it concise.");
    assert!(b.meta().get("preferences").is_none());
    assert!(b.revision().is_none());
    let mut index = Vec::new();
    let mut storage = BTreeMap::new();
    b.save_checkpoint(false, |patch| {
        index = patch.index.clone();
        for row in patch.rows() {
            let (id, bytes) = row?;
            storage.insert(id, bytes.unwrap());
        }
        Ok(())
    })
    .unwrap();
    let mut b =
        Replica::restore_checkpoint(&two, &index, |id| Ok(storage.get(id).cloned())).unwrap();
    let next = settle(&mut b, &two).await;
    assert_eq!(next.upsert.len(), 4);
    assert_eq!(b.chats().count(), 5);
    assert_eq!(b.remaining(), 0);
    let counts = server.command("counts");
    assert_eq!(counts["POST /v1/state/chats"], 5);
    assert_eq!(counts["GET /v1/state/meta"], 1);
    assert!(counts.get("GET /v1/state").is_none());
    assert!(counts.get("POST /v1/state/patch").is_none());
    b.save_checkpoint(false, |patch| {
        assert_eq!(patch.rows().count(), 4);
        assert!(patch.draft_file.is_none());
        Ok(())
    })
    .unwrap();
    server.command("reset");
    for _ in 0..4 {
        assert!(!b.poll(&two).await.unwrap().more);
    }
    assert!(!b.checkpoint_due());
    assert_eq!(
        server.command("counts"),
        json!({"GET /v1/state/revision":4})
    );
    chats[2]["archived"] = true.into();
    a.put_chat(chats[2].clone()).unwrap();
    a.poll(&one).await.unwrap();
    server.command("reset");
    let delta = b.poll(&two).await.unwrap();
    assert_eq!(delta.upsert.len(), 1);
    assert_eq!(*delta.upsert[0], chats[2]);
    assert!(!delta.more);
    assert_eq!(
        server.command("counts"),
        json!({"GET /v1/state/revision":1,"GET /v1/state/manifest":1,"POST /v1/state/chats":1})
    );
}

#[tokio::test]
async fn stale_patch_and_failed_storage_never_drop_local_edits() {
    let mut server = Fixture::start();
    let (relay, mut replica) = device(&server).await;
    replica.poll(&relay).await.unwrap();
    let chat = chat("saved");
    let id = chat["id"].as_str().unwrap();
    replica.put_chat(chat.clone()).unwrap();
    server.command("conflict");
    let first = replica.poll(&relay).await.unwrap();
    assert!(first.retry && first.more && replica.pending());
    assert!(
        replica
            .save_checkpoint(false, |_| Err(Error::Storage))
            .is_err()
    );
    assert!(replica.checkpoint_due());
    let mut data = None;
    replica
        .save_checkpoint(false, |patch| {
            data = Some(patch);
            Ok(())
        })
        .unwrap();
    let patch = data.unwrap();
    let bytes = patch.rows().next().unwrap().unwrap().1;
    assert_eq!(
        Replica::restore_checkpoint(&relay, &patch.index, |_| Ok(None)).err(),
        Some(Error::Storage)
    );
    let mut restored =
        Replica::restore_checkpoint(&relay, &patch.index, |_| Ok(bytes.clone())).unwrap();
    assert!(restored.pending());
    assert_eq!(restored.chat(id), Some(&chat));
    assert!(!restored.poll(&relay).await.unwrap().more);
    assert!(!restored.pending());
    assert_eq!(relay.read_chat(id).await.unwrap(), Some(chat.clone()));
    assert_eq!(server.command("counts")["POST /v1/state/patch"], 2);
}

#[tokio::test]
async fn an_omitted_page_row_is_not_a_delete_and_a_missing_clean_checkpoint_is_redownloaded() {
    let mut server = Fixture::start();
    let (a, mut source) = device(&server).await;
    let (b, mut client) = device(&server).await;
    let chat = chat("old");
    let id = chat["id"].as_str().unwrap();
    source.put_chat(chat.clone()).unwrap();
    source.poll(&a).await.unwrap();
    client.poll(&b).await.unwrap();
    let mut edited = chat.clone();
    edited["title"] = "new".into();
    source.put_chat(edited.clone()).unwrap();
    source.poll(&a).await.unwrap();
    server.command("omit-chat");
    assert_eq!(client.poll(&b).await.err(), Some(Error::InvalidResponse));
    assert_eq!(client.chat(id), Some(&chat));
    client.poll(&b).await.unwrap();
    assert_eq!(client.chat(id), Some(&edited));
    let mut index = Vec::new();
    client
        .save_checkpoint(true, |patch| {
            index = patch.index;
            Ok(())
        })
        .unwrap();
    let mut restored = Replica::restore_checkpoint(&b, &index, |_| Ok(None)).unwrap();
    assert!(restored.revision().is_none());
    assert!(!restored.pending());
    restored.poll(&b).await.unwrap();
    assert_eq!(restored.chat(id), Some(&edited));
}

#[tokio::test]
async fn genuine_conflicts_get_safe_copies_while_two_steps_of_a_run_merge() {
    let server = Fixture::start();
    let (a, mut first) = device(&server).await;
    let (b, mut second) = device(&server).await;
    let mut base = chat("original");
    let id = base["id"].as_str().unwrap().to_owned();
    let run = Uuid::new_v4().to_string();
    base["messages"].as_array_mut().unwrap().push(json!({
        "id":Uuid::new_v4().to_string(),"role":"assistant","status":"running","runId":run,
        "createdAt":"2026-10-10T10:00:01.000Z","blocks":[{"type":"markdown","text":"First"}],
    }));
    first.put_chat(base.clone()).unwrap();
    first.poll(&a).await.unwrap();
    second.poll(&b).await.unwrap();
    let mut remote = base.clone();
    remote["messages"][1]["blocks"][0]["text"] = "Starting again".into();
    first.put_chat(remote).unwrap();
    first.poll(&a).await.unwrap();
    let mut next = base.clone();
    next["settings"]["model"] = "new".into();
    second.put_chat(next).unwrap();
    settle(&mut second, &b).await;
    settle(&mut first, &a).await;
    assert_eq!(first.chats().count(), 1);
    assert_eq!(first.chat(&id).unwrap()["settings"]["model"], "new");
    assert_eq!(
        first.chat(&id).unwrap()["messages"][1]["blocks"][0]["text"],
        "Starting again"
    );
    for (replica, name) in [(&mut first, "left"), (&mut second, "right")] {
        let mut v = replica.chat(&id).unwrap().clone();
        v["settings"]["model"] = name.into();
        replica.put_chat(v).unwrap();
    }
    settle(&mut first, &a).await;
    settle(&mut second, &b).await;
    settle(&mut first, &a).await;
    let titles: BTreeSet<_> = first
        .chats()
        .map(|v| v["title"].as_str().unwrap())
        .collect();
    assert_eq!(
        titles,
        BTreeSet::from(["original", "original (conflict copy)"])
    );
    let copy = first.chats().find(|v| v["id"] != id).unwrap();
    assert_eq!(copy["messages"][1]["status"], "cancelled");
    assert_eq!(first.chat(&id).unwrap()["messages"][1]["status"], "running");
    assert_eq!(first.chat(&id), second.chat(&id));
}

#[tokio::test]
async fn a_shared_run_keeps_explicit_renames_and_the_latest_reply() {
    let server = Fixture::start();
    let (host, mut a) = device(&server).await;
    let (viewer, mut b) = device(&server).await;
    let mut base = chat("Suggested");
    let key = base["id"].as_str().unwrap().to_owned();
    base["titleStatus"] = "generated".into();
    base["titleSource"] = json!({"provider":"codex","model":"example"});
    let response = id();
    let run = id();
    base["messages"].as_array_mut().unwrap().push(json!({
        "id":response,"role":"assistant","status":"running","runId":run,
        "createdAt":"2026-10-10T10:00:01.000Z","blocks":[{"type":"markdown","text":"First"}],
    }));
    a.put_chat(base.clone()).unwrap();
    settle(&mut a, &host).await;
    settle(&mut b, &viewer).await;
    let renamed = |mut chat: Value, title: &str| {
        chat["title"] = title.into();
        chat["titleStatus"] = "generated".into();
        chat.as_object_mut().unwrap().remove("titleSource");
        chat
    };
    // One user rename alongside an update to the running reply. Both
    // versions have titleStatus=generated, but only one is a user edit.
    b.put_chat(renamed(base.clone(), "Chosen name")).unwrap();
    settle(&mut b, &viewer).await;
    let mut updated = base.clone();
    updated["messages"][1]["blocks"][0]["text"] = "First paragraph".into();
    a.put_chat(updated).unwrap();
    settle(&mut a, &host).await;
    settle(&mut b, &viewer).await;
    let shared = a.chat(&key).unwrap();
    assert_eq!(shared["title"], "Chosen name");
    assert!(shared.get("titleSource").is_none());
    assert_eq!(
        shared["messages"][1]["blocks"][0]["text"],
        "First paragraph"
    );
    assert_eq!(a.chats().count(), 1);
    assert_eq!(b.chat(&key), Some(shared));

    // Both authors rename the same chat, and only the host sees the
    // latest stream event. The original continues. The copy cannot run.
    let mut local = renamed(shared.clone(), "Desk");
    local["messages"][1]["blocks"][0]["text"] = "First paragraph with detail".into();
    let remote = renamed(shared.clone(), "Phone");
    b.put_chat(remote).unwrap();
    settle(&mut b, &viewer).await;
    a.put_chat(local).unwrap();
    settle(&mut a, &host).await;
    settle(&mut b, &viewer).await;
    assert_eq!(a.chats().count(), 2);
    assert_eq!(b.chats().count(), 2);
    for replica in [&a, &b] {
        let original = replica.chat(&key).unwrap();
        assert_eq!(original["title"], "Phone");
        assert_eq!(original["messages"][1]["status"], "running");
        assert_eq!(
            original["messages"][1]["blocks"][0]["text"],
            "First paragraph with detail"
        );
        let copy = replica.chats().find(|row| row["id"] != key).unwrap();
        assert_eq!(copy["title"], "Desk (conflict copy)");
        assert_eq!(copy["messages"][1]["status"], "cancelled");
        assert_eq!(copy["messages"][1]["runId"], run);
        assert_eq!(copy["messages"][1]["id"], response);
        assert_eq!(a.chat(copy["id"].as_str().unwrap()), Some(copy));
    }
}

#[tokio::test]
async fn disconnected_drafts_converge_and_a_lost_write_receipt_does_not_duplicate_text() {
    let mut server = Fixture::start();
    let (a, mut first) = device(&server).await;
    let (b, mut second) = device(&server).await;
    let key = format!("scratch:{}", id());
    let details = json!({"images":[{"ignored":true}],"scratch":{"computerId":id(),"createdAt":1}});
    first.put_draft(&key, "initial", &details).unwrap();
    first.flush_drafts(&a).await.unwrap();
    second.poll(&b).await.unwrap();
    assert_eq!(first.draft_file(), second.draft_file());
    server.command("offline");
    first.put_draft(&key, "from one", &details).unwrap();
    second.put_draft(&key, "from two", &details).unwrap();
    assert!(first.flush_drafts(&a).await.unwrap_err().transient());
    server.command("online");
    server.command("lose-draft");
    assert!(first.flush_drafts(&a).await.unwrap_err().transient());
    first.flush_drafts(&a).await.unwrap();
    second.flush_drafts(&b).await.unwrap();
    first.flush_drafts(&a).await.unwrap();
    let draft = first.drafts().next().unwrap();
    assert_eq!(draft["text"], "from one\n\nfrom two");
    assert!(draft.get("images").is_none());
    assert_eq!(first.draft_file(), second.draft_file());
    let saved = first.draft_file();
    second.put_draft(&key, "", &Value::Null).unwrap();
    second.flush_drafts(&b).await.unwrap();
    let mut restored = Replica::new(&a);
    restored.restore_drafts(&saved).unwrap();
    let changes = restored.flush_drafts(&a).await.unwrap();
    assert_eq!(changes[0]["cleared"], true);
    assert_eq!(restored.drafts().count(), 0);
    let counts = server.command("counts");
    assert!(counts.get("POST /v1/state/patch").is_none());
    assert!(counts.get("PUT /v1/state").is_none());
}

#[tokio::test]
async fn restore_acknowledged_drafts_and_clears_once_even_after_losing_the_receipt() {
    let mut server = Fixture::start();
    let (desktop, mut local) = device(&server).await;
    let edit = format!("chat:{}", id());
    let clear = format!("scratch:{}", id());
    local
        .put_draft(&edit, "Before editing", &Value::Null)
        .unwrap();
    local
        .put_draft(&clear, "Before sending", &Value::Null)
        .unwrap();
    local.flush_drafts(&desktop).await.unwrap();
    server.command("backup-drafts");
    local
        .put_draft(&edit, "After editing", &Value::Null)
        .unwrap();
    local.put_draft(&clear, "", &Value::Null).unwrap();
    local.flush_drafts(&desktop).await.unwrap();
    let expected = local.draft_file();
    assert_eq!(expected["drafts"][0]["text"], "After editing");
    assert_eq!(expected["cleared"][0]["key"], clear);
    for restore in ["rollback-drafts", "replace-drafts"] {
        server.command(restore);
        server.command("reset");
        if restore == "replace-drafts" {
            server.command("lose-draft");
            assert!(local.flush_drafts(&desktop).await.unwrap_err().transient());
        }
        local.flush_drafts(&desktop).await.unwrap();
        let (phone, mut viewer) = device(&server).await;
        viewer.flush_drafts(&phone).await.unwrap();
        assert_eq!(viewer.draft_file(), expected);
        assert_eq!(local.draft_file(), expected);
        assert_eq!(server.command("counts")["POST /v1/drafts/write"], 1);
        server.command("reset");
        for _ in 0..3 {
            local.flush_drafts(&desktop).await.unwrap();
            viewer.flush_drafts(&phone).await.unwrap();
        }
        let idle = server.command("counts");
        assert!(
            idle.get("POST /v1/drafts/read").is_none(),
            "{restore}: reread at idle"
        );
        assert!(
            idle.get("POST /v1/drafts/write").is_none(),
            "{restore}: repeated write at idle"
        );
    }
}

#[tokio::test]
async fn draft_and_image_storage_can_be_added_or_removed_on_a_bound_relay() {
    let mut server = Fixture::start();
    server.command("old-storage");
    let (relay, mut replica) = device(&server).await;
    let shared = relay.clone();
    let plain = chat("Plain chat");
    let mut photo = chat("Keep the photo local");
    let bytes = b"\x89PNG\r\n\x1a\nsynthetic".to_vec();
    let image = image_reference("photo.png", &bytes).unwrap();
    let hash = image["hash"].as_str().unwrap();
    let key = format!("chat:{}", plain["id"].as_str().unwrap());
    let id = photo["id"].as_str().unwrap().to_owned();
    photo["messages"][0]["images"] = json!([image]);
    replica.put_chat(photo.clone()).unwrap();
    replica.put_chat(plain.clone()).unwrap();
    replica
        .put_draft(&key, "Local draft", &Value::Null)
        .unwrap();
    settle(&mut replica, &relay).await;
    assert!(!shared.stores_images());
    assert_eq!(
        shared.attach_image("photo.png", bytes.clone()).await,
        Err(Error::Unsupported)
    );
    assert_eq!(relay.read_chat(&id).await.unwrap(), None);
    assert_eq!(
        relay
            .read_chat(plain["id"].as_str().unwrap())
            .await
            .unwrap(),
        Some(plain)
    );
    assert!(replica.image_hold().old_relay);
    assert_eq!(replica.drafts().next().unwrap()["text"], "Local draft");
    let counts = server.command("counts");
    for route in [
        "POST /v1/drafts/read",
        "POST /v1/drafts/write",
        "POST /v1/images/missing",
    ] {
        assert!(counts.get(route).is_none());
    }

    server.command("normal");
    settle(&mut replica, &relay).await;
    assert!(shared.stores_images());
    let loaded = shared
        .attach_image("photo.png", bytes.clone())
        .await
        .unwrap();
    assert_eq!(loaded["hash"], hash);
    settle(&mut replica, &relay).await;
    assert_eq!(relay.read_chat(&id).await.unwrap(), Some(photo.clone()));
    let (peer, mut other) = device(&server).await;
    settle(&mut other, &peer).await;
    assert_eq!(other.drafts().next().unwrap()["text"], "Local draft");
    assert_eq!(peer.download_image(hash).await.unwrap(), bytes);

    // The previous publication proved this hash was present. A downgraded
    // server still must not receive a new edit referring to the cached hash.
    server.command("old-storage");
    let mut change = photo.clone();
    change["title"] = "After downgrade".into();
    replica.put_chat(change.clone()).unwrap();
    replica.put_draft(&key, "", &Value::Null).unwrap();
    settle(&mut replica, &relay).await;
    assert!(replica.image_hold().old_relay);
    assert!(!shared.stores_images());
    assert_eq!(relay.read_chat(&id).await.unwrap(), Some(photo));
    server.command("normal");
    settle(&mut replica, &relay).await;
    settle(&mut other, &peer).await;
    assert!(!replica.image_hold().waiting());
    assert_eq!(relay.read_chat(&id).await.unwrap(), Some(change));
    assert_eq!(other.drafts().count(), 0);
}

#[tokio::test]
async fn image_hold_affects_only_the_chat_that_needs_it() {
    let server = Fixture::start();
    let (relay, mut replica) = device(&server).await;
    let mut photo = chat("photo");
    let plain = chat("plain");
    let bytes = b"\x89PNG\r\n\x1a\nsynthetic fixture".to_vec();
    let image = image_reference("fixture.png", &bytes).unwrap();
    let hash = image["hash"].as_str().unwrap();
    photo["messages"][0]["images"] = json!([image]);
    replica.put_chat(plain.clone()).unwrap();
    replica.put_chat(photo.clone()).unwrap();
    let changed = replica.poll(&relay).await.unwrap();
    assert_eq!(changed.missing_images, [hash]);
    assert_eq!(replica.image_hold().titles, ["photo"]);
    assert!(replica.image_hold().waiting() && !replica.image_hold().old_relay);
    assert_eq!(replica.remaining(), 1);
    assert!(!changed.more && replica.pending());
    assert_eq!(
        relay
            .read_chat(plain["id"].as_str().unwrap())
            .await
            .unwrap(),
        Some(plain)
    );
    let photo_id = photo["id"].as_str().unwrap();
    assert!(relay.read_chat(photo_id).await.unwrap().is_none());
    relay.upload_image(hash, bytes).await.unwrap();
    assert!(
        replica
            .poll(&relay)
            .await
            .unwrap()
            .missing_images
            .is_empty()
    );
    assert_eq!(relay.read_chat(photo_id).await.unwrap(), Some(photo));
    assert!(!replica.image_hold().waiting());
    assert_eq!(replica.remaining(), 0);
    assert!(!replica.pending());
}

#[tokio::test]
async fn saves_queued_during_a_poll_merge_changes_and_protect_fleet_conflicts() {
    let server = Fixture::start();
    let (left, mut a) = device(&server).await;
    let (right, mut b) = device(&server).await;
    let mut initial = a.meta().clone();
    initial["fleet"]["computers"] = json!([{"id":id(),"name":"Original"}]);
    a.set_meta(initial.clone()).unwrap();
    settle(&mut a, &left).await;
    settle(&mut b, &right).await;
    let mut remote = b.meta().clone();
    remote["fleet"]["computers"][0]["name"] = "New name".into();
    remote["codexInstructions"] = "Remote instructions".into();
    b.set_meta(remote.clone()).unwrap();
    settle(&mut b, &right).await;
    settle(&mut a, &left).await;

    // The editor queued a chat-only save before the poll returned.
    assert!(
        a.publish_meta(initial.clone(), || Some(initial.clone()))
            .unwrap()
    );
    assert!(!a.pending_meta());
    assert_eq!(a.drain_changes().meta.as_deref(), Some(&remote));

    let mut local = initial.clone();
    local["claudeInstructions"] = "Local instructions".into();
    assert!(
        a.publish_meta(local.clone(), || Some(initial.clone()))
            .unwrap()
    );
    assert_eq!(a.meta()["fleet"], remote["fleet"]);
    assert_eq!(a.meta()["codexInstructions"], "Remote instructions");
    assert_eq!(a.meta()["claudeInstructions"], "Local instructions");
    assert!(!a.fleet_conflict());
    settle(&mut a, &left).await;
    settle(&mut b, &right).await;
    assert_eq!(a.meta(), b.meta());
    assert!(
        !a.publish_meta(a.meta().clone(), || panic!("unnecessary baseline read"))
            .unwrap()
    );

    // A second queued edit originated on the still-stale editor.
    let mut collision = local.clone();
    collision["fleet"]["computers"][0]["name"] = "Mine".into();
    assert!(a.publish_meta(collision, || Some(local)).unwrap());
    assert!(a.fleet_conflict());
    assert!(matches!(a.poll(&left).await, Err(Error::Conflict)));
    assert_eq!(a.meta()["fleet"]["computers"][0]["name"], "Mine");
    assert_eq!(a.recovery_fleet(&left).await.unwrap(), remote["fleet"]);
    assert_eq!(a.meta()["codexInstructions"], "Remote instructions");
    // Native storage keeps local edits and the common ancestor in separate
    // files. The viewer checkpoint keeps both in its atomic index.
    let baseline = a.baseline(true).unwrap();
    let mut desktop = BaselineRead::open(&left, baseline.value)
        .unwrap()
        .finish(&left)
        .unwrap();
    desktop.set_meta(a.meta().clone()).unwrap();
    let mut index = Vec::new();
    a.save_checkpoint(true, |saved| {
        index = saved.index.clone();
        Ok(())
    })
    .unwrap();
    let viewer = Replica::restore_checkpoint(&left, &index, |_| Ok(None)).unwrap();
    for mut restarted in [desktop, viewer] {
        assert_eq!(restarted.meta(), a.meta());
        assert!(matches!(restarted.poll(&left).await, Err(Error::Conflict)));
        assert!(restarted.fleet_conflict());
        assert_eq!(
            restarted.recovery_fleet(&left).await.unwrap(),
            remote["fleet"]
        );
    }
    settle(&mut b, &right).await;
    assert_eq!(b.meta()["fleet"], remote["fleet"]);
}

#[tokio::test]
async fn recover_only_conflicting_fleet_settings_without_replacing_other_edits() {
    let mut server = Fixture::start();
    let (left, mut a) = device(&server).await;
    let (right, mut b) = device(&server).await;
    assert_eq!(a.recovery_fleet(&left).await, Err(Error::Conflict));
    let mut meta = a.meta().clone();
    meta["fleet"]["computers"] = json!([{"id":id(),"name":"Common"}]);
    a.set_meta(meta).unwrap();
    settle(&mut a, &left).await;
    settle(&mut b, &right).await;
    let mut local = a.meta().clone();
    local["fleet"]["computers"][0]["name"] = "Local".into();
    local["codexInstructions"] = "Keep me".into();
    let pending = chat("Also keep me");
    a.put_chat(pending.clone()).unwrap();
    a.set_meta(local.clone()).unwrap();
    let mut remote = b.meta().clone();
    remote["fleet"]["computers"][0]["name"] = "Remote".into();
    b.set_meta(remote.clone()).unwrap();
    settle(&mut b, &right).await;
    assert!(matches!(a.poll(&left).await, Err(Error::Conflict)));
    assert!(a.fleet_conflict());
    assert_eq!(a.recovery_fleet(&left).await.unwrap(), remote["fleet"]);
    server.command("legacy-settings");
    let recovered = a.recovery_fleet(&left).await.unwrap();
    assert_eq!(recovered, remote["fleet"]);
    assert_eq!(a.meta(), &local);
    server.command("normal");
    // A change during the review window must require a new explicit choice.
    remote["fleet"]["computers"][0]["name"] = "Changed again".into();
    b.set_meta(remote.clone()).unwrap();
    settle(&mut b, &right).await;
    local["fleet"] = recovered;
    a.set_meta(local.clone()).unwrap();
    assert!(matches!(a.poll(&left).await, Err(Error::Conflict)));
    local["fleet"] = a.recovery_fleet(&left).await.unwrap();
    a.set_meta(local).unwrap();
    settle(&mut a, &left).await;
    settle(&mut b, &right).await;
    assert!(!a.fleet_conflict());
    assert_eq!(b.meta()["codexInstructions"], "Keep me");
    assert_eq!(a.meta()["fleet"], remote["fleet"]);
    assert_eq!(b.chats().next(), Some(&pending));
}

#[tokio::test]
async fn a_poll_received_before_a_queued_editor_save_cannot_erase_the_other_writer() {
    let server = Fixture::start();
    let (host, mut a) = device(&server).await;
    let (viewer, mut b) = device(&server).await;
    let mut base = chat("Before the poll");
    let key = base["id"].as_str().unwrap().to_owned();
    base["titleStatus"] = "generated".into();
    base["messages"].as_array_mut().unwrap().push(json!({
        "id":id(),"role":"assistant","runId":id(),"status":"running",
        "createdAt":"2026-10-10T10:00:02.000Z","blocks":[{"type":"markdown","text":"Start"}]
    }));
    a.put_chat(base.clone()).unwrap();
    settle(&mut a, &host).await;
    settle(&mut b, &viewer).await;
    // The editor's save is queued during a poll. The actor has consumed the
    // other writer's update before the editor processes the change event.
    let mut peer = base.clone();
    peer["title"] = "Peer rename".into();
    peer["messages"][1]["blocks"][0]["text"] = "Start with details".into();
    a.put_chat(peer.clone()).unwrap();
    settle(&mut a, &host).await;
    let mut arrived = b.poll(&viewer).await.unwrap();
    assert_eq!(arrived.upsert[0].as_ref(), &peer);
    let prior = arrived.previous.remove(&key).unwrap();
    let mut local = base.clone();
    local["title"] = "Local rename".into();
    b.publish_editor(local.clone(), Some(prior), false).unwrap();
    assert_eq!(b.chat(&key).unwrap(), &peer);
    // A failed Viewer transaction can leave this correction waiting for a
    // durable commit. The editor retries before receiving the corrected row.
    b.publish_editor(local.clone(), None, false).unwrap();
    assert_eq!(b.chat(&key).unwrap(), &peer, "save retry before delivery");
    let correction = b.drain_changes();
    assert_eq!(correction.upsert.len(), 2);
    assert!(correction.remove.is_empty());
    assert_eq!(correction.previous.len(), 1);
    let copy = correction
        .upsert
        .iter()
        .find(|row| row["id"] != key)
        .unwrap();
    assert_eq!(copy["title"], "Local rename (conflict copy)");
    assert_eq!(copy["messages"][1]["status"], "cancelled");
    assert_eq!(copy["messages"][1]["blocks"], peer["messages"][1]["blocks"]);
    settle(&mut b, &viewer).await;
    settle(&mut a, &host).await;
    assert_eq!(a.chat(&key).unwrap(), &peer);
    assert_eq!(a.chats().count(), 2);
    assert_eq!(b.chats().count(), 2);
    assert!(!b.pending());
    let mut queued = local;
    queued["messages"][1]["status"] = "complete".into();
    queued["messages"][1]["blocks"][0]["text"] = "Start with details and finish".into();
    let again = correction.previous.into_values().next();
    b.publish_editor(queued, again, false).unwrap();
    assert_eq!(
        b.chats().count(),
        2,
        "a second stale save did not create a duplicate"
    );
    let final_chat = b.chat(&key).unwrap();
    assert_eq!(final_chat["title"], "Peer rename");
    assert_eq!(final_chat["messages"][1]["status"], "complete");
    assert_eq!(
        final_chat["messages"][1]["blocks"][0]["text"],
        "Start with details and finish"
    );
    let prior = b.drain_changes().previous.remove(&key);
    assert!(prior.is_some());
    let mut other = Replica::new(&viewer);
    assert_eq!(
        other.publish_editor(base, prior, false),
        Err(Error::Replaced)
    );
    assert!(!other.pending());
}

#[tokio::test]
async fn a_queued_deletion_and_a_received_tombstone_honor_deliberate_changes_only() {
    let server = Fixture::start();
    let (host, mut a) = device(&server).await;
    let (viewer, mut b) = device(&server).await;
    let mut base = chat("Seed");
    let key = base["id"].as_str().unwrap().to_owned();
    base["titleStatus"] = "pending".into();
    a.put_chat(base.clone()).unwrap();
    settle(&mut a, &host).await;
    settle(&mut b, &viewer).await;
    let mut peer = base.clone();
    peer["titleStatus"] = "generated".into();
    peer["title"] = "A deliberate change".into();
    a.put_chat(peer.clone()).unwrap();
    settle(&mut a, &host).await;
    let prior = b.poll(&viewer).await.unwrap().previous.remove(&key);
    assert!(prior.is_some());
    b.remove_from_editor(&key, prior).unwrap();
    assert_eq!(b.chat(&key).unwrap(), &peer);
    // A failed cache write can also leave a corrective upsert queued
    // behind the same local deletion. Its retry must retain the peer.
    b.remove_from_editor(&key, None).unwrap();
    assert_eq!(b.chat(&key), Some(&peer), "delete retry before delivery");
    assert_eq!(b.drain_changes().upsert.len(), 1);
    assert!(!b.pending());
    a.delete_chat(&key).unwrap();
    settle(&mut a, &host).await;
    let prior = b.poll(&viewer).await.unwrap().previous.remove(&key);
    assert!(prior.is_some());
    b.publish_editor(peer.clone(), prior, true).unwrap();
    b.publish_editor(peer, None, true).unwrap();
    assert!(b.chat(&key).is_none());
    assert!(!b.pending());
    let correction = b.drain_changes();
    assert_eq!(correction.remove, std::slice::from_ref(&key));
    assert!(correction.upsert.is_empty());
    let prior = correction.previous.into_values().next();
    let mut edited = base;
    edited["title"] = "Rescue this edit".into();
    edited["titleStatus"] = "generated".into();
    b.publish_editor(edited.clone(), prior, false).unwrap();
    b.publish_editor(edited, None, false).unwrap();
    assert!(b.chat(&key).is_none());
    let restored = b.chats().next().unwrap();
    assert_eq!(restored["title"], "Rescue this edit (conflict copy)");
    assert_ne!(restored["id"], key);
    settle(&mut b, &viewer).await;
    settle(&mut a, &host).await;
    assert!(a.chat(&key).is_none());
    assert_eq!(a.chats().count(), 1);
}

#[tokio::test]
async fn old_job_completion_does_not_amputate_a_host_successor() {
    let server = Fixture::start();
    let (host, mut a) = device(&server).await;
    let (viewer, mut b) = device(&server).await;
    let mut short = chat("Background work");
    short["settings"]["provider"] = "claude".into();
    let key = short["id"].as_str().unwrap().to_owned();
    let older = id();
    let reply = json!({"id":older,"role":"assistant","runId":id(),"status":"complete",
        "createdAt":short["createdAt"],"settings":short["settings"],
        "blocks":[{"type":"markdown","text":"Waiting."}]});
    short["messages"]
        .as_array_mut()
        .unwrap()
        .push(reply.clone());
    let mut long = short.clone();
    let prompt = long["messages"][0].clone();
    long["messages"]
        .as_array_mut()
        .unwrap()
        .extend([prompt, reply]);
    long["messages"][2]["id"] = id().into();
    long["messages"][3]["id"] = id().into();
    long["messages"][3]["runId"] = id().into();
    long["messages"][3]["tookOver"] = older.into();
    long["messages"][3]["blocks"][0]["text"] = "Received.".into();
    a.put_chat(long.clone()).unwrap();
    settle(&mut a, &host).await;
    settle(&mut b, &viewer).await;
    let mut running = short.clone();
    running["messages"][1]["status"] = "running".into();
    b.put_stream(running, false).unwrap();
    assert_eq!(b.drain_changes().upsert[0].as_ref(), &long);
    b.publish_chat(short.clone()).unwrap();
    assert_eq!(b.drain_changes().upsert[0].as_ref(), &long);
    assert!(!b.pending_chat(&key));
    settle(&mut b, &viewer).await;
    settle(&mut a, &host).await;
    assert_eq!(a.chat(&key).unwrap(), &long);
    // An intentional rewind with a newer history revision still shortens it.
    short["historyRevision"] = 1.into();
    b.publish_chat(short.clone()).unwrap();
    assert!(b.pending_chat(&key));
    settle(&mut b, &viewer).await;
    settle(&mut a, &host).await;
    assert_eq!(a.chat(&key).unwrap(), &short);
}

#[tokio::test]
async fn optional_metadata_omitted_by_an_older_writer_survives_without_sync_loops() {
    for legacy in [false, true] {
        let mut server = Fixture::start();
        let (host, mut a) = device(&server).await;
        let (viewer, mut b) = device(&server).await;
        if legacy {
            server.command("legacy");
        }
        let mut meta = a.meta().clone();
        let env = id();
        let at = "2026-10-10T10:00:00.000Z";
        meta["appSessions"] = json!([{"id":id(), "environmentId":env, "startedAt":at}]);
        meta["folderIcons"] =
            json!([{"environmentId":env, "path":"/project", "icon":"code", "chosenAt":at}]);
        a.set_meta(meta.clone()).unwrap();
        settle(&mut a, &host).await;
        settle(&mut b, &viewer).await;
        for field in ["appSessions", "folderIcons"] {
            assert_eq!(b.meta()[field], meta[field]);
        }
        // A client predating these lists saves an unrelated instruction.
        let mut old = b.meta().clone();
        old.as_object_mut().unwrap().remove("appSessions");
        old.as_object_mut().unwrap().remove("folderIcons");
        old["claudeInstructions"] = "A legacy edit".into();
        b.set_meta(old.clone()).unwrap();
        settle(&mut b, &viewer).await;
        server.command("reset");
        let observed = settle(&mut a, &host).await.meta.unwrap();
        assert_eq!(observed["claudeInstructions"], old["claudeInstructions"]);
        for field in ["appSessions", "folderIcons"] {
            assert_eq!(
                observed[field], meta[field],
                "omitted {field} legacy={legacy}"
            );
            assert_eq!(a.meta()[field], meta[field]);
        }
        assert!(!a.pending());
        let counts = server.command("counts");
        assert!(counts.get("PUT /v1/state").is_none());
        if legacy {
            assert!(counts.get("POST /v1/state/patch").is_none());
        } else {
            assert_eq!(
                counts["POST /v1/state/patch"], 1,
                "an incremental writer repairs the omission"
            );
        }
        server.command("reset");
        assert!(a.poll(&host).await.unwrap().meta.is_none());
        assert_eq!(
            server.command("counts"),
            json!({"GET /v1/state/revision":1})
        );
        // A modern writer sends explicit empty lists, which must clear them.
        settle(&mut b, &viewer).await;
        if !legacy {
            assert_eq!(b.meta()["folderIcons"], meta["folderIcons"]);
        }
        old["appSessions"] = json!([]);
        old["folderIcons"] = json!([]);
        old["claudeInstructions"] = "An explicit clear".into();
        b.set_meta(old).unwrap();
        settle(&mut b, &viewer).await;
        settle(&mut a, &host).await;
        assert_eq!(a.meta()["appSessions"], json!([]));
        assert_eq!(a.meta()["folderIcons"], json!([]));
        assert!(!a.pending());
    }
}

#[tokio::test]
async fn legacy_route_round_trip_is_conditional_and_leaves_idle_polls_small() {
    let mut server = Fixture::start();
    let (a, mut first) = device(&server).await;
    let (b, mut second) = device(&server).await;
    server.command("legacy");
    let value = chat("legacy");
    first.put_chat(value.clone()).unwrap();
    first.poll(&a).await.unwrap();
    second.poll(&b).await.unwrap();
    assert_eq!(second.chats().next(), Some(&value));
    let counts = server.command("counts");
    assert_eq!(counts["PUT /v1/state"], 1);
    assert_eq!(counts["GET /v1/state"], 2);
    server.command("reset");
    first.poll(&a).await.unwrap();
    second.poll(&b).await.unwrap();
    assert_eq!(
        server.command("counts"),
        json!({"GET /v1/state/revision":2})
    );
}
