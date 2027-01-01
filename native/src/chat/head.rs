//! The head of a chat: its project, its name, which can be changed there, its branch and what it belongs
//! to, and a bar of buttons its reader made up of the pieces there are. That of a sub-agent has the project of
//! its chat and what can be done with it alone.
use super::{agent_menu, open_agent_menu, open_chat, open_find};
use crate::{
    comparisons, composer,
    frame::{self, At, Fit, keys, window_keys},
    history,
    kit::{El, Press, el, folder_icon, ib, icon, item, menu, menu_here, renames},
    look::{HasLook, arranged::Tab},
    model::{HasModel, Row, Start},
    sidebar,
    ui::{self, Drags as _},
    workflows, worktrees,
};
use gpui_kit::{
    App, AppContext as _, Entity, Focusable as _, MouseButton, MouseDownEvent, SharedString,
    Subscription, Window,
    base::input::{InputEvent, InputState},
    prelude::*,
};
use serde_json::Value;

/// The name of a chat being changed.
pub struct Naming {
    chat: SharedString,
    was: SharedString,
    input: Entity<InputState>,
    _hears: Subscription,
}

impl Naming {
    fn new(chat: &SharedString, was: SharedString, window: &mut Window, cx: &mut App) -> Self {
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            input.set_value(was.clone(), window, cx);
            input
        });
        let hears = window.subscribe(&input, cx, |input, event: &InputEvent, window, cx| {
            match event {
                // The menu of the field has the keyboard only for a moment.
                InputEvent::Blur if ui::has_its_menu(&input.focus_handle(cx), window, cx) => {}
                InputEvent::Blur => named(true, cx),
                InputEvent::PressEnter { .. } => {
                    composer::focus(cx);
                    named(true, cx);
                }
                _ => {}
            }
        });
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        Self {
            chat: chat.clone(),
            was,
            input,
            _hears: hears,
        }
    }
}

/// The name that is being changed is done with, and stands where `kept`.
fn named(kept: bool, cx: &mut App) {
    let frame = cx.model().frame.clone();
    if !frame.read(cx).naming {
        return;
    }
    frame.update(cx, |frame, cx| {
        frame.naming = false;
        cx.notify();
    });
    let Some(page) = super::page::shown(cx) else {
        return;
    };
    let done = page.update(cx, |page, _| page.naming.take());
    let Some(done) = done.filter(|_| kept) else {
        return;
    };
    let name = done.input.read(cx).value().trim().to_owned();
    if name.is_empty() || name == *done.was {
        return;
    }
    let workspace = cx.model().workspace.clone();
    workspace.update(cx, |workspace, cx| {
        // It keeps its place in the lists, and no agent that is naming it takes the name away.
        let change = |raw: &mut serde_json::Map<String, Value>| {
            raw.insert("title".into(), name.clone().into());
            raw.insert("titleStatus".into(), "generated".into());
            raw.remove("titleSource");
        };
        workspace.change_chat(&done.chat, change, cx);
    });
}

/// The window goes elsewhere: a name that is being changed is saved as it is written by then, also where the keyboard
/// led there and never left its field.
pub fn ends_naming(cx: &mut App) {
    named(true, cx);
}

/// The field its name is changed in, while it is.
pub(super) fn naming(
    kept: &mut Option<Naming>,
    row: &Row,
    window: &mut Window,
    cx: &mut App,
) -> Option<El> {
    if !cx.model().frame.read(cx).naming {
        *kept = None;
        return None;
    }
    let is_of = kept.as_ref().is_some_and(|kept| kept.chat == row.id);
    if !is_of {
        *kept = Some(Naming::new(&row.id, row.title.clone(), window, cx));
    }
    let input = kept.as_ref()?.input.clone();
    let field = renames(&input, "Name of the chat", cx)
        .class("named")
        .key("naming");
    Some(field.capture_key_down(|event, _, cx| {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            named(false, cx);
        }
    }))
}

/// Where a chat works, in the head.
struct Works {
    icon: El,
    computer: Option<SharedString>,
    name: SharedString,
    path: Option<SharedString>,
    /// The folder is one of this computer's own.
    here: bool,
}

