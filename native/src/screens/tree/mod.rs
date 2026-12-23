//! The screens of the sidebar's Screens tab as a tree (ScreenTree.svelte): under each computer its
//! groups, each holding its own groups and screens, and the screens in no group. A computer's or a
//! group's New group, a screen's or a group's menu and a drag move screens and groups into groups, which
//! the computer that keeps them keeps. rows.rs draws it of what parts.rs has, naming.rs names a group
//! in its place, menu.rs is the menu, and drag.rs moves things by hand.
mod drag;
mod menu;
mod naming;
mod parts;
mod rows;

use super::{
    calls::{Group, Grouped, Listed, Regroup},
    groups::{self, parent_of, with_those_above},
    shelves::Shelves,
};
use crate::model::{HasModel, Place};
use drag::{Drag, Item, Press, Returning, Zone};
use gpui_kit::{
    App, AppContext as _, Bounds, Context, Entity, FocusHandle, Global, Pixels, ScrollHandle,
    SharedString, Size, Subscription, Task, Window, point, px,
};
use menu::Opened;
use naming::Naming;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
};

/// What a menu is of.
#[derive(Clone, Debug, PartialEq)]
enum Subject {
    Screen(Listed),
    Group(Group),
}

impl Subject {
    fn item(&self) -> Item {
        match self {
            Self::Screen(screen) => Item::Screen(screen.id.clone()),
            Self::Group(group) => Item::Group(group.id.clone()),
        }
    }

    fn environment(&self) -> &SharedString {
        match self {
            Self::Screen(screen) => &screen.environment_id,
            Self::Group(group) => &group.environment_id,
        }
    }
}

struct OpenMenu {
    of: Subject,
    /// The computer it is under, by its id and its name.
    computer: groups::Computer,
    opened: Entity<Opened>,
    /// Where the list was scrolled to, and how large the window was: it closes as either changes.
    scrolled: Pixels,
    window: Size<Pixels>,
}

/// Where the parts of the tree stand, as they were last laid out.
#[derive(Default)]
struct Laid {
    /// By what each is called: a computer, a group's heading, a screen.
    rows: HashMap<SharedString, Bounds<Pixels>>,
    zones: Vec<Zone>,
}

pub struct Tree {
    /// What the user searches the tab for.
    search: SharedString,
    /// The computers and groups folded away.
    folded: HashSet<SharedString>,
    naming: Option<Naming>,
    /// How often something was named.
    named: usize,
    menu: Option<OpenMenu>,
    press: Option<Press>,
    drag: Option<Drag>,
    returning: Option<Returning>,
    /// The last press became a drag, whose click means nothing.
    dragged: bool,
    laid: Rc<RefCell<Laid>>,
    handles: HashMap<SharedString, FocusHandle>,
    /// What gets the keyboard, and comes into view, once it is drawn.
    wanted: Option<SharedString>,
    /// Escape puts back what is dragged, wherever the keyboard is.
    escapes: Option<Subscription>,
}

struct Own(Entity<Tree>);

impl Global for Own {}

/// What scrolls the list the tree stands in.
struct Scrolls(ScrollHandle);

impl Global for Scrolls {}

/// Has the tree reveal what gets the keyboard, and what is dragged go on past the edges, by `handle`,
/// which scrolls the list it stands in.
pub fn scrolled_by(handle: &ScrollHandle, cx: &mut App) {
    cx.set_global(Scrolls(handle.clone()));
}

fn scroller(cx: &App) -> Option<ScrollHandle> {
    cx.try_global::<Scrolls>().map(|scrolls| scrolls.0.clone())
}

/// How far the list is scrolled.
fn scrolled(cx: &App) -> Pixels {
    scroller(cx).map_or(px(0.), |handle| -handle.offset().y)
}

/// The key a computer is folded by, and a group of it.
fn fold_of(computer: &str, group: Option<&str>) -> SharedString {
    match group {
        Some(group) => format!("{computer}/{group}").into(),
        None => computer.to_owned().into(),
    }
}

impl Tree {
    /// The app's own, which any window shows as it was left.
    pub fn of(cx: &mut App) -> Entity<Self> {
        if let Some(Own(tree)) = cx.try_global::<Own>() {
            return tree.clone();
        }
        let (shelves, model) = (Shelves::of(cx), cx.model().clone());
        let tree = cx.new(|cx| {
            cx.observe(&shelves, |_, _, cx| cx.notify()).detach();
            // Which screen is open, and which computers can be reached.
            cx.observe(&model.nav, |_, _, cx| cx.notify()).detach();
            cx.observe(&model.accounts, |_, _, cx| cx.notify()).detach();
            Self {
                search: SharedString::default(),
                folded: HashSet::new(),
                naming: None,
                named: 0,
                menu: None,
                press: None,
                drag: None,
                returning: None,
                dragged: false,
                laid: Rc::default(),
                handles: HashMap::new(),
                wanted: None,
                escapes: None,
            }
        });
        cx.set_global(Own(tree.clone()));
        tree
    }

    /// Shows what `search` finds.
    pub fn look_for(&mut self, search: &str, cx: &mut Context<Self>) {
        if self.search != search {
            self.search = search.to_owned().into();
            cx.notify();
        }
    }

    fn searches(&self) -> bool {
        !self.search.trim().is_empty()
    }

