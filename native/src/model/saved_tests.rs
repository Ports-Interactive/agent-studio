//! What the window makes of everything the user has saved, over a copy of the app's data made for
//! the check: `REAL_CHATS` names its folder. Nothing runs, and nothing is sent anywhere.
use super::{
    Message,
    chat::{Saved, head_of},
    read::{self, lost::Lost},
    settings::Index,
};
use serde_json::Value;
use std::{
    fs,
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

fn copy() -> PathBuf {
    let folder = std::env::var("REAL_CHATS").expect("REAL_CHATS names a copy of the app's data");
    PathBuf::from(folder)
}

#[test]
#[ignore = "reads a copy of the user's chats, which REAL_CHATS names"]
fn everything_saved_is_read() {
    let folder = copy();
    let files = fs::read_dir(folder.join("chats")).unwrap();
    let files: Vec<PathBuf> = files.map(|file| file.unwrap().path()).collect();
    let (next, messages) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let all = Mutex::new(Lost::new());
    let keep = |lost: Lost| {
        let mut all = all.lock().unwrap();
        for (what, times) in lost {
            *all.entry(what).or_default() += times;
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let text = fs::read_to_string(file).unwrap();
                    let Some(saved) = read::json::<Saved>(&text) else {
                        continue;
                    };
                    head_of(&saved.head);
                    messages.fetch_add(saved.messages.len(), Ordering::Relaxed);
                    for message in saved.messages {
                        read::json::<Message>(message.get());
                    }
                }
                keep(read::lost::taken());
            });
        }
    });
    let index = fs::read_to_string(folder.join("workspace.json")).unwrap();
    let index: Value = serde_json::from_str(&index).unwrap();
    Index::new(index["rest"].as_object().unwrap().clone());
    keep(read::lost::taken());
    let lost = all.into_inner().unwrap();
    println!("{} chats, {} messages", files.len(), messages.into_inner());
    assert!(lost.is_empty(), "left out: {lost:#?}");
}