fn works(row: &Row, cx: &mut App) -> Works {
    let icons = sidebar::folder_icons(cx);
    let workspace = cx.model().workspace.read(cx);
    let settings = workspace.settings();
    let location = row.location.as_ref().filter(|own| own.has_folder());
    let here = workspace.installation().map(|own| own.computer_id.clone());
    let computer = row.location.as_ref().and_then(|own| {
        let id = settings.fleet.computer_of(own);
        let elsewhere = here.as_ref() != Some(&id);
        let views = settings.fleet.computer_views();
        let known = views.into_iter().find(|view| view.id == id && elsewhere);
        known.map(|view| view.name)
    });
    let Some(location) = location else {
        return Works {
            icon: icon("message-circle", 15.),
            computer,
            name: "No folder".into(),
            path: None,
            here: false,
        };
    };
    let name = location.path.trim_end_matches(['/', '\\']);
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name).to_owned();
    let chosen = icons.of(location);
    Works {
        icon: folder_icon(chosen, 15.),
        computer,
        name: name.into(),
        // A folder inside a distribution is none the file manager opens by its own path.
        here: here.as_ref() == Some(&location.computer_id) && location.path.contains(':'),
        path: Some(location.path.clone()),
    }
}

/// What a press on its project opens.
fn project_menu(
    press: &Press,
    row: &Row,
    (name, path, here): (SharedString, Option<SharedString>, bool),
    window: &mut Window,
    cx: &mut App,
) {
    let row = row.clone();
    menu("project", press).label("Project").open(
        move |_, _| {
            let mut all = Vec::new();
            if let Some(path) = &path {
                let own = el("code").child(path.clone());
                all.push(el("div.menu-note").child(own).into());
            }
            let new = match &path {
                Some(_) => format!("New chat in {name}"),
                None => "New chat".into(),
            };
            let location = row.location.clone();
            all.push(
                item(new)
                    .icon("plus")
                    .press(move |_, cx| {
                        let start = Start {
                            location: location.clone(),
                            ..Start::default()
                        };
                        composer::new_chat(start, cx);
                    })
                    .into(),
            );
            if let Some(path) = path.clone() {
                let shown = path.clone();
                all.push(
                    item("Copy the path")
                        .icon("copy")
                        .press(move |_, cx| crate::kit::copy(path.to_string(), cx))
                        .into(),
                );
                if here {
                    all.push(
                        item("Show in the file manager")
                            .icon("folder")
                            .press(move |_, cx| crate::desktop::reveal(&shown, cx))
                            .into(),
                    );
                }
            }
            all
        },
        window,
        cx,
    );
}

/// The head of the chat `row`.
pub(super) fn head(row: &Row, naming: Option<El>, window: &mut Window, cx: &mut App) -> El {
    drawn(row, naming, None, window, cx)
}

/// The head of the comparison whose runs show side by side, by its first run: what can be done with it
/// comes before what can be done with any chat.
pub(super) fn head_of_runs(
    row: &Row,
    naming: Option<El>,
    acts: Vec<El>,
    window: &mut Window,
    cx: &mut App,
) -> El {
    drawn(row, naming, Some(acts), window, cx)
}

/// The project of the chat `row`, where its reader has it in the head.
fn project(row: &Row, window: &Window, cx: &mut App) -> Option<El> {
    if !cx.own().head_project {
        return None;
    }
    let works = works(row, cx);
    let computer = works.computer.as_ref();
    let words = match computer.filter(|_| !Fit::of(window).phone()) {
        Some(computer) => format!("{computer} / {}", works.name),
        None => works.name.to_string(),
    };
    let row = row.clone();
    let (named, path, here) = (works.name.clone(), works.path.clone(), works.here);
    let own = el("button.where")
        .key("project")
        .title(works.path.clone().unwrap_or("No folder".into()))
        .child(works.icon)
        .child(el("span").child(words));
    Some(own.press(move |press, window, cx| {
        project_menu(press, &row, (named.clone(), path.clone(), here), window, cx);
    }))
}

