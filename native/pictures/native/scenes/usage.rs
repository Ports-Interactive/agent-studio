//! What accounts used, over workspaces/usage.json: the panel under the composer for each state of a
//! chat, chosen by the squares at the foot, and the bars of lists, cards and pools. And where time
//! went, over workspaces/time.json: the reports the squares open, and the card under a reply.
use super::at;
use agent_studio_native::{
    chat::Of,
    look::HasLook,
    model::{HasModel, Model, Place, Provider, accounts::UsageKey},
    ui::measured,
    usage,
};
use gpui_kit::{
    AnyElement, App, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use serde_json::Value;

/// The workspace, and its time.
pub fn stage(cx: &mut App) {
    let workspace = include_str!("../../workspaces/usage.json");
    let workspace: Value = serde_json::from_str(workspace).expect("it is JSON");
    Model::stage(workspace, super::NOW, cx);
    usage::start(cx);
    show("301", cx);
}

fn id(number: &str) -> SharedString {
    format!("00000000-0000-4000-8000-{number:0>12}").into()
}

/// Reads every account, as a list of them does once it opens.
pub fn read_all(cx: &mut App) {
    let model = cx.model().clone();
    let fleet = model.workspace.read(cx).settings().fleet.clone();
    model.accounts.update(cx, |accounts, cx| {
        for connection in &fleet.connections {
            let account = fleet.account(&connection.account_id);
            let key = UsageKey {
                provider: account.map_or(Provider::Claude, |account| account.provider),
                connection: Some(connection.id.clone()),
                ..UsageKey::default()
            };
            accounts.read_usage(&key, false, cx);
        }
    });
}

fn show(chat: &str, cx: &mut App) {
    let place = match chat {
        "new" => Place::NewChat,
        chat => Place::Chat(id(chat)),
    };
    let model = cx.model().clone();
    model.nav.update(cx, |nav, cx| nav.go(place, cx));
}

const CHATS: [&str; 6] = ["301", "302", "303", "304", "305", "new"];

pub fn panel(window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let choices = CHATS.iter().enumerate().map(|(place, chat)| {
        let square = div()
            .id(*chat)
            .size(px(14.))
            .bg(look.border)
            .on_click(move |_, _, cx| show(chat, cx));
        at(20. + 20. * place as f32, 690.).child(measured(format!("show/{chat}"), square))
    });
    let choices: Vec<_> = choices.collect();
    // `.composer-area`, with a box where the composer is.
    let composer = div()
        .absolute()
        .left(px(0.))
        .bottom(px(59.))
        .w(px(880.))
        .px(px(40.))
        .pt(px(10.))
        .pb(px(14.))
        .child(
            div()
                .h(px(60.))
                .border_1()
                .border_color(look.border_strong)
                .rounded(look.radius_2xl)
                .bg(look.surface_1),
        )
        .children(usage::panel(window, cx))
        .children(usage::details(px(40.), None, window, cx));
    div()
        .size_full()
        .relative()
        .children(choices)
        .child(composer)
        .into_any_element()
}

/// The chats of time reports.
pub fn stage_time(cx: &mut App) {
    let workspace = include_str!("../../workspaces/time.json");
    let workspace: Value = serde_json::from_str(workspace).expect("it is JSON");
    Model::stage(workspace, super::NOW, cx);
}

/// The replies of the first of them, by their places among its messages.
fn reply(at: usize, cx: &mut App) -> Option<Of> {
    let chat = id("401");
    let workspace = cx.model().workspace.clone();
    let held = workspace.update(cx, |workspace, cx| workspace.hold(&chat, cx))?;
    let message = held.read(cx).messages.get(at * 2 + 1)?.id.clone();
    Some(Of {
        chat: held,
        chat_id: chat,
        message,
        last: false,
        read_only: false,
    })
}

pub fn time(_: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let of = |at: usize, cx: &mut App| reply(at, cx).map(|of| of.message);
    let opens = [
        ("chat", id("401"), None),
        ("long", id("401"), of(0, cx)),
        ("plain", id("401"), of(2, cx)),
        ("none", id("402"), None),
        ("many", id("403"), None),
    ];
    let squares = opens
        .into_iter()
        .enumerate()
        .map(|(n, (name, chat, reply))| {
            let square = div()
                .id(name)
                .size(px(14.))
                .bg(look.border)
                .on_click(move |_, _, cx| usage::time_report(&chat, reply.as_ref(), cx));
            at(20. + 20. * n as f32, 20.).child(measured(format!("open/{name}"), square))
        });
    let squares: Vec<_> = squares.collect();
    let over = cx.model().nav.clone();
    let over: Vec<_> = over.read(cx).over().map(|(_, view)| view.clone()).collect();
    div()
        .size_full()
        .relative()
        .children(squares)
        .children(over)
        .into_any_element()
}

/// What replies waited on at a glance, one below the other.
pub fn time_cards(window: &mut Window, cx: &mut App) -> AnyElement {
    let mut cards = Vec::new();
    for n in [0, 1, 2, 4] {
        let card = reply(n, cx).and_then(|of| usage::reply_time(&of, window, cx));
        let card = measured(format!("card/{n}"), div().children(card));
        cards.push(div().pt(px(6.)).child(card));
    }
    at(20., 20.).w(px(700.)).children(cards).into_any_element()
}
