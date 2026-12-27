//! Keeps the list where its reader has it as its lines come, leave and move, which changes.rs and
//! places.rs work out (.claude/rules/sidebar.md). What they do something to closes up at once. What goes
//! by itself leaves its room, which closes as soon as they are elsewhere or rest, so that none stands
//! for long.
use super::{
    List, Shown,
    changes::{Changed, Had},
    places::{Came, Flow, HAIR, Lies, Seen, Slides, Stays, View, in_sight},
};
use crate::{
    look::{
        HasLook, Tokens,
        arranged::{Group, Past, Subs},
    },
    model::{HasModel, Place},
    motion::{EASE, eased},
    sidebar::{
        board::Board,
        lights::{self, State},
        lines::{Laid as Layout, Line, Placed, Sizes},
        state::{Lists, Mode, Scope, lists, under_key},
        watch::watch,
    },
};
use gpui_kit::{
    App, Context, Hitbox, HitboxBehavior, IntoElement, MouseButton, MouseDownEvent, MouseExitEvent,
    MouseMoveEvent, Pixels, Point, SharedString, Styled, Task, Window, canvas, point, px,
};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    mem::discriminant,
    rc::Rc,
    time::{Duration, Instant},
};

/// How long its reader is away before the room left blank in it closes: the pointer may only have passed
/// over its edge.
const AWAY: Duration = Duration::from_millis(300);
/// How long nothing more leaves it before that closes where they were away already: what ends one after
/// another closes up once, and what begins right after it takes its room. Waiting longer spares hardly a
/// movement (docs/VERIFICATION.md, 2026-12-26).
const CALM: Duration = Duration::from_secs(1);
/// How long they do nothing in it before it closes around the row they are at: the pointer rests where it
/// pressed the chat they read by now.
const RESTS: Duration = Duration::from_secs(5);
/// The share of its way after which what gives way has cleared the place of what came.
const CLEARED: f32 = 0.35;

/// Which list it is: another one is laid out for itself.
#[derive(Clone, Debug, PartialEq)]
struct Which {
    mode: Mode,
    scope: Scope,
    search: SharedString,
    /// Whether sub-agents, and the chats of runs, are listed under rows.
    under: [bool; 2],
    /// What its chats stand under.
    by: (Group, Past),
    sizes: Sizes,
    /// Whether the workflows were read, whose chats leave it then: nobody has begun to use it before.
    settled: bool,
}

/// What the list stays where it is by.
pub(super) struct Keeping {
    of: Option<Which>,
    /// How far it was scrolled when it was last drawn, and how high its view was: its reader scrolled
    /// it where that is another by now.
    past: Pixels,
    view: Pixels,
    /// Its reader is at its beginning, where what comes atop it shows. They are so too while the row
    /// under the pointer has what is above it go up.
    begins: bool,
    /// Room is left blank between lines, or before the first.
    has_room: bool,
    /// Blank room at its end keeps it where it is.
    has_end: bool,
    /// All of its lines would show at its beginning.
    fits: bool,
    /// How high it is from its first line to its last.
    length: f32,
    /// There is more of it than its view shows, for which it has its scrollbar.
    scrolls: bool,
    /// Its reader is in it: the pointer is over it, or the keyboard or the menu of a row in it.
    attended: bool,
    /// They hold something of it, or have a menu of it open.
    held: bool,
    /// Where the pointer last moved to, and whether it left the window from there.
    pointer: Point<Pixels>,
    is_out: bool,
    /// When they last did something in it, or left it, and when its lines last changed.
    touched: Instant,
    changed: Instant,
    /// What room is left is all their row needs to stay where it is as they rest at it.
    rests: bool,
    /// It is looked at again then, for the room left in it to close.
    looks: Option<(Instant, Task<()>)>,
    /// They went elsewhere, so what room is left closes.
    closes: bool,
    /// The lines changed their order as they moved one from the keyboard.
    ordered: bool,
    /// The row that had the keyboard last.
    keyed: Option<SharedString>,
    /// What the window showed last.
    place: Place,
    slides: Option<Sliding>,
    /// How much further from its beginning it came to be without having moved, since the wheel asked.
    drift: Rc<Cell<Pixels>>,
    /// Where it hears the pointer.
    area: Rc<RefCell<Option<Hitbox>>>,
}

