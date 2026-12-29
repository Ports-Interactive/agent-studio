//! Choosing text with the pointer, across everything the window shows, as in a page: a press and a
//! drag choose from one place to another, a second press a word and a third a paragraph, Shift goes on
//! from what is chosen, and Ctrl+C or the menu copies it.
//!
//! Text is chosen within its region (`region`): a chat is one, whose pieces of which only those near
//! the screen are drawn are chosen and copied all the same. Text of no region is one of its own.
use super::{
    chosen::{self, By, Copied, Scrolls, Shown, Told, Within, joined},
    found::Found,
};
use crate::ui::{Item, Menu, menu, typing};
use gpui_kit::{
    AnyElement, App, AppContext as _, AvailableSpace, Bounds, ClipboardItem, Context, Element,
    ElementId, Entity, GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, IntoElement,
    KeystrokeEvent, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, Render, SharedString, Window,
    base::{Root, RootPlugin},
    div, point, px, size,
};
use std::{
    panic::Location,
    rc::Rc,
    time::{Duration, Instant},
};

/// Has windows opened from now on choose text.
pub fn init(cx: &mut App) {
    Root::register_plugin(cx, |_, _| Choosing { menu: None });
    cx.intercept_keystrokes(|event: &KeystrokeEvent, window, cx| {
        let keys = &event.keystroke;
        let held = keys.modifiers;
        if !held.secondary(cx) || held.shift || held.alt {
            return;
        }
        let answers = match keys.key.as_str() {
            "c" => copy(window, cx),
            // All of what was pressed last, unless a field has the keyboard.
            "a" if !typing(window) => choose_all(window, cx),
            _ => false,
        };
        if answers {
            cx.stop_propagation();
        }
    })
    .detach();
}

/// Chooses all of the text that was pressed last, and answers whether any was.
pub fn choose_all(window: &mut Window, cx: &mut App) -> bool {
    window.refresh();
    chosen::of(window, cx).all()
}

/// Copies what is chosen, and answers whether anything was.
pub fn copy(window: &mut Window, cx: &mut App) -> bool {
    let choice = chosen::of(window, cx);
    let Some((first, last)) = choice.pieces() else {
        return false;
    };
    if !choice.is_drawn_in_part() {
        let copied = joined(choice.copied(None));
        write(copied, cx);
        return true;
    }
    // Pieces out of sight are drawn for it, a few with each frame.
    choice.gathering = Some(Gathering {
        after: first.checked_sub(1),
        last,
        copied: Vec::new(),
    });
    window.refresh();
    true
}

/// Copies `copied`. Nothing is left of a choice whose text became another, and then what was copied
/// before stays.
fn write(copied: String, cx: &mut App) {
    if !copied.is_empty() {
        cx.write_to_clipboard(ClipboardItem::new_string(copied));
    }
}

/// What was copied so far of a choice in a region that draws only some of its pieces.
pub struct Gathering {
    /// The last piece that was, or the one before the first.
    after: Option<u64>,
    last: u64,
    copied: Vec<Copied>,
}

/// Lets `text`, at `hitbox`, be chosen: a press there begins to choose, and one with the other
/// button opens the menu. Called as the text is painted, so that what lies over it answers first.
pub fn listen(text: &Rc<Told>, hitbox: &Hitbox, window: &mut Window) {
    presses(text.region(), hitbox.clone(), window);
}

/// Hears a press at `hitbox`, on the text of `region` or beside it, that nothing over it took.
fn presses(region: Option<GlobalElementId>, hitbox: Hitbox, window: &mut Window) {
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        let is_free = |window: &mut Window, cx: &mut App| {
            !window.default_prevented() && !chosen::of(window, cx).taken
        };
        if phase.bubble() && hitbox.is_hovered(window) && is_free(window, cx) {
            press(event, region.clone(), window, cx);
        }
    });
}

fn press(
    event: &MouseDownEvent,
    region: Option<GlobalElementId>,
    window: &mut Window,
    cx: &mut App,
) {
    let at = event.position;
    let choice = chosen::of(window, cx);
    match event.button {
        MouseButton::Left => {}
        MouseButton::Right if choice.range().is_some() => {
            window.prevent_default();
            cx.stop_propagation();
            return ask(at, None, window, cx);
        }
        _ => return,
    }
    if event.modifiers.shift && choice.has_begun(region.as_ref()) {
        choice.go_on(at, window);
        choice.drags = true;
    } else {
        let by = match event.click_count {
            0 | 1 => By::Character,
            2 => By::Word,
            _ => By::Paragraph,
        };
        choice.begin(at, region, by, window);
    }
    choice.taken = true;
    // The keyboard goes from where it was, as in a page: to what holds the text, where that takes it.
    window.blur(cx);
    chosen::changed(window, cx);
}

