//! The rows of the lists: a chat with its print, its name and its one light, what works for it under it,
//! a draft, and a workflow. A row is one button; a small one over its end does the other thing one
//! does with it.
mod chat;
mod face;
mod flows;
mod under;

pub(super) use chat::{alight, backs, chat, peg, saying};
pub use face::{Is, Stands, ago};
pub(super) use flows::{draft, new_workflow, workflow};
pub(super) use under::{agent, started_chat, waiting_run, worker};

use super::{
    alert_text,
    flights::Shared,
    groups, headings,
    lights::Light,
    list::{List, Shown},
    marks::Uses,
    menus::{Of, open_menu},
    peek,
    watch::minutes,
};
use crate::{
    format,
    kit::{El, Sign, el, ib, print, signed, time},
    look::HasLook,
    model::{HasModel, Message, Row},
    stops,
    ui::{ModelMark, account_color, asks_menu, pointed},
};
use gpui_kit::{
    App, Bounds, Entity, FocusHandle, Hsla, InteractiveElement as _, KeyDownEvent, MouseButton,
    MouseDownEvent, Pixels, SharedString, StatefulInteractiveElement as _, Window,
};
use std::{cell::Cell, rc::Rc, time::Duration};

/// What every line is drawn with.
pub struct Drawing<'a> {
    pub list: &'a Entity<List>,
    pub shown: &'a Rc<Shown>,
    pub stage: &'a Shared,
}

/// The one button a row is, with its place for the keyboard.
fn button(focus: &FocusHandle) -> El {
    el("button").focused_by(&focus.clone().tab_stop(true))
}

/// A name that is cut short where it has no room, with what is under it.
fn named(name: SharedString, under: Option<SharedString>) -> El {
    el("span.name")
        .child(el("span").child(name))
        .children(under.map(|under| el("small").child(under)))
}

/// The folder of a chat, as the heading there has it: what it is called, and that with its icon for the end
/// of a row that stands out of it, by the name `key`.
fn project(row: &Row, key: &str, of: &Drawing, cx: &App) -> (SharedString, El) {
    let board = of.shown.board.borrow();
    let location = board.location(row, cx);
    let name = groups::called(location.as_ref());
    let label = el("small.project")
        .key(SharedString::from(format!("{key}/project")))
        .child(headings::glyph(location.as_ref(), &board.icons, 14.))
        .child(el("span").child(name.clone()));
    (name, label)
}

/// The small button over the end of a row, which shows as the pointer or the keyboard is there.
fn act(
    key: impl Into<SharedString>,
    icon: &str,
    title: impl Into<SharedString>,
    says: String,
    act: impl Fn(&mut Window, &mut App) + 'static,
) -> El {
    let key: SharedString = key.into();
    ib(icon, title)
        .says(says)
        .key(key)
        .class("act")
        .keeps_press()
        .press(move |_, window, cx| {
            // What holds it opens the chat.
            cx.stop_propagation();
            act(window, cx);
        })
}

/// What has a chat that a stop cut off go on from there, in the place of what moves one to History.
fn goes_on(key: &str, id: &SharedString, title: &SharedString) -> El {
    let own = id.clone();
    let says = format!("Continue {title}");
    act(key.to_owned(), "play", "Continue", says, move |_, cx| {
        stops::go_on_from_row(&own, cx);
    })
}

/// What a chat uses, as its row marks it.
pub struct Used {
    pub mark: ModelMark,
    /// The color of its account, and its model and account in words.
    pub account: Option<Hsla>,
    pub label: String,
}

/// What the chat `row` uses, whose messages `voice` holds.
pub fn used(row: &Row, voice: &Row, cx: &App) -> Used {
    let uses = Uses::of(&row.settings, voice);
    of_account(&uses.model, uses.provider, uses.connection.as_deref(), cx)
}

pub(super) fn of_account(
    model: &str,
    provider: crate::model::Provider,
    connection: Option<&str>,
    cx: &App,
) -> Used {
    let settings = cx.model().workspace.read(cx).settings();
    let connection = connection.and_then(|id| settings.fleet.connection(id));
    let account = connection.map(|connection| &connection.account_id);
    let name = account.and_then(|id| Some(&settings.fleet.account(id)?.name));
    let parts = [Some(model), name.map(|name| name.as_ref())];
    let parts: Vec<&str> = parts
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect();
    let look = cx.look();
    Used {
        mark: ModelMark::of(provider, model),
        account: account.map(|id| account_color(settings.account_color(id), &look)),
        label: parts.join(" · "),
    }
}

/// The print of what a chat uses, framed in its account's color where that shows.
fn print_of(used: &Used, size: f32, framed: bool) -> El {
    print(&used.mark, size, used.account.filter(|_| framed))
}

