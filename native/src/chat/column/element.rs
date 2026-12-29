//! Draws the column: makes and lays out the pieces state.rs asks for, puts those on screen in their
//! places, and hears what the reader does over them.
use super::{
    super::{Piece, is_pointed},
    goal::Goal,
    state::{At, Column, Frame, Made, Step},
};
use crate::{
    kit::standing,
    text::{self, Found, InRegion},
    ui::{kept_but_for, made_of, scroll_column, sliding_up_to, typing},
    work,
};
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, Element, ElementId, EntityId,
    FocusHandle, GlobalElementId, HitboxBehavior, HitboxId, InspectorElementId, InteractiveElement,
    IntoElement, KeyDownEvent, KeyUpEvent, Keystroke, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Role, ScrollDelta, ScrollEvent,
    SharedString, Size, Style, Styled, Window, base::ScrollbarHandle, canvas, div, point,
    prelude::FluentBuilder as _, px, size,
};
use smallvec::SmallVec;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

/// The keys that scroll a chat down.
const DOWN: [&str; 4] = ["down", "pagedown", "end", "space"];
/// The keys that press what has the keyboard.
const PRESS: [&str; 2] = ["enter", "space"];
/// The column's own element, in which its rows are.
const ID: &str = "column";

/// What the column asks of the chat it shows.
pub trait Messages {
    /// A number that changes with what the message at `at` shows, other than by its own pieces.
    fn generation(&self, at: usize, id: &SharedString, cx: &mut App) -> u64;
    /// How often the message changed by itself, as a running reply does, or something came and went in it
    /// that nobody opened.
    fn changes(&self, _at: usize, _id: &SharedString, _: &mut App) -> u64 {
        0
    }
    /// A number that changes as its reader opens or closes something of the message, and as nothing else
    /// does: that stays where it is, and a chat stays there with it. Whatever else changes in the message is
    /// followed, however soon after a press.
    fn opened(&self, _at: usize, _id: &SharedString, _: &mut App) -> u64 {
        0
    }
    /// How often something its reader opened of the message brought what had to be read first, such as
    /// what a call returned: it is theirs too, however long it took.
    fn arrived(&self, _at: usize, _id: &SharedString, _: &mut App) -> u64 {
        0
    }
    /// Has everything show that came by now, where some of it waits for its time: its reader was away, and none of
    /// that is to come before their eyes.
    fn shows_all(&self, _: &mut App) {}
    /// What is marked in the text of the piece `key` of a message.
    fn found(&self, _message: &SharedString, _key: &SharedString, _: &App) -> Option<Found> {
        None
    }
    /// The chat its pieces read as they are drawn, with a number that tells what of it they show, but
    /// for the words its reply writes and the calls it makes: those change it many times a second, and the
    /// pieces of that reply are made again for them.
    fn but_words(&self, _: &App) -> Option<(EntityId, u64)> {
        None
    }
    /// The pieces of the message at `at`.
    fn pieces(&self, at: usize, id: &SharedString, window: &mut Window, cx: &mut App)
    -> Vec<Piece>;
}

/// The column of the chat shown, as its element, its scrollbar and the page share it.
#[derive(Clone, Default)]
pub struct Handle(pub(super) Rc<Shared>);

#[derive(Default)]
pub(super) struct Shared {
    /// Its place for the keyboard, where whoever keeps it gives it that.
    focus: RefCell<Option<FocusHandle>>,
    /// What assistive technology finds there, where Tab comes to it.
    heard: RefCell<Option<(Role, SharedString)>>,
    column: RefCell<Column>,
    bounds: Cell<Bounds<Pixels>>,
    /// The rows drawn last, each with its place for the keyboard.
    focuses: RefCell<HashMap<SharedString, FocusHandle>>,
    /// The words its reader goes to with the next frame.
    pub(super) goal: RefCell<Option<Goal>>,
    /// What lies over it, for those not to be beneath.
    pub(super) covered: Cell<Bounds<Pixels>>,
    /// Where it has the pointer, over all that is in it.
    area: Cell<Option<HitboxId>>,
    /// The buttons of the mouse that are down, wherever they went down.
    buttons: RefCell<Vec<MouseButton>>,
    /// Its text, for whoever asks what its reader chose there.
    region: RefCell<Option<InRegion>>,
}

