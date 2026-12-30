//! The row of a chat: what it uses, its name, and its one light, with the step of its plan and how long
//! it has been at it. And the chats that are back, atop the list.
use super::{
    Drawing, Is, Stands, act, alert_text, answers, began, button, named, peeked, print_of, project,
    runs, stands, used,
};
use crate::{
    composer, frame,
    kit::{self, El, el, ib, icon},
    look::{
        self, HasLook,
        arranged::Past,
        ways::{AtWork, Mark},
    },
    model::{HasModel, Message, Place, Row, cut_off, started},
    sidebar::{
        actions,
        board::Board,
        lights,
        lines::Standing,
        menus::Of,
        peek,
        state::{Scope, board, is_open, lists, under_key},
    },
};
use gpui_kit::{
    App, FocusHandle, InteractiveElement as _, MouseButton, SharedString,
    StatefulInteractiveElement as _, Window,
};
use std::collections::HashSet;

/// What the chat does now in words: nothing of a quiet one, and that one is snoozed is no news, since the
/// heading it stands under says so.
fn does(
    id: &SharedString,
    light: &lights::Light,
    window: &mut Window,
    cx: &mut App,
) -> Option<SharedString> {
    light.state?;
    lights::says(id, light, window, cx)
}

/// Whether the row of the chat stands under another heading than that of its folder.
fn is_apart(id: &SharedString, of: &Drawing, cx: &App) -> bool {
    let scope = of.shown.scope;
    let by_session = scope == Scope::History && cx.own().side.past == Past::Sessions;
    by_session || of.shown.board.borrow().group_of(scope).leads(id)
}

/// Opens the chat of a row: in a tab of its own with Ctrl or the middle button, and with the keyboard in
/// its message box where the reader has that.
pub(in crate::sidebar) fn open(id: &SharedString, apart: bool, window: &mut Window, cx: &mut App) {
    peek::pressed(id, cx);
    match apart {
        true => frame::go(Place::Chat(id.clone()), true, cx),
        false => actions::open(id, cx),
    }
    if look::acts(cx).opened && !frame::Fit::of(window).phone() {
        composer::focus(cx);
    }
}

/// What works, or waits for its reader, under the row of a chat once they folded that away.
struct Folded {
    count: usize,
    /// The first of the chats there that waits for its reader: it asks something, a stop cut it off, or its
    /// command waits for PowerShell.
    asks: Option<SharedString>,
}

fn folded(id: &SharedString, board: &Board, cx: &mut App) -> Option<Folded> {
    if !lists(cx).read(cx).is_folded(&under_key(id)) {
        return None;
    }
    let model = cx.model();
    let (workspace, computer) = (model.workspace.read(cx), model.computer.read(cx));
    let find = |id: &str| workspace.row(id);
    let restarts = computer.restart().is_some();
    let is_cut = |row: &Row| !restarts && !row.archived && cut_off::waits(row, find);
    let started = board.under.rows.get(id).into_iter().flatten();
    let started = started.filter_map(|id| find(id));
    let below: Vec<&Row> = started
        .filter(|row| started::at_work(row) || is_cut(row))
        .collect();
    let asks = |row: &&&Row| {
        let asks = started::standing(row) == started::Standing::Asking;
        asks || computer.waits_since(&row.id).is_some() || is_cut(row)
    };
    let voice = find(id).map(|row| board.compared.voice(row, find, cx.now()));
    let count = voice.map_or(0, |voice| voice.agents().len()) + below.len();
    (count > 0).then(|| Folded {
        count,
        asks: below.iter().find(asks).map(|row| row.title.clone()),
    })
}

