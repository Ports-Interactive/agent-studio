//! Menus: what opens at a button or under the pointer and closes with a choice, Escape, or a press
//! anywhere else, which is not kept from what it is on. Arrows go around the entries and a letter goes
//! to the next that begins with it. One menu is open at a time.
use super::{Child, Press, afloat, el, icon};
use crate::model::HasModel;
use agent_studio_markup::stays_out_of_view;
use gpui_kit::{
    App, AppContext as _, Bounds, Context, DispatchPhase, Entity, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseDownEvent, Pixels, Point, Render,
    SharedString, Size, Styled as _, Window, canvas, point, px,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

/// What a menu holds, drawn anew with each frame.
type Holds = Rc<dyn Fn(&mut Window, &mut App) -> Vec<Child>>;
type Act = Rc<dyn Fn(&mut Window, &mut App)>;
/// An entry as the keyboard knows it: its name, whether it can be used, and whether it is chosen.
type Named = (SharedString, bool, bool);

/// The name menus lie over the window by.
const MENU: &str = "menu";

/// A menu about to open: where, and how.
pub struct MenuAt {
    kind: &'static str,
    label: SharedString,
    at: Bounds<Pixels>,
    /// The element it belongs to, a second press of which closes it.
    anchor: Option<(u64, FocusHandle)>,
    ends: bool,
    above: bool,
    calm: bool,
    wide: Option<Pixels>,
    /// What in it has the keyboard first, as a field to find by.
    first: Option<FocusHandle>,
}

/// A menu at the element that was pressed. `kind` is its class in the sheets, `m-kind`.
pub fn menu(kind: &'static str, press: &Press) -> MenuAt {
    MenuAt {
        kind,
        label: SharedString::default(),
        at: press.bounds,
        anchor: Some((press.path, press.focus.clone())),
        ends: false,
        above: false,
        calm: false,
        wide: None,
        first: None,
    }
}

/// A menu at the element that lies at `at`, which a command opens rather than a press.
pub fn menu_at(kind: &'static str, at: Bounds<Pixels>) -> MenuAt {
    MenuAt {
        at,
        ..menu_here(kind, at.origin)
    }
}

/// A menu where the pointer is, for a press of its right button.
pub fn menu_here(kind: &'static str, at: Point<Pixels>) -> MenuAt {
    MenuAt {
        kind,
        label: SharedString::default(),
        at: Bounds::new(at, Size::default()),
        anchor: None,
        ends: false,
        above: false,
        calm: false,
        wide: None,
        first: None,
    }
}

impl MenuAt {
    /// What assistive technology calls it.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }

    /// Ends where its button ends, for one at the end of its row.
    pub fn ends(mut self) -> Self {
        self.ends = true;
        self
    }

    /// Opens above its button, wherever there is more room.
    pub fn above(mut self) -> Self {
        self.above = true;
        self
    }

    /// Leaves the keyboard where it is as it opens.
    pub fn calm(mut self) -> Self {
        self.calm = true;
        self
    }

    /// Is as wide as this.
    pub fn wide(mut self, wide: Pixels) -> Self {
        self.wide = Some(wide);
        self
    }

    /// Has the keyboard begin at `focus` rather than at an entry.
    pub fn first(mut self, focus: &FocusHandle) -> Self {
        self.first = Some(focus.clone());
        self
    }

    /// Opens it with what `holds` answers, or closes it where the same button opened the one that is
    /// open.
    pub fn open(
        self,
        holds: impl Fn(&mut Window, &mut App) -> Vec<Child> + 'static,
        window: &mut Window,
        cx: &mut App,
    ) {
        let before = open_menu(cx);
        let same = before.as_ref().is_some_and(|menu| {
            let menu = menu.read(cx);
            menu.now.kind == self.kind
                && menu.now.anchor.is_some()
                && menu.now.anchor.as_ref().map(|own| own.0)
                    == self.anchor.as_ref().map(|own| own.0)
        });
        close_menu(window, cx);
        if same {
            return;
        }
        let menu = cx.new(|cx| Menu::new(self, Rc::new(holds), window, cx));
        cx.default_global::<Opened>().0 = Some(menu.clone());
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.open(MENU, menu, cx));
    }
}

/// The menu that is open.
#[derive(Default)]
struct Opened(Option<Entity<Menu>>);

impl gpui_kit::Global for Opened {}

pub fn open_menu(cx: &App) -> Option<Entity<Menu>> {
    let open = cx.try_global::<Opened>()?.0.clone();
    open.filter(|_| cx.model().nav.read(cx).is_open(MENU))
}

