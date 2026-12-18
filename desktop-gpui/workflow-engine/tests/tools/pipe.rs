//! Native peer for the paired Viewer test. The ordinary tool journey and
//! the browser both use the same synthetic CLI and real isolated host.
use super::platform::Harness;
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, IsTerminal, Write},
    path::PathBuf,
    time::Duration,
};
use studio_bridge::{Bridge, BridgeEvent as E, Command as C};
use studio_workflow::{WorkflowAction as A, WorkflowService};

fn print(value: Value) {
    let mut writer = io::stdout().lock();
    writeln!(writer, "{value}").unwrap();
    writer.flush().unwrap();
}

fn bridge_update(harness: &mut Harness, event: E) {
    match event {
        E::Ready { .. } => print(json!({"kind":"ready"})),
        E::Connection { phase, detail } => {
            print(json!({"kind":"phase","value":format!("{phase:?}"),"detail":detail}))
        }
        E::Error(message) => print(json!({"kind":"error","message":message})),
        E::Presence(items) => {
            if let Some(service) = &harness.service {
                service.send(A::Presence(items)).unwrap();
            }
        }
        E::Changes {
            changes_id,
            meta,
            upsert,
            remove,
            ..
        } => {
            if let Some(value) = meta {
                harness.store.meta_mut().apply_shared(&value).unwrap();
            }
            for row in upsert {
                if let Some(current) = harness.store.edit(&row.id) {
                    *current = row.as_ref().clone();
                } else {
                    harness.store.insert(row.as_ref().clone()).unwrap();
                }
            }
            for id in remove {
                harness.store.remove(&id).unwrap();
            }
            let bridge = harness.bridge.take().unwrap();
            harness.sync();
            if changes_id != 0 {
                bridge.send(C::SavedLocal(changes_id)).unwrap();
            }
            harness.bridge = Some(bridge);
        }
        _ => {}
    }
}
pub(super) async fn paired(
    mut harness: Harness,
    profile: PathBuf,
    local: String,
    connection: String,
    seed: String,
) {
    assert!(!io::stdin().is_terminal() && !io::stdout().is_terminal());
    let mut line = String::new();
    io::stdin().read_line(&mut line).unwrap();
    let first: Value = serde_json::from_str(&line).unwrap();
    drop(line);
    let origin = first["origin"].as_str().unwrap();
    let address = origin
        .strip_prefix("http://")
        .unwrap()
        .parse::<std::net::SocketAddr>()
        .unwrap();
    assert!(address.ip().is_loopback());
    let key = first["key"].as_str().unwrap();
    let initial = harness.store.patch().unwrap();
    harness.sync();
    let (bridge, bus) = Bridge::isolated(harness.client.clone(), local.clone(), profile);
    let signals = harness.client.events();
    harness.bridge = Some(bridge.clone());
    bridge.send(C::Seed(initial)).unwrap();
    bridge.send(C::Presence(json!({"connections":[{"connectionId":connection,"installed":true,"auth":"ready","detail":"Fixture","version":"1.2.3"}],"running":[]}))).unwrap();
    bridge
        .send(C::Pair {
            origin: origin.into(),
            key: key.into(),
        })
        .unwrap();
    drop(first);
    print(json!({"kind":"opened","environment":local,"connection":connection,"seed":seed}));
    while let Ok(event) = bus.recv().await {
        let ready = matches!(event, E::Ready { .. });
        bridge_update(&mut harness, event);
        if ready {
            break;
        }
    }
    let (service, updates) =
        WorkflowService::desktop(harness.client.clone(), local.clone(), bridge.sessions());
    harness.service = Some(service.clone());
    harness.store.mark_all();
    harness.sync();
    service.send(A::Presence(studio_domain::decode(json!([{"environmentId":local,"online":true,"seenAt":studio_domain::millis(),"running":[],"connections":[{"connectionId":connection,"installed":true,"auth":"ready","detail":"Fixture"}]}])).unwrap())).unwrap();
    let (tx, rx) = async_channel::unbounded();
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            let Ok(line) = line else {
                break;
            };
            let command: Value = serde_json::from_str(&line).unwrap();
            if command["op"] == "stop" {
                break;
            }
            assert_eq!(command["op"], "refresh");
            if tx.try_send(()).is_err() {
                return;
            }
        }
    });
    while !rx.is_closed() {
        while rx.try_recv().is_ok() {
            service.send(A::Refresh).unwrap();
        }
        while let Ok(event) = bus.try_recv() {
            bridge_update(&mut harness, event);
        }
        while let Ok((name, signal)) = signals.try_recv() {
            if name == "studio-workflow-call" {
                service.send(A::Tool(signal)).unwrap();
            }
        }
        while let Ok(update) = updates.try_recv() {
            harness.update(update);
        }
        harness.poll();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    service.send(A::Shutdown).unwrap();
    while updates.recv().await.is_ok() {}
    bridge.send(C::Shutdown).unwrap();
    while bus.recv().await.is_ok() {}
    harness.client.shutdown();
}
