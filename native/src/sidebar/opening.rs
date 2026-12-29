//! What a start of the app does to the lists (src/routes/+page.svelte as it opens): Active begins
//! empty, so every chat but those at work, cut off, or that go on by themselves, moves to History, where the
//! chats used until the next start are listed under this one. It happens once, as the app starts: a
//! window built again finds its chats as they were.
use super::sessions;
use crate::{
    format::{self, Millis},
    model::{HasModel, Location, Row, Told, limits, settings::AppSession},
};
use futures::channel::oneshot;
use gpui_kit::{App, AppContext as _, SharedString};
use serde_json::json;
use std::collections::HashSet;

/// Makes the lists ready for this start once the chats were read, and says once they are saved so.
/// Called once, as the app starts, before they are.
pub fn begin(cx: &mut App) -> oneshot::Receiver<()> {
    let session = agent_studio_core::session::started();
    let (says, saved) = oneshot::channel();
    let mut waiting = Some((SharedString::from(session.id.clone()), says));
    let started_at = session.started_at as Millis;
    let workspace = cx.model().workspace.clone();
    cx.subscribe(&workspace, move |workspace, told, cx| {
        if *told != Told::Opened {
            return;
        }
        tell_lost(workspace.read(cx).lost, cx);
        let Some((id, says)) = waiting.take() else {
            return;
        };
        start(id, started_at, cx);
        let kept = workspace.read(cx).saved();
        cx.background_spawn(async move {
            kept.await;
            let _ = says.send(());
        })
        .detach();
    })
    .detach();
    saved
}

/// Says how many of the saved chats could not be read.
fn tell_lost(lost: usize, cx: &mut App) {
    let says: SharedString = match lost {
        0 => return,
        1 => "One saved chat could not be read.".into(),
        _ => format!("{lost} saved chats could not be read.").into(),
    };
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.tell(says, cx));
}

/// Whether a start leaves the chat in Active: only its user puts away one that replies now, that waits to
/// go on by itself after a usage limit, or that the stop before this start cut off, which waits for them. A
/// comparison is one row, which stays with all its runs where one of them does.
fn stays(row: &Row, replies_here: bool) -> bool {
    let waits = row.cut_off().is_some() || limits::goes_on(row);
    (row.running().is_some() && replies_here) || waits
}