/// Puts away the menu that is open, and has the keyboard where it was.
pub fn close_menu(window: &mut Window, cx: &mut App) {
    let Some(menu) = open_menu(cx) else {
        return;
    };
    cx.default_global::<Opened>().0 = None;
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.close(MENU, cx));
    let (focus, before) = {
        let menu = menu.read(cx);
        (menu.focus.clone(), menu.before.clone())
    };
    if focus.contains_focused(window, cx)
        && let Some(before) = before
    {
        stays_out_of_view(&before, window, cx);
        before.focus(window, cx);
    }
}

pub struct Menu {
    now: MenuAt,
    holds: Holds,
    focus: FocusHandle,
    /// What had the keyboard as it opened.
    before: Option<FocusHandle>,
    /// The entries' places for the keyboard, each by what it is known by, so that it stays at one where others come
    /// before that, and those of the entries there are, in the order they stand.
    places: HashMap<SharedString, FocusHandle>,
    order: Vec<FocusHandle>,
    /// Some that are no entry's yet.
    spare: Vec<FocusHandle>,
    lies: Rc<Cell<Bounds<Pixels>>>,
    /// The keyboard has not come to it yet.
    fresh: bool,
}

impl Focusable for Menu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The entries of the menu that is drawn now.
#[derive(Default)]
struct Building {
    places: HashMap<SharedString, FocusHandle>,
    order: Vec<FocusHandle>,
    spare: Vec<FocusHandle>,
    /// Which of them has the keyboard, in the order they stood.
    at: Option<usize>,
    /// Each entry's name, whether it can be used, and whether it is the chosen one.
    names: Vec<(SharedString, bool, bool)>,
    /// What each does, and whether the menu stays open as it does.
    acts: Vec<(Option<Act>, bool)>,
    /// What each is known by, with how many others went by that before it.
    known: HashMap<SharedString, usize>,
}

impl Building {
    /// What the next entry is known by, which `name` is or is called: no two by the same, though an agent's accounts on
    /// two computers have one name.
    fn known_as(&mut self, name: &SharedString) -> SharedString {
        let mut key = name.clone();
        while let Some(before) = self.known.get_mut(&key) {
            *before += 1;
            key = format!("{name}/{before}").into();
        }
        self.known.insert(key.clone(), 0);
        key
    }

    /// The place of the next entry, known by `key`. None where there is no spare one, and it is built again.
    fn place(&mut self, key: &SharedString) -> Option<FocusHandle> {
        let known = self.places.get(key).cloned();
        let place = known.or_else(|| self.spare.pop())?;
        self.places.insert(key.clone(), place.clone());
        self.order.push(place.clone());
        Some(place)
    }
}

thread_local!(static BUILDING: RefCell<Option<Building>> = const { RefCell::new(None) });

/// An entry of a menu.
pub struct Item {
    name: SharedString,
    key: Option<SharedString>,
    icon: Option<Child>,
    note: Option<SharedString>,
    keys: Option<SharedString>,
    title: Option<SharedString>,
    on: Option<bool>,
    danger: bool,
    off: bool,
    stays: bool,
    class: Vec<&'static str>,
    whole: Option<Vec<Child>>,
    press: Option<Act>,
}

/// An entry called `name`.
pub fn item(name: impl Into<SharedString>) -> Item {
    Item {
        name: name.into(),
        key: None,
        icon: None,
        note: None,
        keys: None,
        title: None,
        on: None,
        danger: false,
        off: false,
        stays: false,
        class: Vec::new(),
        whole: None,
        press: None,
    }
}

impl Item {
    pub fn icon(self, name: &str) -> Self {
        self.before(icon(name, 16.))
    }

    /// Something of its own before its name, as a print or an account's mark.
    pub fn before(mut self, before: impl Into<Child>) -> Self {
        self.icon = Some(before.into());
        self
    }

    /// Is known by `key` rather than by its name, which others of the menu may have too.
    pub fn keyed(mut self, key: impl Into<SharedString>) -> Self {
        self.key = Some(key.into());
        self
    }

    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into()).filter(|note: &SharedString| !note.is_empty());
        self
    }

    /// The keys that do the same.
    pub fn keys(mut self, keys: impl Into<SharedString>) -> Self {
        self.keys = Some(keys.into()).filter(|keys: &SharedString| !keys.is_empty());
        self
    }

    /// Says more as the pointer rests on it.
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Whether it is the chosen one of several.
    pub fn on(mut self, on: bool) -> Self {
        self.on = Some(on);
        self
    }

    /// Destroys something.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub fn off(mut self, off: bool) -> Self {
        self.off = off;
        self
    }

    /// Looks as the sheets have an entry of this class.
    pub fn class(mut self, class: &'static str) -> Self {
        self.class.push(class);
        self
    }

    /// Holds these in place of its icon, name, note and keys.
    pub fn whole(mut self, whole: Vec<Child>) -> Self {
        self.whole = Some(whole);
        self
    }

    /// Leaves the menu open.
    pub fn stays(mut self) -> Self {
        self.stays = true;
        self
    }

    pub fn press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