impl Handle {
    /// One whose column opens at its beginning, where others open at their end.
    pub fn from_the_beginning() -> Self {
        let handle = Self::default();
        handle.with(|column| column.begin_at_start());
        handle
    }

    /// Takes the messages the column has now, in their order, each with a guess at how high it is.
    /// Those it had keep their rows.
    pub fn set_messages(&self, messages: impl Iterator<Item = (SharedString, f64)>) {
        self.with(|column| column.set_messages(messages));
    }

    /// Reads or changes the column, but not while it is laid out.
    pub fn with<R>(&self, with: impl FnOnce(&mut Column) -> R) -> R {
        with(&mut self.0.column.borrow_mut())
    }

    /// Has the keyboard as `focus` from now on, for whoever gives it that.
    pub fn track_focus(&self, focus: &FocusHandle) {
        self.0.focus.replace(Some(focus.clone()));
    }

    /// Tab comes to it as `focus`, so that the keys scroll it without a pointer, and assistive
    /// technology finds it by `name`.
    pub fn stop(&self, focus: &FocusHandle, role: Role, name: impl Into<SharedString>) {
        self.track_focus(focus);
        self.0.heard.replace(Some((role, name.into())));
    }

    fn focus(&self) -> Option<FocusHandle> {
        self.0.focus.borrow().clone()
    }

    /// Its text, once it was laid out.
    pub fn region(&self) -> Option<InRegion> {
        self.0.region.borrow().clone()
    }

    /// Makes the rows of the message at `at`, and answers the number of what they were made of, which
    /// is `generation` where that is known already.
    pub(super) fn make(
        &self,
        at: usize,
        generation: Option<u64>,
        messages: &dyn Messages,
        window: &mut Window,
        cx: &mut App,
    ) -> u64 {
        let id = self.with(|column| column.id(at).clone());
        let generation = generation.unwrap_or_else(|| messages.generation(at, &id, cx));
        let made = Made {
            generation,
            changes: messages.changes(at, &id, cx),
            opened: messages.opened(at, &id, cx),
            arrived: messages.arrived(at, &id, cx),
        };
        let pieces = messages.pieces(at, &id, window, cx);
        self.with(|column| column.made(at, pieces, made));
        generation
    }

    /// The first row below the one numbered `after` (`At::number`), or of all of them, with its number
    /// and drawn apart from the column, as it stands there: what reads the text of rows out of sight
    /// goes from one to the next, and has those of further messages made on its way.
    fn next_piece(
        &self,
        after: Option<u64>,
        messages: &dyn Messages,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<(u64, AnyElement)> {
        loop {
            match self.with(|column| column.next_row(after)) {
                Ok(at) => {
                    let at = at?;
                    let piece = self.with(|column| column.piece(at).clone());
                    let row = div().id(row_id(&piece.key)).child((piece.draw)(window, cx));
                    let row = div().id(piece.key.clone()).child(row);
                    return Some((at.number(), div().id(ID).child(row).into_any_element()));
                }
                Err(message) => {
                    self.make(message, None, messages, window, cx);
                }
            }
        }
    }

    /// A key that presses what has the keyboard may open or close something: the row it is in keeps
    /// its place, as one the pointer pressed does.
    fn touched_by(&self, key: &Keystroke, window: &Window, cx: &App) {
        if !PRESS.contains(&key.key.as_str()) || typing(window) {
            return;
        }
        let focuses = self.0.focuses.borrow();
        let mut rows = focuses.iter();
        let row = rows.find(|(_, focus)| focus.contains_focused(window, cx));
        self.with(|column| {
            let place = row.and_then(|(key, _)| column.find_row(key));
            // Just within it.
            column.touched(place.map(|(_, y)| y + 1.));
        });
    }

    /// Whether the pointer is on the column, on whatever in it that is: the bar of a box and a web page, which keep
    /// it from all that lies beneath, are in it too. Its own bar is not.
    pub fn has_pointer(&self, window: &Window) -> bool {
        let area = self.0.area.get();
        area.is_some_and(|area| area.is_hovered(window))
    }

    /// Whether a scrollbar and a way back to the end stand beside the rows.
    fn beside(&self) -> [bool; 2] {
        self.with(|column| [column.scrolls(), column.offers_end()])
    }

    fn drift(&self) -> Pixels {
        self.with(|column| px(column.take_drift() as f32))
    }
}

impl ScrollbarHandle for Handle {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.0.bounds.get()
    }

