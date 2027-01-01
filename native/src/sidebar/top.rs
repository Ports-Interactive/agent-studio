//! The top of the sidebar: the mark that leads to Now, the field that finds everything, the plus of a new
//! chat, the line of Now with a light for each chat, and the row of lists.
use super::{
    lights,
    lines::Standing,
    peek,
    state::{board, lists},
    waiting,
    watch::watch,
};
use crate::{
    badge::Waiting,
    composer,
    frame::keys::{self, Does},
    kit::{El, el, ib, icon, many, svg},
    look::{
        HasLook,
        arranged::{Find, List},
    },
    model::{HasModel, Place, Start},
    palette,
    ui::Drags as _,
    workflows,
};
use gpui_kit::{
    App, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent, Pixels, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window,
    accesskit::{Live, Role},
    div,
};
use serde_json::Value;
use std::{collections::HashSet, sync::LazyLock};

/// The brand's mark, Wing: a kite over two wings, which a small one has further apart. The page draws it by the same file,
/// and scripts/brand-icons.mjs every icon.
pub fn brand(size: f32) -> El {
    static MARKS: LazyLock<Value> = LazyLock::new(|| {
        let marks = include_str!("../../../src/lib/brand-marks.json");
        serde_json::from_str(marks).unwrap_or_default()
    });
    let own = if size < 32. { "small" } else { "regular" };
    let [kite, wings] = ["kite", "wings"].map(|part| MARKS[own][part].as_str().unwrap_or_default());
    svg(&format!(
        r#"<svg class="brand" width="{size}" height="{size}" viewBox="0 0 64 64"><path class="on" d="{kite}"/><path d="{wings}"/></svg>"#
    ))
}

/// The mark, which leads to Now.
pub(super) fn logo() -> El {
    el("button.logo")
        .key("brand")
        .title("Now")
        .says("Now")
        .occlude()
        .child(brand(18.))
        .press(|_, _, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(Place::Now, cx));
        })
}

pub(super) fn find_button(cx: &App) -> El {
    ib(
        "search",
        format!("Search or run ({})", keys::of(Does::Search, cx)),
    )
    .key("search")
    .occlude()
    .press(|_, window, cx| palette::toggle(window, cx))
}

pub(super) fn plus(cx: &App) -> El {
    let starts = *cx.model().nav.read(cx).place() == Place::NewChat;
    ib("plus", format!("New chat ({})", keys::of(Does::New, cx)))
        .key("new-chat")
        .class_if(starts, "is-on")
        .occlude()
        .press(|_, _, cx| composer::new_chat(Start::default(), cx))
}

/// What the row atop the sidebar needs at least: the mark, the field as its icon alone and the plus.
pub(super) const LEAST: f32 = 106.;

/// The row atop the sidebar, `wide` wide, whose free room moves the window. Where macOS's own buttons lie over it
/// it leaves room for them, at its left or above it.
pub(super) fn top(wide: f32, (beside, above): (f32, f32), cx: &App) -> El {
    let whole = el("div.side-top").key("side-top").drags_window();
    let whole = match () {
        () if beside > 0. => whole.style(format!("padding-left:{beside}px")),
        () if above > 0. => whole.style(format!(
            "padding-top:{above}px;height:calc(var(--bar) + {above}px)"
        )),
        () => whole,
    };
    let whole = whole.child(logo());
    let whole = match cx.own().side.find {
        Find::Field => {
            let (says, with_key) = field_says(wide, beside, cx);
            whole.child(
                el("button.find")
                    .key("search")
                    .says(format!("Search or run {}", keys::of(Does::Search, cx)))
                    .occlude()
                    .child(icon("search", 15.))
                    .children(says.map(|says| el("span").key("search/word").child(says)))
                    .children(with_key.then(|| el("kbd").child(keys::of(Does::Search, cx))))
                    .press(|_, window, cx| palette::toggle(window, cx)),
            )
        }
        Find::Icon => {
            let mark = el("span.wordmark")
                .child(el("b").child("agent"))
                .child("studio");
            whole.child(mark).child(find_button(cx))
        }
    };
    whole.child(plus(cx))
}