impl Keeping {
    pub fn new(place: Place, now: Instant) -> Self {
        Self {
            of: None,
            past: px(0.),
            view: px(0.),
            begins: true,
            has_room: false,
            has_end: false,
            fits: false,
            length: 0.,
            scrolls: false,
            attended: false,
            held: false,
            pointer: Point::default(),
            is_out: false,
            touched: now,
            changed: now,
            rests: false,
            looks: None,
            closes: false,
            ordered: false,
            keyed: None,
            place,
            slides: None,
            drift: Rc::default(),
            area: Rc::default(),
        }
    }

    /// Whether it is elsewhere than its lines alone would have it.
    fn is_apart(&self) -> bool {
        self.has_room || self.has_end || (self.past > px(HAIR) && (self.begins || self.fits))
    }

    /// When the room left in it closes, unless its reader does something in it before.
    fn closes_at(&self) -> Option<Instant> {
        if !self.is_apart() || self.held || self.rests {
            return None;
        }
        let calm = self.changed + CALM;
        Some(match self.attended {
            true => calm.max(self.touched + RESTS),
            // What was there as they left closes right after.
            false if self.changed <= self.touched => self.touched + AWAY,
            false => calm,
        })
    }

    /// Its reader does something in it, or left it.
    fn stirs(&mut self, now: Instant) {
        (self.touched, self.rests) = (now, false);
    }

    /// Whether there is more of it than its view shows, once that was laid out.
    pub fn scrolls(&self) -> Option<bool> {
        (self.view > px(0.)).then_some(self.scrolls)
    }

    /// Answers whether what was drawn holds in a view that turned out to be so high.
    pub fn holds_in(&self) -> impl Fn(Pixels, &Window) -> bool + use<> {
        let (view, length, has_end) = (self.view, self.length, self.has_end);
        move |now, window| {
            let is_longer = |view: Pixels| is_longer(length, view, window);
            now == view || view > px(0.) && !has_end && is_longer(now) == is_longer(view)
        }
    }

    /// Answers how far it drifted since this was last asked.
    pub fn drifts(&self) -> impl Fn() -> Pixels + use<> {
        let drift = self.drift.clone();
        move || drift.take()
    }

    pub fn slides(&self) -> Option<&Sliding> {
        self.slides.as_ref()
    }

    /// The list goes the way its reader has a line of it from the keyboard.
    pub fn order_by_hand(&mut self) {
        self.ordered = true;
    }
}

/// Whether lines so high together have more than a view shows.
fn is_longer(length: f32, view: Pixels, window: &Window) -> bool {
    window.pixel_snap(px(length)) - window.pixel_snap(view) > px(0.5)
}

/// Lines on their way to where they lie.
#[derive(Clone)]
pub(super) struct Sliding {
    slides: Slides,
    began: Instant,
}

impl Sliding {
    /// The share of its time that passed.
    fn share(&self, now: Instant, look: &Tokens) -> f32 {
        let passed = now.saturating_duration_since(self.began);
        (passed.as_secs_f32() / look.duration.as_secs_f32()).min(1.)
    }

    fn is_over(&self, now: Instant, look: &Tokens) -> bool {
        self.share(now, look) >= 1.
    }

    /// How much of their way the lines have still to go.
    fn left(&self, now: Instant, look: &Tokens) -> f32 {
        1. - eased(look.ease_out, self.share(now, look))
    }

    /// How far the line is from where it lies.
    pub fn by(&self, line: usize, now: Instant, look: &Tokens) -> f32 {
        self.slides.set_off(line) * self.left(now, look)
    }

    /// How far any of them is from there at most.
    pub fn furthest(&self, now: Instant, look: &Tokens) -> f32 {
        self.slides.furthest() * self.left(now, look)
    }

    /// How much shows of the line, which fades in where it came once the others made room.
    pub fn shows(&self, line: usize, now: Instant, look: &Tokens) -> f32 {
        let share = self.share(now, look);
        match self.slides.fades(line) {
            None => 1.,
            Some(None) => eased(EASE, ((share - CLEARED) / (1. - CLEARED)).max(0.)),
            Some(Some(from)) => from + (1. - from) * eased(EASE, share),
        }
    }
}

