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
    App, AppContext as _, Bounds, Context, Entity, Global, IntoElement, Pixels, Point, Render,
    SharedString, Task, Window, point, px,
};
use std::{rc::Rc, time::Duration};

/// How long the pointer rests on a row before its chat is told of, and on the next one while one is.
const RESTS: Duration = Duration::from_millis(520);
const NEXT: Duration = Duration::from_millis(90);
/// How long it stays once the pointer left.
const LEAVES: Duration = Duration::from_millis(60);

/// Where the row of a chat lies now, which goes along as its list scrolls. Nowhere once it is out of sight.
type Lies = Rc<dyn Fn() -> Option<Bounds<Pixels>>>;

/// The look that shows, over the window, which hears of nothing else.
#[derive(Default)]
pub struct Peeks {
    /// The chat, and where its row lies.
    shows: Option<(SharedString, Lies)>,
    /// What is about to show, or to go, and the chat of which that is.
    waits: Option<(SharedString, Task<()>)>,
    /// The chat whose row was pressed, which is told of no more until the pointer leaves it.
    pressed: Option<SharedString>,
    /// Where the pointer rested as the list moved under it by itself.
    rested: Option<Point<Pixels>>,
}

struct Shared(Entity<Peeks>);

impl Global for Shared {}

pub fn peeks(cx: &mut App) -> Entity<Peeks> {
    if let Some(Shared(peeks)) = cx.try_global::<Shared>() {
        return peeks.clone();
    }
    let model = cx.model().clone();
    let peeks = cx.new(|cx| {
        // It says what the chat does now.
        cx.observe(&model.workspace, Peeks::again).detach();
        cx.observe(&model.clock, Peeks::again).detach();
        Peeks::default()
    });
    cx.set_global(Shared(peeks.clone()));
    peeks
}

/// Puts it away.
pub(super) fn shut(cx: &mut App) {
    peeks(cx).update(cx, |peeks, cx| {
        peeks.waits = None;
        if peeks.shows.take().is_some() {
            cx.notify();
        }
    });
}

/// The row of `chat` was pressed: who opens a chat reads it, with nothing over it.
pub(super) fn pressed(chat: &SharedString, cx: &mut App) {
    shut(cx);
    peeks(cx).update(cx, |peeks, _| peeks.pressed = Some(chat.clone()));
}

/// The list moved by itself while the pointer is over it, `at` which it has the row of the chat `under` that
/// now. Where that came to a pointer that rests nobody went there, and none is told of over what its reader
/// looks at for that. A look at a chat whose row is gone from there goes too.
pub(super) fn rests(under: Option<&SharedString>, at: Point<Pixels>, cx: &mut App) {
    peeks(cx).update(cx, |peeks, cx| {
        peeks.rested = Some(at);
        peeks.pressed.take_if(|chat| Some(&*chat) != under);
        peeks.waits.take_if(|(chat, _)| Some(&*chat) != under);
        let shown = peeks.shows.take_if(|(chat, _)| Some(&*chat) != under);
        if shown.is_some() {
            cx.notify();
        }
    });
}

/// Its reader scrolls the list, and so goes to what comes under the pointer.
pub(super) fn goes_on(cx: &mut App) {
    peeks(cx).update(cx, |peeks, _| {
        (peeks.rested, peeks.pressed) = (None, None);
    });
}

/// The pointer came to rest on the row of a chat, or left it. `lies` tells where that is.
pub(super) fn hovers(
    chat: &SharedString,
    lies: impl Fn() -> Option<Bounds<Pixels>> + 'static,
    on: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let peeks = peeks(cx);
    let is_open = peeks.read(cx).shows.is_some();
    if peeks.read(cx).pressed.as_ref() == Some(chat) {
        if !on {
            peeks.update(cx, |peeks, _| peeks.pressed = None);
        }
        return;
    }
    let rested = peeks.update(cx, |peeks, _| {
        let at = window.mouse_position();
        peeks.rested = peeks.rested.filter(|rested| *rested == at);
        peeks.rested.is_some()
    });
    if on && rested {
        peeks.update(cx, |peeks, _| peeks.pressed = Some(chat.clone()));
        return;
    }
    if !on {
        // The next row may have been told of first, as what lies above this one is.
        let own = peeks.read(cx);
        let shown = own.shows.as_ref().map(|(chat, _)| chat);
        let waits = own.waits.as_ref().map(|(chat, _)| chat);
        if waits.or(shown) == Some(chat) {
            let leaves = cx.spawn(async move |cx| {
                cx.background_executor().timer(LEAVES).await;
                cx.update(shut);
            });
            let leaves = (chat.clone(), leaves);
            peeks.update(cx, |peeks, _| peeks.waits = Some(leaves));
        }
        return;
    }
    if !look::acts(cx).peek || kit::open_menu(cx).is_some() {
        return;
    }
    let rests = if is_open { NEXT } else { RESTS };
    let (about, chat, own) = (chat.clone(), chat.clone(), peeks.downgrade());
    let shows = window.spawn(cx, async move |cx| {
        cx.background_executor().timer(rests).await;
        let _ = cx.update(|window, cx| {
            // The list may have taken the row along from under the pointer since.
            let at = window.mouse_position();
            let is_there = lies().is_some_and(|row| row.contains(&at));
            if !is_there || kit::open_menu(cx).is_some() {
                return;
            }
            let _ = own.update(cx, |peeks, cx| {
                peeks.shows = Some((chat, Rc::new(lies)));
                cx.notify();
            });
        });
    });
    peeks.update(cx, |peeks, _| peeks.waits = Some((about, shows)));
}

