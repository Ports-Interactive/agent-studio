//! The list of the sidebar, which draws only the lines near the screen (near.rs) and keeps them where
//! its reader has them (keeping.rs): its scrolling, where the keyboard is (keyboard.rs), the menu of a
//! row, and moving a chat, a folder or a computer.
mod changes;
mod keeping;
mod keyboard;
mod near;
mod places;

use super::{
    actions,
    board::Board,
    flights::Shared,
    lines::{self, Line, Placed, chat_key},
    menus::{self, Of},
    reorder::{Drag, Press, Settled},
    state::{Mode, Scope, lists},
    watch::watch,
};
use crate::{
    frame::keys::Pressed,
    kit::{self, ScrollsBy, el, scrolled_with},
    look::{HasLook, Tokens, arranged},
    model::{HasModel, Model},
    screens,
    ui::shows_focus,
};
use gpui_kit::{
    App, Context, Entity, FocusHandle, IntoElement, KeyDownEvent, MouseDownEvent, Pixels, Point,
    Render, ScrollHandle, SharedString, Styled, Subscription, Window, base::input::InputState,
    canvas, point, prelude::*, px,
};
use keeping::Keeping;
use keyboard::Wanted;
use near::Lines;
use places::Flow;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    mem::Discriminant,
    rc::Rc,
};

/// The lines as they were laid out last.
#[derive(Clone)]
pub struct Shown {
    /// Which laying out of them it is.
    pub serial: u64,
    /// Where each lies, with the blank room there is among them, and how high they are with it.
    pub lines: Rc<Vec<Placed>>,
    pub height: f32,
    pub scope: Scope,
    pub board: Rc<RefCell<Board>>,
    /// The same right after one another.
    flow: Rc<Vec<Placed>>,
    flow_height: f32,
    /// What each is known by.
    keys: Rc<Vec<SharedString>>,
}

impl Shown {
    fn flow(&self) -> Flow<'_> {
        Flow {
            lines: &self.flow,
            height: self.flow_height,
        }
    }

    fn tops(&self) -> Vec<f32> {
        self.lines.iter().map(|placed| placed.top).collect()
    }

    /// How far a line stands in from the list's edge: a row under another does that by itself.
    pub fn left_of(&self, _: &Placed) -> f32 {
        0.
    }

    fn key(&self, at: usize) -> SharedString {
        self.keys[at].clone()
    }

    fn find(&self, key: &str) -> Option<usize> {
        self.keys.iter().position(|own| own == key)
    }
}

pub struct List {
    pub(super) scroll: ScrollHandle,
    stage: Shared,
    shown: Rc<Shown>,
    /// What the lines were laid out with, until something they are of changes: it goes through every
    /// chat, and the pointer passing over a row changes none.
    laid_with: Option<(Rc<Tokens>, u32)>,
    handles: HashMap<SharedString, FocusHandle>,
    /// The line that had the keyboard when the list was last drawn.
    focused: Option<SharedString>,
    /// The tab over the list, which takes the keyboard where no row is left.
    tab: FocusHandle,
    /// The whole list, which the keyboard comes to before its rows and scrolls.
    panel: FocusHandle,
    wanted: Option<Wanted>,
    /// The row whose menu is open, by its key, and how far the list was scrolled as that opened.
    menu: Option<(SharedString, Point<Pixels>)>,
    keeps: Keeping,
    /// What is looked for in History.
    seek: Entity<InputState>,
    press: Option<Press>,
    drag: Option<Drag>,
    /// What the clicks of the pointer that follow one another put away, by the kind of its line.
    puts_away: Option<Discriminant<Line>>,
    /// Escape puts what is dragged back, wherever the keyboard is meanwhile.
    escape: Option<Subscription>,
    /// Hears each key before whatever takes it.
    _keys: Subscription,
    /// The last press became a drag, whose click means nothing.
    dragged: bool,
    drags: usize,
}