/// A control of the head as a press reaches it. The system takes a press for one on the bar wherever that shows
/// through, and moves the window by it: a control shuts the bar out, and so opens the menu of the other button,
/// `asks`, itself. While something is `dragged` over the window nothing is pressed, and the chat takes that
/// wherever it is dropped.
fn reaches(
    control: El,
    dragged: bool,
    asks: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> El {
    match dragged {
        true => control,
        false => control.occlude().on_mouse_down(MouseButton::Right, asks),
    }
}

/// What the head begins with where no tabs stand above. What goes back has a list of its own for the other button.
fn begins(
    dragged: bool,
    asks: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> Vec<El> {
    if frame::tabbed(window, cx) {
        return Vec::new();
    }
    let [list, back] = frame::leading(window, cx);
    let list = list.map(|own| reaches(own, dragged, asks));
    let back = back.map(|own| if dragged { own } else { own.occlude() });
    list.into_iter().chain(back).collect()
}

/// The head of the sub-agent `id` of the chat `row`, called `name` by the agent that gave it its task. Whose it
/// is stands in the line under it.
pub(super) fn head_of_agent(
    row: &Row,
    id: &SharedString,
    name: SharedString,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let tabbed = frame::tabbed(window, cx);
    let (chat, own) = (row.id.clone(), id.clone());
    let asks = move |event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
        open_agent_menu(&chat, &own, Some("header"), event, window, cx);
    };
    let dragged = cx.has_active_drag();
    let reached = |control: El| reaches(control, dragged, asks.clone());
    let project = project(row, window, cx);
    let slash = project.is_some().then(|| el("em").child("/"));
    let title = el("div.title")
        .children(project.map(reached))
        .children(slash)
        .child(el("b.named").role("heading").child(name));
    let (chat, own) = (row.id.clone(), id.clone());
    let more = ib("ellipsis", "More")
        .key("more")
        .press(move |press, window, cx| {
            let (chat, own) = (chat.clone(), own.clone());
            menu("agent", press).ends().label("Sub-agent").open(
                move |window, cx| agent_menu(&chat, &own, None, window, cx),
                window,
                cx,
            );
        });
    let bar = el("div.bar")
        .child(more)
        .children(piece("panel", row, window, cx));
    el("header.head")
        .key("chat/head")
        .drags_window()
        .children(begins(dragged, asks.clone(), window, cx))
        .child(title)
        .child(reached(bar))
        .children((!tabbed).then(|| window_keys(window)).flatten())
        .on_mouse_down(MouseButton::Right, asks)
}

fn drawn(
    row: &Row,
    naming: Option<El>,
    runs: Option<Vec<El>>,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let phone = Fit::of(window).phone();
    let tabbed = frame::tabbed(window, cx);
    let own = cx.own();
    let id = row.id.clone();
    let asks = move |event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
        let id = id.clone();
        menu_here("chat", event.position).label("Chat").open(
            move |window, cx| sidebar::chat_menu(&id, None, Some("header"), window, cx),
            window,
            cx,
        );
    };
    let dragged = cx.has_active_drag();
    let reached = |control: El| reaches(control, dragged, asks.clone());
    let project = project(row, window, cx);
    let slash = project.is_some().then(|| el("em").child("/"));
    let name = match naming {
        // Its field has a menu of its own, where that of the chat would take the keyboard from it and so end the change.
        Some(field) if dragged => field,
        Some(field) => field.occlude(),
        None => reached(
            el("button.named")
                .key("name")
                .title(format!("{}. Press to rename", row.title))
                .child(row.title.clone())
                .press(|_, _, cx| {
                    let frame = cx.model().frame.clone();
                    frame.update(cx, |frame, cx| {
                        frame.naming = true;
                        cx.notify();
                    });
                }),
        ),
    };
    let chips = (!phone && runs.is_none()).then(|| chips(row, cx));
    let title = el("div.title")
        .children(project.map(reached))
        .children(slash)
        .child(name)
        .children(chips.into_iter().flatten().map(reached));
    let list: Vec<String> = match phone {
        true => vec!["more".into(), "panel".into()],
        false => own.head.clone(),
    };
    // Its runs have branches, times and a side panel of their own.
    let of_all = |name: &&String| runs.is_none() || matches!(name.as_str(), "archive" | "more");
    let own = list.iter().filter(of_all);
    let own: Vec<El> = own
        .filter_map(|name| piece(name, row, window, cx))
        .collect();
    let bar = el("div.bar")
        .children(runs.into_iter().flatten())
        .children(own);
    let whole = el("header.head").key("chat/head");
    let whole = match tabbed {
        true => whole,
        false => frame::clear(whole, window, cx),
    };
    whole
        .drags_window()
        .children(begins(dragged, asks.clone(), window, cx))
        .child(title)
        .child(reached(bar))
        .children((!tabbed).then(|| window_keys(window)).flatten())
        .on_mouse_down(MouseButton::Right, asks)
}

/// What it belongs to: its branch, the workflow or the comparison it is of, and the chat that started it where it
/// stands apart from that. One that works for it says so in the line under the head (`whose.rs`).
fn chips(row: &Row, cx: &mut App) -> Vec<El> {
    let chip = |key: &'static str, mark: &str, words: SharedString| {
        el("button.branch-chip")
            .key(key)
            .child(icon(mark, 13.))
            .child(el("span").child(words))
    };
    let mut chips: Vec<El> = worktrees::chip(row, cx).into_iter().collect();
    let run = workflows::run_of(&row.id, cx);
    if let Some(run) = run.filter(|_| !workflows::read_only(&row.id, cx)) {
        let (id, mark) = (
            run.id.clone(),
            if run.dynamic { "target" } else { "workflow" },
        );
        let own = chip("of-workflow", mark, run.title.clone());
        chips.push(own.press(move |_, _, cx| workflows::open(&id, cx)));
    }
    let workspace = cx.model().workspace.read(cx);
    let mut comparisons = workspace.settings().comparisons.iter();
    let place = comparisons.find_map(|comparison| {
        let mut runs = comparison.runs.iter();
        let at = runs.position(|run| run.conversation_id == row.id)?;
        Some((comparison, at))
    });
    if let Some((comparison, at)) = place {
        let words = format!("Run {} of {}", at + 1, comparison.runs.len());
        let id = comparison.id.clone();
        let own = chip("of-comparison", "columns-3", words.into()).title("Back to the comparison");
        chips.push(own.press(move |_, _, cx| comparisons::open(&id, cx)));
    }
    let starter = row.started_by.as_ref().filter(|by| by.apart == Some(true));
    let starter = starter.and_then(|by| workspace.row(&by.chat_id));
    if let Some(starter) = starter {
        let words = format!("Started by {}", starter.title);
        let id = starter.id.clone();
        let own = chip("of-chat", "message-circle", words.into());
        chips.push(own.press(move |_, _, cx| open_chat(id.clone(), cx)));
    }
    chips
}

