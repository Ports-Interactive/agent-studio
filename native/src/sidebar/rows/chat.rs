//! The row of a chat: what it uses, its title, what it does or waits for, and what lies under it folded
//! away or shown.
use super::{
    Drawing, Says, Stands, Tail, began, fold_button, limited_mark, presses, question, running_time,
    surface, title, unread_dot, used, uses_mark,
};
use crate::{
    format,
    look::HasLook,
    model::{HasModel, Message, Row, limits, started},
    motion::{eased, moving},
    reservations::{self, Mark},
    sidebar::{
        actions, mail,
        marks::{self, Doing, Progress},
        menus::Of,
        signs,
        state::is_open,
        watch::watch,
    },
    ui::{
        Held, TextStyles, at_scale, faded, folder_icon, icon, marks_move, measured, part, ringed,
        shows_focus,
    },
    work,
};
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement, SharedString, Styled, Window, div,
    prelude::*, px,
};
use std::time::Duration;

/// The envelope of a message the chat's agent has not read: it fades in as the message arrives, and
/// lifts and fades, opened, once it was read.
fn envelope(
    id: &ElementId,
    waits: bool,
    arriving: bool,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    const READ: Duration = Duration::from_millis(360);
    let name = format!("{id}/mail");
    let id = part(id, "mail");
    let look = cx.look();
    let now = cx.background_executor().now();
    // Whether it was there, and since when it is not.
    let kept = window.use_keyed_state(id.clone(), cx, |_, _| (false, None));
    let (was, mut left) = *kept.read(cx);
    if was != waits {
        left = (!waits && marks_move(cx)).then_some(now);
        kept.update(cx, |kept, _| *kept = (waits, left));
    }
    let mark = || icon("mail", 14.).color(cx.look().accent_strong);
    if waits {
        let shows = if arriving { 0. } else { 1. };
        let mark = mark();
        let shows = moving(
            &id,
            "arrives",
            shows,
            look.duration_slow,
            look.ease_out,
            window,
            cx,
        );
        let mark = faded(at_scale(0.75 + 0.25 * shows, mark), shows);
        return Some(if arriving {
            mark.into_any_element()
        } else {
            measured(name, mark).into_any_element()
        });
    }
    let passed = now.saturating_duration_since(left?);
    if passed >= READ {
        return None;
    }
    window.request_animation_frame();
    // `cubicOut`, as it leaves.
    let gone = eased(
        [0.33, 1., 0.68, 1.],
        passed.as_secs_f32() / READ.as_secs_f32(),
    );
    let mark = at_scale(1. + 0.3 * gone, mark());
    let mark = div().relative().top(px(-7. * gone)).child(mark);
    Some(faded(mark, 1. - gone).into_any_element())
}

/// The one icon of what the chat does or waits for.
fn doing(
    id: &ElementId,
    shown: marks::Icon,
    standing: &[Mark],
    voice: &Row,
    current: bool,
    cx: &mut App,
) -> Option<AnyElement> {
    let look = cx.look();
    let quiet = if current {
        look.text_muted
    } else {
        look.text_faint
    };
    let id = id.clone();
    Some(match shown {
        marks::Icon::Snoozed => icon("alarm-clock", 14.).color(quiet).into_any_element(),
        // It stands in the running time's place.
        marks::Icon::Resting => return None,
        marks::Icon::Limited => limited_mark(voice, cx),
        marks::Icon::Compacting => {
            let idle = voice.running().is_some_and(|reply| reply.idle_compact);
            let color = if idle {
                look.text_muted
            } else {
                look.accent_strong
            };
            signs::compacting(id, color).into_any_element()
        }
        marks::Icon::Monitor => signs::monitor(id, look.accent_strong).into_any_element(),
        marks::Icon::Standing(at) => reservations::sign(id, &standing[at], cx),
    })
}