/// A line its reader let go of, by its key, and where it lies below the top of the view.
pub(super) type Dropped = (SharedString, f32);

impl Shown {
    /// The chats that are back, whose box is one line.
    fn backs(&self) -> impl Iterator<Item = &SharedString> {
        let boxes = self.flow.iter().filter_map(|placed| match &placed.line {
            Line::Backs(projects) => Some(projects),
            _ => None,
        });
        boxes.flat_map(|projects| projects.iter().flatten().map(|own| &own.0))
    }

    /// What its reader did something to a moment ago for which the line `at` left its place, or part of it
    /// did (`acts_on`): what it is of, the row it lies under, or a chat of its box that is no longer in
    /// that of `after`.
    fn acted_on(&self, at: usize, after: &Self, lists: &Lists, now: Instant) -> Vec<SharedString> {
        let line = &self.flow[at].line;
        let mut of: Vec<SharedString> = Vec::new();
        if matches!(line, Line::Backs(_)) {
            let stays: HashSet<&SharedString> = after.backs().collect();
            of.extend(self.backs().filter(|own| !stays.contains(own)).cloned());
        } else if let Some((_, own)) = self.keys[at].split_once(':') {
            of.push(own.to_owned().into());
        }
        if line.is_under() {
            let row = self.flow[..at].iter().rfind(|own| !own.line.is_under());
            of.extend(row.and_then(|row| match &row.line {
                Line::Chat { id, .. } => Some(under_key(id)),
                _ => None,
            }));
        }
        of.retain(|own| lists.is_acted_on(own, now));
        of
    }
}

/// The keys of `lines`, those of `before` for a line that is the same.
fn keys(lines: &[Placed], before: &Shown, board: &Board, scope: Scope) -> Vec<SharedString> {
    // These are known by their places in the board, which holds others there by now.
    let by_place = |line: &Line| {
        matches!(
            line,
            Line::Section(_) | Line::Folder(..) | Line::Workflow(_)
        )
    };
    let known = |at: usize, line: &Line| {
        let same = before.lines.get(at).filter(|known| known.line == *line);
        same.map(|_| before.keys[at].clone())
    };
    let keys = lines.iter().enumerate().map(|(at, placed)| {
        let line = &placed.line;
        let known = known(at, line).filter(|_| !by_place(line));
        known.unwrap_or_else(|| line.key(board, scope))
    });
    keys.collect()
}

impl List {
    fn view(&self, window: &Window) -> View {
        let height = window.pixel_snap(self.scroll.bounds().size.height);
        View {
            height: height.as_f32(),
            scale: window.scale_factor(),
        }
    }

    /// How far past its beginning the list shows, which goes by whole pixels of the display.
    fn past(&self, window: &Window) -> f32 {
        -window.pixel_snap(self.scroll.offset().y).as_f32()
    }

    /// Brings the list up to what changed in it, what its reader did and where they are. `is_laid` says
    /// that what its lines tell of is as it was.
    pub(super) fn keep(&mut self, is_laid: bool, window: &mut Window, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        self.attends(now, window, cx);
        let view = self.scroll.bounds().size.height;
        // A view that got higher has come down to where the list ended, whose blank room gets as much
        // higher.
        let ends = (self.keeps.past - (view - self.keeps.view)).max(px(0.));
        let has_grown = self.keeps.has_end && view > self.keeps.view;
        if has_grown && (-self.scroll.offset().y - ends).abs() < px(2.) {
            let x = self.scroll.offset().x;
            self.scroll.set_offset(point(x, -self.keeps.past));
        }
        let past = -self.scroll.offset().y;
        let scrolled = (past - self.keeps.past).abs() > px(HAIR);
        if scrolled || past <= px(HAIR) {
            self.keeps.begins = past <= px(HAIR);
        }
        if scrolled {
            // They are in it still, whatever is under the pointer.
            self.keeps.stirs(now);
        }
        if !is_laid {
            self.lay(None, window, cx);
        } else if scrolled || view != self.keeps.view {
            self.follow_reader(window);
        }
        let is_left = std::mem::take(&mut self.keeps.closes) && !self.keeps.attended;
        if is_left || self.keeps.closes_at().is_some_and(|at| at <= now) {
            self.close_up(window, cx);
        }
        self.looks_again(cx);
        (self.keeps.past, self.keeps.view) = (-self.scroll.offset().y, view);
        let look = cx.look();
        let slides = self.keeps.slides.take();
        self.keeps.slides = slides.filter(|slides| !slides.is_over(now, &look));
        if self.keeps.slides.is_some() {
            window.request_animation_frame();
        }
    }

