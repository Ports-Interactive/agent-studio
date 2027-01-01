//! The chats and what is kept beside them: an interface opens the workspace and reads its chats by
//! id, a list at a time, each read alone from its own file, and asks for changes, which the app
//! applies and saves (chats.rs); the sync checkpoint of an interface that syncs itself, the images
//! of the chats, the drafts, and an export.
use super::{arguments, bytes, entries, json, Answer, Call, Entry};
use crate::{
    chat_images, chats, light_chats, panics, parts, relay_sync, reply_record, sends, sync_state,
    with_sync_state, with_workspace, workspace_file, worktrees, App,
};

pub(super) const CALLS: &[Entry] = entries![
    Reads open_workspace,
    Reads read_workspace_chats,
    Reads read_saved_chats,
    Reads unsynced_chats,
    Reads stage_workspace_changes,
    Reads change_workspace,
    Reads adopt_chats,
    Reads open_sync_state,
    Reads read_sync_state_chats,
    Reads read_checkpoint_chats,
    Reads close_sync_state,
    Reads stage_sync_state_chats,
    Reads save_sync_state,
    Reads store_chat_image,
    Reads read_chat_image,
    Reads upload_chat_images,
    Reads load_drafts,
    Reads save_drafts,
    Acts export_workspace,
];

const CANNOT_READ_WORKSPACE: &str =
    "Cannot read the saved workspace. Check your app data permissions.";

/// Opens the saved workspace for an interface to read: everything but its conversations, with the
/// id and size of each, which the interface then reads a few at a time (parts.rs). A file of an
/// earlier version, whose conversations cannot be told apart by id, comes whole, once, for the
/// interface to bring up to date; its first save lists them.
async fn open_workspace(app: App, call: Call) -> Result<Answer, String> {
    let interface = call.interface();
    json(
        panics::spawn_blocking(move || {
            with_workspace(&app, |root, held| {
                // The interface reads every chat as it is saved, the sync's saves included.
                let sync = app.state::<relay_sync::Sync>();
                sync.views
                    .lock()
                    .map_err(|_| "Sync state failed")?
                    .of(interface)
                    .opened();
                match workspace_file::open(root, held)? {
                    Some(opened) => Ok(opened),
                    None => workspace_file::read_whole(root, held).map(parts::Opened::Whole),
                }
            })
        })
        .await
        .map_err(|_| CANNOT_READ_WORKSPACE)?,
    )
}

/// Some of the conversations of the workspace an interface opened, as the bytes of their JSON
/// list. Fails with `parts::MOVED` once the workspace was saved since, so the interface opens it
/// again.
async fn read_workspace_chats(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, read: u64, ids: Vec<String>, light: Option<bool>, listed: Option<bool>);
    bytes(
        panics::spawn_blocking(move || match (light, listed) {
            // Each without the work of its replies, with the ids of the messages that held some
            // (light.rs).
            (Some(true), _) => read_light(&app, read, &ids, true),
            // And without the pages these showed, for lists alone: whoever saves what it holds
            // would save them without.
            (_, Some(true)) => read_light(&app, read, &ids, false),
            _ => with_workspace(&app, |root, held| {
                workspace_file::read_chats(root, held, read, &ids)
            }),
        })
        .await
        .map_err(|_| CANNOT_READ_WORKSPACE)?,
    )
}

/// How often a save may take a file away between finding it and reading it.
const ATTEMPTS: usize = 5;

/// Reads them outside the storage lock, so that no save waits, nor any other read, of the many an
/// interface makes at once.
fn read_light(app: &App, read: u64, ids: &[String], with_pages: bool) -> Result<Vec<u8>, String> {
    let mut attempt = 0;
    loop {
        attempt += 1;
        let (root, chats) = with_workspace(app, |root, held| {
            Ok((root.to_owned(), workspace_file::to_read(held, read, ids)?))
        })?;
        match light_chats::list(&root, &chats, ids, with_pages) {
            Err(error) if error == parts::MOVED && attempt < ATTEMPTS => {}
            read => return read,
        }
    }
}

/// These conversations whole, as they are saved now, as the bytes of a JSON list holding each or
/// `null`: one chat read alone, or a few. A window that holds its conversations light reads one so
/// to show it.
async fn read_saved_chats(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, ids: Vec<String>);
    bytes(
        panics::spawn_blocking(move || {
            with_workspace(&app, |root, held| {
                workspace_file::read_saved(root, held, &ids)
            })
        })
        .await
        .map_err(|_| CANNOT_READ_WORKSPACE)?,
    )
}

/// The conversations saved otherwise than the sync checkpoint holds them, or `null` when the files
/// cannot tell.
async fn unsynced_chats(app: App, _call: Call) -> Result<Answer, String> {
    json(
        panics::spawn_blocking(move || {
            // Compared outside the storage lock, so no save waits while the files are read.
            let listed = with_workspace(&app, |root, held| {
                Ok(workspace_file::listed(root, held)?.map(|lists| (root.to_owned(), lists)))
            })?;
            Ok(listed.map(|(root, (here, there))| {
                workspace_file::unsynced(&root, &here, &there, &Default::default())
            }))
        })
        .await
        .map_err(|_| CANNOT_READ_WORKSPACE)?,
    )
}