impl List {
    pub fn new(
        stage: &Shared,
        tab: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // The sidebar keeps it as it was drawn until something its lines tell of changes.
        let Model {
            workspace,
            background,
            accounts,
            nav,
            next,
            reservations,
            clock,
            ..
        } = cx.model().clone();
        let (known, watch) = (lists(cx), watch(cx));
        draws_with(&known, cx);
        draws_with(&watch, cx);
        draws_with(&workspace, cx);
        draws_with(&background, cx);
        draws_with(&accounts, cx);
        draws_with(&nav, cx);
        draws_with(&next, cx);
        draws_with(&reservations, cx);
        draws_with(&clock, cx);
        let board = known.update(cx, |lists, cx| lists.board(cx));
        let own = cx.weak_entity();
        let keys = cx.intercept_keystrokes(move |_, window, cx| {
            let _ = own.update(cx, |list, cx| list.hears_key(window, cx));
        });
        cx.observe_window_activation(window, |list, window, cx| {
            // A drag whose release goes to another window is put back.
            if !window.is_window_active() {
                list.end_drag(false, cx);
                list.is_left(cx);
            }
        })
        .detach();
        let seek = cx.new(|cx| InputState::new(window, cx).placeholder("Find in history"));
        let looks = known.clone();
        cx.observe(&seek, move |_, seek, cx| {
            let text = seek.read(cx).value();
            looks.update(cx, |lists, cx| lists.search_for(text, cx));
        })
        .detach();
        cx.observe_in(&known, window, |list, lists, window, cx| {
            // What opens a chat elsewhere, or another list, ends the search.
            let text = lists.read(cx).search().clone();
            if list.seek.read(cx).value() != text {
                let seek = list.seek.clone();
                seek.update(cx, |seek, cx| seek.set_value(text, window, cx));
            }
        })
        .detach();
        let scroll = ScrollHandle::new();
        screens::scrolled_by(&scroll, cx);
        Self {
            scroll,
            stage: stage.clone(),
            laid_with: None,
            shown: Rc::new(Shown {
                serial: 0,
                lines: Rc::default(),
                height: 0.,
                scope: Scope::Active,
                board,
                flow: Rc::default(),
                flow_height: 0.,
                keys: Rc::default(),
            }),
            handles: HashMap::new(),
            focused: None,
            tab: tab.clone(),
            panel: cx.focus_handle(),
            wanted: None,
            menu: None,
            keeps: Keeping::new(),
            seek,
            press: None,
            drag: None,
            puts_away: None,
            escape: None,
            _keys: keys,
            dragged: false,
            drags: 0,
        }
    }

    pub fn seek(&self) -> &Entity<InputState> {
        &self.seek
    }