/// The same with the sign of what works for another chat.
fn signed_of(used: &Used, size: f32, framed: bool, sign: Sign) -> El {
    signed(&used.mark, size, used.account.filter(|_| framed), sign)
}

/// How the chat `id` stands, whose messages `voice` holds, as its row among those in use shows it.
fn stands(
    id: &SharedString,
    voice: &Row,
    light: &Light,
    of: &Drawing,
    window: &Window,
    cx: &mut App,
) -> Stands {
    let Some(is) = Is::of(light, true) else {
        return Stands::default();
    };
    let own = cx.own();
    let just = just_came(id, is, of, window, cx);
    let since = {
        let model = cx.model();
        let told = light.by.as_ref();
        let told = told.and_then(|by| model.workspace.read(cx).row(by));
        let told = told.unwrap_or(voice);
        match is {
            Is::Hangs => model.computer.read(cx).waits_since(&told.id),
            _ => told.stands_since(),
        }
    };
    let since = since.filter(|_| !matches!(is, Is::Works | Is::Waits));
    let mut stands = Stands {
        is: Some(is),
        ago: since.map(|since| ago(cx.now() - since)),
        just,
        sub: false,
        bare: !own.row.print,
    };
    // It goes by the minutes where its row says them.
    if let Some(since) = since.filter(|_| stands.says_since(&own.row.way)) {
        stands.ago = Some(ago(minutes(cx) - since));
    }
    stands
}

/// A row that is no chat's, as a workflow's, in the color of what it does.
fn by_light(row: El, light: &Light) -> El {
    match Is::of(light, false) {
        Some(is) => row.class(is.class()),
        None => row,
    }
}

/// Whether the chat came to `is` a moment ago, before the eyes of whoever looks at its row: its marks grow in
/// then. That its reader saw what it came to is nothing that comes, nor what it came to while its row was folded away or
/// out of sight.
fn just_came(id: &SharedString, is: Is, of: &Drawing, window: &Window, cx: &App) -> bool {
    /// As long as what grows in takes, and a frame.
    const LASTS: Duration = Duration::from_millis(900);
    let now = cx.background_executor().now();
    let mut stage = of.stage.borrow_mut();
    let before = stage.stood.get(id).copied();
    let came = match before {
        Some((was, came)) if was == is => came,
        Some(_) if is != Is::Read && stage.in_sight.contains(id) && !window.was_unseen() => {
            Some(now)
        }
        _ => None,
    };
    stage.stood.insert(id.clone(), (is, came));
    came.is_some_and(|came| now.saturating_duration_since(came) < LASTS)
}

/// How long something runs since `began`, counted on while it is on screen.
fn runs(began: Option<format::Millis>, cx: &mut App) -> Option<El> {
    let passed = cx.clock() - began?;
    Some(el("time").child(time(passed as f64 / 1000.)))
}

fn began(reply: &Message) -> Option<format::Millis> {
    format::parse(&reply.created_at)
}

/// What a row that can be moved or has a menu does beside opening: the right button or the menu's key
/// opens that, a press may become a drag, and Alt with the arrows moves it.
fn answers(row: El, what: Of, of: &Drawing) -> El {
    let (list, menu) = (of.list.clone(), what.clone());
    let row = row.on_mouse_down(
        MouseButton::Right,
        move |event: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            open_menu(&menu, pointed(event.position), &list, window, cx);
        },
    );
    let moved = match &what {
        Of::Chat(id) => Some((super::lines::chat_key(id), id.clone())),
        _ => None,
    };
    let (list, key_of) = (of.list.clone(), moved.clone());
    let row = row.on_key_down(move |event: &KeyDownEvent, window, cx| {
        if asks_menu(event) {
            list.update(cx, |own, cx| own.open_menu_under(&what, window, cx));
            cx.stop_propagation();
        } else if let Some((key, _)) = &key_of
            && list.update(cx, |list, cx| list.key_moves(key, event, cx))
        {
            cx.stop_propagation();
        }
    });
    let Some((key, id)) = moved else { return row };
    let list = of.list.clone();
    row.on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| workspace.expects(&id, cx));
        list.update(cx, |list, _| list.press(&key, event));
    })
}