/// What the chat says under its name while its row is marked, where the look has that: what it asks, why it
/// failed, or what it came to.
fn said(stands: &Stands, light: &lights::Light, voice: &Row) -> Option<SharedString> {
    let said = match stands.is? {
        Is::Asks => {
            let still = || voice.cut_off()?.still_asks()?.questions.first();
            let asks = voice.running().and_then(Message::asks);
            let asks = asks.or_else(|| still().map(|own| own.question.clone()));
            asks?.to_string()
        }
        Is::CutOff => voice.cut_off()?.cut_off()?.title().to_owned(),
        Is::Failed | Is::Hangs => light.brief.to_string(),
        Is::Done | Is::Read => voice.first_words()?,
        Is::Works | Is::Waits => return None,
    };
    let said = alert_text::markdown_text(&said, alert_text::BODY);
    let said = alert_text::line(&said, alert_text::BODY);
    (!said.is_empty()).then(|| said.into())
}

/// Those of `chats` whose rows have a second line for what they say, though the others have none.
pub(in crate::sidebar) fn saying(
    chats: impl IntoIterator<Item = SharedString>,
    cx: &mut App,
) -> HashSet<SharedString> {
    let own = cx.own();
    let mut all = HashSet::new();
    if own.row.lines == 2 || !own.row.way.marks(Mark::Says) {
        return all;
    }
    let board = board(cx);
    for id in chats {
        // What asks below it is out of sight, which its row says in the place of anything of its own.
        if folded(&id, &board.borrow(), cx).is_some_and(|below| below.asks.is_some()) {
            continue;
        }
        let light = lights::of(&id, cx);
        let voice = light.by.clone().unwrap_or_else(|| id.clone());
        let workspace = cx.model().workspace.read(cx);
        let Some(voice) = workspace.row(&voice) else {
            continue;
        };
        let stands = Stands {
            is: Is::of(&light, true),
            // Whether that is known is all that counts here.
            ago: voice.latest_reply().map(|_| SharedString::default()),
            ..Stands::default()
        };
        if stands.says(&own.row.way) && said(&stands, &light, voice).is_some() {
            all.insert(id);
        }
    }
    all
}

/// What a chat uses, and since when it stands as it does.
pub(super) fn described(used: &super::Used, stands: &Stands) -> String {
    let told = stands.told().into_iter();
    let parts: Vec<String> = [used.label.clone()].into_iter().chain(told).collect();
    parts.join(", ")
}

/// The chat whose messages tell of the row `row`: itself, or a run of its comparison.
fn voice_of(row: &Row, of: &Drawing, cx: &App) -> Row {
    let board = of.shown.board.borrow();
    let workspace = cx.model().workspace.read(cx);
    let find = |id: &str| workspace.row(id);
    board.compared.voice(row, find, cx.now()).clone()
}

/// The lights of the row of the chat `id`, `high` as that, by themselves: they lie beneath all rows, and none of
/// them on the name of another. Nothing where it has none.
pub(in crate::sidebar) fn alight(
    id: &SharedString,
    sub: bool,
    high: f32,
    of: &Drawing,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let own = cx.own();
    let none = || el("div");
    if of.shown.scope != Scope::Active && !sub {
        return none();
    }
    let Some(row) = cx.model().workspace.read(cx).row(id).cloned() else {
        return none();
    };
    let voice = voice_of(&row, of, cx);
    let light = lights::of(id, cx);
    let mut stands = stands(id, &voice, &light, of, window, cx);
    let below = (!sub).then(|| folded(id, &of.shown.board.borrow(), cx));
    if below.flatten().is_some_and(|below| below.asks.is_some()) {
        stands = stands.for_another();
    }
    let way = &own.row.way;
    let lights = stands.lights(way);
    if lights.is_empty() {
        return none();
    }
    let row = el("div.row.alight").class_if(sub, "sub");
    let row = row.style(format!("height:{high}px"));
    stands.row(row, way).children(lights)
}

