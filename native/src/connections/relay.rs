//! Workspace sync, at the end of the page (`.fleet-relay`): whether the relay joins this computer with
//! the user's others, how the last sync went, and setting it up or leaving it.
use super::{
    marks::{dot_in_line, hint, titled, told, warning},
    page::{ConnectionsPage, Frame},
};
use crate::{
    format::{self, Look},
    look::{HasLook, Tokens},
    model::{HasModel, Link, fleet},
    ui::{Button, Kind, TextStyles, connection_badge, disclosure, hairline, icon, measured},
};
use gpui_kit::{
    AnyElement, AsyncApp, Context, Div, IntoElement, ParentElement, Role, SharedString, Styled,
    div, prelude::*, px,
};
use serde::Deserialize;
use serde_json::{Value, json};

/// What the sync says of settings that were changed on both sides (`FLEET_CONFLICT` in the core).
const CONFLICT: &str = "changed on both devices";

/// What its buttons say, which its columns are as wide as.
const SET_UP: &str = "Set up sync";
const TAKE: &str = "Back up local data & use relay settings";
const LEAVE: &str = "Disconnect relay";

/// How the last sync went (`syncStatus` in src/routes/+page.svelte).
fn synced(link: &Link) -> SharedString {
    match (link.left, link.synced_at) {
        _ if !link.is_paired() => "".into(),
        (0, Some(at)) => format!("Synced {}", format::time(at, Look::Time2Seconds)).into(),
        (0, None) => "".into(),
        (1, _) => "Syncing, 1 chat left".into(),
        (left, _) => format!("Syncing, {} chats left", format::count(left as i64)).into(),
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

// The section is a grid of four columns, or of two in a narrow window, the first two as wide as the
// widest of what stands in them. What fills a whole row of it ends the row before, and what comes
// after begins another.

fn row() -> Div {
    div().flex().items_center().gap(px(20.))
}

/// `cell`, as wide as what needs `room` in its column too.
fn as_wide(cell: Div, room: Div) -> Div {
    let unseen = room.h(px(0.)).overflow_hidden();
    div()
        .flex()
        .flex_col()
        .flex_none()
        .child(cell)
        .child(unseen)
}

/// What a button takes that says `label`, after an icon or alone.
fn room_of(label: &'static str, icon: bool, look: &Tokens) -> Div {
    div()
        .flex()
        .gap(px(7.))
        .px(px(13.) + hairline(look))
        .text_size(look.text_base)
        .weight(500.)
        .whitespace_nowrap()
        .children(icon.then(|| div().flex_none().size(look.control_px(14.))))
        .child(label)
}

/// What Disconnect relay takes, an action within text.
fn room_to_leave(look: &Tokens) -> Div {
    let room = div().px(px(2.)).sized(look.text_sm, look).weight(500.);
    room.whitespace_nowrap().child(LEAVE)
}

const TITLE: &str = "Workspace sync";

fn title(look: &Tokens) -> Div {
    title_of(titled(TITLE, 2), look)
}

fn title_of(words: impl IntoElement, look: &Tokens) -> Div {
    let words = div()
        .text_size(look.text_md)
        .leading(look.leading_tight)
        .weight(600.)
        .letter_spacing(look.tracking_tight, look)
        .child(words);
    div()
        .flex()
        .items_center()
        .gap(px(9.))
        .child(icon("server", 18.).color(look.text_muted))
        .child(words)
}

/// What can be done about the relay, each where it can be.
struct Actions {
    /// Takes the relay's settings where both sides changed theirs.
    take: Option<Button>,
    set_up: Option<Button>,
    leave: Option<Button>,
    /// Its settings, while it answers.
    settings: Option<AnyElement>,
}

impl Actions {
    /// The rows they make below what the section says. In a narrow window its second column has how
    /// the relay `stands`, and is at least as wide.
    fn rows(self, stands: Option<Div>, look: &Tokens) -> Vec<Div> {
        // The column that takes what room is left has it in its middle.
        let middle = |leave: Button| div().flex_1().flex().child(leave.wide());
        let set_up = self.set_up.map(|button| button.wide());
        match (self.take, self.settings) {
            (Some(take), _) if stands.is_some() => vec![
                row()
                    .child(div().flex().flex_1().child(take.wide()))
                    .children(set_up),
                row()
                    .children(self.leave.map(middle))
                    .child(as_wide(div(), room_of(SET_UP, true, look))),
            ],
            (Some(take), _) => vec![
                row()
                    .child(take)
                    .children(set_up.map(|button| div().flex_none().child(button)))
                    .children(self.leave.map(middle))
                    // Its last column is empty.
                    .child(div()),
            ],
            (None, Some(settings)) => vec![div().child(settings)],
            (None, None) => {
                let set_up = set_up.map(|button| match stands {
                    Some(_) => div().flex_1().child(button),
                    // Only as wide as the title: assistive technology hears of that once.
                    None => as_wide(div().flex().child(button), title_of(TITLE, look)),
                });
                let empty = stands.filter(|_| self.leave.is_none());
                let empty = empty.map(|stands| as_wide(div(), stands));
                vec![row().children(set_up).children(self.leave).children(empty)]
            }
        }
    }
}

impl ConnectionsPage {
    fn leave_relay(&mut self, cx: &mut Context<Self>) {
        let link = cx.model().link.clone();
        let left = link.update(cx, |link, cx| link.disconnect(cx));
        let (page, mut app) = (cx.weak_entity(), cx.to_async());
        self.act(
            async move {
                left.await?;
                // The settings of the next one begin closed.
                let _ = page.update(&mut app, |page, _| page.sync_open = false);
                Ok(())
            },
            cx,
        );
    }

    fn relay_actions(&self, cx: &Context<Self>) -> Actions {
        let link = cx.model().link.read(cx);
        let (paired, error) = (link.is_paired(), &link.error);
        let leaves = |id: &'static str| {
            Button::new(id, LEAVE)
                .kind(Kind::Text)
                .disabled(self.busy)
                .on_click(cx.listener(|page, _, _, cx| page.leave_relay(cx)))
        };
        let conflicts = error.as_ref().is_some_and(|error| error.contains(CONFLICT));
        let answers = paired && error.is_none();
        Actions {
            take: conflicts.then(|| {
                Button::new("take-relay-settings", TAKE)
                    .disabled(self.busy)
                    .on_click(cx.listener(|page, _, _, cx| {
                        let mut app = cx.to_async();
                        page.act(async move { take_settings(&mut app).await }, cx);
                    }))
            }),
            set_up: (!answers).then(|| {
                Button::new("set-up-sync", SET_UP)
                    .leading(icon("link", 14.))
                    .disabled(self.busy)
                    .on_click(cx.listener(|page, _, window, cx| page.open_pairing(window, cx)))
            }),
            // One that does not answer is left from here; it was paired, or is being found again.
            leave: error.is_some().then(|| leaves("leave-unheard")),
            settings: answers.then(|| self.sync_settings(leaves("leave"), cx)),
        }
    }

    pub(super) fn relay(&self, frame: &Frame, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let link = cx.model().link.read(cx);
        let (paired, error) = (link.is_paired(), link.error.clone());
        let state = match (&error, paired) {
            (Some(_), _) => "Reconnecting",
            (None, true) => "Paired",
            (None, false) => "Local only",
        };
        let notice = link.notice.clone().filter(|_| paired);
        let mut actions = self.relay_actions(cx);
        // A row of its own takes none of its height while there is nothing to say.
        let says = match synced(link) {
            says if says.is_empty() => div(),
            says => hint(says, cx).min_w(px(0.)),
        };

        let badge = connection_badge(state, paired && error.is_none(), cx);
        let badge = told(div().child(badge), "relay-state", Role::Status, state);
        let badge = dot_in_line(7., measured("relay-state", badge), &look);
        let badge = match (&actions.take, &actions.leave) {
            (Some(_), _) => as_wide(badge, room_of(SET_UP, true, &look)),
            (_, Some(_)) => as_wide(badge, room_to_leave(&look)),
            _ => badge.flex_none(),
        };
        let opens = actions.settings.is_some() && self.sync_open;
        let breaks = error.is_some() || notice.is_some() || frame.narrow || opens;
        let (first, says) = if frame.narrow {
            (row().child(title(&look).flex_1()).child(badge), Some(says))
        } else {
            let title = match (&actions.take, &error) {
                (Some(_), _) => as_wide(title(&look), room_of(TAKE, false, &look)),
                (_, Some(_)) => as_wide(title(&look), room_of(SET_UP, true, &look)),
                _ => title(&look).flex_none(),
            };
            let first = row().child(title).child(badge).child(says.flex_1());
            let (settings, set_up) = match breaks {
                true => (None, None),
                false => (actions.settings.take(), actions.set_up.take()),
            };
            let first = first
                .children(settings.map(|settings| div().flex_none().child(settings)))
                .children(set_up);
            (first, None)
        };
        let below = if breaks {
            let stands = frame.narrow.then(|| {
                let badge = connection_badge(state, paired && error.is_none(), cx);
                dot_in_line(7., badge, &look)
            });
            actions.rows(stands, &look)
        } else {
            Vec::new()
        };
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .mt(px(32.))
            .px(px(18.))
            .py(px(16.))
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_xl)
            .bg(look.surface_1)
            .child(first)
            .children(says)
            .children(error.map(|error| warning(error, cx)))
            .children(notice.map(|notice| hint(notice, cx)))
            .children(below)
            .into_any_element()
    }

    /// What can be done with a relay that answers: leave it.
    fn sync_settings(&self, leave: Button, cx: &Context<Self>) -> AnyElement {
        let toggle = cx.processor(|page: &mut Self, open, _, cx| {
            page.sync_open = open;
            cx.notify();
        });
        let settings = disclosure("sync-settings", "Sync settings", self.sync_open);
        // Open, it has a row of the section to itself, all of which closes it.
        let (settings, whole) = match self.sync_open {
            true => (settings, true),
            false => (settings.fits(), false),
        };
        settings
            .heading(move |heading, cx| {
                let look = cx.look();
                let color = match heading.hovered {
                    true => look.text,
                    false => look.text_muted,
                };
                div()
                    .flex()
                    .when(whole, |this| this.w_full())
                    .sized(look.text_sm, &look)
                    .weight(500.)
                    .text_color(color)
                    .child(heading.triangle(look.text_sm, color, &look))
                    .child("Sync settings")
            })
            .content(move |_, _| div().flex().mt(px(12.)).child(leave))
            .on_change(toggle)
            .into_any_element()
    }
}