    fn offset(&self) -> Point<Pixels> {
        point(px(0.), px(-self.with(|column| column.past()) as f32))
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        self.with(|column| column.scroll_to(f64::from(-offset.y.as_f32())));
    }

    fn content_size(&self) -> Size<Pixels> {
        let length = self.with(|column| column.length());
        size(self.0.bounds.get().size.width, px(length as f32))
    }

    fn start_drag(&self) {
        self.with(Column::start_drag);
    }

    fn end_drag(&self) {
        self.with(Column::end_drag);
    }
}

/// How the column's content lies: how wide it is at most, and the room around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lies {
    pub widest: Pixels,
    pub aside: Pixels,
    pub above: Pixels,
    pub below: Pixels,
}

/// The column named `id`, over the chat `messages` answers for. `live` says a reply of it runs.
pub fn column(
    id: impl Into<ElementId>,
    handle: &Handle,
    messages: Rc<dyn Messages>,
    lies: Lies,
    live: bool,
) -> impl IntoElement {
    let (drifts, hears) = (handle.clone(), handle.clone());
    let (moves, draws, asks) = (Rc::downgrade(&handle.0), handle.clone(), messages.clone());
    let element = ColumnElement {
        handle: handle.clone(),
        messages,
        lies,
        live,
        beside: handle.beside(),
    };
    // Its text is chosen as one, the rows out of sight among it.
    let element = text::region("text", element)
        // Regions are kept in mind long after they show, and would keep the column with all its chat.
        .scrolls(move |by, _, _| {
            if let Some(moves) = moves.upgrade().map(Handle) {
                moves.set_offset(moves.offset() - point(px(0.), by));
            }
        })
        .draws(move |after, window, cx| draws.next_piece(after, &*asks, window, cx));
    let laid = handle.clone();
    let area = canvas(
        move |bounds, window, _| {
            let area = window.insert_hitbox(bounds, HitboxBehavior::Normal);
            laid.0.area.set(Some(area.id));
        },
        |_, (), _, _| {},
    );
    let (keys, turned) = (handle.clone(), handle.clone());
    let scrolls = scroll_column(id, handle, move || drifts.drift(), element)
        .turns(move |down, cx| {
            let now = cx.background_executor().now();
            turned.with(|column| match down {
                true => column.asks_down(now),
                false => column.turns_up(),
            });
        })
        .hears(listens(hears))
        .over(area.absolute().inset_0())
        .keys(move |event, cx| {
            let (key, now) = (event.keystroke.key.as_str(), cx.background_executor().now());
            keys.with(|column| match key {
                _ if DOWN.contains(&key) && !event.keystroke.modifiers.shift => {
                    column.asks_down(now);
                }
                "up" | "pageup" | "home" => column.turns_up(),
                _ => {}
            });
        })
        .when_some(handle.focus(), |this, focus| this.track_focus(&focus))
        .when_some(handle.0.heard.borrow().clone(), |this, (role, name)| {
            this.heard(role, name)
        })
        .size_full();
    let (pressed, released) = (handle.clone(), handle.clone());
    div()
        .size_full()
        .capture_key_down(move |event: &KeyDownEvent, window, cx| {
            pressed.with(Column::waits_no_more);
            pressed.touched_by(&event.keystroke, window, cx);
        })
        // A control is pressed as its key is let go.
        .capture_key_up(move |event: &KeyUpEvent, window, cx| {
            released.touched_by(&event.keystroke, window, cx);
        })
        .child(scrolls)
}

