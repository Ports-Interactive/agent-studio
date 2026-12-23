//! What opens beside a chat, docked and over the window, and the cards that open it, over a chat that
//! holds what each scene shows.
use super::{NOW, at};
use agent_studio_native::{
    chat::{Of, Piece, collapsed},
    look::HasLook,
    model::{HasModel, Model, Place},
    panels::{self, Beside, Panels},
    ui::{Button, measured},
    web::Phase,
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Entity, IntoElement, ParentElement, SharedString, Styled,
    Window, div, px,
};
use serde_json::{Value, json};

const ACCOUNT: &str = "00000000-0000-4000-8000-0000000000aa";
const PAGE: &str = "00000000-0000-4000-8000-000000000001";

/// A chat for each of `replies`, by their ids, the first of which the window shows.
fn stage(replies: Vec<Value>, cx: &mut App) {
    let chats: Vec<Value> = replies
        .into_iter()
        .map(|reply| {
            json!({
                "id": reply["id"], "title": reply["id"], "messages": [reply],
                "settings": { "provider": "claude", "connectionId": "own" },
            })
        })
        .collect();
    let shown = chats[0]["id"].as_str().unwrap_or_default().to_owned();
    let workspace = json!({
        "installation": { "id": "here", "computerId": "pc", "name": "Desktop",
            "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }],
            "environments": [{ "id": "here", "computerId": "pc", "name": "Windows",
                "platform": "windows" }],
            "accounts": [{ "id": ACCOUNT, "name": "Work", "provider": "claude",
                "purpose": "work" }],
            "connections": [{ "id": "own", "environmentId": "here", "accountId": ACCOUNT,
                "profile": "existing" }],
        },
        "accountColors": [{ "accountId": ACCOUNT, "color": "violet" }],
        "conversations": chats,
    });
    let staged = Model::stage(workspace, NOW, cx);
    staged.answers("save_artifact", |_| {
        Ok(json!("C:/Downloads/Release notes.html"))
    });
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.go(Place::Chat(shown.into()), cx));
    panels::begin(cx);
}

fn reply(id: &str, more: Value) -> Value {
    let mut reply = json!({
        "id": id, "role": "assistant", "status": "complete", "blocks": [],
        "createdAt": "2026-12-22T14:59:00.000Z",
    });
    let more = more.as_object().cloned().unwrap_or_default();
    reply.as_object_mut().unwrap().extend(more);
    reply
}

pub struct State {
    panels: Entity<Panels>,
    /// The sub-agents the chat's card can switch between, and the chat each is of.
    agents: &'static [(&'static str, &'static str)],
}

/// Opens what the scene `name` shows.
pub fn open(name: &str, window: &mut Window, cx: &mut App) -> State {
    let mut agents: &'static [(&str, &str)] = &[];
    match name {
        "artifact" => {
            let source = include_str!("../../samples/artifact.html");
            let page = json!({ "id": "notes", "revision": 1, "title": "Release notes",
                "language": "html", "source": source });
            stage(vec![reply("reply", json!({ "artifacts": [page] }))], cx);
            let (message, id) = ("reply".into(), "notes".into());
            panels::open(&"reply".into(), Beside::Artifact { message, id }, cx);
        }
        "visual-large" => {
            let source = include_str!("../../samples/visual.html");
            let visual = json!({ "id": "visual", "revision": 1, "title": "Replies",
                "source": source });
            stage(
                vec![reply("reply", json!({ "visualizations": [visual] }))],
                cx,
            );
            let (message, id) = ("reply".into(), "visual".into());
            panels::open_large(&"reply".into(), Beside::Visual { message, id }, cx);
        }
        "claude-page" => {
            let page = json!({ "id": PAGE, "revision": 1, "title": "Quarterly report, checked",
                "url": format!("https://claude.ai/code/artifact/{PAGE}") });
            stage(
                vec![reply(
                    "reply",
                    json!({ "publishedArtifacts": [page.clone()] }),
                )],
                cx,
            );
            let page = serde_json::from_value(page).unwrap();
            let message = "reply".into();
            panels::open(&"reply".into(), Beside::Page { message, page }, cx);
        }
        "subagent" => {
            let calls: Value =
                serde_json::from_str(include_str!("../../workspaces/subagents.json")).unwrap();
            let holds = |id: &str, status: &str| {
                let block = json!({ "type": "activity", "text": "Sub-agents", "tool": calls[id] });
                reply(id, json!({ "status": status, "blocks": [block] }))
            };
            stage(
                vec![holds("done", "complete"), holds("running", "running")],
                cx,
            );
            agents = &[
                ("done", "done"),
                ("failed", "done"),
                ("running", "running"),
                ("aside", "running"),
            ];
            let narrow = window.viewport_size().width < px(1100.);
            open_agent(if narrow { "failed" } else { "done" }, "done", cx);
        }
        _ => {
            let page = |id: &str| {
                json!([{ "id": id, "revision": 1, "title": "Quarterly report",
                "url": format!("https://claude.ai/code/artifact/{PAGE}") }])
            };
            let text =
                "```html Named\n<p>It is a card already</p>\n```\n\n```svg\n<svg></svg>\n```";
            let made = |artifacts: Value| {
                json!({
                    "blocks": [{ "type": "markdown", "text": text }],
                    "artifacts": artifacts,
                    "publishedArtifacts": page("report"),
                    "screens": [{ "id": "builds", "revision": 1, "title": "Build status",
                        "environmentId": "here" }],
                })
            };
            let shown = json!([{ "id": "dashboard", "revision": 1, "language": "html",
                "title": "Dashboard of the week", "source": "<h1>KPIs</h1>" }]);
            stage(
                vec![
                    reply("reply", made(shown)),
                    reply("narrow", made(json!([]))),
                ],
                cx,
            );
        }
    }
    State {
        panels: cx.new(|cx| Panels::new(window, cx)),
        agents,
    }
}