/// Notes `item` as the next entry of the menu that is drawn now, and answers what it is known by and its place for the
/// keyboard.
fn noted(item: &Item) -> (SharedString, Option<FocusHandle>) {
    let mut key = item.key.as_ref().unwrap_or(&item.name).clone();
    let place = BUILDING.with_borrow_mut(|building| {
        let building = building.as_mut()?;
        key = building.known_as(&key);
        let own = (item.name.clone(), !item.off, item.on == Some(true));
        building.names.push(own);
        building.acts.push((item.press.clone(), item.stays));
        building.place(&key)
    });
    (key, place)
}

/// The next entry of a long menu, which lies out of sight and is not drawn: the keyboard comes to it as to any, and the
/// menu is drawn again then, `with_keyboard` on it. It is known by the same key as where it is drawn.
pub fn out_of_sight(item: Item) {
    noted(&item);
}

/// Which entry of the menu that is drawn now has the keyboard, by its place among all of them.
pub fn with_keyboard() -> Option<usize> {
    BUILDING.with_borrow(|building| building.as_ref()?.at)
}

impl From<Item> for Child {
    fn from(item: Item) -> Self {
        let (key, place) = noted(&item);
        let own = el("button.item")
            .class_if(item.danger, "danger")
            .disabled(item.off);
        let own = own.key(SharedString::from(format!("menu/{key}")));
        let own = item.class.iter().fold(own, |own, class| own.class(class));
        let own = match item.on {
            None => own.role("menuitem"),
            Some(on) => own.role("menuitemradio").ticked(on),
        };
        let own = match place {
            Some(place) => own.focused_by(&place.tab_stop(!item.off)),
            None => own,
        };
        let own = match item.title {
            Some(title) => own.title(title),
            None => own,
        };
        let on = item.on == Some(true);
        let (press, stays) = (item.press, item.stays);
        let own = own.says(match &item.note {
            Some(note) => format!("{}, {note}", item.name).into(),
            None => item.name.clone(),
        });
        let own = match item.whole {
            Some(whole) => own.children(whole),
            None => own
                .children(item.icon)
                .child(el("span").child(item.name))
                .children(item.note.map(|note| el("small").child(note)))
                .children(on.then(|| icon("check", 14.)))
                .children(item.keys.map(|keys| el("kbd").child(keys))),
        };
        own.press(move |_, window, cx| {
            if !stays {
                close_menu(window, cx);
            }
            if let Some(press) = &press {
                press(window, cx);
            }
        })
        .into()
    }
}

impl Menu {
    fn new(now: MenuAt, holds: Holds, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let before = window.focused(cx);
        let before = before.or(now.anchor.as_ref().map(|own| own.1.clone()));
        Self {
            fresh: !now.calm,
            now,
            holds,
            focus: cx.focus_handle(),
            before,
            places: HashMap::new(),
            order: Vec::new(),
            spare: Vec::new(),
            lies: Rc::default(),
        }
    }

