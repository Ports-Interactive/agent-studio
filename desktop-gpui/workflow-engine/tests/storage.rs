//! Exercise the native store through the same helper process and atomic writer as the app.
#[cfg(target_family = "wasm")]
fn main() {}
#[cfg(not(target_family = "wasm"))]
fn main() {
    if studio_host::run_helper() {
        return;
    }
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(platform::exercise());
}
#[cfg(not(target_family = "wasm"))]
mod platform {
    use serde_json::{Value, json};
    use std::{
        collections::BTreeMap,
        process::{Command, Stdio},
    };
    use studio_domain::{iso, new_id};
    use studio_host::{Client, Reply};
    use studio_workflow::*;
    fn call(client: &Client, command: &str, args: Value) -> Value {
        match client.request(command, args).recv().unwrap() {
            Reply::Done(r) => r.unwrap(),
            _ => panic!("unexpected event"),
        }
    }
    fn read(client: &Client, name: &str) -> Value {
        serde_json::from_str(
            call(client, "workflow_file_read", json!({"name":name}))
                .as_str()
                .unwrap(),
        )
        .unwrap()
    }
    fn write(client: &Client, name: &str, item: &Value) {
        call(
            client,
            "workflow_file_write",
            json!({"name":name,"text":item.to_string()}),
        );
    }
    fn roundtrip(client: &Client, id: &str) {
        let names = call(client, "workflow_file_names", json!({}));
        let mut files = json!({});
        for n in names.as_array().unwrap() {
            let name = n.as_str().unwrap();
            files[name] = call(client, "workflow_file_read", json!({"name":name}));
        }
        let mut child = Command::new("node")
            .args(["--experimental-strip-types", "tests/store.mjs"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        serde_json::to_writer(child.stdin.take().unwrap(), &json!({"files":files,"id":id}))
            .unwrap();
        let result = child.wait_with_output().unwrap();
        assert!(result.status.success(), "Version 1 reads GPUI history");
        let newer: Value = serde_json::from_slice(&result.stdout).unwrap();
        for (name, file) in newer.as_object().unwrap() {
            call(
                client,
                "workflow_file_write",
                json!({"name":name,"text":file}),
            );
        }
    }
    pub(super) async fn exercise() {
        let tmp = tempfile::Builder::new()
            .prefix("qa-workflow-store-")
            .tempdir_in("target")
            .unwrap();
        let cli = tmp.path().join("empty-clis");
        std::fs::create_dir(&cli).unwrap();
        let root = tmp.path().join("profile");
        let client = Client::start_with_cli_dir(&root, &cli).unwrap();
        let (host, other, id) = (new_id(), new_id(), new_id());
        let mut store = WorkflowStore::desktop(client.clone(), host.clone())
            .await
            .unwrap();
        let body = json!({"mode":"static","title":"Fixture","status":"running"});
        let events: Vec<_> = (0..=EVENTS_PER_FILE)
            .map(|i| WorkflowEvent {
                kind: "task".into(),
                at: iso(i),
                text: format!("item {i}"),
                ..Default::default()
            })
            .collect();
        assert_eq!(store.list(0).await.unwrap().revision, 0);
        assert!(
            store
                .put("../invalid", "run", None, &body, &events)
                .await
                .is_err()
        );
        assert!(matches!(
            store.put(&id, "run", None, &body, &events).await.unwrap(),
            PutResult::Written {
                seq: 1001,
                revision: 1,
                ..
            }
        ));
        assert!(matches!(
            store.put(&id, "run", None, &body, &[]).await.unwrap(),
            PutResult::Conflict(Some(_))
        ));
        let doc = format!("doc-{id}.json");
        let part = format!("events-{id}-1.json");
        let mut orphan = read(&client, &part);
        orphan
            .as_array_mut()
            .unwrap()
            .push(json!({"seq":1002,"kind":"missing","at":iso(1),"text":"never committed"}));
        write(&client, &part, &orphan);
        let mut wrong = read(&client, "index.json");
        wrong["revision"] = 0.into();
        write(&client, "index.json", &wrong);
        drop(store);
        let mut store = WorkflowStore::desktop(client.clone(), host.clone())
            .await
            .unwrap();
        assert_eq!(store.list(0).await.unwrap().revision, 1);
        let after = BTreeMap::from([(id.clone(), 999)]);
        let history = store.read(&[id.clone(), id.clone()], &after).await.unwrap();
        assert_eq!(history.docs.len(), 1);
        assert_eq!(history.events[&id].len(), 2);
        assert_eq!(history.events[&id][1].seq, 1001);
        assert!(!history.events[&id].iter().any(|e| e.kind == "missing"));
        store
            .put(&id, "run", Some(1), &body, &events[..1])
            .await
            .unwrap();
        let page = read(&client, &part);
        assert_eq!(page.as_array().unwrap().len(), 2);
        assert_eq!(page[1]["text"], "item 0");
        let lease = store.lease(&id, 60000, false).await.unwrap();
        assert!(lease.granted);
        let renewed = store.lease(&id, 60000, false).await.unwrap();
        assert_eq!(lease.revision, renewed.revision);
        assert!(store.list(renewed.revision).await.unwrap().docs.is_empty());
        drop(store);
        let mut second = WorkflowStore::desktop(client.clone(), other).await.unwrap();
        assert!(!second.lease(&id, 60000, false).await.unwrap().granted);
        assert_eq!(
            second
                .lease(&id, 60000, true)
                .await
                .unwrap()
                .lease
                .unwrap()
                .holder,
            host
        );
        drop(second);
        roundtrip(&client, &id);
        let mut store = WorkflowStore::desktop(client.clone(), host.clone())
            .await
            .unwrap();
        let restored = store.read(std::slice::from_ref(&id), &after).await.unwrap();
        assert_eq!(restored.docs[0].doc.revision, 3);
        assert_eq!(restored.docs[0].doc.body["status"], "completed");
        assert_eq!(
            restored.events[&id].last().unwrap().text,
            "From the v1 store"
        );
        assert!(store.lease(&id, 60000, true).await.unwrap().lease.is_none());
        let previous = read(&client, &doc);
        assert!(matches!(
            store.remove(&id, 2).await.unwrap(),
            PutResult::Conflict(Some(_))
        ));
        assert!(matches!(
            store.remove(&id, 3).await.unwrap(),
            PutResult::Written { seq: 1003, .. }
        ));
        assert_eq!(
            store.list(0).await.unwrap().removed,
            std::slice::from_ref(&id)
        );
        drop(store);
        write(&client, &doc, &previous);
        client.shutdown();
        let client = Client::start_with_cli_dir(&root, &cli).unwrap();
        let mut reopened = WorkflowStore::desktop(client.clone(), host).await.unwrap();
        assert!(reopened.one(&id).await.unwrap().is_none());
        assert!(matches!(
            reopened.put(&id, "run", None, &body, &[]).await.unwrap(),
            PutResult::Conflict(None)
        ));
        assert!(reopened.list(0).await.unwrap().docs.is_empty());
        let wide = new_id();
        let mut record = WorkflowDoc {
            id: wide.clone(),
            kind: "run".into(),
            revision: 1,
            updated_at: iso(1),
            body: body.clone(),
        };
        let mut payload = Value::Bool(true);
        for _ in 0..8192 {
            payload = Value::Array(vec![payload]);
        }
        record.body["output"] = payload;
        assert!(matches!(
            reopened
                .put(&wide, "run", None, &record.body, &[])
                .await
                .unwrap(),
            PutResult::Written { .. }
        ));
        drop(reopened);
        drop(record);
        let mut restored = WorkflowStore::desktop(client.clone(), new_id())
            .await
            .unwrap();
        let current = restored.one(&wide).await.unwrap().unwrap();
        let mut value = &current.body["output"];
        for _ in 0..8192 {
            value = &value[0];
        }
        assert_eq!(value, true);
        client.shutdown();
        println!(
            "Passed native workflow store, v1 interoperability, crash recovery and tombstones."
        );
    }
}
