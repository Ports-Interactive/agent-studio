//! End a dedicated test subprocess during a real save. No error propagation,
//! destructor cleanup or return from save. Verify by opening from another
//! process with a new Held, then writing a third generation over the remnants.
use crate::{parts::Ahead, sent::Sent, sync_state as sync, workspace_file as local};
use serde_json::{json, value::to_raw_value, Value};
use std::{
    cell::Cell,
    env, fs,
    path::Path,
    process::{self, Command},
};
use uuid::Uuid;

const TEST: &str = "STUDIO_STORAGE_CUT";
const CUT: i32 = 73;
const A: &str = "a0000000-0000-4000-8000-000000000000";
const B: &str = "b0000000-0000-4000-8000-000000000000";
const C: &str = "c0000000-0000-4000-8000-000000000000";
const D: &str = "d0000000-0000-4000-8000-000000000000";

thread_local! {
    static LEFT: Cell<Option<usize>> = const { Cell::new(None) };
}

pub(crate) fn boundary() {
    LEFT.with(|steps| {
        if let Some(left) = steps.get() {
            if left == 0 {
                process::exit(CUT);
            }
            steps.set(Some(left - 1));
        }
    });
}

fn chat(id: &str, text: &str) -> Value {
    json!({"id":id,"title":text,"messages":[{"id":id,"role":"assistant",
        "blocks":[{"type":"markdown","text":text},{"type":"reasoning","text":"kept"}]}]})
}

fn workspace(revision: u32) -> Value {
    let messages = match revision {
        1 => vec![chat(A, "before"), chat(B, "same"), chat(C, "deleted")],
        2 => vec![chat(D, "new"), chat(B, "same"), chat(A, "after")],
        3 => vec![chat(A, "subsequent"), chat(D, "another")],
        _ => unreachable!(),
    };
    json!({"version":3,"preferences":{"revision":revision},"conversations":messages})
}

fn checkpoint(base: Value) -> Value {
    json!({"url":"https://relay.invalid","instanceId":"isolated","base":base})
}

fn complete(root: &Path, remote: bool, revision: u32) {
    let data = workspace(revision);
    if remote {
        let request = Sent::Plain(json!({"value":checkpoint(data)}));
        sync::save(root, request, &mut Default::default()).unwrap();
    } else {
        local::save_whole(root, &mut Default::default(), data).unwrap();
    }
}

fn reopen(root: &Path, remote: bool) -> Value {
    if remote {
        let mut held = sync::Held::default();
        sync::open(root, &mut held).unwrap().unwrap();
        sync::read_whole(root, &held).unwrap().unwrap()["base"].take()
    } else {
        let mut held = local::Held::default();
        local::open(root, &mut held).unwrap().unwrap();
        local::read_whole(root, &mut held).unwrap().unwrap()
    }
}

#[test]
fn isolated_writer() {
    let Some(raw) = env::var_os(TEST) else { return };
    let (id, remote, cut): (String, bool, usize) =
        serde_json::from_str(raw.to_str().unwrap()).unwrap();
    let id = Uuid::parse_str(&id).unwrap();
    let temp = env::temp_dir().canonicalize().unwrap();
    let dir = env::current_dir().unwrap().canonicalize().unwrap();
    assert!(dir.starts_with(temp));
    // Only an empty directory just made for this child may be written.
    let root = dir.join(id.to_string());
    fs::create_dir(&root).unwrap();
    complete(&root, remote, 1);
    let mut index = workspace(2);
    let conversations = index
        .as_object_mut()
        .unwrap()
        .remove("conversations")
        .unwrap();
    let order = Vec::from([D.to_owned(), B.to_owned(), A.to_owned()]);
    let mut local = local::Held::default();
    let mut sync = sync::Held::default();
    let staged = if remote {
        &mut sync.staged
    } else {
        &mut local.staged
    };
    LEFT.set(Some(cut));
    for row in [0, 2] {
        staged
            .add(Ahead {
                save: "change".into(),
                upsert: vec![to_raw_value(&conversations[row]).unwrap()],
            })
            .unwrap();
        boundary();
    }
    if remote {
        let body = json!({"value": checkpoint(index),"order":order,"staged":"change"});
        sync::save(&root, Sent::Plain(body), &mut sync).unwrap();
    } else {
        local::save_patch(&root, &mut local, index, vec![], &order, Some("change")).unwrap();
    }
    boundary();
    LEFT.set(None);
}

fn assert_durable(remote: bool) {
    let mut before = 0;
    let mut after = 0;
    for cut in 0usize.. {
        let place = tempfile::tempdir().unwrap();
        let id = Uuid::new_v4().to_string();
        let result = Command::new(env::current_exe().unwrap())
            .args(["--exact", "interruption::isolated_writer", "--nocapture"])
            .env(TEST, json!([id, remote, cut]).to_string())
            .current_dir(place.path())
            .output()
            .unwrap();
        let ended = match result.status.code() {
            Some(CUT) => true,
            Some(0) => false,
            _ => panic!(
                "Writer failed at {cut}: {}",
                String::from_utf8_lossy(&result.stderr)
            ),
        };
        let root = place.path().join(id);
        let data = reopen(&root, remote);
        if data == workspace(1) {
            assert!(
                ended && after == 0,
                "rollback after replacement at step {cut}"
            );
            before += 1;
        } else {
            assert_eq!(data, workspace(2), "torn generation at step {cut}");
            after += usize::from(ended);
        }
        let directory = root.join(if remote { "sync-chats" } else { "chats" });
        assert_eq!(
            fs::read_dir(directory).unwrap().count(),
            3,
            "stale file after reopening"
        );
        complete(&root, remote, 3);
        assert_eq!(reopen(&root, remote), workspace(3));
        if !ended {
            break;
        }
    }
    // Two stages, two new files, ready to fill, manifest created, written
    // and flushed, then the two removed files and the return from save.
    assert_eq!((before, after), (8, 3));
}

#[test]
fn workspace_survives_abrupt_exit_at_every_save_boundary() {
    assert_durable(false);
}

#[test]
fn checkpoint_survives_abrupt_exit_at_every_save_boundary() {
    assert_durable(true);
}