impl Peeks {
    /// The chat it tells of.
    #[cfg(test)]
    pub fn tells_of(&self) -> Option<&SharedString> {
        self.shows.as_ref().map(|(chat, _)| chat)
    }

    fn again<T>(&mut self, _: Entity<T>, cx: &mut Context<Self>) {
        if self.shows.is_some() {
            cx.notify();
        }
    }

    fn draw(chat: &SharedString, window: &mut Window, cx: &mut App) -> Option<El> {
        let model = cx.model().clone();
        let row = model.workspace.read(cx).row(chat)?.clone();
        let light = lights::of(chat, cx);
        let used = used(&row, &row, cx);
        let does = lights::says(chat, &light, window, cx).unwrap_or("Quiet".into());
        let since = row
            .running()
            .and_then(|reply| crate::format::parse(&reply.created_at));
        let since = since.map(|began| time((cx.clock() - began) as f64 / 1000.));
        let now = el("p.peek-now")
            .children(light.draw())
            .child(el("span").child(does))
            .children(since.map(|since| el("time").child(since)));
        let said = row.first_words();
        let said = said.map(|line| el("p.peek-says").children(rich(&line)));
        let settings = model.workspace.read(cx).settings().clone();
        let fleet = &settings.fleet;
        let place = row.project().filter(|own| own.has_folder());
        let place = place.as_ref();
        let folder = place.map_or("No folder", |own| folder_name(&own.path));
        let on = row.location.as_ref().map(|own| fleet.computer_of(own));
        let here = model
            .workspace
            .read(cx)
            .installation()
            .map(|own| own.computer_id.clone());
        let views = fleet.computer_views();
        let computer = match on.filter(|on| Some(on) != here.as_ref()) {
            Some(on) => views
                .iter()
                .find(|view| view.id == on)
                .map(|view| view.name.clone()),
            None => None,
        };
        let computer = computer.unwrap_or("This computer".into());
        let account = row.settings.connection_id.as_deref();
        let account = account.and_then(|id| fleet.connection(id));
        let account = account.and_then(|own| fleet.account(&own.account_id));
        let name = account.map(|own| own.name.clone()).unwrap_or_default();
        let limit = usage::tightest(&row.settings, cx).map(|first| {
            let used = format!("{} {}", first.name, first.stand.percent());
            let off = first.stand.words();
            let comma = off.is_some().then_some(", ");
            el("dd").child(used).children(comma).children(off)
        });
        let context = usage::context_line(&row);
        let pair = |term: El, says: El| el("div.both").child(term).child(says);
        let tells = |says: SharedString| el("dd").child(says);
        let dot = used
            .account
            .map(|color| el("i.dot").style(format!("background:{}", css(color))));
        let list = el("dl")
            .child(pair(
                el("dt").child(SharedString::from(folder.to_owned())),
                tells(computer),
            ))
            // A long name gives way, and how the limit stands does not.
            .child(
                pair(
                    el("dt").children(dot).child(format!(" {name}")),
                    limit.unwrap_or_else(|| el("dd")),
                )
                .class("keeps"),
            )
            .child(pair(
                el("dt").child(usage::model_line(&row)),
                tells(context.unwrap_or_default()),
            ));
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

impl Render for Peeks {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let right = cx.own().side.at == look::arranged::Edge::Right;
        let whole = el("div")
            .key("peek-place")
            .style("position:absolute;inset:0");
        let shown = self.shows.clone().and_then(|(chat, lies)| {
            let row = lies()?;
            Some((Self::draw(&chat, window, cx)?, row, lies))
        });
        let Some((own, row, lies)) = shown else {
            return whole;
        };
        whole.child(afloat(own, move |own, whole| {
            // The list is laid out by now, maybe elsewhere than as it was drawn last.
            let row = lies().unwrap_or(row);
            let (after, before) = (row.right() + px(10.), row.left() - own.width - px(10.));
            let fits = !right && after + own.width < whole.width;
            let left = if fits { after } else { before.max(px(8.)) };
            let top = (row.top() - px(6.)).min(whole.height - own.height - px(8.));
            point(left, top.max(px(8.)))
        }))
    }
}