/// What the field that finds everything says in a row `wide` wide that begins `beside` macOS's own buttons, if
/// there is room for a word, and whether there is for its key too. Where they are not beside it there is for all.
fn field_says(wide: f32, beside: f32, cx: &App) -> (Option<&'static str>, bool) {
    const ALL: &str = "Search or run";
    const SHORT: &str = "Search";
    /// What the mark, the plus, its icon and the gaps between all of them take of the row.
    const OTHERS: f32 = 114.;
    /// How wide a letter is at most, by the size of its text.
    const LETTER: f32 = 0.6;
    if beside == 0. {
        return (Some(ALL), true);
    }
    let look = cx.look();
    let long = |words: &str, size: Pixels| words.chars().count() as f32 * LETTER * size.as_f32();
    let key = long(&keys::of(Does::Search, cx), look.text_xs) + 8.;
    let room = wide - beside - OTHERS;
    let has = |words: &str, key: f32| long(words, look.text_base) + key <= room;
    match () {
        () if has(ALL, key) => (Some(ALL), true),
        () if has(SHORT, key) => (Some(SHORT), true),
        () => (has(SHORT, 0.).then_some(SHORT), false),
    }
}

/// The chats of Active by what they do, each with its light, and nothing for those that have nothing new. And
/// those started for them that need the user.
pub fn standings(cx: &mut App) -> Vec<(Option<Standing>, SharedString, lights::Light)> {
    let mut all = Vec::new();
    for id in lights::active_chats(cx) {
        let light = lights::in_now(&id, cx);
        all.push((light.state.map(Standing::of), id.clone(), light));
        for started in lights::under(&id, cx) {
            let light = lights::in_now(&started, cx);
            let needs = Some(Standing::Needs);
            all.extend(light.needs().then_some((needs, started, light)));
        }
    }
    in_order(&mut all, |own| own.0);
    all
}

/// Those of them that do something.
fn lit(cx: &mut App) -> Vec<(Standing, SharedString, lights::Light)> {
    let all = standings(cx).into_iter();
    all.filter_map(|(what, id, light)| Some((what?, id, light)))
        .collect()
}

/// As Now has them: what needs the user first, and last what has nothing new.
fn in_order<T>(all: &mut [T], what: impl Fn(&T) -> Option<Standing>) {
    let order = |own: Option<Standing>| Standing::ALL.iter().position(|one| *one == own);
    all.sort_by_key(|own| order(what(own)));
}

/// The runs of workflows that Now has, by what they do: all that ask their user something, and of the others
/// those that stand under no chat's row, which shows them there.
pub fn runs(cx: &mut App) -> Vec<(Standing, workflows::Listed)> {
    let atop: HashSet<SharedString> = board(cx).borrow().runs.iter().cloned().collect();
    let running = workflows::running(cx).into_iter();
    let running = running.filter(|run| run.asks || atop.contains(&run.id));
    let placed = running.map(|run| match run.status.as_ref() {
        _ if run.asks => (Standing::Needs, run),
        "paused" => (Standing::Waits, run),
        _ => (Standing::Works, run),
    });
    placed.collect()
}

/// How many chats and runs need the user, the number beside Now, and all that waits for them, which the badge on the
/// app's icon tells of (`waiting.rs`).
pub fn counted(cx: &mut App) -> (usize, Waiting) {
    let (chats, runs) = (standings(cx), runs(cx));
    let need = chats.iter().filter(|own| own.0 == Some(Standing::Needs));
    let need = need.count() + runs.iter().filter(|own| own.0 == Standing::Needs).count();
    (need, waiting::counted(chats, &runs, cx))
}

