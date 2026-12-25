//! How the relay joins this computer with the user's others: setting it up or leaving it, how the last
//! sync went, and the computers it reaches.
use super::{pair::PairDialog, standing::Standing};
use crate::{
    format::{self, Look},
    kit::{self, El, danger, el, go, icon, opt, soft},
    model::{HasModel, Link, fleet},
};
use gpui_kit::{App, AsyncApp, Context, IntoElement, Render, SharedString, Window};
use serde::Deserialize;
use serde_json::{Value, json};

/// What the sync says of settings that were changed on both sides (`FLEET_CONFLICT` in the core).
const CONFLICT: &str = "changed on both devices";

pub struct Sync {
    busy: bool,
    error: Option<SharedString>,
}

/// How the last sync went.
fn synced(link: &Link, computers: usize) -> String {
    let joined = kit::many(computers, "computer", "computers");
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
    pub fn new(cx: &mut Context<Self>) -> Self {
        let model = cx.model().clone();
        cx.observe(&model.link, |_, _, cx| cx.notify()).detach();
        cx.observe(&model.accounts, |_, _, cx| cx.notify()).detach();
        Self {
            busy: false,
            error: None,
        }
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
}

impl Render for Sync {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let link = cx.model().link.read(cx);
        let (paired, error) = (link.is_paired(), link.error.clone());
        let notice = link.notice.clone().filter(|_| paired);
        let computers = Self::computers(cx);
        let stands = match (&error, paired) {
            (Some(_), _) => "Looks for the relay again".to_owned(),
            _ => synced(link, computers.len()),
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
            .children(paired.then_some(computers).into_iter().flatten())
    }
}