/// A chat's own row.
pub(in crate::sidebar) fn chat(
    id: &SharedString,
    held: &FocusHandle,
    of: &Drawing,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let model = cx.model().clone();
    let Some(row) = model.workspace.read(cx).row(id).cloned() else {
        return el("div.row");
    };
    let own = cx.own();
    let now = cx.now();
    let voice = voice_of(&row, of, cx);
    let (compared, mail) = {
        let board = of.shown.board.borrow();
        let compared = board.compared.of(id).map(|own| own.runs.len());
        (compared, board.mail.get(id).cloned().unwrap_or_default())
    };
    let reply = voice.running();
    let mut light = lights::of(id, cx);
    // Its envelope comes as the message lands on it.
    if of.stage.borrow().travels.arriving(&mail, now) {
        light.mail = None;
    }
    let current = is_open(&row, cx);
    let way = &own.row.way;
    let below = folded(id, &of.shown.board.borrow(), cx);
    let asks_below = below.as_ref().and_then(|below| below.asks.clone());
    let mut stands = match of.shown.scope {
        Scope::Active => stands(id, &voice, &light, of, window, cx),
        _ => Stands::default(),
    };
    // What asks is out of sight there, and its row says so in its place.
    if stands.is.is_some() && asks_below.is_some() {
        stands = stands.for_another();
    }
    // Where the look has it so, what a chat asks or came to stands under its name, whatever else would.
    let told = light
        .by
        .as_ref()
        .and_then(|by| model.workspace.read(cx).row(by).cloned());
    let said = match stands.says(way) && asks_below.is_none() {
        true => said(&stands, &light, told.as_ref().unwrap_or(&voice)),
        false => None,
    };
    let two = own.row.lines == 2;
    let used = used(&row, &voice, cx);
    let running = reply.is_some() && light.state.map(Standing::of) == Some(Standing::Works);
    // A second line says what the chat does, or else where it is. One that stands out of its folder says that
    // at its end, unless it does so there. Where one below it waits, out of sight, the line is about that one.
    let waits_below = asks_below
        .as_ref()
        .map(|title| SharedString::from(format!("{title} waits for you")));
    let does = match &waits_below {
        Some(waits) => two.then(|| waits.clone()),
        None => said.or_else(|| two.then(|| does(id, &light, window, cx)).flatten()),
    };
    let says_where = two && does.is_none();
    let two = two || does.is_some();
    let is_apart = is_apart(id, of, cx);
    // Of the snoozed chats of a project the first names it for all, and stands apart from those before.
    let (names, is_parted) = {
        let board = of.shown.board.borrow();
        let group = board.group_of(of.shown.scope);
        let begins = group.begins(id);
        let follows = begins.is_none() && group.is_snoozed(id);
        (is_apart && !follows, begins.is_some_and(|at| at > 0))
    };
    let key = super::super::lines::chat_key(id);
    let project = (says_where || is_apart).then(|| project(&row, &key, of, cx));
    let (folder, project) = project.unzip();
    let mut notes = vec![row.title.to_string()];
    let told = folder.as_ref().filter(|_| is_apart);
    notes.extend(told.map(ToString::to_string));
    notes.extend(compared.map(|runs| format!("comparison of {runs} runs")));
    notes.extend(light.plan.map(|plan| plan.text().to_lowercase()));
    notes.extend((!light.why.is_empty()).then(|| light.told()));
    notes.extend(light.mail.as_ref().map(ToString::to_string));
    notes.extend(
        below
            .as_ref()
            .map(|below| format!("{} folded below", below.count)),
    );
    notes.extend(waits_below.as_ref().map(ToString::to_string));
    let mark = match compared {
        Some(_) => Some(icon("columns-3", 16.)),
        None => own.row.print.then(|| print_of(&used, 17., own.row.account)),
    };
    let under = does.or(folder.filter(|_| says_where));
    let time = match own.row.time && running && asks_below.is_none() {
        true => reply.and_then(|reply| runs(began(reply), cx)),
        false => None,
    };
    // What works, waits or has news of another kind says so with its light, unless it stands for one below.
    let shines = stands
        .is
        .is_none_or(|is| matches!(is, Is::Works | Is::Waits));
    let shines = shines || light.aside || light.mail.is_some() && !light.needs();
    let shines = shines && asks_below.is_none();
    let drawn = match way.works(AtWork::Line) {
        true => light.without_ring().draw(),
        false => light.draw(),
    };
    let light_there = drawn.filter(|_| shines);
    let told = stands.end(light_there, waits_below.as_ref().unwrap_or(&light.why), way);
    let end = el("span.end")
        .children(project.filter(|_| names && !says_where))
        .children(below.map(|below| {
            let count = el("small").child(format!("+{}", below.count));
            count.class_if(below.asks.is_some(), "needs")
        }))
        .children(time)
        .children(told);
    let mark = mark.map(|mark| stands.mark(mark, way));
    let (list, opened) = (of.list.clone(), id.clone());
    let face = button(held)
        .key(key)
        .says(notes.join(", "))
        .aria_description(described(&used, &stands))
        .aria_selected(current)
        .aria_keyshortcuts("Alt+ArrowUp Alt+ArrowDown")
        .children(mark)
        .child(stands.name(row.title.clone(), under, way))
        .child(end)
        .press(move |press, window, cx| {
            // The click that ends a drag opens nothing.
            if list.update(cx, |list, _| list.was_dragged()) {
                return;
            }
            if press.event.click_count() == 2 {
                let nav = cx.model().nav.clone();
                return nav.update(cx, |nav, cx| nav.used(cx));
            }
            let apart = press.event.modifiers().secondary(cx);
            open(&opened, apart, window, cx);
        });
    let middle = id.clone();
    let goes_on = light.state == Some(lights::State::CutOff);
    let archivable = !goes_on && !row.archived && actions::can_archive(id, cx);
    let whole = el("div.row");
    let planned = light.ring().filter(|_| shines);
    let whole = stands
        .row(whole, way)
        .class_if(planned.is_some(), "planned");
    let whole = match planned {
        Some(plan) => whole.own("--at", format!("{}%", plan.share() * 100.)),
        None => whole,
    };
    let whole = whole
        .class_if(current, "on")
        .class_if(two, "two")
        .class_if(is_parted, "parted")
        .child(face);
    let whole = kit::middle(whole, move |window, cx| open(&middle, true, window, cx));
    let back = row.archived.then(|| {
        let own = id.clone();
        let says = format!("Move {} back to Chats", row.title);
        act(
            format!("chat:{id}/back"),
            "inbox",
            "Back to Chats",
            says,
            move |_, cx| {
                actions::bring_back(&own, cx);
            },
        )
    });
    let away = archivable.then(|| {
        let (list, own) = (of.list.clone(), id.clone());
        let says = format!("Move {} to history", row.title);
        act(
            format!("chat:{id}/archive"),
            "archive",
            "Move to history",
            says,
            move |_, cx| {
                list.update(cx, |list, cx| {
                    list.leave(&own, cx, |id, cx| {
                        actions::archive(id, cx);
                    });
                });
            },
        )
    });
    let on = goes_on.then(|| super::goes_on(&format!("chat:{id}/go-on"), id, &row.title));
    let whole = whole.children(back).children(away).children(on);
    let listed = Some((super::super::lines::chat_key(id), of.stage));
    peeked(answers(whole, Of::Chat(id.clone()), of), id, listed)
}