/// Hears the wheel over the column that nothing within it took, and every press in it before what is
/// pressed does, until its button comes up wherever that is.
fn listens(handle: Handle) -> impl IntoElement {
    let measured = handle.clone();
    canvas(
        move |_, window, _| {
            window.insert_hitbox(measured.viewport_bounds(), HitboxBehavior::Normal)
        },
        move |_, hitbox, window, _| {
            let view = window.current_view();
            let (wheel, over) = (handle.clone(), hitbox);
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if !phase.bubble() || event.modifiers.control || !over.should_handle_scroll(window)
                {
                    return;
                }
                let down = match event.delta {
                    ScrollDelta::Lines(lines) => -lines.y,
                    ScrollDelta::Pixels(pixels) => -pixels.y.as_f32(),
                };
                let now = cx.background_executor().now();
                wheel.with(|column| match down {
                    0. => {}
                    down if down > 0. => column.asks_down(now),
                    _ => column.turns_up(),
                });
            });
            let down = |handle: &Handle, at: Point<Pixels>| {
                f64::from((at.y - handle.viewport_bounds().top()).as_f32())
            };
            let pressed = handle.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if !phase.capture() {
                    return;
                }
                pressed.0.buttons.borrow_mut().push(event.button);
                if !pressed.has_pointer(window) {
                    return;
                }
                let y = down(&pressed, event.position);
                pressed.with(|column| column.press(y));
                // The scrollbar goes a page at a time beside its thumb.
                let bounds = pressed.viewport_bounds();
                if event.button == MouseButton::Left && event.position.x >= bounds.right() {
                    let now = cx.background_executor().now();
                    pressed.with(|column| column.asks_down(now));
                }
            });
            let lets_go = move |handle: &Handle, cx: &mut App| {
                if handle.with(Column::let_go) {
                    cx.notify(view);
                }
            };
            let released = handle.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if !phase.capture() {
                    return;
                }
                if released.has_pointer(window) {
                    let y = down(&released, event.position);
                    released.with(|column| column.touched(Some(y)));
                }
                // It is held until the last of them comes up. A Mac tells of a press with Control as the right one's,
                // and of its end as the left one's where Control came up first.
                let is_down = {
                    let mut buttons = released.0.buttons.borrow_mut();
                    let is_known = buttons.contains(&event.button);
                    buttons.retain(|button| is_known && *button != event.button);
                    !buttons.is_empty()
                };
                if !is_down {
                    lets_go(&released, cx);
                }
            });
            // One that came up where the window did not hear of it.
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase.capture() && event.pressed_button.is_none() {
                    handle.0.buttons.take();
                    lets_go(&handle, cx);
                }
            });
        },
    )
    .absolute()
}

pub(super) struct ColumnElement {
    pub(super) handle: Handle,
    pub(super) messages: Rc<dyn Messages>,
    lies: Lies,
    live: bool,
    /// What stands beside the rows, drawn for the column as it was.
    beside: [bool; 2],
}

/// How many times as high as the view a row is at most that is moved as it was drawn.
const HIGHEST: f32 = 2.;

/// What a row's text is found under, below its key.
fn row_id(key: &SharedString) -> ElementId {
    (ElementId::from(key.clone()), "row").into()
}

/// What the row of `piece`, the one at `at`, draws: `width` wide, `left` into what is drawn, with what
/// is `found` in it marked.
///
/// It stays as it was drawn while it is the same piece in the same place, with the same marks: what is
/// hovered in one, or comes to another, draws that alone. Where it `slides` it is moved so too, all of it
/// drawn for that, out of sight as well, as long as it comes out no higher than that says.
#[allow(clippy::too_many_arguments, reason = "all that a row is drawn by")]
pub(super) fn row_content(
    at: At,
    piece: &Piece,
    [left, width]: [Pixels; 2],
    slides: Option<Pixels>,
    but_words: Option<(EntityId, u64)>,
    found: Option<Found>,
    window: &mut Window,
    cx: &mut App,
) -> text::Piece {
    let (draw, (chat, told)) = (piece.draw.clone(), but_words.unzip());
    let work = piece.told_of_work.then(|| work::told_of(cx));
    let but_for: SmallVec<[EntityId; 3]> =
        chat.into_iter().chain(work.into_iter().flatten()).collect();
    let more = piece
        .points
        .as_ref()
        .is_some_and(|message| is_pointed(message, cx));
    let of = made_of((piece.made(), told, &found, standing(cx), more));
    let (id, of) = (row_id(&piece.key), (of, but_for.as_slice()));
    let draw = move |window: &mut Window, cx: &mut App| draw(window, cx);
    let row = match slides {
        Some(most) => sliding_up_to("row", id, [width, most], of, draw, window, cx),
        None => kept_but_for("row", id, width, of, draw, window, cx),
    };
    text::piece(at.number(), div().pl(left).child(row)).found(found)
}