/// Opens the menu over text at `at`, for the link to `address` if there is one.
pub fn ask(at: Point<Pixels>, address: Option<SharedString>, window: &mut Window, cx: &mut App) {
    let copies = chosen::of(window, cx).range().is_some();
    if !copies && address.is_none() {
        return;
    }
    let root = Root::read(window, cx);
    let Some(choosing) = root.plugin::<Choosing>() else {
        return;
    };
    let menu = cx.new(|cx| Menu::open(at, window, cx));
    choosing.update(cx, |choosing, cx| {
        choosing.menu = Some(Asked {
            menu,
            address,
            copies,
        });
        cx.notify();
    });
}

/// What a window keeps to choose text by: the menu over it while that is open.
pub struct Choosing {
    menu: Option<Asked>,
}

struct Asked {
    menu: Entity<Menu>,
    address: Option<SharedString>,
    /// Something is chosen, which it copies.
    copies: bool,
}

impl Render for Choosing {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(asked) = &self.menu else {
            return div().into_any_element();
        };
        let mut items = Vec::new();
        if let Some(address) = asked.address.clone() {
            items.push(Item::new(
                "copy-link",
                "Copy link",
                "link-2",
                move |_, cx| write(address.to_string(), cx),
            ));
        }
        if asked.copies {
            items.push(Item::new("copy-text", "Copy", "copy", |window, cx| {
                copy(window, cx);
            }));
        }
        let own = cx.weak_entity();
        menu("text-menu", "Text", &asked.menu, items, move |_, cx| {
            let _ = own.update(cx, |choosing, cx| {
                choosing.menu = None;
                cx.notify();
            });
        })
        .into_any_element()
    }
}

impl RootPlugin for Choosing {
    fn decorate(
        &self,
        surface: AnyElement,
        _: &Root,
        _: &mut Window,
        _: &mut App,
    ) -> impl IntoElement {
        Everything(surface)
    }

    fn has_open_layers(&self, _: &App) -> bool {
        self.menu.is_some()
    }
}

/// All a window shows, over which a drag goes on that began on some text.
struct Everything(AnyElement);

impl Element for Everything {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.0.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.0.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.on_mouse_event(|event: &MouseDownEvent, phase, window, cx| {
            let choice = chosen::of(window, cx);
            if phase.capture() {
                choice.taken = false;
                return;
            }
            // All that is within heard it before: a press no text took lets go of what is chosen.
            if !choice.taken && event.button == MouseButton::Left && choice.clear() {
                chosen::changed(window, cx);
            }
        });
        window.on_mouse_event(|event: &MouseMoveEvent, phase, window, cx| {
            let choice = chosen::of(window, cx);
            if !phase.capture() || !choice.drags {
                return;
            }
            if event.pressed_button != Some(MouseButton::Left) {
                choice.drags = false;
                return;
            }
            choice.pointer = event.position;
            if choice.go_on(event.position, window) {
                chosen::changed(window, cx);
            }
            scroll_on(window, cx);
        });
        window.on_mouse_event(|event: &MouseUpEvent, phase, window, cx| {
            if phase.capture() && event.button == MouseButton::Left {
                chosen::of(window, cx).drags = false;
            }
        });
        self.0.paint(window, cx);
    }
}

/// How long a frame takes in which a drag past an edge scrolls by as far as it is past it.
const FRAME: Duration = Duration::from_micros(16_667);

/// Scrolls the region the pointer drags over with each frame, while it is past its edge.
fn scroll_on(window: &mut Window, cx: &mut App) {
    let choice = chosen::of(window, cx);
    if past(choice).is_none() || choice.scrolled.is_some() {
        return;
    }
    choice.scrolled = Some(Instant::now());
    fn on(window: &mut Window, cx: &mut App) {
        let choice = chosen::of(window, cx);
        let last = choice.scrolled.take();
        let Some((by, scrolls)) = past(choice).filter(|_| choice.drags) else {
            return;
        };
        let now = Instant::now();
        choice.scrolled = Some(now);
        let took = last.map_or(FRAME, |last| (now - last).min(FRAME * 3));
        scrolls(by * (took.as_secs_f32() / FRAME.as_secs_f32()), window, cx);
        let choice = chosen::of(window, cx);
        choice.go_on(choice.pointer, window);
        chosen::changed(window, cx);
        window.on_next_frame(on);
    }
    window.on_next_frame(on);
}

/// How far past the edge of its region the pointer drags, up below zero, and what scrolls that.
fn past(choice: &chosen::Choice) -> Option<(Pixels, Scrolls)> {
    let (sight, scrolls) = choice.edge()?;
    let at = choice.pointer.y;
    let by = (at - sight.top()).min(px(0.)) + (at - sight.bottom()).max(px(0.));
    (by != px(0.)).then_some((by, scrolls))
}

type DrawPiece = Rc<dyn Fn(Option<u64>, &mut Window, &mut App) -> Option<(u64, AnyElement)>>;

/// Text that is chosen as one, such as a chat's.
pub struct Region {
    id: ElementId,
    child: AnyElement,
    scrolls: Option<Scrolls>,
    draws: Option<DrawPiece>,
}