/// Changes of conversations, sent ahead of the `change_workspace` that asks for them.
async fn stage_workspace_changes(app: App, call: Call) -> Result<Answer, String> {
    let sent = call.sent();
    json(
        panics::spawn_blocking(move || {
            let ahead: chats::Ahead = sent.read().map_err(|_| "Invalid workspace")?;
            for change in &ahead.changes {
                workspace_file::readable(change)?;
            }
            with_workspace(&app, |_, held| {
                held.staged
                    .add(ahead.into())
                    .map_err(|()| "Invalid workspace".into())
            })
        })
        .await
        .map_err(|_| "Cannot save the workspace")?,
    )
}

/// Applies the changes an interface asks for to the chats this app saved, and saves them (chats.rs):
/// the `index`, everything else the workspace holds, the `order` of every conversation in it, and a
/// change of each conversation that changed. Changes of many conversations go ahead, a few
/// megabytes a call (`stage_workspace_changes`), and are named here with `staged`. A window sends
/// them as bytes (sent.rs): a streamed reply changes its conversation every few seconds. Answers how
/// many bytes of conversations were written. Every other interface hears what changed, as it hears
/// what the sync saved.
async fn change_workspace(app: App, call: Call) -> Result<Answer, String> {
    let interface = call.interface();
    let sent = call.sent();
    json(
        panics::spawn_blocking(move || {
            let asked: chats::Asked = sent.read().map_err(|_| "Invalid workspace")?;
            for change in &asked.changes {
                workspace_file::readable(change)?;
            }
            let sync = app.state::<relay_sync::Sync>();
            let records = app.state::<reply_record::Records>();
            let closed = chats::closed(&asked.changes);
            let changed = with_workspace(&app, |root, held| {
                chats::change(root, held, asked, Some((&sync, interface)), Some(&records))
            })?;
            worktrees::tending::saved(&app, closed);
            // A message it queued may go now, and how its chats end may have changed.
            sends::changed(&app, &changed.chats, changed.settings);
            // The interface takes what the sync saved that its change was merged with, and the
            // others what it changed.
            let told = changed.told;
            if !told.chats.is_empty() || !told.removed.is_empty() || told.meta {
                let _ = app.emit_to(interface, relay_sync::EVENT, told);
            }
            let others = changed.others;
            if !others.chats.is_empty() || !others.removed.is_empty() || others.meta {
                let _ = app.emit_except(interface, relay_sync::EVENT, others);
            }
            Ok(changed.bytes)
        })
        .await
        .map_err(|_| "Cannot save the workspace")?,
    )
}

/// The app's copies of chats the sync, the app or another interface saved, for the interface to
/// take: `whole` and `light` name them as it holds them, and `meta` asks for the settings too. It
/// builds its changes on these from then on.
async fn adopt_chats(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, whole: Vec<String>, light: Vec<String>, meta: Option<bool>);
    let interface = call.interface();
    bytes(
        panics::spawn_blocking(move || {
            relay_sync::adopt(&app, interface, &whole, &light, meta.unwrap_or(false))
        })
        .await
        .map_err(|_| CANNOT_READ_WORKSPACE)?,
    )
}

/// Opens the sync checkpoint for a window that syncs itself to read: everything but its
/// conversations, which it then reads a few at a time (parts.rs), or the whole file where it
/// cannot be taken apart, one of an earlier version.
async fn open_sync_state(app: App, _call: Call) -> Result<Answer, String> {
    json(
        panics::spawn_blocking(move || match with_sync_state(&app, sync_state::open)? {
            Some(opened) => Ok(opened),
            None => crate::read_sync_state(&app).map(parts::Opened::Whole),
        })
        .await
        .map_err(|_| "Cannot read sync checkpoint")?,
    )
}

/// Some of the conversations of the checkpoint a window opened, as the bytes of their JSON list.
async fn read_sync_state_chats(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, read: u64, ids: Vec<String>, light: Option<bool>);
    // Each without the work of its replies (light.rs).
    bytes(
        panics::spawn_blocking(move || {
            with_sync_state(&app, |root, held| match light {
                Some(true) => held.read_light(root, read, &ids),
                _ => held.read(root, read, &ids),
            })
        })
        .await
        .map_err(|_| "Cannot read sync checkpoint")?,
    )
}

/// The checkpoint's copies of these conversations, whole, as the bytes of a JSON list holding each
/// or `null`: what a sync of a window that holds its baseline light merges against.
async fn read_checkpoint_chats(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, ids: Vec<String>);
    bytes(
        panics::spawn_blocking(move || {
            with_sync_state(&app, |root, _| sync_state::read_copies(root, &ids))
        })
        .await
        .map_err(|_| "Cannot read sync checkpoint")?,
    )
}