fn open_agent(agent: &'static str, chat: &'static str, cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.go(Place::Chat(chat.into()), cx));
    let (message, agent) = (chat.into(), agent.into());
    panels::open(&chat.into(), Beside::Subagent { message, agent }, cx);
}

/// Whether the page beside the chat shows what it holds.
pub fn is_shown(cx: &App) -> bool {
    panels::page_beside(cx).is_some_and(|page| *page.read(cx).phase() == Phase::Shown)
}

pub fn draw(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let agents = state.agents.iter().map(|(agent, chat)| {
        Button::new(*agent, *agent).on_click(move |_, _, cx| open_agent(agent, chat, cx))
    });
    let card = div()
        .size_full()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(8.))
        .p(px(24.))
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_xl)
        .bg(look.bg)
        .shadow(look.shadow_md.clone())
        .children(agents);
    div()
        .size_full()
        .flex()
        .px(px(12.))
        .pb(px(12.))
        .child(panels::beside(
            &state.panels,
            measured("chat", card),
            window,
            cx,
        ))
        .into_any_element()
}

/// The cards of a reply, in a wide column and in a narrow one, and one that is still being written.
pub fn draw_cards(_: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut column = |chat: &'static str, cx: &mut App| -> Vec<AnyElement> {
        let workspace = cx.model().workspace.clone();
        let held = workspace.update(cx, |workspace, cx| workspace.hold(chat, cx));
        let of = Of {
            chat: held.expect("the scene has it"),
            chat_id: chat.into(),
            message: chat.into(),
            last: true,
            read_only: false,
        };
        // Each is measured without the room it asks for.
        let named = |piece: Piece| {
            let Piece { key, draw, .. } = piece;
            Piece::new(key.clone(), 0, move |window, cx| {
                measured(key.clone(), draw(window, cx)).into_any_element()
            })
        };
        let placed = panels::card(&of, "dashboard", cx);
        let placed = placed.map(|piece| named(piece).margins(14., 14.));
        // The cards that follow an answer stand 16px beneath it.
        let follow = panels::pieces(&of, cx).into_iter();
        let follow = follow.map(|piece| named(piece).margins(16., 0.));
        let pieces = collapsed(placed.into_iter().chain(follow).collect());
        let pieces = pieces.into_iter();
        pieces.map(|piece| (piece.draw)(window, cx)).collect()
    };
    let wide = column("reply", cx);
    let narrow = column("narrow", cx);
    let source = "<p>\n".repeat(1203);
    let title = SharedString::from("Quarterly report");
    let writing = panels::writing_card(&title, &source, cx);
    div()
        .child(at(24., 24.).w(px(760.)).children(wide))
        .child(at(24., 240.).w(px(300.)).children(narrow))
        .child(
            at(24., 520.)
                .w(px(420.))
                .child(measured("writing", writing)),
        )
        .into_any_element()
}