    pub fn kind(&self) -> &'static str {
        self.now.kind
    }

    /// What it holds, each entry with a place for the keyboard.
    fn drawn(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (Vec<Child>, Building) {
        loop {
            let mut order = self.order.iter();
            BUILDING.set(Some(Building {
                at: order.position(|place| place.is_focused(window)),
                places: self.places.clone(),
                spare: self.spare.clone(),
                ..Building::default()
            }));
            let holds = self.holds.clone();
            let children = holds(window, cx);
            let mut built = BUILDING.take().unwrap_or_default();
            if built.order.len() == built.names.len() {
                let order = std::mem::take(&mut built.order);
                self.stays(&order, &built.names, window, cx);
                (self.places, self.order) = (std::mem::take(&mut built.places), order);
                self.spare = std::mem::take(&mut built.spare);
                return (children, built);
            }
            let more = built.names.len() + 8;
            self.spare.resize_with(more, || cx.focus_handle());
        }
    }

    /// Where the entry the keyboard was at is none of those in `order`, it is at the one in its place.
    fn stays(
        &self,
        order: &[FocusHandle],
        names: &[Named],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = self.order.iter().position(|own| own.is_focused(window));
        let Some(at) = at.filter(|at| !order.contains(&self.order[*at])) else {
            return;
        };
        let can = |at: &usize| names[*at].1;
        let next = (at..order.len()).find(can);
        let next = next.or_else(|| (0..at.min(order.len())).rev().find(can));
        next.map_or(&self.focus, |at| &order[at]).focus(window, cx);
    }

    fn key(
        &mut self,
        (names, acts): (&[Named], &[(Option<Act>, bool)]),
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        let writes = crate::ui::typing(window);
        let at = (0..names.len()).find(|at| self.order[*at].is_focused(window));
        let count = names.len();
        let around = |from: usize, back: bool| {
            (0..count).map(move |by| match back {
                true => (from + count * 2 - by) % count,
                false => (from + by) % count,
            })
        };
        let to = match key.key.as_str() {
            "escape" => {
                // It cannot be read while it hears the key.
                window.defer(cx, close_menu);
                return cx.stop_propagation();
            }
            _ if count == 0 => None,
            // In the field to find by, Enter takes the first that was found.
            "enter" if writes && at.is_none() => {
                if let Some(first) = names.iter().position(|own| own.1) {
                    let (act, stays) = acts[first].clone();
                    window.defer(cx, move |window, cx| {
                        if !stays {
                            close_menu(window, cx);
                        }
                        if let Some(act) = act {
                            act(window, cx);
                        }
                    });
                }
                return cx.stop_propagation();
            }
            "down" => around(at.map_or(0, |at| at + 1), false).find(|at| names[*at].1),
            "up" => around(at.map_or(count - 1, |at| at + count - 1), true).find(|at| names[*at].1),
            "home" if !writes => around(0, false).find(|at| names[*at].1),
            "end" if !writes => around(count - 1, true).find(|at| names[*at].1),
            letter if !writes && letter.chars().count() == 1 && !key.modifiers.modified() => {
                around(at.map_or(0, |at| at + 1), false).find(|at| {
                    let (name, usable, _) = &names[*at];
                    *usable && name.trim().to_lowercase().starts_with(letter)
                })
            }
            _ => None,
        };
        if let Some(to) = to {
            self.order[to].focus(window, cx);
            cx.stop_propagation();
        }
    }
}

impl Render for Menu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (children, built) = self.drawn(window, cx);
        if std::mem::take(&mut self.fresh) && !self.focus.contains_focused(window, cx) {
            let chosen = built.names.iter().position(|own| own.2 && own.1);
            let first = chosen.or_else(|| built.names.iter().position(|own| own.1));
            let first = first.map_or(&self.focus, |at| &self.order[at]);
            self.now.first.as_ref().unwrap_or(first).focus(window, cx);
            // What was drawn before it has the ring around what opened it still.
            if window.last_press_was_keyboard() {
                window.defer(cx, |window, _| window.refresh());
            }
        }
        let (names, acts) = (Rc::new(built.names), Rc::new(built.acts));
        let lies = self.lies.clone();
        let anchored = self.now.anchor.is_some();
        let (at, ends, above) = (self.now.at, self.now.ends, self.now.above);
        // A press anywhere else puts it away and does what it does there. Its own button's closes it
        // by itself.
        let outside = {
            let (lies, own) = (self.lies.clone(), self.now.at);
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                        let on = |bounds: Bounds<Pixels>| bounds.contains(&event.position);
                        let within = on(lies.get()) || anchored && on(own);
                        if phase == DispatchPhase::Capture && !within {
                            window.defer(cx, close_menu);
                        }
                    });
                },
            )
            .absolute()
        };
        let own = el("div.menu")
            .class(&format!("m-{}", self.now.kind))
            .key("menu")
            .role("menu")
            .says(self.now.label.clone())
            .track_focus(&self.focus)
            .occlude()
            .on_key_down(cx.listener(move |menu, event: &KeyDownEvent, window, cx| {
                menu.key((&names, &acts), event, window, cx);
            }))
            .lies(move |bounds, _, _| lies.set(bounds))
            .still(outside)
            .children(children);
        let own = match self.now.wide {
            Some(wide) => own.style(format!("width:{}px", wide.as_f32())),
            None => own,
        };
        let own = super::scrolled("menu-scroll", own, window, cx).track_focus(&self.focus);
        // Tab stays within the menu, as with a dialog.
        let own = super::holds_tab(own, &self.focus, cx);
        el("div")
            .key("menu-place")
            .style("position:absolute;inset:0")
            .child(afloat(own, move |own, whole| {
                let near = |at: Pixels, long: Pixels, whole: Pixels| {
                    (at.min(whole - long - px(8.))).max(px(8.))
                };
                let left = match ends {
                    true => at.right() - own.width,
                    false => at.left(),
                };
                let over = above
                    || at.bottom() + own.height + px(12.) > whole.height && at.top() > own.height;
                let top = match over {
                    true => at.top() - own.height - px(6.),
                    false => at.bottom() + px(if anchored { 6. } else { 0. }),
                };
                point(
                    near(left, own.width, whole.width),
                    near(top, own.height, whole.height),
                )
            }))
    }
}
