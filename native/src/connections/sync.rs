//! How the relay joins this computer with the user's others: setting it up or leaving it, how the last
//! sync went, and the computers, phones and browsers it reaches.
use super::{
    devices::{self, Devices, last_here},
    pair::PairDialog,
    standing::Standing,
};
use crate::{
    format::{self, Look},
    kit::{self, El, danger, el, go, icon, opt, soft},
    model::{HasModel, Link, fleet, nav::Awaited},
    settings::shows,
    usage::while_shown,
};
use gpui_kit::{App, AsyncApp, Context, IntoElement, Render, SharedString, Task, Window};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;

/// What the sync says of settings that were changed on both sides (`FLEET_CONFLICT` in the core).
const CONFLICT: &str = "changed on both devices";

/// How often the page asks again who is signed in.
const AGAIN: Duration = Duration::from_secs(60);
/// The page of Settings it stands on.
const PAGE: &str = "data";

pub struct Sync {
    busy: bool,
    error: Option<SharedString>,
    /// The phones and browsers signed in, once the relay told of them.
    devices: Option<Devices>,
    /// The page shows with the first answer.
    first: Option<Awaited>,
    _looks: Task<()>,
}

/// How the last sync went between so many computers and `others`, the phones and browsers.
fn synced(link: &Link, computers: usize, others: usize) -> String {
    let joined = match others {
        0 => kit::many(computers, "computer", "computers"),
        others => kit::many(computers + others, "device", "devices"),
    };
    match (link.is_paired(), link.left, link.synced_at) {
        (false, ..) => "Only on this computer".into(),
        (_, 0, Some(at)) => format!("{joined}, last at {}", format::time(at, Look::Time24)),
        (_, 0, None) => joined,
        (_, 1, _) => "Syncs, 1 chat left".into(),
        (_, left, _) => format!("Syncs, {} chats left", format::count(left as i64)),
    }
}

/// What the relay answers a request with.
#[derive(Deserialize)]
struct Answered {
    status: u16,
    #[serde(default)]
    body: Value,
}

/// Takes the relay's computers and accounts in place of this one's, which changed on both sides,
/// once the chats and settings here were written to a file (`resolveRelaySettings`).
async fn take_settings(cx: &mut AsyncApp) -> Result<(), String> {
    let model = cx.update(|cx| cx.model().clone());
    let (saved, exported) = model.workspace.read_with(cx, |workspace, _| {
        let mut whole = workspace.settings().raw().clone();
        let chats: Vec<Value> = workspace
            .rows()
            .map(|row| json!({ "id": row.id }))
            .collect();
        whole.insert("conversations".into(), chats.into());
        (workspace.saved(), whole)
    });
    // What changed here until now is in the files the export reads.
    saved.await;
    #[derive(Deserialize)]
    struct Export {
        path: String,
    }
    let exported = json!({ "workspace": exported, "saved": true });
    let export = model.client.call::<Export>("export_workspace", exported);
    let backup = export.await?.path;
    let asked = json!({ "method": "GET", "path": "v1/state/meta" });
    let answer = model.client.call::<Answered>("relay_request", asked);
    let answer = answer.await?;
    let theirs = answer.body["meta"]["fleet"].clone();
    if answer.status != 200 || !theirs.is_object() {
        return Err(
            "The relay did not answer with its settings. Update it, then try again.".into(),
        );
    }
    let kept = model.workspace.read_with(cx, |workspace, _| {
        workspace.keep_settings(move |raw| *fleet::registry(raw) = theirs.clone())
    });
    kept.await?;
    let polled = model.link.update(cx, |link, cx| {
        let told = format!(
            "Local workspace backed up to {backup}. Using the relay’s computer and account settings."
        );
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.tell(told, cx));
        link.poll(true, cx)
    });
    polled.await;
    Ok(())
}

