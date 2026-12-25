//! What can be done with a screen, in the one menu its row in the list and the `⋯` of its head open
//! (`MENUS.screenrow` of the design's page), and with a group of them (`MENUS.screengroup`).
use super::{
    calls::{Group, Listed},
    changes,
    groups::{self, group_of, parent_of},
    over, page, quiet,
    shelves::{Shelves, is_online},
    tree::{Item, Names, Tree},
};
use crate::{
    kit::{self, Child, Press, el, item},
    model::{HasModel, Place},
};
use gpui_kit::{App, SharedString, Window};
use std::rc::Rc;

type Goes = Rc<dyn Fn(Option<SharedString>, &mut Window, &mut App)>;

/// Where a menu was opened: a new group is named in its place in the list, or in a dialog.
#[derive(Clone, Copy, PartialEq)]
pub enum Asked {
    List,
    Head,
}

fn line() -> Child {
    el("hr").into()
}

/// Opens the menu of the screen `id` at the button of its head, or puts it away.
pub fn open_more(id: &SharedString, press: &Press, window: &mut Window, cx: &mut App) {
    let id = id.clone();
    kit::menu("screenrow", press).label("Screen").ends().open(
        move |window, cx| {
            let place = cx.model().nav.read(cx).place();
            if !matches!(place, Place::Screen { id: shown, .. } if *shown == id) {
                // It goes with its screen.
                window.defer(cx, kit::close_menu);
                return Vec::new();
            }
            of_screen(&id, Asked::Head, cx)
        },
        window,
        cx,
    );
}

/// The groups something of `environment` can be in, the one it is `now` in checked, and none. `moving` is
/// that itself, where it is a group.
fn places(
    environment: &str,
    now: Option<SharedString>,
    moving: Option<&str>,
    usable: bool,
    into: Goes,
    cx: &mut App,
) -> Vec<Child> {
    let all = Shelves::of(cx).read(cx).groups();
    let all = groups::destinations(&all, environment, moving).into_iter();
    let goes = |to: Option<SharedString>| {
        let (into, now) = (into.clone(), now.clone());
        move |window: &mut Window, cx: &mut App| {
            if to != now {
                into(to.clone(), window, cx);
            }
        }
    };
    let named = all.map(|place| {
        item(place.name)
            .note(place.within.join(" › "))
            .on(now.as_ref() == Some(&place.group))
            .off(!usable)
            .press(goes(Some(place.group)))
            .into()
    });
    let mut list: Vec<Child> = named.collect();
    let none = item("None").on(now.is_none()).off(!usable);
    list.push(none.press(goes(None)).into());
    list
}

/// What can be done with something of the list.
pub fn of_item(of: &Item, cx: &mut App) -> Vec<Child> {
    match of {
        Item::Screen(id) => of_screen(id, Asked::List, cx),
        Item::Group(id) => {
            let mut groups = Shelves::of(cx).read(cx).groups().into_iter();
            let group = groups.find(|group| group.id == *id);
            group.map_or_else(Vec::new, |group| of_group(&group, cx))
        }
    }
}

/// What can be done with the screen `id`.
fn of_screen(id: &SharedString, from: Asked, cx: &mut App) -> Vec<Child> {
    let Some(screen) = page::listed(id, cx) else {
        return vec![quiet("status", "This screen is gone.").into()];
    };
    let environment = screen.environment_id.clone();
    let online = is_online(&environment, cx);
    let chat = screen.conversation_id.clone();
    let has_chat = cx.model().workspace.read(cx).row(&chat).is_some();
    let opens = item("Change it in its chat")
        .icon("message-circle")
        .off(!has_chat);
    let named = id.clone();
    let rename = item("Rename").icon("pencil").off(!online);
    let mut all: Vec<Child> = vec![
        opens
            .press(move |_, cx| {
                let nav = cx.model().nav.clone();
                nav.update(cx, |nav, cx| nav.go(Place::Chat(chat.clone()), cx));
            })
            .into(),
        rename
            .press(move |window, cx| changes::rename(&named, window, cx))
            .into(),
    ];
    let shelves = Shelves::of(cx);
    if shelves.read(cx).is_grouped(&environment, cx) {
        let now = group_of(&shelves.read(cx).groups(), &screen);
        let moved = Item::Screen(id.clone());
        let into: Goes = Rc::new(move |to, _, cx| {
            let tree = Tree::of(cx);
            tree.update(cx, |tree, cx| {
                tree.move_into(&moved, to, from == Asked::List, cx)
            });
        });
        all.push(line());
        all.push(over("In group").into());
        all.extend(places(&environment, now.clone(), None, online, into, cx));
        let new = item("New group").icon("plus").off(!online);
        all.push(new.press(makes_group(&screen, now, from)).into());
    }
    all.push(line());
    let gone = id.clone();
    let delete = item("Delete").icon("trash").danger().off(!online);
    all.push(
        delete
            .press(move |window, cx| changes::ask_to_delete(&gone, window, cx))
            .into(),
    );
    all
}

/// Makes a group beside the screen, in the group it is `now` in, that holds it.
fn makes_group(
    screen: &Listed,
    now: Option<SharedString>,
    from: Asked,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let (id, environment) = (screen.id.clone(), screen.environment_id.clone());
    move |window, cx| match from {
        Asked::Head => changes::new_group(&id, &environment, now.clone(), window, cx),
        Asked::List => {
            let names = Names::New {
                parent: now.clone(),
                holds: Some(id.clone()),
            };
            let tree = Tree::of(cx);
            tree.update(cx, |tree, cx| {
                tree.name(names, environment.clone(), window, cx)
            });
        }
    }
}

/// What can be done with a group.
fn of_group(group: &Group, cx: &mut App) -> Vec<Child> {
    let environment = group.environment_id.clone();
    let online = is_online(&environment, cx);
    let names = |names: Names| {
        let environment = environment.clone();
        move |window: &mut Window, cx: &mut App| {
            let (names, environment) = (names.clone(), environment.clone());
            let tree = Tree::of(cx);
            tree.update(cx, |tree, cx| tree.name(names, environment, window, cx));
        }
    };
    let old = Names::Old {
        group: group.id.clone(),
        name: group.name.clone(),
    };
    let new = Names::New {
        parent: Some(group.id.clone()),
        holds: None,
    };
    let gone = group.clone();
    let mut all: Vec<Child> = vec![
        item("Rename")
            .icon("pencil")
            .off(!online)
            .press(names(old))
            .into(),
        item("New group inside")
            .icon("plus")
            .off(!online)
            .press(names(new))
            .into(),
        item("Ungroup")
            .icon("layers")
            .off(!online)
            .press(move |_, cx| {
                let tree = Tree::of(cx);
                tree.update(cx, |tree, cx| tree.ungroup(&gone, cx));
            })
            .into(),
    ];
    let now = parent_of(&Shelves::of(cx).read(cx).groups(), group);
    let moved = Item::Group(group.id.clone());
    let into: Goes = Rc::new(move |to, _, cx| {
        let tree = Tree::of(cx);
        tree.update(cx, |tree, cx| tree.move_into(&moved, to, true, cx));
    });
    let moving = Some(&*group.id);
    let others = places(&environment, now, moving, online, into, cx);
    // One with no other to go into is at the top already.
    if others.len() > 1 {
        all.push(line());
        all.push(over("In group").into());
        all.extend(others);
    }
    all
}