/// A row laid out for a frame.
struct LaidRow {
    element: AnyElement,
    focus: FocusHandle,
}

impl LaidRow {
    /// The row of `piece`, as `row_content` has it.
    fn new(focus: FocusHandle, key: SharedString, content: text::Piece) -> Self {
        let element = div()
            .id(key)
            .track_focus(&focus)
            .child(content)
            .into_any_element();
        Self { element, focus }
    }
}

/// The rows laid out for a frame.
pub struct Laid {
    rows: Vec<AnyElement>,
}

impl ColumnElement {
    /// Has the messages on screen made again whose pieces changed, and those that came at the end of a chat that
    /// follows it.
    fn look(&self, checked: &mut HashMap<SharedString, u64>, cx: &mut App) -> bool {
        let mut changed = false;
        let looked = |column: &mut Column| column.on_screen().chain(column.since());
        for at in self.handle.with(looked) {
            changed |= self.is_late(at, checked, cx);
        }
        changed
    }

    /// Whether the pieces of the message at `at` changed, which is made again then.
    fn is_late(&self, at: usize, checked: &mut HashMap<SharedString, u64>, cx: &mut App) -> bool {
        let named = |column: &mut Column| (column.id(at).clone(), column.generation(at));
        let (id, made) = self.handle.with(named);
        let now = checked
            .entry(id.clone())
            .or_insert_with(|| self.messages.generation(at, &id, cx));
        let late = made != Some(*now);
        if late {
            self.handle.with(|column| column.stale(at));
        }
        late
    }
}

impl Element for ColumnElement {
    type RequestLayoutState = ();
    type PrepaintState = Laid;

