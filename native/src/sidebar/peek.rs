//! A short look at a chat without opening it, as the pointer rests on its row: its whole name, what it
//! does, the last it said, where it is, what it uses and how much room that has left.
use super::{lights, rows::used};
use crate::{
    kit::{self, El, afloat, css, el, rich, time},
    look::{self, HasLook},
    model::{HasModel, folder_name},
    usage,
};
use gpui_kit::{
    App, AppContext as _, Bounds, Context, Global, IntoElement, Pixels, Render, SharedString, Task,
    Window, point, px,
};
use std::time::Duration;

const PEEK: &str = "peek";
/// How long the pointer rests on a row before its chat is told of, and on the next one while one is.
const RESTS: Duration = Duration::from_millis(520);
const NEXT: Duration = Duration::from_millis(90);
/// How long it stays once the pointer left.
const LEAVES: Duration = Duration::from_millis(60);

/// What is about to show, or to go.
#[derive(Default)]
struct Waits(Option<Task<()>>);

impl Global for Waits {}

struct Peek {
    chat: SharedString,
    row: Bounds<Pixels>,
}

fn is_open(cx: &App) -> bool {
    cx.model().nav.read(cx).is_open(PEEK)
}

/// Puts it away.
pub(super) fn shut(cx: &mut App) {
    cx.default_global::<Waits>().0 = None;
    if is_open(cx) {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.close(PEEK, cx));
    }
}

/// The pointer came to rest on the row of a chat, which lies at `row`, or left it.
pub(super) fn hovers(
    chat: &SharedString,
    row: Bounds<Pixels>,
    on: bool,
    window: &mut Window,
    cx: &mut App,
) {
    if !on {
        if is_open(cx) || cx.default_global::<Waits>().0.is_some() {
            let leaves = cx.spawn(async move |cx| {
                cx.background_executor().timer(LEAVES).await;
                cx.update(shut);
            });
            cx.default_global::<Waits>().0 = Some(leaves);
        }
        return;
    }
    let frame = cx.model().frame.read(cx);
    if !look::acts(cx).peek || frame.picking || kit::open_menu(cx).is_some() {
        return;
    }
    let rests = if is_open(cx) { NEXT } else { RESTS };
    let chat = chat.clone();
    let shows = window.spawn(cx, async move |cx| {
        cx.background_executor().timer(rests).await;
        let _ = cx.update(|_, cx| {
            if kit::open_menu(cx).is_some() {
                return;
            }
            let view = cx.new(|_| Peek { chat, row });
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.open(PEEK, view, cx));
        });
    });
    cx.default_global::<Waits>().0 = Some(shows);
}

impl Peek {
    fn draw(&self, cx: &mut App) -> Option<El> {
        let model = cx.model().clone();
        let row = model.workspace.read(cx).row(&self.chat)?.clone();
        let light = lights::of(&self.chat, cx);
        let used = used(&row, &row, cx);
        let does = crate::work::doing_now(&self.chat, cx);
        let does = does.unwrap_or_else(|| match light.why.is_empty() {
            true => "Quiet".into(),
            false => light.why.clone(),
        });
        let since = row.running().and_then(|reply| crate::format::parse(&reply.created_at));
        let since = since.map(|began| time((cx.clock() - began) as f64 / 1000.));
        let now = el("p.peek-now")
            .children(light.draw())
            .child(el("span").child(does))
            .children(since.map(|since| el("time").child(since)));
        let said = row.last().and_then(crate::model::Message::last_line);
        let said = said.map(|line| el("p.peek-says").children(rich(&line)));
        let settings = model.workspace.read(cx).settings().clone();
        let fleet = &settings.fleet;
        let place = row.location.as_ref().filter(|own| own.has_folder());
        let folder = place.map_or("No folder".into(), |own| folder_name(&own.path));
        let on = row.location.as_ref().map(|own| fleet.computer_of(own));
        let here = model.workspace.read(cx).installation().map(|own| own.computer_id.clone());
        let views = fleet.computer_views();
        let computer = match on.filter(|on| Some(on) != here.as_ref()) {
            Some(on) => views.iter().find(|view| view.id == on).map(|view| view.name.clone()),
            None => None,
        };
        let computer = computer.unwrap_or("This computer".into());
        let account = row.settings.connection_id.as_deref();
        let account = account.and_then(|id| fleet.connection(id));
        let account = account.and_then(|own| fleet.account(&own.account_id));
        let name = account.map(|own| own.name.clone()).unwrap_or_default();
        let limit = usage::tightest(&row, cx);
        let context = usage::context_line(&row);
        let pair = |term: El, says: SharedString| {
            el("div").child(term).child(el("dd").child(says))
        };
        let dot = used.account.map(|color| el("i.dot").style(format!("background:{}", css(color))));
        let list = el("dl")
            .child(pair(el("dt").child(SharedString::from(folder)), computer))
            .child(pair(
                el("dt").children(dot).child(format!(" {name}")),
                limit.unwrap_or_default(),
            ))
            .child(pair(el("dt").child(usage::model_line(&row)), context.unwrap_or_default()));
        Some(
            el("div.peek")
                .key("peek")
                .role("tooltip")
                .child(el("b").child(row.title.clone()))
                .child(now)
                .children(said)
                .child(list),
        )
    }
}

impl Render for Peek {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let right = cx.own().side.at == look::arranged::Edge::Right;
        let whole = el("div").key("peek-place").style("position:absolute;inset:0");
        let Some(own) = self.draw(cx) else {
            return whole;
        };
        let row = self.row;
        whole.child(afloat(own, move |own, whole| {
            let (after, before) = (row.right() + px(10.), row.left() - own.width - px(10.));
            let fits = !right && after + own.width < whole.width;
            let left = if fits { after } else { before.max(px(8.)) };
            let top = (row.top() - px(6.)).min(whole.height - own.height - px(8.));
            point(left, top.max(px(8.)))
        }))
    }
}