/// The piece `name` of the head's bar, where it has something to do with this chat.
fn piece(name: &str, row: &Row, window: &mut Window, cx: &mut App) -> Option<El> {
    let id = row.id.clone();
    let does = |act: fn(&SharedString, &mut App)| {
        let id = id.clone();
        move |_: &Press, _: &mut Window, cx: &mut App| act(&id, cx)
    };
    let opens = |tab: Tab, kind: &'static str| {
        move |_: &Press, _: &mut Window, cx: &mut App| {
            let at = (!kind.is_empty()).then(|| At::new(kind));
            frame::show_in_panel(tab, at, cx);
        }
    };
    let key = |does: keys::Does, cx: &App| keys::of(does, cx);
    Some(match name {
        "pr" => return super::pulls(row, cx),
        "archive" => match row.archived {
            true => ib("inbox", "Back to Chats")
                .key("archive")
                .press(does(sidebar::bring_back)),
            false => {
                let name = format!("Move to history ({})", key(keys::Does::Away, cx));
                ib("archive", name)
                    .key("archive")
                    .disabled(!sidebar::can_archive(&id, cx))
                    .press(does(|id, cx| _ = sidebar::archive(id, cx)))
            }
        },
        "snooze" => {
            let away = sidebar::snoozed(&id, cx).is_some();
            let name = if away { "Do not snooze" } else { "Snooze" };
            ib("alarm-clock", name)
                .key("snooze")
                .class_if(away, "is-on")
                .disabled(!away && row.running().is_some())
                .press(does(match away {
                    true => sidebar::end_snooze,
                    false => sidebar::snooze,
                }))
        }
        "pin" => {
            let on = sidebar::pinned(&id, cx);
            ib("pin", if on { "Unpin" } else { "Pin" })
                .key("pin")
                .class_if(on, "is-on")
                .pressed(on)
                .press(does(sidebar::pin))
        }
        "flow" => ib("workflow", "Make a workflow")
            .key("make-workflow")
            .disabled(!workflows::can_convert(&id, cx))
            .press(|_, window, cx| workflows::make_of_shown(window, cx)),
        "fork" => ib("git-fork", "Fork")
            .key("fork")
            .disabled(history::is_busy(&id, cx))
            .press(does(|id, cx| history::fork(id, None, cx))),
        "time" => ib("clock", "Time and cost")
            .key("time")
            .press(opens(Tab::Work, "time")),
        "context" => ib("book-open", "What the model reads")
            .key("context")
            .press(opens(Tab::Context, "")),
        "instructions" => ib("sliders-horizontal", "Instructions")
            .key("instructions")
            .press(opens(Tab::Details, "")),
        "find" => ib(
            "search",
            format!("Find in chat ({})", key(keys::Does::Find, cx)),
        )
        .key("find")
        .press(|_, _, cx| open_find(cx)),
        "more" => ib("ellipsis", "More")
            .key("more")
            .press(move |press, window, cx| {
                let id = id.clone();
                menu("chat", press).ends().label("Chat").open(
                    move |window, cx| sidebar::chat_menu(&id, None, None, window, cx),
                    window,
                    cx,
                );
            }),
        "panel" => {
            let fit = Fit::of(window);
            let on = cx.model().frame.read(cx).shows_panel(&id, fit, cx);
            ib(
                "panel-right",
                format!("Side panel ({})", key(keys::Does::Panel, cx)),
            )
            .key("side-panel")
            .class_if(on, "is-on")
            .pressed(on)
            .press(|_, window, cx| frame::toggle_panel(window, cx))
        }
        "customize" => {
            let on = cx.model().frame.read(cx).edit.is_some();
            ib("paintbrush", "Customize")
                .key("customize")
                .class_if(on, "is-on")
                .press(|_, _, cx| frame::customize("", cx))
        }
        _ => return None,
    })
}