/// The line that leads to Now: a light for each chat and each run that does something, and how many need the
/// user.
pub(super) fn fleet(cx: &mut App) -> El {
    let failed = |light: &lights::Light| light.state == Some(lights::State::Failed);
    let chats = lit(cx).into_iter();
    let chats = chats.map(|(what, id, light)| (what, id, failed(&light)));
    let runs = runs(cx)
        .into_iter()
        .map(|(what, run)| (what, run.id, false));
    let mut lit: Vec<(Standing, SharedString, bool)> = chats.chain(runs).collect();
    in_order(&mut lit, |own| Some(own.0));
    let count = |what: Standing| lit.iter().filter(|own| own.0 == what).count();
    let need = count(Standing::Needs);
    let says = [
        many(need, "needs you", "need you"),
        format!("{} working", count(Standing::Works)),
        format!("{} waiting", count(Standing::Waits)),
        format!("{} finished", count(Standing::Done)),
    ];
    let lamps = lit.iter().map(|(what, id, bad)| {
        let class = match what {
            Standing::Needs => "needs",
            Standing::Works => "work",
            Standing::Waits => "wait",
            Standing::Done => "done",
        };
        el("i.lamp")
            .key(id.clone())
            .class(class)
            .class_if(*bad, "bad")
            .may_move("The lamps are a small chart, each beside those of its color, and none is pressed by itself")
    });
    let on = *cx.model().nav.read(cx).place() == Place::Now;
    el("button.fleet")
        .key("now")
        .class_if(on, "on")
        .title(says.join(", "))
        .says(format!("Now, {}", says.join(", ")))
        .child(icon("inbox", 16.))
        .child(el("span").child("Now"))
        .child(el("span.lights").children(lamps))
        .children((need > 0).then(|| el("b.need").child(need.to_string())))
        .press(|_, _, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(Place::Now, cx));
        })
}

/// The name of a list and its icon.
pub fn list_of(list: List) -> (&'static str, &'static str) {
    match list {
        List::Chats => ("Chats", "message-square"),
        List::History => ("History", "rotate-ccw-clock"),
        List::Screens => ("Screens", "layout-dashboard"),
        List::Flows => ("Workflows", "workflow"),
    }
}

/// Shows a list, whose tab has the keyboard.
fn show(list: List, tab: &FocusHandle, window: &mut Window, cx: &mut App) {
    peek::shut(cx);
    lists(cx).update(cx, |lists, cx| lists.show_list(list, cx));
    tab.focus(window, cx);
}

/// The row of lists, in the order its reader has them. Tab comes to the one that shows, by `tab`, and the
/// arrows go on to the others.
pub(super) fn row_of_lists(tab: &FocusHandle, cx: &mut App) -> El {
    let own = cx.own();
    let now = lists(cx).read(cx).list();
    let narrow = own.side.width <= 20. * cx.look().text_base.as_f32();
    let tabs = own.lists.iter().map(|list| {
        let list = *list;
        let (name, glyph) = list_of(list);
        let held = tab.clone();
        let one = el("button")
            .key(SharedString::from(format!("list/{}", list.word())))
            .role("tab")
            .selected(list == now)
            .says(name)
            .child(el("span").child(name))
            .child(icon(glyph, 15.))
            .press(move |_, window, cx| show(list, &held, window, cx));
        // Where the others are icons alone (`.lists` in parts.css).
        let one = if narrow && list != now {
            one.title(name)
        } else {
            one
        };
        match list == now {
            true => one.focused_by(&tab.clone().tab_stop(true)),
            false => one.tab(false),
        }
    });
    let tabs: Vec<El> = tabs.collect();
    let (all, held) = (own.lists.clone(), tab.clone());
    el("div.lists")
        .key("lists")
        .role("tablist")
        .says("Lists")
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            let at = all.iter().position(|list| *list == now).unwrap_or(0);
            let last = all.len().saturating_sub(1);
            let to = match event.keystroke.key.as_str() {
                _ if event.keystroke.modifiers.modified() => return,
                "left" | "up" => at.checked_sub(1).unwrap_or(last),
                "right" | "down" if at == last => 0,
                "right" | "down" => at + 1,
                "home" => 0,
                "end" => last,
                _ => return,
            };
            cx.stop_propagation();
            if let Some(list) = all.get(to) {
                show(*list, &held, window, cx);
            }
        })
        .children(tabs)
}

/// How many chats and runs need their user, which assistive technology tells of as it changes.
pub(super) fn pending(cx: &mut App) -> impl IntoElement + use<> {
    let count = watch(cx).read(cx).pending();
    div()
        .id("pending-chats")
        .role(Role::Status)
        .aria_live(Live::Polite)
        .aria_label(many(count, "needs you", "need you"))
        .absolute()
        .size_0()
}