    /// Notes whether what the list holds has more than the room there is, once it is laid out:
    /// `lines` of it are known to have more, where it shows any.
    fn notes_scrolling(
        &self,
        lines: Option<bool>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (scroll, shown) = (self.scroll.clone(), super::scrolls_of(cx));
        let (holds, list) = (self.keeps.holds_in(), cx.weak_entity());
        canvas(
            move |_, window, cx| {
                // How high its view is was known only from the frame before.
                if !holds(scroll.bounds().size.height, window) {
                    window.defer(cx, move |_, cx| {
                        let _ = list.update(cx, |_, cx| cx.notify());
                    });
                }
                let scrolls = lines.unwrap_or_else(|| scroll.max_offset().y > px(0.));
                if *shown.read(cx) != scrolls {
                    window.defer(cx, move |_, cx| {
                        shown.update(cx, |shown, cx| {
                            *shown = scrolls;
                            cx.notify();
                        });
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
    }

    /// The place for the keyboard of the line `key`, whether or not it is drawn.
    fn handle(&mut self, key: &SharedString, cx: &mut App) -> FocusHandle {
        let handles = &mut self.handles;
        let handle = handles.entry(key.clone());
        handle.or_insert_with(|| cx.focus_handle()).clone()
    }

    /// Brings a line into view: one out of sight to the middle, one half in sight by its nearer
    /// edge, as a browser does for what takes the keyboard.
    fn reveal(&self, at: usize, window: &mut Window) {
        let placed = &self.shown.lines[at];
        let view = self.scroll.bounds().size.height.as_f32();
        let past = -self.scroll.offset().y.as_f32();
        let (top, bottom) = (placed.top, placed.bottom());
        let to = if bottom <= past || top >= past + view {
            top - (view - placed.height) / 2.
        } else if top < past {
            top
        } else if bottom > past + view {
            bottom - view
        } else {
            return;
        };
        let most = (self.shown.height - view).max(0.);
        let to = to.clamp(0., most);
        self.scroll
            .set_offset(point(self.scroll.offset().x, px(-to)));
        // Room that is out of sight by that closes with the next frame.
        window.request_animation_frame();
    }

    // ---- The menu of a row -------------------------------------------------------------------------

    /// Notes that the menu of a row is open, which has that stay where it is.
    pub fn menu_opened(&mut self, of: &Of, cx: &mut Context<Self>) {
        self.menu = Some((Self::key_of(of), self.scroll.offset()));
        cx.notify();
    }

    fn key_of(of: &Of) -> SharedString {
        match of {
            Of::Chat(id) => chat_key(id),
            Of::Started(id) => format!("started:{id}").into(),
            Of::Draft(id) => format!("draft:{id}").into(),
        }
    }

    /// Opens the menu of a row under it, as from the keyboard.
    pub fn open_menu_under(&mut self, of: &Of, window: &mut Window, cx: &mut Context<Self>) {
        let key = Self::key_of(of);
        let at = {
            let stage = self.stage.borrow();
            let laid = stage.laid.as_ref();
            let line = self.shown.find(&key).map(|at| &self.shown.lines[at]);
            laid.zip(line)
                .map(|(laid, line)| laid.origin + point(px(12.), px(line.bottom())))
        };
        let Some(at) = at else { return };
        let (of, list) = (of.clone(), cx.entity());
        window.defer(cx, move |window, cx| {
            menus::open_menu(&of, at, &list, window, cx)
        });
    }

    // ---- Moving an item ----------------------------------------------------------------------------

    /// Whether what the reader moves stays: a search shows only part of each list.
    fn can_move(cx: &mut Context<Self>) -> bool {
        !lists(cx).read(cx).searches()
    }

    /// The pointer went down on what moves the line `key`.
    pub fn press(&mut self, key: &SharedString, event: &MouseDownEvent) {
        self.dragged = false;
        let held = event.modifiers;
        if held.control || held.platform || held.shift || held.alt || self.drag.is_some() {
            return;
        }
        self.press = Some(Press::new(key.clone(), event.position));
    }

    /// Whether the press that just ended was a drag.
    pub fn was_dragged(&self) -> bool {
        self.dragged
    }

    fn pointer(&mut self, to: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(drag) = &mut self.drag {
            drag.pointer = to.y;
            cx.notify();
            return;
        }
        // One whose lines are of what the lists held before something changed lifts nothing before they are
        // laid out anew: they are known by their places there.
        let press = self.press.as_ref().filter(|_| self.laid_with.is_some());
        let Some(press) = press.filter(|press| press.lifts(to)) else {
            return;
        };
        let (line, from) = (press.line.clone(), press.at());
        self.press = None;
        if !Self::can_move(cx) || self.stage.borrow().laid.is_none() {
            return;
        }
        let Some(at) = self.shown.find(&line) else {
            return;
        };
        // Blank room among the items would be taken for theirs.
        self.close_around(at, window);
        // They are drawn as they were for as long as it is held, whatever the lists hold by then.
        let board = self.shown.board.borrow().clone();
        self.shown = Rc::new(Shown {
            board: Rc::new(RefCell::new(board)),
            ..self.shown.as_ref().clone()
        });
        let origin = self.scroll.bounds().top() + window.pixel_snap(self.scroll.offset().y);
        let start = (from.y - origin).as_f32();
        let items = {
            let board = self.shown.board.borrow();
            lines::items_of(&self.shown.lines, at, &board, self.shown.scope)
        };
        let Some((space, items, index)) = items else {
            return;
        };
        self.drags += 1;
        self.drag = Drag::lift(space, items, index, start, to.y, self.drags);
        if let Some(drag) = &mut self.drag {
            let focus = self.handles.get(&line);
            drag.focused = focus.is_some_and(|focus| focus.is_focused(window));
            self.dragged = true;
            let list = cx.weak_entity();
            self.escape = Some(cx.intercept_keystrokes(move |event, _, cx| {
                if event.keystroke.key == "escape" {
                    let _ = list.update(cx, |list, cx| list.end_drag(false, cx));
                    cx.stop_propagation();
                }
            }));
            cx.notify();
        }
    }

    /// Lets go of what is dragged, which settles into its place or goes back.
    fn end_drag(&mut self, moves: bool, cx: &mut Context<Self>) {
        (self.press, self.escape) = (None, None);
        if let Some(drag) = &mut self.drag {
            drag.let_go(moves, cx.background_executor().now());
            cx.notify();
        }
    }

    /// Alt with the up or down arrow moves the line's item one place within its list. Answers whether
    /// it was one of those.
    pub fn key_moves(
        &mut self,
        key: &SharedString,
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let held = event.keystroke.modifiers;
        if !held.alt || held.control || held.platform || held.shift {
            return false;
        }
        match event.keystroke.key.as_str() {
            "up" => self.moves(key, true, cx),
            "down" => self.moves(key, false, cx),
            _ => false,
        }
    }

    /// Moves the line's item one place up or down within its list. Answers whether it is an item of one,
    /// though it may be at its end.
    fn moves(&mut self, key: &SharedString, up: bool, cx: &mut Context<Self>) -> bool {
        let Some(at) = self.shown.find(key) else {
            return false;
        };
        if self.laid_with.is_none() {
            // As in `pointer`.
            return true;
        }
        let items = {
            let board = self.shown.board.borrow();
            lines::items_of(&self.shown.lines, at, &board, self.shown.scope)
        };
        let Some((space, items, index)) = items else {
            return false;
        };
        if !Self::can_move(cx) || self.drag.is_some() {
            return true;
        }
        let to = if up {
            index.checked_sub(1)
        } else {
            Some(index + 1).filter(|to| *to < items.len())
        };
        if let Some(to) = to {
            let ids: Vec<SharedString> = items.iter().map(|item| item.id.clone()).collect();
            let id = ids[index].clone();
            self.wanted = Some(Wanted::Line {
                key: key.clone(),
                reveal: true,
            });
            self.keeps.order_by_hand();
            cx.defer(move |cx| actions::place(space, &ids, &id, to, cx));
            cx.notify();
        }
        true
    }

    /// Moves a drag on by a frame: the list scrolls near its ends, and an item let go of settles.
    fn drag_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let look = cx.look();
        let now = cx.background_executor().now();
        let still = cx.reduce_motion();
        let Some(drag) = &mut self.drag else { return };
        let view = self.scroll.bounds();
        let above = (drag.pointer - view.top()).as_f32();
        let below = (view.bottom() - drag.pointer).as_f32();
        let by = drag.scrolls(above, below, now);
        if by != 0. {
            let most = (self.shown.height - view.size.height.as_f32()).max(0.);
            let past = -self.scroll.offset().y.as_f32();
            let to = (past + by).clamp(0., most);
            self.scroll
                .set_offset(point(self.scroll.offset().x, px(-to)));
        }
        let origin = view.top() + self.scroll.offset().y;
        drag.follow((drag.pointer - origin).as_f32());
        let within = if still {
            Default::default()
        } else {
            look.duration_fast
        };
        let (offset, settled) = drag.place(now, within, look.ease_out);
        if settled == Settled::Not {
            window.request_animation_frame();
            return;
        }
        let Some(drag) = self.drag.take() else { return };
        // What changed meanwhile shows with the next frame, by which the room left around it closes too.
        window.request_animation_frame();
        if let Settled::At(to) = settled {
            let ids: Vec<SharedString> = drag.items.iter().map(|item| item.id.clone()).collect();
            let id = ids[drag.index].clone();
            let item = &drag.items[drag.index];
            let key = self.shown.key(item.lines.start);
            if drag.focused {
                let key = key.clone();
                self.wanted = Some(Wanted::Line { key, reveal: false });
            }
            // It shows in its place at once, as the list did while it was held.
            actions::place(drag.space, &ids, &id, to, cx);
            lists(cx).update(cx, |lists, _| lists.look_again());
            let past = window.pixel_snap(self.scroll.offset().y).as_f32();
            self.lay(Some((key, item.top + offset + past)), window, cx);
        }
    }
}

/// What assistive technology calls a list.
fn list_name(list: arranged::List) -> &'static str {
    match list {
        arranged::List::Chats => "Chats",
        arranged::List::History => "History",
        arranged::List::Screens => "Screens",
        arranged::List::Flows => "Workflows",
    }
}

/// Has the list drawn again as `what` changes.
fn draws_with<T: 'static>(what: &Entity<T>, cx: &mut Context<List>) {
    cx.observe(what, |list, _, cx| {
        list.laid_with = None;
        cx.notify();
    })
    .detach();
}

/// The list that was drawn last and how often it was, which tests look at.
#[cfg(test)]
#[derive(Default)]
struct Drawings {
    times: usize,
    list: Option<gpui_kit::WeakEntity<List>>,
}

/// How the list stands beside what its lines alone make it.
#[cfg(test)]
#[derive(Debug)]
pub struct Stands {
    /// What each line is known by, and how far below its place among the lines alone it is.
    pub lines: Vec<(SharedString, f32)>,
    /// How high they are alone.
    pub high: f32,
    /// How far the view is past its beginning, and how much there is beneath the last of the lines.
    pub past: f32,
    pub more: f32,
    /// What it keeps its lines where they are by.
    pub keeps: String,
}

#[cfg(test)]
impl gpui_kit::Global for Drawings {}

#[cfg(test)]
pub fn drawn(cx: &mut App) -> usize {
    cx.default_global::<Drawings>().times
}

#[cfg(test)]
fn drawn_last(cx: &App) -> Entity<List> {
    let list = cx.global::<Drawings>().list.as_ref();
    list.and_then(|list| list.upgrade()).expect("a list shows")
}

#[cfg(test)]
pub fn stands(cx: &App) -> Stands {
    drawn_last(cx).read(cx).stands(cx)
}

/// Its reader goes to another window with the pointer where it is, which a test's window has in its corner
/// then.
#[cfg(test)]
pub fn leave(cx: &mut App) {
    drawn_last(cx).update(cx, |list, cx| list.is_left(cx));
}

/// Something it is laid out by changed, and it was not drawn since.
#[cfg(test)]
pub fn outdate(cx: &mut App) {
    drawn_last(cx).update(cx, |list, _| list.laid_with = None);
}

#[cfg(test)]
impl List {
    fn note_drawing(&self, cx: &mut Context<Self>) {
        let list = cx.weak_entity();
        let drawings = cx.default_global::<Drawings>();
        (drawings.times, drawings.list) = (drawings.times + 1, Some(list));
    }

    fn stands(&self, cx: &App) -> Stands {
        let shown = &self.shown;
        let lines = shown.lines.iter().zip(shown.flow.iter()).enumerate();
        let lines = lines.map(|(at, (placed, own))| (shown.key(at), placed.top - own.top));
        Stands {
            lines: lines.collect(),
            high: shown.flow_height,
            past: -self.scroll.offset().y.as_f32(),
            more: shown.height - shown.flow_height,
            keeps: self.told_keeping(cx),
        }
    }
}

impl Render for List {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::draws("sidebar/list");
        let look = cx.look();
        let laid = self.laid_with.as_ref().is_some_and(|(with, scale)| {
            Rc::ptr_eq(with, &look) && *scale == window.scale_factor().to_bits()
        });
        // The menu of a row goes as the list is scrolled away under it.
        let scrolled = self.scroll.offset();
        let open = kit::open_menu(cx).is_some_and(|menu| menu.read(cx).kind() == "chat");
        if let Some((_, opened)) = &self.menu {
            if open && *opened != scrolled {
                window.defer(cx, kit::close_menu);
            }
            if !open || *opened != scrolled {
                self.menu = None;
                self.uses(cx);
            }
        }
        if self.drag.is_none() {
            self.keep(laid, window, cx);
        }
        self.drag_on(window, cx);
        self.settle(window, cx);
        #[cfg(test)]
        self.note_drawing(cx);
        let focused = self
            .handles
            .iter()
            .find(|(_, handle)| handle.contains_focused(window, cx))
            .map(|(key, _)| key.clone());
        if focused != self.focused {
            self.focused = focused.clone();
            if let Some(key) = &focused {
                self.comes_with_keyboard(key, cx);
            }
            if let Some(key) = &focused
                && shows_focus(&self.handles[key], window)
                && let Some(at) = self.shown.find(key)
            {
                self.reveal(at, window);
            }
            // Only the lines near the screen keep theirs.
            let shown = &self.shown;
            if self.handles.len() > 400 {
                let keys: HashSet<SharedString> =
                    (0..shown.lines.len()).map(|at| shown.key(at)).collect();
                self.handles
                    .retain(|key, _| keys.contains(key) || focused.as_ref() == Some(key));
            }
        }
        let lists = lists(cx);
        let (mode, scope) = (lists.read(cx).mode(), lists.read(cx).scope());
        // The screens are no lines of it, and their box finds out by itself what fits.
        let is_lines = (mode, scope) != (Mode::Agent, Scope::Screens);
        let overflows = self.keeps.scrolls().filter(|_| is_lines);
        let content = match is_lines {
            false => {
                self.stage.borrow_mut().laid = None;
                screens::tree(window, cx)
            }
            true => Lines {
                list: cx.entity(),
                shown: self.shown.clone(),
                stage: self.stage.clone(),
            }
            .into_any_element(),
        };
        let name = lists.read(cx).list().word();
        let rows = el("div.rows")
            .key(name)
            .track_focus(&self.panel)
            .put(content);
        // It is a view of its own, laid out in the room the sidebar has for it.
        let scroll = el("div.scroll")
            .key("list")
            // The room beneath its last line is one of the lines' own.
            .style("width:100%;height:100%;padding-bottom:0")
            .role("tabpanel")
            .says(list_name(lists.read(cx).list()))
            // On a row the keys that lead to the next chat move that instead.
            .on_action(cx.listener(|list, pressed: &Pressed, _, cx| {
                let row = pressed.moves_up(cx).zip(list.focused.clone());
                if !row.is_some_and(|(up, key)| list.moves(&key, up, cx)) {
                    cx.propagate();
                }
            }));
        let by = ScrollsBy {
            handle: Some(self.scroll.clone()),
            drifts: Some(Rc::new(self.keeps.drifts())),
            within: Some(self.panel.clone()),
            ..ScrollsBy::default()
        };
        scrolled_with("conversations", by, scroll.child(rows), window, cx)
            .still(self.hears_pointer(cx))
            .still(self.notes_scrolling(overflows, cx))
    }
}