/// A chat's own row.
pub(in crate::sidebar) fn chat(
    id: &SharedString,
    pinned: Option<usize>,
    held: Held,
    of: &Drawing,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let model = cx.model().clone();
    let workspace = model.workspace.read(cx);
    let Some(row) = workspace.row(id).cloned() else {
        return div().into_any_element();
    };
    let look = cx.look();
    let now = model.clock.read(cx).now();
    let watch = watch(cx);
    let board = of.shown.board.borrow();
    let compared = board.compared.of(id).cloned();
    let runs: Vec<SharedString> = match &compared {
        Some(comparison) => {
            let runs = comparison.runs.iter();
            runs.map(|run| run.conversation_id.clone()).collect()
        }
        None => vec![id.clone()],
    };
    let workspace = model.workspace.read(cx);
    let voice = board
        .compared
        .voice(&row, |id| workspace.row(id), now)
        .clone();
    let reply = voice.running();
    let limited = reply.is_none() && limits::at_limit(&voice, now);
    let monitored = {
        let find = |id: &str| workspace.row(id);
        let kept = watch.read(cx).monitored();
        board.compared.monitored_rows(kept, find).contains(id)
    };
    let unread = watch.read(cx).is_unread(id);
    let finished = reply.is_none() && !limited && !monitored && unread;
    let told = reply.is_some() && unread;
    let monitors =
        runs.iter()
            .filter(|_| reply.is_none())
            .fold(work::Monitors::default(), |all, run| {
                let own = work::monitors(run, cx);
                work::Monitors {
                    running: all.running + own.running,
                    acting: all.acting || own.acting,
                }
            });
    let monitors = work::Monitors {
        acting: monitors.acting && monitors.running == 0,
        ..monitors
    };
    let plan = Progress::of(&voice);
    let snoozed = actions::snoozed(id, cx).is_some();
    let names: Vec<&str> = runs.iter().map(AsRef::as_ref).collect();
    let standing = reservations::marks(&names, cx);
    let compacting = reply.is_some_and(Message::is_compacting);
    let rest = reply.and_then(Message::rests);
    let asking = reply.is_some_and(Message::awaits_answer);
    let nested = of.shown.nested(id);
    let folded = nested == Some(true);
    let is_nested = nested.is_some();
    // Those that ask under a folded row are told by it.
    let asks_below: Vec<SharedString> = board
        .under
        .rows
        .get(id)
        .into_iter()
        .flatten()
        .filter(|_| folded)
        .filter_map(|id| workspace.row(id))
        .filter(|row| started::standing(row) == started::Standing::Asking)
        .map(|row| row.title.clone())
        .collect();
    let started_runs = board.under.rows.get(id).is_some_and(|under| {
        let mut under = under.iter();
        under.any(|id| actions::is_running(id, cx))
    });
    let archivable = !row.archived && row.running().is_none() && reply.is_none() && !started_runs;

    let mut notes: Vec<String> = Vec::new();
    notes.extend(plan.map(Progress::text));
    notes.extend(finished.then(|| "New reply".to_owned()));
    notes.extend(marks::monitor_notes(monitors));
    notes.extend(snoozed.then(|| "Snoozed".to_owned()));
    if limited {
        notes.extend(limits::notes(&voice, now));
    }
    notes.extend(compacting.then(|| "Compacting context".to_owned()));
    notes.extend(told.then(|| "New message".to_owned()));
    notes.extend(rest.map(|(until, _)| marks::resting_note(until as format::Millis, now)));
    let mail = board.mail.get(id).cloned().unwrap_or_default();
    let named = |id: &str| -> SharedString {
        let row = workspace.row(id);
        row.map_or("another chat".into(), |row| row.title.clone())
    };
    notes.extend(mail::note(&mail, named));
    notes.extend(standing.iter().map(|mark| mark.title.to_string()));
    let waits = asks_below
        .iter()
        .map(|title| format!("{title} waits for you"));
    let several = compared.as_ref().map(|comparison| comparison.runs.len());
    let hint: Vec<String> = [row.title.to_string()]
        .into_iter()
        .chain(several.map(|runs| format!("{runs} runs")))
        .chain(notes.iter().cloned())
        .chain(waits.clone())
        .collect();
    let says_more = !notes.is_empty() || several.is_some() || !asks_below.is_empty();
    let name: Vec<String> = [row.title.to_string()]
        .into_iter()
        .chain(several.map(|runs| format!("comparison of {runs} runs")))
        .chain(notes.iter().map(|note| note.to_lowercase()))
        .chain(waits)
        .collect();
    let used = used(&row, &voice, cx);
    let current = is_open(&row, cx);
    let location = pinned.and_then(|at| {
        let group = board.group_of(of.shown.scope);
        Some(group.pinned.get(at)?.location.clone())
    });
    let own_icon = match &location {
        _ if compared.is_some() => Some(icon("columns-3", 13.)),
        Some(Some(location)) if location.has_folder() => {
            Some(folder_icon(board.icons.of(location), 13.))
        }
        Some(_) => Some(icon("message-circle", 13.)),
        None => None,
    };
    drop(board);

    let doing_now = Doing {
        marks: &standing,
        asking,
        compacting,
        snoozed: reply.is_none() && snoozed,
        limited,
        monitored: monitors.running > 0 || monitors.acting,
        resting: rest.is_some(),
    };
    let shown_icon = marks::icon(doing_now);
    let element = held.id.clone();
    let mark = shown_icon.and_then(|shown| doing(&element, shown, &standing, &voice, current, cx));
    let arriving = marks_move(cx) && of.stage.borrow().travels.arriving(&mail, now);
    let mail = envelope(&element, !mail.is_empty(), arriving, window, cx);
    let end = if asking || !asks_below.is_empty() {
        Some(question(&element, cx))
    } else if shown_icon == Some(marks::Icon::Resting) {
        let quiet = if current {
            look.text_muted
        } else {
            look.text_faint
        };
        Some(icon("moon", 14.).color(quiet).into_any_element())
    } else {
        reply.map(|reply| running_time(began(reply), reply.idle_compact, cx))
    };

    let (away, fold) = (part(&element, "archive"), part(&element, "fold"));
    let (over_away, on_away) = Tail::touched(&away, window, cx);
    let (over_fold, on_fold) = Tail::touched(&fold, window, cx);
    let hovered = held.hovered() || (over_away && archivable) || (over_fold && is_nested);
    let keyed = shows_focus(&held.focus, window);
    let one = px(8.) + look.control_px(24.);
    let two = px(10.) + look.control_px(48.);
    let right = if is_nested && archivable && (hovered || keyed || on_away || on_fold) {
        two
    } else if folded
        || ((archivable || is_nested) && (hovered || keyed))
        || (archivable && on_away)
        || (is_nested && on_fold)
    {
        one
    } else {
        px(10.)
    };
    let stands = Stands {
        current,
        ..Stands::default()
    };
    let says = Says {
        hint: hint.join(" · "),
        name: Some(if says_more {
            name.join(", ")
        } else {
            row.title.to_string()
        }),
        about: Some(used.label.clone()),
    };
    let left = px(15.) + look.control_px(14.);
    let quiet_icon = if current {
        look.text_secondary
    } else {
        look.text_faint
    };
    let face = surface(&held, stands, says, (left, right), window, cx)
        .aria_keyshortcuts("Alt+ArrowUp Alt+ArrowDown")
        .child(uses_mark(&element, &used, false, cx))
        .children(own_icon.map(|own| own.color(quiet_icon)))
        .child(title(row.title.clone()))
        .children(mail)
        .children(mark)
        .children(plan.map(|plan| {
            div()
                .flex_none()
                .sized(look.text_xs, &look)
                .weight(500.)
                .text_color(look.text_muted)
                .font_features(look.interface.with(&[("tnum", 1)]))
                .child(format!("{}/{}", plan.count, plan.total))
        }))
        .children(end)
        .when(finished || told, |face| face.child(unread_dot(&look)));
    let face = presses(face, &held.focus, Of::Chat(id.clone()), of);
    let opens = {
        let (list, id) = (of.list.clone(), id.clone());
        move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
            // The click that ends a drag opens nothing.
            if !list.update(cx, |list, _| list.was_dragged()) {
                actions::open(&id, cx);
            }
        }
    };
    let radius = look.radius_sm;
    let whole = div()
        .relative()
        .size_full()
        .child(ringed(face.on_click(opens), &held, radius));
    let whole = whole.children(archivable.then(|| {
        let nested_right = px(5.) + look.control_px(24.);
        let tail = Tail {
            id: away,
            icon: "archive",
            icon_size: 14.,
            turned: 0.,
            name: format!("Move {} to history", row.title),
            hint: "Move to history".into(),
            right: if is_nested { nested_right } else { px(3.) },
            shows: hovered || keyed || on_away || on_fold,
            expanded: None,
        };
        let (list, id) = (of.list.clone(), id.clone());
        tail.draw(
            move |_, cx| {
                list.update(cx, |list, cx| {
                    list.leave(&id, cx, |id, cx| {
                        actions::archive(id, cx);
                    });
                });
            },
            window,
            cx,
        )
    }));
    let whole = whole.children(is_nested.then(|| {
        let shows = hovered || keyed || on_away || on_fold || folded;
        fold_button(
            fold,
            format!("chat:{id}"),
            &row.title,
            folded,
            shows,
            window,
            cx,
        )
    }));
    whole.into_any_element()
}