pub(super) fn start(id: SharedString, started_at: Millis, cx: &mut App) {
    let workspace = cx.model().workspace.clone();
    workspace.update(cx, |workspace, cx| {
        let here = workspace.installation().cloned();
        // No one sits at a server, whose chats stay where everyone left them.
        let server = here.as_ref().and_then(|here| here.server) == Some(true);
        let fleet = workspace.settings().fleet.clone();
        let mut put_away: Vec<SharedString> = Vec::new();
        let mut placed: Vec<(SharedString, Location)> = Vec::new();
        let stays = |row: &Row| {
            let replies_here = workspace.runs_here(row.settings.connection_id.as_deref());
            !row.archived && stays(row, replies_here)
        };
        let comparisons = workspace.settings().comparisons.iter();
        let compared: HashSet<SharedString> = comparisons
            .map(|own| own.runs.iter().map(|run| &run.conversation_id))
            .filter(|runs| {
                runs.clone()
                    .any(|run| workspace.row(run).is_some_and(stays))
            })
            .flatten()
            .cloned()
            .collect();
        for row in workspace.rows() {
            if !server && !row.archived && !stays(row) && !compared.contains(&row.id) {
                put_away.push(row.id.clone());
            }
            // An old chat keeps the computer it was made on once the workspace is synced.
            if row.location.is_none()
                && let Some(location) = row.listed_at(&fleet, here.as_ref())
            {
                placed.push((row.id.clone(), location));
            }
        }
        let used: Vec<Millis> = workspace.rows().filter_map(sessions::last_used).collect();
        // Moving a chat this way leaves the time of its last use as it was.
        for chat in put_away {
            workspace.change_chat(
                &chat,
                |raw| {
                    raw.insert("archived".into(), true.into());
                },
                cx,
            );
        }
        for (chat, location) in placed {
            workspace.change_chat(
                &chat,
                |raw| {
                    raw.insert("location".into(), json!(location));
                },
                cx,
            );
        }
        let Some(here) = here.filter(|_| !server) else {
            return;
        };
        let session = AppSession {
            id,
            environment_id: here.id,
            started_at: format::iso(started_at).into(),
        };
        workspace.change_settings(|raw| sessions::record(raw, &session, used.into_iter()), cx);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Model;
    use gpui_kit::TestAppContext;
    use serde_json::{Value, json};

    fn chat(id: &str, more: Value) -> Value {
        let mut chat = json!({
            "id": id, "title": id, "updatedAt": "2026-12-21T10:00:00.000Z",
            "createdAt": "2026-12-21T09:00:00.000Z", "settings": { "provider": "claude" },
            "messages": [{ "id": format!("m-{id}"), "role": "user",
                "createdAt": "2026-12-21T10:00:00.000Z" }],
        });
        let more = more.as_object().cloned().unwrap();
        chat.as_object_mut().unwrap().extend(more);
        chat
    }

    fn workspace(server: bool) -> Value {
        let reply = |status: &str, more: Value| {
            let mut reply = json!({ "id": "r", "role": "assistant", "status": status,
                "runId": "run", "createdAt": "2026-12-21T10:00:00.000Z" });
            let more = more.as_object().cloned().unwrap();
            reply.as_object_mut().unwrap().extend(more);
            json!({ "messages": [reply] })
        };
        let limit = json!({ "usageLimit": { "revision": 1, "text": "Limit." },
            "autoContinue": { "changedAt": "2026-12-21T10:00:00.000Z" } });
        json!({
            "installation": { "id": "win", "computerId": "pc", "name": "Desktop",
                "platform": "windows", "server": server },
            "fleet": {
                "computers": [{ "id": "pc", "name": "Desktop" }],
                "environments": [{ "id": "win", "computerId": "pc", "name": "Windows",
                    "platform": "windows" }],
                "accounts": [], "connections": [],
            },
            "conversations": [
                chat("done", json!({})),
                chat("running", reply("running", json!({}))),
                chat("limited", reply("error", limit)),
                chat("away", json!({ "archived": true })),
            ],
        })
    }

    fn active(cx: &mut TestAppContext) -> Vec<String> {
        cx.update(|cx| {
            let workspace = cx.model().workspace.clone();
            let workspace = workspace.read(cx);
            let active = workspace.rows().filter(|row| !row.archived);
            active.map(|row| row.id.to_string()).collect()
        })
    }

    #[gpui_kit::test]
    fn a_start_begins_with_an_empty_active_list(cx: &mut TestAppContext) {
        let now = format::parse("2026-12-22T15:00:00Z").unwrap();
        cx.update(|cx| {
            Model::stage(workspace(false), now, cx);
            start("session".into(), now, cx);
        });
        assert_eq!(active(cx), ["running", "limited"]);
        cx.update(|cx| {
            let workspace = cx.model().workspace.clone();
            let workspace = workspace.read(cx);
            let done = workspace.row("done").unwrap();
            // Its last use stays as it was, and it has a place among the computers now.
            assert_eq!(done.updated_at, "2026-12-21T10:00:00.000Z");
            assert_eq!(done.location.as_ref().unwrap().environment_id, "win");
            let session = &workspace.settings().app_sessions[0];
            assert_eq!(session.id, "session");
            assert_eq!(session.environment_id, "win");
            assert_eq!(session.started_at, "2026-12-22T15:00:00.000Z");
        });
    }

    #[gpui_kit::test]
    fn a_comparison_stays_whole_where_a_stop_cut_one_of_its_runs_off(cx: &mut TestAppContext) {
        let now = format::parse("2026-12-22T15:00:00Z").unwrap();
        let mut kept = workspace(false);
        let ends = |status: &str, more: Value| {
            let mut reply = json!({ "id": "r", "role": "assistant", "status": status,
                "runId": "run", "createdAt": "2026-12-21T10:00:00.000Z" });
            let more = more.as_object().cloned().unwrap();
            reply.as_object_mut().unwrap().extend(more);
            json!({ "messages": [reply] })
        };
        let cut = json!({ "cutOff": { "at": "2026-12-21T10:05:00.000Z", "by": "computer" } });
        let more = [
            chat("first", ends("complete", json!({}))),
            chat("second", ends("cancelled", cut)),
            chat("third", ends("complete", json!({}))),
            chat("fourth", ends("complete", json!({}))),
        ];
        kept["conversations"].as_array_mut().unwrap().extend(more);
        let compares = |id: &str, runs: [&str; 2]| {
            json!({ "id": id, "createdAt": "2026-12-21T09:00:00.000Z",
                "at": "2026-12-21T09:00:00.000Z", "isolation": "worktree",
                "runs": runs.map(|run| json!({ "conversationId": run })) })
        };
        let one = compares("one", ["first", "second"]);
        kept["comparisons"] = json!([one, compares("two", ["third", "fourth"])]);
        cx.update(|cx| {
            Model::stage(kept, now, cx);
            start("session".into(), now, cx);
        });
        assert_eq!(active(cx), ["running", "limited", "first", "second"]);
    }

    #[gpui_kit::test]
    fn a_start_says_once_what_it_changed_is_saved(cx: &mut TestAppContext) {
        let now = format::parse("2026-12-22T15:00:00Z").unwrap();
        let (staged, mut ready) = cx.update(|cx| {
            let staged = Model::stage(json!({ "conversations": [] }), now, cx);
            staged.holds("change_workspace");
            (staged, begin(cx))
        });
        cx.update(|cx| {
            let held = cx.model().workspace.clone();
            held.update(cx, |held, cx| held.stage(workspace(false), cx));
        });
        cx.run_until_parked();
        assert_eq!(active(cx), ["running", "limited"]);
        assert_eq!(ready.try_recv(), Ok(None));
        staged.release("change_workspace", Ok(json!(0)));
        cx.run_until_parked();
        assert_eq!(ready.try_recv(), Ok(Some(())));
    }

    #[gpui_kit::test]
    fn chats_that_could_not_be_read_are_told_of(cx: &mut TestAppContext) {
        let says = |lost: usize, cx: &mut TestAppContext| {
            cx.update(|cx| {
                Model::stage(json!({ "conversations": [] }), 0, cx);
                tell_lost(lost, cx);
                cx.model().nav.read(cx).notice().cloned()
            })
        };
        assert_eq!(says(0, cx), None);
        assert_eq!(
            says(1, cx).as_deref(),
            Some("One saved chat could not be read.")
        );
        assert_eq!(
            says(3, cx).as_deref(),
            Some("3 saved chats could not be read.")
        );
    }

    #[gpui_kit::test]
    fn a_server_s_start_leaves_everyone_s_chats_where_they_are(cx: &mut TestAppContext) {
        let now = format::parse("2026-12-22T15:00:00Z").unwrap();
        cx.update(|cx| {
            Model::stage(workspace(true), now, cx);
            start("session".into(), now, cx);
        });
        assert_eq!(active(cx).len(), 3);
        cx.update(|cx| {
            let settings = cx.model().workspace.read(cx).settings();
            assert!(settings.app_sessions.is_empty());
        });
    }
}