/// `child`, whose text is chosen as one and apart from any other. What scrolls stands within it, but
/// for a box that takes the keyboard (`ui::scroll_box`), which it stands in.
pub fn region(id: impl Into<ElementId>, child: impl IntoElement) -> Region {
    Region {
        id: id.into(),
        child: child.into_any_element(),
        scrolls: None,
        draws: None,
    }
}

impl Region {
    /// Scrolls it down by some pixels, up below zero, while a drag goes past its edge.
    pub fn scrolls(mut self, scrolls: impl Fn(Pixels, &mut Window, &mut App) + 'static) -> Self {
        self.scrolls = Some(Rc::new(scrolls));
        self
    }

    /// It draws only the [`piece`]s in sight itself: `draws` draws the first after the one of a number,
    /// or the very first after none, and answers it with its own number, or nothing after the last.
    /// Copying takes the text of them all.
    pub fn draws(
        mut self,
        draws: impl Fn(Option<u64>, &mut Window, &mut App) -> Option<(u64, AnyElement)> + 'static,
    ) -> Self {
        self.draws = Some(Rc::new(draws));
        self
    }

    /// Goes on gathering what is copied, for as long as a frame has room for it.
    fn gather(&self, id: &GlobalElementId, width: Pixels, window: &mut Window, cx: &mut App) {
        const ROOM: Duration = Duration::from_millis(3);
        let choice = chosen::of(window, cx);
        if choice.region() != Some(id) {
            return;
        }
        let (Some(mut gathering), Some(draws)) = (choice.gathering.take(), &self.draws) else {
            return;
        };
        let began = Instant::now();
        while began.elapsed() < ROOM {
            let next = draws(gathering.after, window, cx);
            let next = next.filter(|(number, _)| *number <= gathering.last);
            let Some((number, drawn)) = next else {
                // What was made on the way is as high as it is now, and no more a guess.
                window.request_animation_frame();
                return write(joined(gathering.copied), cx);
            };
            gathering.after = Some(number);
            if chosen::of(window, cx).is_drawn(id, number) {
                let copied = chosen::of(window, cx).copied(Some(number));
                gathering.copied.extend(copied);
                continue;
            }
            let mut drawn = piece(number, drawn).into_any_element();
            // Out of sight, and gone again before the frame is painted.
            let _ = window.transact(|window| {
                let place = point(px(0.), px(-1e6));
                let room = size(AvailableSpace::Definite(width), AvailableSpace::MaxContent);
                chosen::around(
                    |around| around.region = Some(id.clone()),
                    window,
                    cx,
                    |window, cx| drawn.prepaint_as_root(place, room, window, cx),
                );
                let copied = chosen::of(window, cx).copied(Some(number));
                gathering.copied.extend(copied);
                Err::<(), ()>(())
            });
        }
        chosen::of(window, cx).gathering = Some(gathering);
        window.request_animation_frame();
    }
}

impl Element for Region {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let Some(id) = id else {
            return hitbox;
        };
        let sight = bounds.intersect(&window.sight());
        let shown = Shown {
            sight,
            scrolls: self.scrolls.clone(),
            in_part: self.draws.is_some(),
        };
        chosen::of(window, cx).stands(id, shown);
        let child = &mut self.child;
        chosen::around(
            |around| {
                around.region = Some(id.clone());
                around.piece = None;
            },
            window,
            cx,
            |window, cx| child.prepaint(window, cx),
        );
        self.gather(id, bounds.size.width, window, cx);
        hitbox
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        // Beside its text too, a drag begins at what is nearest.
        if let Some(id) = id {
            presses(Some(id.clone()), hitbox.clone(), window);
        }
        self.child.paint(window, cx);
    }
}

/// One piece of a [`region`] that draws only those near the screen.
pub struct Piece {
    number: u64,
    found: Option<Found>,
    child: AnyElement,
}

/// `child`, the piece `number` of its region: it keeps its number for good, and those below it have
/// greater ones.
pub fn piece(number: u64, child: impl IntoElement) -> Piece {
    Piece {
        number,
        found: None,
        child: child.into_any_element(),
    }
}

impl Piece {
    /// Marks what was found in its text.
    pub fn found(mut self, found: Option<Found>) -> Self {
        self.found = found;
        self
    }
}

impl Element for Piece {
    type RequestLayoutState = ();
    /// Where it is, and the region it stands in.
    type PrepaintState = (Hitbox, Option<GlobalElementId>);

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let within = Within {
            number: self.number,
            top: bounds.top(),
            told: Rc::default(),
            found: self.found.take(),
        };
        let child = &mut self.child;
        let mut region = None;
        chosen::around(
            |around| {
                region.clone_from(&around.region);
                around.piece = Some(within);
            },
            window,
            cx,
            |window, cx| child.prepaint(window, cx),
        );
        (hitbox, region)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        (hitbox, region): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        // It hears a press beside its text before what gives it a place for the keyboard does.
        if region.is_some() {
            presses(region.clone(), hitbox.clone(), window);
        }
        self.child.paint(window, cx);
    }
}