    fn is_folded(&self, key: &str) -> bool {
        self.folded.contains(key)
    }

    fn fold(&mut self, key: &SharedString, cx: &mut Context<Self>) {
        // The click that ends a drag folds nothing.
        if self.dragged {
            return;
        }
        if !self.folded.remove(key) {
            self.folded.insert(key.clone());
        }
        cx.notify();
    }

    /// Shows a group with those it is in and its computer, so that what goes there shows.
    fn reveal(&mut self, computer: &str, group: Option<&str>, groups: &[Group]) {
        self.folded.remove(&fold_of(computer, None));
        for id in group.map_or_else(Vec::new, |id| with_those_above(groups, id)) {
            self.folded.remove(&fold_of(computer, Some(&id)));
        }
    }

    fn handle(&mut self, key: &SharedString, cx: &mut App) -> FocusHandle {
        let handle = self.handles.entry(key.clone());
        let handle = handle.or_insert_with(|| cx.focus_handle().tab_stop(true));
        handle.clone()
    }

    fn open_screen(&mut self, screen: &Listed, cx: &mut Context<Self>) {
        if self.dragged {
            return;
        }
        let place = Place::Screen {
            environment: screen.environment_id.clone(),
            id: screen.id.clone(),
        };
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(place, cx));
    }

    fn fail(&self, error: SharedString, cx: &mut App) {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.tell(error, cx));
    }

    fn regroup(
        environment: &str,
        change: &Regroup,
        cx: &mut App,
    ) -> Task<Result<Grouped, SharedString>> {
        let shelves = Shelves::of(cx);
        shelves.update(cx, |shelves, cx| shelves.regroup(environment, change, cx))
    }

    /// Says why a change did not happen, if it does not.
    fn tell_failure(&self, change: Task<Result<Grouped, SharedString>>, cx: &mut Context<Self>) {
        cx.spawn(async move |tree, cx| {
            if let Err(error) = change.await {
                let _ = tree.update(cx, |tree, cx| tree.fail(error, cx));
            }
        })
        .detach();
    }

    /// Takes a group away and leaves what it held a level up.
    fn ungroup(&mut self, computer: &SharedString, group: &Group, cx: &mut Context<Self>) {
        let groups = Shelves::of(cx).read(cx).groups();
        let parent = parent_of(&groups, group);
        let change = Regroup::Delete {
            group: group.id.clone(),
        };
        let asked = Self::regroup(&group.environment_id, &change, cx);
        let computer = computer.clone();
        cx.spawn(async move |tree, cx| {
            let answer = asked.await;
            let _ = tree.update(cx, |tree, cx| match answer {
                Ok(_) => {
                    let groups = Shelves::of(cx).read(cx).groups();
                    tree.reveal(&computer, parent.as_deref(), &groups);
                    tree.wanted = Some(match parent {
                        Some(parent) => Item::Group(parent).key(),
                        None => rows::computer_key(&computer),
                    });
                    cx.notify();
                }
                Err(error) => tree.fail(error, cx),
            });
        })
        .detach();
    }

    /// Moves a screen or a group into a group, or to the top of its computer where that is none.
    fn move_into(
        &mut self,
        computer: &str,
        item: &Item,
        into: Option<SharedString>,
        follows: bool,
        cx: &mut Context<Self>,
    ) {
        let shelves = Shelves::of(cx);
        let (groups, environment) = {
            let shelves = shelves.read(cx);
            let groups = shelves.groups();
            let environment = match item {
                Item::Screen(id) => shelves
                    .listed(id)
                    .map(|screen| screen.environment_id.clone()),
                Item::Group(id) => groups
                    .iter()
                    .find(|group| group.id == *id)
                    .map(|group| group.environment_id.clone()),
            };
            (groups, environment)
        };
        let Some(environment) = environment else {
            return;
        };
        self.reveal(computer, into.as_deref(), &groups);
        let change = match item {
            Item::Screen(id) => Regroup::MoveScreen {
                id: id.clone(),
                group: into,
            },
            Item::Group(id) => Regroup::MoveGroup {
                group: id.clone(),
                parent: into,
            },
        };
        let moved = Self::regroup(&environment, &change, cx);
        self.tell_failure(moved, cx);
        if follows {
            self.wanted = Some(item.key());
        }
        cx.notify();
    }

    /// Gives what was wanted the keyboard, and brings it into view, now that it is where it is.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.wanted.clone() else {
            return;
        };
        let place = self.laid.borrow().rows.get(&key).copied();
        let Some(place) = place else {
            // It is not there: nothing takes the keyboard.
            self.wanted = None;
            return;
        };
        self.wanted = None;
        let handle = self.handle(&key, cx);
        window.defer(cx, move |window, cx| handle.focus(window, cx));
        if let Some(scroll) = scroller(cx) {
            let view = scroll.bounds();
            let by = match () {
                () if place.top() < view.top() => place.top() - view.top(),
                () if place.bottom() > view.bottom() => place.bottom() - view.bottom(),
                () => return,
            };
            let offset = scroll.offset();
            scroll.set_offset(point(offset.x, offset.y - by));
            cx.notify();
        }
    }
}

#[cfg(test)]
impl Tree {
    /// Gives what is called `key` the keyboard.
    pub fn wants(&mut self, key: &str, cx: &mut Context<Self>) {
        self.wanted = Some(key.to_owned().into());
        cx.notify();
    }
}