    fn id(&self) -> Option<ElementId> {
        Some(ID.into())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style {
            flex_grow: 1.,
            flex_shrink: 1.,
            flex_basis: px(0.).into(),
            ..Style::default()
        };
        style.min_size.height = px(0.).into();
        style.size.width = gpui_kit::relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Laid {
        let Lies {
            widest,
            aside,
            above,
            below,
        } = self.lies;
        let whole = bounds.size.width.min(widest);
        let width = (whole - aside * 2.).max(px(0.));
        let left = (bounds.size.width - whole) / 2. + aside;
        let handle = self.handle.clone();
        handle.0.bounds.set(bounds);
        handle.0.region.replace(InRegion::now(window, cx));
        let focuses = handle.0.focuses.take();
        let goal = handle.0.goal.take();
        if let Some(goal) = &goal {
            self.approach(goal, bounds, [left, width], window, cx);
        }
        let frame = Frame {
            width: width.as_f32(),
            height: f64::from(bounds.size.height.as_f32()),
            scale: f64::from(window.scale_factor()),
            now: cx.background_executor().now(),
            live: self.live,
        };
        // Its reader is back at it: another page was in its place, its window out of sight, or another one theirs.
        let id = id.expect("it has a name");
        let is_active = window.is_window_active();
        let was_active = window.with_element_state(id, |was: Option<bool>, _| (was, is_active));
        let unseen = was_active.is_none() || window.was_unseen();
        let comes = unseen || is_active && was_active == Some(false);
        if was_active.is_none() {
            // Another page was in its place, where a button that came up was heard of by that alone.
            handle.0.buttons.take();
            handle.with(Column::let_go);
        }
        let is_back = handle.with(|column| {
            column.set_pads([above, below].map(|pad| f64::from(pad.as_f32())));
            column.begin(frame);
            comes && column.comes_back(unseen)
        });
        if is_back {
            self.messages.shows_all(cx);
        }
        // What has the keyboard keeps it, on screen or not.
        let held = focuses
            .iter()
            .find(|(_, focus)| focus.contains_focused(window, cx))
            .map(|(key, _)| key.clone());
        let focus = |key: &SharedString, cx: &mut App| {
            let known = focuses.get(key).cloned();
            known.unwrap_or_else(|| cx.focus_handle())
        };
        let (messages, column) = (self.messages.clone(), handle.clone());
        let but_words = messages.but_words(cx);
        let across = [left, width];
        // What is chosen as the view moves goes by where the text lies.
        let chooses = text::is_choosing(window, cx);
        let most = bounds.size.height * HIGHEST;
        // The row of a piece, with what is found in it.
        let lay = |at: At, piece: &Piece, focus: FocusHandle, window: &mut Window, cx: &mut App| {
            let message = column.with(|column| column.id(at.message).clone());
            let found = messages.found(&message, &piece.key, cx);
            // One much higher than what shows of it is made anew, of what is in sight alone. How high it is may be
            // known only once it is laid out: one that slides from the first is drawn once as it comes.
            let slides = (piece.slides && !chooses).then_some(most);
            let content = row_content(at, piece, across, slides, but_words, found, window, cx);
            LaidRow::new(focus, piece.key.clone(), content)
        };
        let mut elements: HashMap<At, LaidRow> = HashMap::new();
        let mut checked = HashMap::new();
        let space = size(
            AvailableSpace::Definite(left + width),
            AvailableSpace::MinContent,
        );
        self.look(&mut checked, cx);
        loop {
            match handle.with(Column::step) {
                Step::Make(at) => {
                    let id = handle.with(|column| column.id(at).clone());
                    let known = checked.get(&id).copied();
                    let made = handle.make(at, known, &*self.messages, window, cx);
                    checked.insert(id, made);
                    elements.retain(|row, _| row.message != at);
                }
                // What stands around a row can be another, and so how high it is, though it says the
                // same.
                Step::Measure(at) if self.is_late(at.message, &mut checked, cx) => {}
                Step::Measure(at) => {
                    let piece = handle.with(|column| column.piece(at).clone());
                    let focus = focus(&piece.key, cx);
                    let mut row = lay(at, &piece, focus, window, cx);
                    let height = row.element.layout_as_root(space, window, cx).height;
                    handle.with(|column| column.measured(at, height.as_f32()));
                    elements.insert(at, row);
                }
                Step::Done => {
                    if !self.look(&mut checked, cx) {
                        break;
                    }
                }
            }
        }
        let mut shown = handle.with(|column| column.shown().to_vec());
        let on_screen = |key: &SharedString| {
            handle.with(|column| shown.iter().any(|(at, _)| column.piece(*at).key == *key))
        };
        if let Some(key) = held.filter(|key| !on_screen(key))
            && let Some((at, y)) = handle.with(|column| column.find_row(&key))
        {
            let piece = handle.with(|column| column.piece(at).clone());
            let focus = focus(&key, cx);
            let mut row = lay(at, &piece, focus, window, cx);
            row.element.layout_as_root(space, window, cx);
            elements.insert(at, row);
            shown.push((at, y));
        }
        let nudge = handle.with(|column| column.nudge());
        // As fine as a browser's lengths are: a row's lines and edges are rounded from where it lies
        // among the others, which only its layout tells and no whole pixel of the display.
        let scale = f64::from(window.scale_factor()) * 64.;
        let top = f64::from(bounds.top().as_f32());
        let place = |y: f64| px((((top + y + nudge) * scale).round() / scale) as f32);
        let mut rows = Vec::with_capacity(shown.len());
        let mut kept = HashMap::with_capacity(shown.len());
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for (at, y) in shown {
                let Some(mut row) = elements.remove(&at) else {
                    continue;
                };
                let origin = point(bounds.left(), place(y));
                row.element.prepaint_at(origin, window, cx);
                rows.push(row.element);
                let key = handle.with(|column| column.piece(at).key.clone());
                kept.insert(key, row.focus);
            }
        });
        handle.0.focuses.replace(kept);
        if let Some(goal) = &goal {
            self.arrive(goal, window, cx);
        }
        if handle.with(|column| column.is_moving()) || handle.beside() != self.beside {
            window.request_animation_frame();
        }
        Laid { rows }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        laid: &mut Laid,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for row in &mut laid.rows {
                row.paint(window, cx);
            }
        });
    }
}
