//! The row of a chat: what it uses, its name, and its one light, with the step of its plan and how long
//! it has been at it. And the chats that are back, atop the list.
use super::{Drawing, act, answers, began, button, named, peeked, print_of, runs, used};
use crate::{
    composer, customize, frame,
    kit::{El, el, ib, icon},
    look::{self, HasLook},
    model::{HasModel, Place, Row, started},
    sidebar::{
        actions, lights,
        lines::Standing,
        marks::Progress,
        menus::Of,
        peek,
        state::{is_open, lists, under_key},
    },
};
use gpui_kit::{
    App, FocusHandle, InteractiveElement as _, MouseButton, SharedString,
    StatefulInteractiveElement as _, Window,
};

/// What the chat does now in words, or where it is.
fn does(
    id: &SharedString,
    light: &lights::Light,
    window: &mut Window,
    cx: &mut App,
) -> Option<SharedString> {
    // That a quiet one is snoozed is no news: the heading it stands under says so.
    if light.state.is_some()
        && let Some(does) = lights::says(id, light, window, cx)
    {
        return Some(does);
    }
    let row = cx.model().workspace.read(cx).row(id)?;
    let location = row.project().filter(|own| own.has_folder());
    Some(location.map_or("No folder".into(), |own| {
        crate::model::folder_name(&own.path).into()
    }))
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

/// How much works under the row of the chat `id`, once its reader folded that away.
fn folded(id: &SharedString, voice: &Row, of: &Drawing, cx: &mut App) -> Option<usize> {
    if !lists(cx).read(cx).is_folded(&under_key(id)) {
        return None;
    }
    let board = of.shown.board.borrow();
    let workspace = cx.model().workspace.read(cx);
    let started = board.under.rows.get(id).into_iter().flatten();
    let works = started.filter(|id| workspace.row(id).is_some_and(started::at_work));
    Some(voice.agents().len() + works.count()).filter(|count| *count > 0)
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
    let (compared, voice, mail) = {
        let board = of.shown.board.borrow();
        let workspace = model.workspace.read(cx);
        let compared = board.compared.of(id).map(|own| own.runs.len());
        let voice = board
            .compared
            .voice(&row, |id| workspace.row(id), now)
            .clone();
        let mail = board.mail.get(id).cloned().unwrap_or_default();
        (compared, voice, mail)
    };
    let reply = voice.running();
    let mut light = lights::of(id, cx);
    // Its envelope comes as the message lands on it.
    if of.stage.borrow().travels.arriving(&mail, now) {
        light.mail = None;
    }
    let plan = Progress::of(&voice);
    let current = is_open(&row, cx);
    let two = own.row.lines == 2;
    let used = used(&row, &voice, cx);
    let running = reply.is_some() && light.state.map(Standing::of) == Some(Standing::Works);
    let mut notes = vec![row.title.to_string()];
    notes.extend(compared.map(|runs| format!("comparison of {runs} runs")));
    notes.extend(plan.map(|plan| plan.text().to_lowercase()));
    notes.extend((!light.why.is_empty()).then(|| light.told()));
    notes.extend(light.mail.as_ref().map(ToString::to_string));
    let below = folded(id, &voice, of, cx);
    notes.extend(below.map(|count| format!("{count} folded below")));
    let mark = match compared {
        Some(_) => Some(icon("columns-3", 16.)),
        None => own.row.print.then(|| print_of(&used, 17., own.row.account)),
    };
    let under = two.then(|| does(id, &light, window, cx)).flatten();
    let steps = plan.filter(|_| own.row.plan && reply.is_some());
    let time = match own.row.time && running {
        true => reply.and_then(|reply| runs(began(reply), cx)),
        false => None,
    };
    let end = el("span.end")
        .children(below.map(|count| el("small").child(format!("+{count}"))))
        .children(steps.map(|plan| el("small").child(format!("{}/{}", plan.count, plan.total))))
        .children(time)
        .children(light.draw());
    let (list, opened) = (of.list.clone(), id.clone());
    let face = button(held)
        .key(super::super::lines::chat_key(id))
        .says(notes.join(", "))
        .aria_description(used.label.clone())
        .aria_selected(current)
        .aria_keyshortcuts("Alt+ArrowUp Alt+ArrowDown")
        .children(mark)
        .child(named(row.title.clone(), under))
        .child(end)
        .press(move |press, window, cx| {
            // The click that ends a drag opens nothing.
            if list.update(cx, |list, _| list.was_dragged()) {
                return;
            }
            if press.event.click_count() == 2 {
                let nav = cx.model().nav.clone();
                return nav.update(cx, |nav, cx| nav.keep(cx));
            }
            let apart = press.event.modifiers().secondary(cx);
            open(&opened, apart, window, cx);
        });
    let middle = id.clone();
    let archivable = !row.archived && actions::can_archive(id, cx);
    let whole = customize::part(el("div.row"), "row", customize::of(id), current)
        .class_if(current, "on")
        .class_if(two, "two")
        .on_mouse_down(MouseButton::Middle, |_, window, _| window.prevent_default())
        .on_mouse_up(MouseButton::Middle, move |_, window, cx| {
            open(&middle, true, window, cx)
        })
        .child(face);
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
    let whole = whole.children(back).children(away);
    peeked(answers(whole, Of::Chat(id.clone()), of), id)
}

/// A chat of the rail: its print alone, with its light.
pub(in crate::sidebar) fn peg(
    id: &SharedString,
    title: SharedString,
    used: &super::Used,
    light: Option<El>,
    on: bool,
) -> El {
    let (opened, menu) = (id.clone(), id.clone());
    let own = el("button.peg")
        .key(super::super::lines::chat_key(id))
        .class_if(on, "on")
        .says(title)
        .child(print_of(used, 22., true))
        .children(light)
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
    peeked(own, id)
}

type Act = fn(&SharedString, &mut App);

/// The chats that are back by themselves: snoozed until this start, or stopped by a limit that has reset.
pub(in crate::sidebar) fn backs(
    chats: &[(SharedString, bool)],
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
    for (id, reset) in chats {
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
        let face = button(&place)
            .key(SharedString::from(format!("card:{id}/open")))
            .says(format!("{}, {}", row.title, told.to_lowercase()))
            .child(print_of(&used, 17., own.row.account))
            .child(named(row.title.clone(), why.map(Into::into)))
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
            el("div.row")
                .key(SharedString::from(format!("card:{id}")))
                .class_if(why.is_some(), "two")
                .class_if(current, "on")
                .child(face)
                .children(acts),
        );
    }
    group
}