/// A chat of the rail: its print alone, with its light.
pub(in crate::sidebar) fn peg(
    id: &SharedString,
    title: SharedString,
    used: &super::Used,
    light: &lights::Light,
    on: bool,
) -> El {
    let (opened, apart, menu) = (id.clone(), id.clone(), id.clone());
    let own = el("button.peg")
        .key(super::super::lines::chat_key(id))
        .class_if(on, "on")
        .says(title)
        .child(print_of(used, 22., true))
        .children(light.draw())
        .press(move |press, window, cx| {
            let apart = press.event.modifiers().secondary(cx);
            open(&opened, apart, window, cx);
        })
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            cx.stop_propagation();
            let id = menu.clone();
            crate::kit::menu_here("chat", event.position)
                .label("Chat")
                .open(
                    move |window, cx| super::super::chat_menu(&id, None, Some("row"), window, cx),
                    window,
                    cx,
                );
        });
    let own = kit::middle(own, move |window, cx| open(&apart, true, window, cx));
    peeked(own, id, None)
}

type Act = fn(&SharedString, &mut App);

/// The chats that are back by themselves: snoozed until this start, or stopped by a limit that has reset.
pub(in crate::sidebar) fn backs(
    projects: &[Vec<(SharedString, bool)>],
    places: impl Fn(&SharedString, &mut App) -> FocusHandle,
    of: &Drawing,
    cx: &mut App,
) -> El {
    let own = cx.own();
    let heading = el("header").child(
        el("span.fold")
            .child(icon("alarm-clock", 15.))
            .child(el("span").child("Back again")),
    );
    let mut group = el("section.group.backs")
        .role("group")
        .says("Back again")
        .child(heading);
    let chats = projects.iter().enumerate().flat_map(|(at, own)| {
        // The first of a project names it for all, and stands apart from those before.
        let chats = own.iter().enumerate();
        chats.map(move |(place, chat)| (place == 0, place == 0 && at > 0, chat))
    });
    for (names, is_parted, (id, reset)) in chats {
        let Some(row) = cx.model().workspace.read(cx).row(id).cloned() else {
            continue;
        };
        let used = used(&row, &row, cx);
        // One that was snoozed is no news: the heading says that it is back.
        let why = reset.then_some("Its limit has reset");
        let told = why.unwrap_or("Snoozed until now");
        let current = is_open(&row, cx);
        let place = places(id, cx);
        let opened = id.clone();
        let (folder, project) = project(&row, &format!("card:{id}"), of, cx);
        let face = button(&place)
            .key(SharedString::from(format!("card:{id}/open")))
            .says(format!("{}, {folder}, {}", row.title, told.to_lowercase()))
            .child(print_of(&used, 17., own.row.account))
            .child(named(row.title.clone(), why.map(Into::into)))
            .children(names.then(|| el("span.end").child(project)))
            .press(move |_, _, cx| actions::open_card(&opened, cx));
        let snooze: Act = |id, cx| _ = actions::snooze(id, cx);
        let end: Act = |id, cx| actions::end_snooze(id, cx);
        let go_on: Act = |id, cx| actions::go_on(id, cx);
        let dismiss: Act = |id, cx| actions::dismiss(id, cx);
        let [first, second]: [(&str, &str, &str, Act); 2] = match reset {
            true => [
                ("go-on", "play", "Go on", go_on),
                ("dismiss", "x", "Leave it in History", dismiss),
            ],
            false => [
                ("again", "alarm-clock", "Snooze again", snooze),
                ("close", "x", "Leave it in History", end),
            ],
        };
        let acts = [(first, "two-act"), (second, "x")].map(|((key, glyph, title, act), class)| {
            let (list, chat) = (of.list.clone(), id.clone());
            ib(glyph, title)
                .key(SharedString::from(format!("card:{id}/{key}")))
                .class("act")
                .class_if(class == "two-act", class)
                .press(move |_, _, cx| {
                    // The card goes, and the keyboard moves on to the one now in its place.
                    list.update(cx, |list, cx| list.leave_card(&chat, act, cx));
                })
        });
        group = group.child(
            el("div.row.yours")
                .key(SharedString::from(format!("card:{id}")))
                .class_if(why.is_some(), "two")
                .class_if(current, "on")
                .class_if(is_parted, "parted")
                .child(face)
                .children(acts),
        );
    }
    group
}