/// Has a short look at the chat `id` show while the pointer rests on its row. The list may have taken that along since
/// it was drawn: it lies where its line does there, known by `listed`.
fn peeked(row: El, id: &SharedString, listed: Option<(SharedString, &Shared)>) -> El {
    let (id, listed) = (id.clone(), listed.map(|(key, stage)| (key, stage.clone())));
    let drawn = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let own = drawn.clone();
    row.lies(move |bounds, _, _| own.set(bounds))
        .on_hover(move |on, window, cx| {
            let (listed, drawn) = (listed.clone(), drawn.clone());
            let lies = move || {
                let mut lies = drawn.get();
                if let Some((key, stage)) = &listed {
                    let [top, bottom] = stage.borrow().in_sight_at(key)?;
                    lies.origin.y = (top + bottom - lies.size.height) / 2.;
                }
                Some(lies)
            };
            peek::hovers(&id, lies, *on, window, cx)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        kit,
        look::{self, Tokens, ways::Hue},
        sidebar::lights::State,
        testing::{settle, stage},
    };
    use gpui_kit::{IntoElement as _, Rgba, TestAppContext, canvas};
    use serde_json::json;
    use std::{cell::RefCell, collections::BTreeMap};

    /// What works by itself has the ink its reader chose, or all they chose at once, the app's own work beside an
    /// idle chat aside. What is their turn is white, and a workflow that does nothing is as it always was.
    #[gpui_kit::test]
    fn names_have_the_inks_their_reader_chose(cx: &mut TestAppContext) {
        const WORKS: Option<State> = Some(State::Works);
        // The name of each, its row, what its chat does, and whether that is listed among those in use.
        const ROWS: [(&str, &str, Option<State>, bool); 11] = [
            ("works", "div.row", WORKS, true),
            ("waits", "div.row", Some(State::Waits(None)), true),
            ("limited", "div.row", Some(State::Waits(Some(0.5))), true),
            ("open", "div.row.on", WORKS, true),
            ("below", "div.row.sub", WORKS, true),
            ("yours", "div.row", None, true),
            ("done", "div.row", Some(State::Done), true),
            ("failed", "div.row", Some(State::Failed), true),
            ("aside", "div.row", WORKS, true),
            ("asks below", "div.row.sub", Some(State::Asks), true),
            ("workflow", "div.row", None, false),
        ];
        let seen: Rc<RefCell<BTreeMap<&str, Hsla>>> = Rc::default();
        let told = seen.clone();
        let (_, cx) = stage(cx, move |_, cx| {
            let own = cx.own();
            let rows = ROWS.map(|(name, sign, state, listed)| {
                let mut light = Light::works();
                (light.state, light.aside) = (state, name == "aside");
                let told = told.clone();
                let ink = canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        told.borrow_mut().insert(name, window.text_style().color);
                    },
                );
                let stands = Stands {
                    is: Is::of(&light, listed),
                    ..Stands::default()
                };
                let row = stands.row(el(sign), &own.row.way);
                row.key(name).child(el("button").put(ink))
            });
            kit::page(cx).children(rows).into_any_element()
        });
        let look = cx.update(|_, cx| cx.look());
        let Tokens {
            text,
            text_secondary: soft,
            text_muted: muted,
            text_quiet: quiet,
            ..
        } = *look;
        let blue = Rgba::try_from(Hue::Blue.css(crate::look::Mode::Dark))
            .unwrap()
            .into();
        let mixed = |one: Hsla, share: f32, other: Hsla| crate::look::mix(other, one, share);
        // At work, waiting, open and below another, which goes for all that do either.
        for (ways, [works, waits, open, below]) in [
            (json!(["grey"]), [quiet, quiet, soft, quiet]),
            (json!(["soft"]), [soft, soft, text, muted]),
            // One that only moves goes over names in a soft white.
            (json!(["sweep"]), [soft, soft, text, muted]),
            (json!(["white"]), [text, text, text, soft]),
            // In full color it is the same everywhere, and beside it what waits is quieter.
            (json!(["full"]), [blue, mixed(soft, 0.5, quiet), blue, blue]),
            (
                json!(["grey", "tint", "sweep"]),
                [
                    mixed(mixed(blue, 0.55, soft), 0.5, quiet),
                    mixed(soft, 0.5, quiet),
                    text,
                    mixed(mixed(blue, 0.4, muted), 0.5, quiet),
                ],
            ),
        ] {
            cx.update(|_, cx| look::set("row.way.work", ways.clone(), cx));
            settle(cx);
            let own = [
                works, waits, waits, open, below, text, text, text, text, text, soft,
            ];
            let seen = seen.borrow();
            for ((name, ..), due) in ROWS.iter().zip(own) {
                let (is, due) = (Rgba::from(seen[name]), Rgba::from(due));
                let off = [is.r - due.r, is.g - due.g, is.b - due.b];
                let near = off.iter().all(|off| off.abs() < 0.006);
                assert!(near, "{name} is {is:?} and not {due:?} by {ways}");
            }
        }
    }
}