    // ---- Where its reader is -----------------------------------------------------------------------

    /// Whether its reader is over the list with the pointer. They are not while they write elsewhere,
    /// for which it may rest on the chat they pressed.
    fn is_over(&self, window: &Window) -> bool {
        let area = self.keeps.area.borrow();
        let is_over = area.as_ref().is_some_and(|area| area.is_hovered(window));
        // One that left the window was last seen where it was. A test's window never says, and on macOS
        // it only tells that it left.
        is_over
            && !self.keeps.is_out
            && (window.is_window_hovered() || cfg!(any(test, feature = "pictures")))
    }

    /// Whether its reader is in it with the keyboard.
    fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        let row = self.focused.as_ref().and_then(|row| self.handles.get(row));
        let mut within = [Some(&self.panel), row].into_iter().flatten();
        window.last_press_was_keyboard() && within.any(|focus| focus.contains_focused(window, cx))
    }

    /// The row its reader has the menu or the keyboard at. On its way through the buttons of a row the
    /// keyboard is at that still.
    fn row_at_hand(&self, window: &Window, cx: &App) -> Option<&SharedString> {
        if let Some((row, _)) = &self.menu {
            return Some(row);
        }
        let row = self.focused.as_ref().or(self.keeps.keyed.as_ref())?;
        self.has_keyboard(window, cx).then_some(row)
    }

    /// The keyboard came to the row.
    pub(super) fn comes_with_keyboard(&mut self, row: &SharedString, cx: &mut Context<Self>) {
        self.keeps.keyed = Some(row.clone());
        self.keeps.stirs(cx.background_executor().now());
        self.looks_again(cx);
    }

    /// Looks where its reader is, who came to it or left it by now.
    fn attends(&mut self, now: Instant, window: &Window, cx: &App) {
        let held = self.press.is_some() || self.drag.is_some() || self.menu.is_some();
        let attended = held || self.has_keyboard(window, cx) || self.is_over(window);
        if (held, attended) != (self.keeps.held, self.keeps.attended) {
            (self.keeps.held, self.keeps.attended) = (held, attended);
            self.keeps.stirs(now);
        }
    }

    /// The pointer moved to `at`, or out of the window.
    fn points(&mut self, at: Option<Point<Pixels>>, window: &Window, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        // Windows tells of one that did not move as well, as when what is under it changed.
        let has_moved = at.is_some_and(|at| at != self.keeps.pointer);
        self.keeps.is_out = at.is_none();
        self.keeps.pointer = at.unwrap_or(self.keeps.pointer);
        self.attends(now, window, cx);
        if has_moved && self.is_over(window) {
            self.keeps.stirs(now);
        }
        self.looks_again(cx);
    }

    /// Whether the press goes on with clicks that put something away where it is, and what came under the
    /// pointer by now is of another kind: one click too many on the cross of the cards puts away no chat,
    /// whose own button is there then, and discards no draft.
    fn is_too_many(&mut self, press: &MouseDownEvent, window: &Window, cx: &Context<Self>) -> bool {
        if press.click_count < 2 {
            self.puts_away = None;
        }
        let Some(kind) = self.puts_away.filter(|_| self.is_over(window)) else {
            return false;
        };
        let seen = self.shown.tops();
        let seen = in_sight(
            self.shown.flow(),
            &seen,
            self.past(window),
            self.view(window),
        );
        let (line, _) = self.reader(&seen, window, cx).unwrap_or_default();
        line.is_none_or(|line| discriminant(&self.shown.lines[line].line) != kind)
    }

    /// Whether the last press was where the pointer had moved to.
    pub(super) fn is_pointed(&self, window: &Window) -> bool {
        self.keeps.pointer == window.mouse_position()
    }

    /// Has it looked at again as the room left in it may close. That is once, however often its reader does
    /// something before.
    fn looks_again(&mut self, cx: &mut Context<Self>) {
        let Some(at) = self.keeps.closes_at() else {
            self.keeps.looks = None;
            return;
        };
        if self
            .keeps
            .looks
            .as_ref()
            .is_some_and(|(then, _)| *then <= at)
        {
            return;
        }
        let wait = at.saturating_duration_since(cx.background_executor().now());
        let looks = cx.spawn(async move |list, cx| {
            cx.background_executor().timer(wait).await;
            let _ = list.update(cx, |list, cx| {
                list.keeps.looks = None;
                let now = cx.background_executor().now();
                match list.keeps.closes_at() {
                    Some(at) if at <= now => cx.notify(),
                    _ => list.looks_again(cx),
                }
            });
        });
        self.keeps.looks = Some((at, looks));
    }

    /// Its reader does something else by now, so that nothing they look at moves as its room closes.
    pub(super) fn goes_elsewhere(&mut self, cx: &mut Context<Self>) {
        if self.keeps.is_apart() {
            self.keeps.closes = true;
            cx.notify();
        }
    }

    /// The window shows `place`.
    pub(super) fn comes_to(&mut self, place: &Place, cx: &mut Context<Self>) {
        if self.keeps.place != *place {
            self.keeps.place = place.clone();
            self.keeps.closes = true;
            cx.notify();
        }
    }

    /// Hears the pointer come over what shows of the list and leave it, and each of its presses first.
    pub(super) fn hears_pointer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (area, list) = (self.keeps.area.clone(), cx.weak_entity());
        canvas(
            move |bounds, window, _| {
                let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
                area.replace(Some(hitbox));
            },
            move |_, _, window, _| {
                let (left, pressed) = (list.clone(), list.clone());
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if !phase.capture() || event.button != MouseButton::Left {
                        return;
                    }
                    let is = pressed.update(cx, |list, cx| list.is_too_many(event, window, cx));
                    if is.unwrap_or(false) {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                });
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.capture() {
                        let at = Some(event.position);
                        let _ = list.update(cx, |list, cx| list.points(at, window, cx));
                    }
                });
                window.on_mouse_event(move |_: &MouseExitEvent, phase, window, cx| {
                    if phase.capture() {
                        let _ = left.update(cx, |list, cx| list.points(None, window, cx));
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    // ---- Where its lines lie -----------------------------------------------------------------------

    /// Lays the lines out anew: each its reader sees stays there as far as what changed lets it.
    /// `dropped` is the one they put somewhere.
    pub(super) fn lay(
        &mut self,
        dropped: Option<Dropped>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.laid_with = Some((cx.look(), window.scale_factor().to_bits()));
        let known = lists(cx);
        let (board, folds) = known.update(cx, |lists, cx| (lists.drawn(cx), lists.take_folds()));
        let own = cx.own();
        let sizes = Sizes::of(&own);
        let (agents, runs) = (own.row.subs == Subs::All, own.row.subs != Subs::Off);
        // Only a list by what chats do asks each.
        let states: HashMap<SharedString, State> = match own.side.group == Group::State {
            false => HashMap::new(),
            true => {
                let chats: Vec<_> = {
                    let board = board.borrow();
                    let sections = &board.groups.active.sections;
                    let folders = sections.iter().flat_map(|section| &section.folders);
                    folders.flat_map(|folder| folder.chats.clone()).collect()
                };
                let light = |id: SharedString| Some((id.clone(), lights::of(&id, cx).state?));
                chats.into_iter().filter_map(light).collect()
            }
        };
        let model = cx.model().clone();
        let now = cx.now();
        let watch = watch(cx).read(cx);
        let workspace = model.workspace.read(cx);
        let lists = known.read(cx);
        let layout = Layout {
            board: &board.borrow(),
            lists,
            find: &|id| workspace.row(id),
            sizes: &sizes,
            own: &own,
            state: &|id| states.get(id).copied(),
            agents,
            runs,
            open: model.nav.read(cx).chat().map(|open| open.as_ref()),
            kept: watch.monitored(),
            unread: &|row| watch.answered_unseen(row, now),
            now,
        }
        .lay();
        let scope = lists.scope();
        let of = Which {
            mode: lists.mode(),
            scope,
            search: lists.search().clone(),
            under: [agents, runs],
            by: (own.side.group, own.side.past),
            sizes,
            settled: model.flows.read(cx).settled(),
        };
        let ordered = std::mem::take(&mut self.keeps.ordered);
        let before = self.shown.clone();
        let keys = keys(&layout.lines, &before, &board.borrow(), scope);
        let is_new = self.keeps.of.as_ref() != Some(&of);
        self.keeps.of = Some(of);
        let mut shown = Shown {
            serial: before.serial + 1,
            flow: Rc::new(layout.lines),
            flow_height: layout.height,
            keys: Rc::new(keys),
            scope,
            board: board.clone(),
            lines: Rc::default(),
            height: 0.,
        };
        let is_same = || {
            before.keys == shown.keys
                && before.flow_height == shown.flow_height
                && (before.flow.iter().zip(shown.flow.iter()))
                    .all(|(before, now)| before.top == now.top && before.height == now.height)
        };
        if is_new || shown.flow.is_empty() || self.scroll.bounds().size.height <= px(0.) {
            // Another list is as far from its beginning as its reader had the one before it.
            if self.keeps.begins {
                self.scroll
                    .set_offset(point(self.scroll.offset().x, px(0.)));
            }
            (shown.lines, shown.height) = (shown.flow.clone(), shown.flow_height);
            (self.keeps.has_room, self.keeps.has_end) = (false, false);
            (self.keeps.scrolls, self.keeps.slides) = (false, None);
            self.keeps.length = shown.flow_height;
            self.shown = Rc::new(shown);
            self.measures(window);
        } else if is_same() {
            // What a line is of may be elsewhere among the folders by now.
            (shown.lines, shown.height) = (at(&shown.flow, &before.tops()), before.height);
            self.shown = Rc::new(shown);
            self.follow_reader(window);
        } else {
            let now = cx.background_executor().now();
            let changed = {
                let places = shown.keys.iter().enumerate();
                let places: HashMap<&SharedString, usize> =
                    places.map(|(at, key)| (key, at)).collect();
                let places = before
                    .keys
                    .iter()
                    .map(|key| places.get(key).copied())
                    .collect();
                let lists = known.read(cx);
                let is_acted_on = |line| !before.acted_on(line, &shown, lists, now).is_empty();
                let folded_by = |line: usize| before.flow[line].line.folded_by(&before.keys[line]);
                let is_folded = |line: usize| !folds.is_empty() && folds.contains(&folded_by(line));
                Changed::new(&before.flow, &shown.flow, places, is_acted_on, is_folded)
            };
            known.update(cx, |lists, _| {
                let done = changed.done.iter();
                let done = done.flat_map(|line| before.acted_on(*line, &shown, lists, now));
                for own in done.collect::<Vec<_>>() {
                    lists.act_shows(&own);
                }
            });
            (self.keeps.changed, self.keeps.rests) = (now, false);
            self.change(&changed, (dropped, ordered), shown, window, cx);
        }
    }

    /// Has `shown` in the place of what the list shows now, from which it `changed`: maybe as its reader
    /// `dropped` a line somewhere, or `ordered` them from the keyboard.
    fn change(
        &mut self,
        changed: &Changed,
        (dropped, ordered): (Option<Dropped>, bool),
        shown: Shown,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let (view, past) = (self.view(window), self.past(window));
        let before = self.shown.clone();
        let (flow, tops) = (shown.flow(), before.tops());
        let seen = in_sight(before.flow(), &tops, past, view);
        let dropped = dropped.and_then(|(key, y)| Some(Stays::Line(shown.find(&key)?, y)));
        // Ordered from the keyboard, it is as far from its beginning as it was.
        let ordered = ordered.then(|| match past <= HAIR {
            true => Stays::Beginning,
            false => Stays::Line(0, flow.lines[0].top - past),
        });
        let (lies, by_itself) = match dropped.or(ordered) {
            Some(stays) => (flow.place(stays, &[], view), false),
            None => {
                let had = Had {
                    flow: before.flow(),
                    tops: &tops,
                    past,
                    begins: self.keeps.begins,
                    reader: self.reader(&seen, window, cx),
                };
                changed.lies(&had, flow, view)
            }
        };
        // Where they show now, some of them on their way to where they lie. What its reader does is
        // there at once.
        let shows = seen.iter().filter(|_| by_itself);
        let shows = shows.filter_map(|seen| {
            let line = changed.now[seen.line]?;
            let (y, much) = self.shows(seen, cx);
            Some((Seen { line, y }, much))
        });
        let shows: Vec<(Seen, f32)> = shows.collect();
        let known: HashSet<usize> = changed.now.iter().flatten().copied().collect();
        let left = seen.iter().filter(|seen| changed.now[seen.line].is_none());
        let left: Vec<f32> = left.map(|seen| seen.y).collect();
        let came = |seen: &Seen| match known.contains(&seen.line) {
            true => Came::Aside,
            false if left.iter().any(|y| (y - seen.y).abs() < 1.) => Came::Instead,
            false => Came::Anew,
        };
        self.slide(&shows, flow, &lies, came, view, cx);
        self.put(shown, lies, window);
    }

    /// Where the line shows, on its way to where it lies, and how much of it does.
    fn shows(&self, seen: &Seen, cx: &Context<Self>) -> (f32, f32) {
        let Some(slides) = &self.keeps.slides else {
            return (seen.y, 1.);
        };
        let (now, look) = (cx.background_executor().now(), cx.look());
        let y = seen.y + slides.by(seen.line, now, &look);
        (y, slides.shows(seen.line, now, &look))
    }

    /// The line its reader is at, of those in sight, and how far below the top of the view they are:
    /// at none where the pointer is over blank room.
    fn reader(
        &self,
        seen: &[Seen],
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<(Option<usize>, f32)> {
        let height = |seen: &Seen| self.shown.lines[seen.line].height;
        let is_over = self.is_over(window);
        let is_at_hand = self.menu.is_some() || !is_over;
        let row = self.row_at_hand(window, cx).filter(|_| is_at_hand);
        let row = row.and_then(|row| {
            // A card has the keyboard on a button of it.
            let card = row
                .strip_suffix("/open")
                .filter(|row| row.starts_with("card:"));
            let line = self.shown.find(card.unwrap_or(row))?;
            seen.iter().find(|seen| seen.line == line)
        });
        if let Some(row) = row {
            return Some((Some(row.line), row.y + height(row) / 2.));
        }
        if !is_over {
            return None;
        }
        let pointer = window.mouse_position().y - self.scroll.bounds().top();
        let pointer = pointer.as_f32();
        let ends = |seen: &&Seen| pointer < self.shows(seen, cx).0 + height(seen);
        let next = seen.iter().find(ends)?;
        // On its way there, it is where it lies that counts.
        let at = pointer - (self.shows(next, cx).0 - next.y);
        Some(((at >= next.y).then_some(next.line), at))
    }

    /// Has the lines that have to move slide from where they show, unless nothing in the sidebar moves.
    fn slide(
        &mut self,
        shows: &[(Seen, f32)],
        flow: Flow,
        lies: &Lies,
        came: impl Fn(&Seen) -> Came,
        view: View,
        cx: &mut Context<Self>,
    ) {
        let slides = (!cx.reduce_motion()).then(|| {
            let now = in_sight(flow, &lies.tops, lies.past, view);
            let before: Vec<Seen> = shows.iter().map(|(seen, _)| *seen).collect();
            let much = |line: usize| {
                let own = shows.iter().find(|(seen, _)| seen.line == line);
                own.map_or(1., |(_, much)| *much)
            };
            Slides::new(&before, &now, came, much)
        });
        let began = cx.background_executor().now();
        self.keeps.slides = (slides.flatten()).map(|slides| Sliding { slides, began });
    }

    /// Room its reader scrolled out of sight closes, and as far as they scrolled up from its end, the
    /// room there does. What they see stays where they have it.
    fn follow_reader(&mut self, window: &Window) {
        let shown = self.shown.clone();
        let tops = [&shown.lines, &shown.flow].map(|lines| lines.first().map(|placed| placed.top));
        // Scrolled by whole pixels of the display, it may begin a part of one further down.
        let is_off = self.keeps.begins && tops[0] != tops[1];
        if self.keeps.has_room || self.keeps.has_end || is_off {
            let (view, past) = (self.view(window), self.past(window));
            let tops = shown.tops();
            if let Some(lies) = shown.flow().scrolled(&tops, past, view) {
                let same = lies.past == past && lies.height == shown.height;
                if !same || tops != lies.tops {
                    self.put(shown.as_ref().clone(), lies, window);
                }
            }
        }
        self.measures(window);
    }

    /// Closes the room left in the list, whose lines slide to where they alone would have them: around the
    /// row its reader is at, or from its beginning if they were there or all of it shows, else from the
    /// first in sight.
    fn close_up(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.keeps.rests = true;
        let (view, past) = (self.view(window), self.past(window));
        let shown = self.shown.clone();
        if !self.keeps.is_apart() || shown.flow.is_empty() || view.height <= 0. {
            return;
        }
        let flow = shown.flow();
        let seen = in_sight(flow, &shown.tops(), past, view);
        let at = self.reader(&seen, window, cx).and_then(|(line, _)| line);
        let lies = match seen.iter().find(|seen| Some(seen.line) == at) {
            Some(own) => flow.around(&seen, *own, view),
            None => {
                let stays = flow.closes(&seen, self.keeps.begins, view);
                self.keeps.begins = stays == Stays::Beginning;
                flow.alone(stays, view)
            }
        };
        let shows = seen.iter().map(|seen| {
            let (y, much) = self.shows(seen, cx);
            (Seen { y, ..*seen }, much)
        });
        let shows: Vec<(Seen, f32)> = shows.collect();
        self.slide(&shows, flow, &lies, |_| Came::Aside, view, cx);
        self.put(shown.as_ref().clone(), lies, window);
    }

    /// Closes the room left in the list at once, with the line `at` where it is and nothing on its way.
    pub(super) fn close_around(&mut self, at: usize, window: &Window) {
        self.keeps.slides = None;
        if !self.keeps.has_room {
            return;
        }
        let (view, past) = (self.view(window), self.past(window));
        let shown = self.shown.clone();
        let stays = Stays::Line(at, shown.lines[at].top - past);
        let lies = shown.flow().place(stays, &[], view);
        self.put(shown.as_ref().clone(), lies, window);
    }

    /// Has the list lie as `lies` says: nothing its reader sees moves as it comes to be further from
    /// its beginning, or nearer to it.
    fn put(&mut self, mut shown: Shown, lies: Lies, window: &Window) {
        let moved = px(lies.past - self.past(window));
        if moved != px(0.) {
            let offset = self.scroll.offset();
            let y = match lies.past > 0. {
                true => offset.y - moved,
                false => px(0.),
            };
            self.scroll.set_offset(point(offset.x, y));
            self.keeps.drift.set(self.keeps.drift.get() + moved);
            if let Some((_, scrolled)) = &mut self.menu {
                scrolled.y += y - offset.y;
            }
        }
        self.keeps.begins |= lies.past <= 0.;
        self.keeps.has_room = lies.has_room;
        self.keeps.has_end = lies.has_end;
        (shown.height, self.keeps.length) = (lies.height, lies.length);
        shown.lines = at(&shown.flow, &lies.tops);
        self.shown = Rc::new(shown);
        self.keeps.past = -self.scroll.offset().y;
        self.measures(window);
    }

    /// Looks whether the list has more than its view shows. One that has its scrollbar keeps it while
    /// part of it is out of sight, and one only ever has it for its lines, not for what keeps them
    /// where they are: its rows would get narrower for it.
    fn measures(&mut self, window: &Window) {
        let height = self.scroll.bounds().size.height;
        self.keeps.fits = self.shown.flow_height <= height.as_f32() + HAIR;
        let is_longer = is_longer(self.keeps.length, self.scroll.bounds().size.height, window);
        let is_past = self.scroll.offset().y < px(-HAIR);
        self.keeps.scrolls = is_longer || (self.keeps.scrolls && is_past);
    }
}

/// `flow` with its lines where `tops` says.
fn at(flow: &Rc<Vec<Placed>>, tops: &[f32]) -> Rc<Vec<Placed>> {
    let lines = || flow.iter().zip(tops);
    if lines().all(|(placed, top)| placed.top == *top) {
        return flow.clone();
    }
    let lines = lines().map(|(placed, top)| Placed {
        top: *top,
        ..placed.clone()
    });
    Rc::new(lines.collect())
}