/// The window read what it needed of the checkpoint it opened.
async fn close_sync_state(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, read: u64);
    json(
        panics::spawn_blocking(move || {
            with_sync_state(&app, |_, held| {
                held.close(read);
                Ok(())
            })
        })
        .await
        .map_err(|_| "Cannot read sync checkpoint")?,
    )
}

/// Conversations of a checkpoint write, sent ahead of the `save_sync_state` that names them.
async fn stage_sync_state_chats(app: App, call: Call) -> Result<Answer, String> {
    let sent = call.sent();
    json(
        panics::spawn_blocking(move || {
            let ahead = sent.read().map_err(|_| "Invalid sync checkpoint")?;
            with_sync_state(&app, |_, held| {
                held.staged
                    .add(ahead)
                    .map_err(|()| "Invalid sync checkpoint".into())
            })
        })
        .await
        .map_err(|_| "Cannot save sync checkpoint")?,
    )
}

/// Saves the sync checkpoint: `value` whole, or `value` without its conversations beside the
/// `upsert` of those that changed and the `order` of them all, which sync_state.rs completes
/// from those sent ahead under the name `staged` gives and from what is saved.
async fn save_sync_state(app: App, call: Call) -> Result<Answer, String> {
    let sent = call.sent();
    json(
        panics::spawn_blocking(move || {
            with_sync_state(&app, |root, held| sync_state::save(root, sent, held))
        })
        .await
        .map_err(|_| "Cannot save sync checkpoint")?,
    )
}

/// Keeps an attached image, sent as the call's bytes, in the image store.
async fn store_chat_image(app: App, call: Call) -> Result<Answer, String> {
    let sent = call.bytes()?;
    let root = chat_images::root(&app)?;
    json(
        panics::spawn_blocking(move || chat_images::store(&root, &sent))
            .await
            .map_err(|_| "Cannot keep the image")?,
    )
}

/// A kept image's bytes, from this computer or the relay, for an interface that attaches a sent
/// message's images again, as a rewind returning the message to the composer does.
async fn read_chat_image(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, hash: String);
    bytes(chat_images::ensure(&app, &hash).await)
}

/// Uploads the images of `hashes` the relay lacks from this computer, answering those it still
/// lacks because this computer does not hold them either.
async fn upload_chat_images(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, hashes: Vec<String>);
    json(chat_images::upload(&app, hashes).await)
}

// Drafts save several times a second while typing; their files are written off the window thread.
async fn load_drafts(app: App, _call: Call) -> Result<Answer, String> {
    json(crate::drafts::load_drafts(app).await)
}

async fn save_drafts(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, drafts: serde_json::Value);
    json(crate::drafts::save_drafts(app, drafts).await)
}

/// Where an export went, and how many of its images neither this computer nor the relay held.
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Export {
    path: String,
    missing_images: usize,
}

/// Writes the workspace an interface sends to a file in Downloads. A window that holds its chats
/// light (`saved`) sends them so: each is exported as it is saved.
async fn export_workspace(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, workspace: serde_json::Value, saved: Option<bool>);
    let mut workspace = workspace;
    if saved == Some(true) {
        let stored = app.clone();
        workspace = panics::spawn_blocking(move || {
            with_workspace(&stored, |root, held| {
                workspace_file::with_saved(root, held, &mut workspace)
            })
            .map(|()| workspace)
        })
        .await
        .map_err(|_| "Cannot write workspace export")??;
    }
    // An export stands on its own: its images carry their bytes. Those this computer does not hold
    // are read from the relay first.
    if let Some(conversations) = workspace.get_mut("conversations") {
        for hash in chat_images::hashes(conversations) {
            let _ = chat_images::ensure(&app, &hash).await;
        }
    }
    json(
        panics::spawn_blocking(move || {
            let root = chat_images::root(&app)?;
            let missing_images = workspace
                .get_mut("conversations")
                .map_or(0, |conversations| {
                    chat_images::inline_all(&root, conversations)
                });
            Ok(Export {
                path: write_export(&app, &workspace)?,
                missing_images,
            })
        })
        .await
        .map_err(|_| "Cannot write workspace export")?,
    )
}

fn write_export(app: &App, workspace: &serde_json::Value) -> Result<String, String> {
    if workspace["version"] != 3 {
        return Err("Invalid workspace".into());
    }
    let root = app
        .path()
        .download_dir()
        .map_err(|_| "Cannot locate Downloads")?;
    std::fs::create_dir_all(&root).map_err(|_| "Cannot create Downloads directory")?;
    let path = root.join(format!("agent-studio-{}.json", uuid::Uuid::new_v4()));
    let bytes = serde_json::to_vec_pretty(workspace).map_err(|_| "Cannot encode export")?;
    std::fs::write(&path, bytes).map_err(|_| "Cannot write workspace export")?;
    Ok(path.to_string_lossy().into_owned())
}
