//! The screens of every computer as the list at the side holds them (`LISTED.screens` of the design's
//! page): their groups by name, each holding its own groups and screens, and then those in none. A
//! group's or a screen's menu (menus.rs), New group and a drag move screens and groups into groups,
//! which the computer that keeps them keeps. rows.rs draws it, naming.rs names a group in its place,
//! and drag.rs moves things by hand.
mod drag;
mod naming;
mod parts;
mod rows;

pub use drag::Item;
pub use naming::Names;

use super::{
    calls::{Group, Grouped, Regroup},
    groups::{parent_of, with_those_above},
    menus,
    shelves::Shelves,
};
use crate::{
    frame,
    kit::{self, menu_here},
    model::{HasModel, Place},
};
use drag::{Drag, Press, Returning, Zone};
use gpui_kit::{
    App, AppContext as _, Bounds, Context, Entity, FocusHandle, Global, Pixels, Point,
    ScrollHandle, SharedString, Subscription, Task, Window, point, px,
};
use naming::Naming;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
};

/// What a group is named in, and what begins one, among the things of the list.
const NAMING: &str = "screens/naming";
const NEW_GROUP: &str = "screens/new";
/// The menus of what stands in it.
const MENUS: [&str; 2] = ["screenrow", "screengroup"];

/// Where the parts of the list stand, as they were last laid out.
#[derive(Default)]
struct Laid {
    /// By what each is called: a group's heading, a screen, the field a group is named in.
    rows: HashMap<SharedString, Bounds<Pixels>>,
    zones: Vec<Zone>,
}

/// Something that comes into view once it is drawn, and gets the keyboard where it is asked to.
#[derive(Clone, Debug)]
enum Wanted {
    Keyboard(SharedString),
    Sight(SharedString),
}

pub struct Tree {
    /// What the user searches the list for.
    search: SharedString,
    /// The groups folded away.
    folded: HashSet<SharedString>,
    naming: Option<Naming>,
    /// How often something was named.
    named: usize,
    /// How far the list was scrolled as the menu of a row opened, which closes as that changes.
    menu: Option<Pixels>,
    press: Option<Press>,
    drag: Option<Drag>,
    returning: Option<Returning>,
    /// The last press became a drag, whose click means nothing.
    dragged: bool,
    laid: Rc<RefCell<Laid>>,
    handles: HashMap<SharedString, FocusHandle>,
    wanted: Option<Wanted>,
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

    fn fold(&mut self, group: &SharedString, cx: &mut Context<Self>) {
        // The click that ends a drag folds nothing.
        if self.dragged {
            return;
        }
        if !self.folded.remove(group) {
            self.folded.insert(group.clone());
        }
        cx.notify();
    }

    /// Shows a group with those it is in, so that what goes there shows.
    fn reveal(&mut self, group: Option<&str>, groups: &[Group]) {
        for id in group.map_or_else(Vec::new, |id| with_those_above(groups, id)) {
            self.folded.remove(&id);
        }
    }

    fn handle(&mut self, key: &SharedString, cx: &mut App) -> FocusHandle {
        let handle = self.handles.entry(key.clone());
        let handle = handle.or_insert_with(|| cx.focus_handle().tab_stop(true));
        handle.clone()
    }

    /// Opens the screen, in a tab of its own where one asks for that.
    fn open_screen(&mut self, place: Place, apart: bool, cx: &mut Context<Self>) {
        if !self.dragged {
            frame::go(place, apart, cx);
        }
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
    pub fn ungroup(&mut self, group: &Group, cx: &mut Context<Self>) {
        let (parent, first) = {
            let shelves = Shelves::of(cx).read(cx);
            let groups = shelves.groups();
            let mut screens = shelves.screens();
            let inside = groups
                .iter()
                .find(|own| own.parent.as_ref() == Some(&group.id));
            let inside = inside.map(|own| Item::Group(own.id.clone()));
            let held = || {
                let held = screens.find(|screen| screen.group.as_ref() == Some(&group.id))?;
                Some(Item::Screen(held.id.clone()))
            };
            (parent_of(&groups, group), inside.or_else(held))
        };
        let change = Regroup::Delete {
            group: group.id.clone(),
        };
        let asked = Self::regroup(&group.environment_id, &change, cx);
        cx.spawn(async move |tree, cx| {
            let answer = asked.await;
            let _ = tree.update(cx, |tree, cx| match answer {
                Ok(_) => {
                    let groups = Shelves::of(cx).read(cx).groups();
                    tree.reveal(parent.as_deref(), &groups);
                    // The keyboard goes on in the group it was in, or to what it held.
                    let next = parent.map(Item::Group).or(first);
                    let next = next.map_or(NEW_GROUP.into(), |next| next.key());
                    tree.wanted = Some(Wanted::Keyboard(next));
                    cx.notify();
                }
                Err(error) => tree.fail(error, cx),
            });
        })
        .detach();
    }

    /// Moves a screen or a group into a group, or out of all where that is none.
    pub fn move_into(
        &mut self,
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
        self.reveal(into.as_deref(), &groups);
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
            self.wanted = Some(Wanted::Keyboard(item.key()));
        }
        cx.notify();
    }

    /// Opens the menu of `item` at the pointer, or under its row from the keyboard.
    fn open_menu(
        &mut self,
        item: Item,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.press = None;
        let under = || {
            let row = self.laid.borrow().rows.get(&item.key()).copied()?;
            Some(point(row.left() + px(12.), row.bottom()))
        };
        let Some(at) = at.or_else(under) else { return };
        // It gives the keyboard back to the row it is of.
        self.handle(&item.key(), cx).focus(window, cx);
        self.menu = Some(scrolled(cx));
        window.defer(cx, move |window, cx| {
            let (kind, label) = match &item {
                Item::Screen(_) => (MENUS[0], "Screen"),
                Item::Group(_) => (MENUS[1], "Group"),
            };
            let holds = move |_: &mut Window, cx: &mut App| menus::of_item(&item, cx);
            menu_here(kind, at).label(label).open(holds, window, cx);
        });
    }

    /// The menu of a row goes as the list is scrolled away under it.
    fn keep_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(opened) = self.menu else { return };
        if opened == scrolled(cx) {
            return;
        }
        self.menu = None;
        let own = kit::open_menu(cx);
        if own.is_some_and(|menu| MENUS.contains(&menu.read(cx).kind())) {
            window.defer(cx, kit::close_menu);
        }
    }

    /// Brings what is wanted into view, and gives it the keyboard, now that it is where it is.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(wanted) = self.wanted.take() else {
            return;
        };
        let (Wanted::Keyboard(key) | Wanted::Sight(key)) = &wanted;
        let place = self.laid.borrow().rows.get(key).copied();
        // Where it is not there nothing takes the keyboard.
        let Some(place) = place else { return };
        if let Wanted::Keyboard(key) = &wanted {
            let handle = self.handle(key, cx);
            window.defer(cx, move |window, cx| handle.focus(window, cx));
        }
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
        self.wanted = Some(Wanted::Keyboard(key.to_owned().into()));
        cx.notify();
    }
}