impl Sync {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = cx.model().clone();
        let mut paired = model.link.read(cx).is_paired();
        cx.observe(&model.link, move |own, link, cx| {
            let was = std::mem::replace(&mut paired, link.read(cx).is_paired());
            // As its page shows again it looks by itself.
            if paired != was && shows(PAGE, cx) {
                own.look(cx);
            }
            cx.notify();
        })
        .detach();
        cx.observe(&model.accounts, |_, _, cx| cx.notify()).detach();
        let looks = while_shown(|cx| shows(PAGE, cx), AGAIN, Self::look, window, cx);
        let mut own = Self {
            busy: false,
            error: None,
            devices: None,
            first: Some(model.nav.update(cx, |nav, _| nav.awaits_first())),
            _looks: looks,
        };
        own.look(cx);
        own
    }

    /// Asks the relay who is signed in. Until it answers, or where it knows nothing of them, only the
    /// computers show.
    fn look(&mut self, cx: &mut Context<Self>) {
        let (nav, first) = (cx.model().nav.clone(), self.first.take());
        let shows = move |cx: &mut App| {
            if let Some(first) = first {
                nav.update(cx, |nav, cx| nav.arrived(first, cx));
            }
        };
        if !cx.model().link.read(cx).is_paired() {
            self.devices = None;
            return shows(cx);
        }
        let read = devices::read(&cx.model().client);
        cx.spawn(async move |own, cx| {
            if let Ok(devices) = read.await {
                let _ = own.update(cx, |own, cx| {
                    own.devices = devices;
                    cx.notify();
                });
            }
            cx.update(shows);
        })
        .detach();
    }

    /// Runs one thing asked for here at a time, and says why it failed.
    fn act(
        &mut self,
        work: impl Future<Output = Result<(), String>> + 'static,
        cx: &mut Context<Self>,
    ) {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        self.error = None;
        cx.spawn(async move |own, cx| {
            let done = work.await;
            let _ = own.update(cx, |own, cx| {
                own.busy = false;
                own.error = done.err().map(Into::into);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn leave(&mut self, cx: &mut Context<Self>) {
        let link = cx.model().link.clone();
        let left = link.update(cx, |link, cx| link.disconnect(cx));
        self.act(left, cx);
    }

    /// The button that leaves the relay, once that was asked about.
    fn leaves(&self, cx: &Context<Self>) -> El {
        let own = cx.weak_entity();
        soft("Disconnect")
            .key("leave")
            .disabled(self.busy)
            .press(move |_, window, cx| {
                let own = own.clone();
                kit::sure("Stop syncing?", "Stop syncing")
                    .danger()
                    .text("What is on this computer stays. Your other devices keep what they have.")
                    .ask(
                        move |_, cx| {
                            let _ = own.update(cx, |own, cx| own.leave(cx));
                        },
                        window,
                        cx,
                    );
            })
    }

    /// The computers the relay reaches, each with how it stands.
    fn computers(cx: &App) -> Vec<El> {
        let standing = Standing::of(cx);
        let lines = standing
            .computers()
            .into_iter()
            .filter(|view| !view.wsl)
            .map(|view| {
                let (state, _) = standing.state(&view);
                el("div.line")
                    .child(icon(standing.icon(&view), 16.))
                    .child(el("span.name").child(el("span").child(view.name.clone())))
                    .child(el("small").child(state))
            });
        lines.collect()
    }

    /// The phones and browsers signed in to it, the one last here first.
    fn others(&self, cx: &App) -> Vec<El> {
        let now = cx.now();
        let devices = self.devices.iter().flat_map(|own| &own.devices);
        let lines = devices.map(|device| {
            el("div.line")
                .child(device.icon())
                .child(el("span.name").child(el("span").child(device.name.clone())))
                .child(el("small").child(last_here(device.seen, now)))
        });
        lines.collect()
    }
}

impl Render for Sync {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let link = cx.model().link.read(cx);
        let (paired, error) = (link.is_paired(), link.error.clone());
        let notice = link.notice.clone().filter(|_| paired);
        let mut all = Self::computers(cx);
        let others = self.others(cx);
        let counts = (all.len(), others.len());
        all.extend(others);
        let stands = match (&error, paired) {
            (Some(_), _) => "Looks for the relay again".to_owned(),
            _ => synced(link, counts.0, counts.1),
        };
        let conflicts = error.as_ref().is_some_and(|error| error.contains(CONFLICT));
        let sets_up = || {
            go("Set up")
                .key("set-up-sync")
                .disabled(self.busy)
                .press(|_, window, cx| {
                    PairDialog::open(window, cx);
                })
        };
        // One that does not answer is left from here too; it was paired, or is being found again.
        let does: Vec<El> = match (paired, error.is_some()) {
            (true, false) => vec![self.leaves(cx)],
            (_, true) => vec![self.leaves(cx), sets_up()],
            (false, false) => vec![sets_up()],
        };
        let take = conflicts.then(|| {
            let own = cx.weak_entity();
            let take = soft("Use the relay’s settings, and keep a copy of these")
                .key("take-relay-settings")
                .disabled(self.busy)
                .press(move |_, _, cx| {
                    let _ = own.update(cx, |own, cx| {
                        let mut app = cx.to_async();
                        own.act(async move { take_settings(&mut app).await }, cx);
                    });
                });
            el("div.acts").child(take)
        });
        let does = match does.len() {
            1 => does.into_iter().map(Into::into).collect(),
            _ => vec![el("span.acts").children(does).into()],
        };
        el("div.sections")
            .key("sync")
            .child(opt("Sync", Some(stands.into()), does))
            .children(error.map(danger))
            .children(take)
            .children(self.error.clone().map(danger))
            .children(notice.map(|notice| el("p.none").child(notice)))
            .children(paired.then_some(all).into_iter().flatten())
    }
}
