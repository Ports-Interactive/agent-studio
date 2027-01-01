//! An element of the window as a page writes one: a tag, classes, what is in it. Where it stands and
//! what it looks like is the sheet's.
//!
//! A value it says of itself (`own`, `style`) makes another element of it and of all in it, for which the sheet is asked
//! anew. What changes with every frame goes through `adjust`.
use crate::{
    boxes::Boxes,
    computed::{Computed, Kind, White, within as length_within},
    css::{Declaration, Sheet, What},
    draw::{Drawing, Lies, Shown, drawing, sized},
    inline::{Inline, Known, Piece, collapsed},
    motion::{Fades, fading, in_fading, in_pulse, in_tint, pulses_in, shown as shown_now, tinted},
    names::Name,
    notes::note,
    page::{
        Apart, Inside, Kinds, New, Placed, around, aside, held, know_room, note_room, pass_over,
        place, stands_in, stirred, within,
    },
    paint,
    press::{
        By, Hooks, Press, Pressed, comes_into_view, hear, keep, named, role_of, says_at_rest,
        toggled,
    },
    select::{Among, Sign, States},
    touch::{BY_POINTER, Touch, follow, leaves, touch, touches},
};
use gpui_kit::{
    AnyElement, App, Bounds, ContentMask, Element, ElementId, FocusHandle, GlobalElementId, Hitbox,
    HitboxBehavior, InspectorElementId, InteractiveElement, Interactivity, IntoElement, LayoutId,
    LetterLight, Overflow, Pixels, Point, Refineable, SharedString, StatefulInteractiveElement,
    Style, StyleRefinement, Window, point, px,
};
use rustc_hash::{FxHashMap, FxHasher};
use smallvec::SmallVec;
use std::{
    cell::RefCell,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

/// Something in an element.
pub enum Child {
    El(Box<El>),
    Text(SharedString),
    /// Anything the window draws by itself, one item of what it stands in.
    Any(AnyElement),
}

impl From<El> for Child {
    fn from(el: El) -> Self {
        Self::El(Box::new(el))
    }
}

impl From<&'static str> for Child {
    fn from(text: &'static str) -> Self {
        Self::Text(text.into())
    }
}

impl From<String> for Child {
    fn from(text: String) -> Self {
        Self::Text(text.into())
    }
}

impl From<SharedString> for Child {
    fn from(text: SharedString) -> Self {
        Self::Text(text)
    }
}

impl From<AnyElement> for Child {
    fn from(element: AnyElement) -> Self {
        Self::Any(element)
    }
}

/// An element that is drawn somewhere else: a long page is drawn a part at a time, and each part has to
/// know what stands around it.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Elsewhere {
    /// The rules see it, and nothing more.
    Seen,
    /// It lies right above, so the room its parent leaves after it is here.
    Above,
}

/// Changes what the sheet makes of an element, for what no sheet can say.
type Adjust = Box<dyn FnOnce(&mut StyleRefinement)>;
/// Told where an element lies.
type Told = Box<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;
/// Told where an element shows what it scrolls, and where each of its children lies with nothing scrolled.
type ToldOfKids = Box<dyn Fn(Bounds<Pixels>, &[Bounds<Pixels>], &mut Window, &mut App)>;

pub struct El {
    sign: Rc<Sign>,
    said: Vec<Declaration>,
    states: States,
    key: Option<ElementId>,
    /// What answers the pointer and the keyboard, made as it is first asked for.
    interactivity: Option<Box<Interactivity>>,
    focus: Option<FocusHandle>,
    children: Vec<Child>,
    adjust: Option<Adjust>,
    scrolled: Point<Pixels>,
    placed: Option<Rc<Placed>>,
    lies: Option<Told>,
    laid: Option<ToldOfKids>,
    drawing: Option<Rc<Drawing>>,
    /// Where the thumb of a slider stands, as a share of its way.
    thumb: Option<f32>,
    /// What a field without text says.
    hint: Option<SharedString>,
    note: Option<u32>,
    rows: Option<usize>,
    touch: Option<Touch>,
    scrolls: bool,
    still: Vec<AnyElement>,
    press: Option<Pressed>,
    /// What that goes by beside what shows, by its number (`leads`).
    leads: Option<u64>,
    /// What it is called, and what shows while the pointer rests on it.
    says: Option<SharedString>,
    title: Option<SharedString>,
    /// Whether Tab comes to it, where that is said.
    tab: Option<isize>,
    /// Its press is the pointer's alone.
    points: bool,
    /// The pointer going down on it is nothing of what it stands in (`keeps_press`).
    keeps: bool,
    /// It answers a press.
    hears: bool,
    beneath: Vec<AnyElement>,
    /// What it stands in is called by the text in it, so that assistive technology is told of that once.
    hushed: bool,
    /// The same goes for what is in it.
    hushes: bool,
    elsewhere: Option<Elsewhere>,
    /// How wide it comes out, where that is known before it is laid out.
    comes_out: Option<Pixels>,
    /// Whether it goes on above, and below, what is drawn of it here.
    goes_on: [bool; 2],
    /// It goes by a look of its own, whatever it stands in.
    apart: Option<Apart>,
    /// What GPUI knows it by, the same from the first time that is asked: before it is placed for one no
    /// other lays out.
    known: std::cell::OnceCell<Option<ElementId>>,
    /// The rules of a good interface it is an exception to, and its number among what the tests watch.
    #[cfg(feature = "rules")]
    pub(crate) may: Vec<crate::rules::May>,
    #[cfg(feature = "rules")]
    pub(crate) part: Option<u32>,
    #[cfg(feature = "rules")]
    presses: bool,
}

/// The sign `tag.class.class` writes.
fn sign_of(text: &str) -> Sign {
    let mut parts = text.split('.');
    let tag = parts.next().filter(|tag| !tag.is_empty()).unwrap_or("div");
    Sign {
        tag: Some(Name::of(tag)),
        classes: parts.map(Name::of).collect(),
        attributes: SmallVec::new(),
    }
}

thread_local!(static SIGNS: RefCell<FxHashMap<&'static str, Rc<Sign>>> = RefCell::default());

/// An element written as `tag.class.class`, a `div` without a tag.
pub fn el(sign: &'static str) -> El {
    let known = SIGNS.with_borrow(|signs| signs.get(sign).cloned());
    let sign = known.unwrap_or_else(|| {
        let read = Rc::new(sign_of(sign));
        SIGNS.with_borrow_mut(|signs| signs.insert(sign, read.clone()));
        read
    });
    El::new(sign)
}

/// As `el`, for a sign that is put together.
pub fn el_of(sign: &str) -> El {
    El::new(Rc::new(sign_of(sign)))
}

/// The drawing an SVG writes, an element as any other.
pub fn svg(text: &str) -> El {
    let drawing = drawing(text);
    let mut el = El::new(drawing.sign.clone());
    el.said = drawing.said.clone();
    el.drawing = Some(drawing);
    el
}

/// What the sheets make of an element as `signs` write it, each in the one before it, were it to stand here:
/// for what a view paints by itself in the look its elements would have.
pub fn stands_as(signs: &[&'static str], window: &mut Window, cx: &mut App) -> Rc<Computed> {
    let Some((first, more)) = signs.split_first() else {
        return around().map_or_else(
            || stands_as(&["div"], window, cx),
            |own| own.computed().clone(),
        );
    };
    let mut own = el(first).key(SharedString::from(format!("as {first}")));
    aside(|| {
        let placed = own.place(window, cx);
        match more.is_empty() {
            true => placed.computed().clone(),
            false => within(&placed, own.kinds(), || stands_as(more, window, cx)),
        }
    })
}

impl El {
    fn new(sign: Rc<Sign>) -> Self {
        Self {
            sign,
            said: Vec::new(),
            states: States::default(),
            key: None,
            interactivity: None,
            focus: None,
            children: Vec::new(),
            adjust: None,
            scrolled: Point::default(),
            placed: None,
            lies: None,
            laid: None,
            drawing: None,
            thumb: None,
            hint: None,
            note: None,
            rows: None,
            touch: None,
            scrolls: false,
            still: Vec::new(),
            press: None,
            leads: None,
            says: None,
            title: None,
            tab: None,
            points: false,
            keeps: false,
            hears: false,
            beneath: Vec::new(),
            hushed: false,
            hushes: false,
            elsewhere: None,
            comes_out: None,
            goes_on: [false; 2],
            apart: None,
            known: Default::default(),
            #[cfg(feature = "rules")]
            may: Vec::new(),
            #[cfg(feature = "rules")]
            part: None,
            #[cfg(feature = "rules")]
            presses: false,
        }
    }

    pub fn class(mut self, class: &str) -> Self {
        let class = Name::of(class);
        if !self.sign.classes.contains(&class) {
            Rc::make_mut(&mut self.sign).classes.push(class);
        }
        self
    }

    pub fn has_class(&self, class: &str) -> bool {
        self.sign.classes.contains(&Name::of(class))
    }

    /// Has `class` while `on`.
    pub fn class_if(self, on: bool, class: &str) -> Self {
        match on {
            true => self.class(class),
            false => self,
        }
    }

    pub fn attr(mut self, name: &str, value: impl AsRef<str>) -> Self {
        let own = (Name::of(name), Name::of(value.as_ref()));
        let sign = Rc::make_mut(&mut self.sign);
        sign.attributes.retain(|(known, _)| *known != own.0);
        sign.attributes.push(own);
        self
    }

    /// Has the attribute `name` while `on`.
    pub fn attr_if(self, on: bool, name: &str) -> Self {
        match on {
            true => self.attr(name, ""),
            false => self,
        }
    }

    /// Says `css` of itself alone, as a page's `style` attribute.
    pub fn style(mut self, css: impl AsRef<str>) -> Self {
        self.said.extend(Declaration::list(css.as_ref()));
        self
    }

    /// Sets a value of the sheet's own (`--name`) for itself and what is in it.
    pub fn own(mut self, name: &str, value: impl std::fmt::Display) -> Self {
        self.said.push(Declaration {
            what: What::Own(Name::of(name)),
            value: value.to_string().into(),
            important: false,
        });
        self
    }

    /// Goes by `apart` and by nothing around it, as a page in a page does: a sample of the window in another look
    /// than the window has. It is there to be looked at, so nothing in it answers or tells anything.
    pub fn apart(mut self, apart: Apart) -> Self {
        self.apart = Some(apart);
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.states = self.states.with(States::CHECKED, checked);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.states = self.states.with(States::DISABLED, disabled);
        self.attr_if(disabled, "disabled")
    }

    /// Does `press` as the pointer, Enter or Space, or assistive technology presses it: it is a button
    /// that Tab comes to, unless its role says otherwise.
    pub fn press(mut self, press: impl Fn(&Press, &mut Window, &mut App) + 'static) -> Self {
        self.interactivity();
        self.press = Some(Rc::new(press));
        self
    }

    /// Has what it stands in hear nothing of the pointer that goes down on it, which would begin to drag that, while
    /// it answers the pointer itself.
    pub fn keeps_press(mut self) -> Self {
        self.keeps = true;
        self
    }

    /// What a press on it goes by beside what it shows and is known by, as the chat of a row that says no more than how
    /// that is called: made again to the same, but for this, it is drawn anew (`shows`).
    pub fn leads(mut self, to: impl Hash) -> Self {
        let mut hash = FxHasher::default();
        to.hash(&mut hash);
        self.leads = Some(hash.finish());
        self
    }

    /// As `press`, where there may be nothing to do.
    pub fn press_if(self, press: Option<impl Fn(&Press, &mut Window, &mut App) + 'static>) -> Self {
        match press {
            Some(press) => self.press(press),
            None => self,
        }
    }

    /// Does `press` as the pointer presses it, and is no button for the keyboard: what is in it is, as
    /// the box of a switch is for its words.
    pub fn pointed(
        mut self,
        press: Option<impl Fn(&Press, &mut Window, &mut App) + 'static>,
    ) -> Self {
        let Some(press) = press else {
            return self;
        };
        self.points = true;
        self.press(press)
    }

    /// Whether it is on, for assistive technology alone.
    pub fn aria(self, on: bool) -> Self {
        self.aria_toggled(toggled(on))
    }

    /// What it is for assistive technology, by the name a page's `role` has for it.
    pub fn role(self, role: &str) -> Self {
        let mut own = self.attr("role", role);
        let _ = By(own.interactivity()).role(role_of(role));
        own
    }

    /// What it is called, where that is not the text in it.
    pub fn says(mut self, says: impl Into<SharedString>) -> Self {
        self.says = Some(says.into());
        self
    }

    /// What shows while the pointer rests on it, which is what it is called if nothing else is.
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.interactivity();
        self.title = Some(title.into());
        self
    }

    /// Whether it is on, as a button that stays pressed says.
    pub fn pressed(self, on: bool) -> Self {
        let told = if on { "true" } else { "false" };
        self.attr("aria-pressed", told).aria_toggled(toggled(on))
    }

    /// Whether it is the chosen one of several.
    pub fn selected(self, on: bool) -> Self {
        let told = if on { "true" } else { "false" };
        self.attr("aria-selected", told).aria_selected(on)
    }

    /// Whether it is checked, as an entry of a menu or a switch says.
    pub fn ticked(self, on: bool) -> Self {
        let told = if on { "true" } else { "false" };
        self.attr("aria-checked", told).aria_toggled(toggled(on))
    }

    /// Whether what it opens is open.
    pub fn expanded(self, open: bool) -> Self {
        let told = if open { "true" } else { "false" };
        self.attr("aria-expanded", told).aria_expanded(open)
    }

    /// Whether Tab comes to it by itself, or it takes the keyboard only as the app gives it.
    pub fn tab(mut self, comes: bool) -> Self {
        self.tab = Some(if comes { 0 } else { -1 });
        self.interactivity();
        self
    }

    /// What it is known by from frame to frame, where its place among its siblings may change.
    pub fn key(mut self, key: impl Into<ElementId>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// What it is known by, where that was said (`key`).
    pub fn known_by(&self) -> Option<&ElementId> {
        self.key.as_ref()
    }

    pub fn child(mut self, child: impl Into<Child>) -> Self {
        self.children.push(child.into());
        self
    }

    pub fn children<C: Into<Child>>(mut self, children: impl IntoIterator<Item = C>) -> Self {
        self.children.extend(children.into_iter().map(Into::into));
        self
    }

    /// Something the window draws by itself.
    pub fn put(self, element: impl IntoElement) -> Self {
        self.child(Child::Any(element.into_any_element()))
    }

    /// Has many small boxes with nothing in them in it: for each number of `each` one as the sign there in `kinds`
    /// writes it, all of them as large as the first of those. They stand as items that wrap do, and are drawn as one
    /// element, so those of a kind glide together.
    pub fn boxes(self, kinds: &'static [&'static str], each: Vec<u8>) -> Self {
        self.put(Boxes { kinds, each })
    }

    /// Changes what the sheet makes of it.
    pub fn adjust(mut self, adjust: impl FnOnce(&mut StyleRefinement) + 'static) -> Self {
        self.adjust = Some(Box::new(adjust));
        self
    }

    /// Shows what is in it as far on as `handle` was scrolled. What hears the wheel and draws the
    /// scrollbar stands `still` over it (`El::still`).
    pub fn scrolls(mut self, handle: &gpui_kit::ScrollHandle) -> Self {
        self.scrolls = true;
        self.track_scroll(handle)
    }

    /// Calls `laid` once what it scrolls was laid out, and before that is placed: with where it shows that, and
    /// where each of its children lies with nothing scrolled. How far it is scrolled can still be changed there.
    pub fn laid(
        mut self,
        laid: impl Fn(Bounds<Pixels>, &[Bounds<Pixels>], &mut Window, &mut App) + 'static,
    ) -> Self {
        self.laid = Some(Box::new(laid));
        self
    }

    /// Something over what is in it that is not scrolled with that.
    pub fn still(mut self, element: impl IntoElement) -> Self {
        self.still.push(element.into_any_element());
        self
    }

    /// Something under what is in it that is not scrolled with that, as what hears the wheel is: what is
    /// in it hears that first.
    pub fn beneath(mut self, element: impl IntoElement) -> Self {
        self.beneath.push(element.into_any_element());
        self
    }

    /// Shows what is in it moved by so much, as something scrolled.
    pub fn scrolled(mut self, by: Point<Pixels>) -> Self {
        self.scrolled = by;
        self
    }

    pub fn focused_by(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self.track_focus(focus)
    }

    /// Calls `lies` with where it is, each time it was laid out.
    pub fn lies(mut self, lies: impl Fn(Bounds<Pixels>, &mut Window, &mut App) + 'static) -> Self {
        self.lies = Some(match self.lies.take() {
            Some(before) => Box::new(move |bounds, window, cx| {
                before(bounds, window, cx);
                lies(bounds, window, cx);
            }),
            None => Box::new(lies),
        });
        self
    }

    /// Says how wide it comes out, where that is known before it is laid out: the rules for what is in it that
    /// go by that (`@container`) hold from its first drawing, and not from a second one of the same frame.
    pub fn comes_out(mut self, wide: Pixels) -> Self {
        self.comes_out = Some(wide);
        self
    }

    /// Has a slider's thumb stand at `share` of its way.
    pub fn thumb(mut self, share: f32) -> Self {
        self.thumb = Some(share);
        self
    }

    /// Says `hint` in the look of a field's placeholder.
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Is as high as so many lines of its text, as a page's `textarea`.
    pub fn rows(mut self, rows: usize) -> Self {
        self.rows = Some(rows);
        self
    }

    /// It is one of its parent's that is drawn elsewhere, which the rules see all the same
    /// (`:first-child`, `+`, `:has()`): what is above here or below.
    pub fn seen(mut self) -> Self {
        self.elsewhere = Some(Elsewhere::Seen);
        self
    }

    /// As `seen`, for the one right above what its parent begins with here: the room between them is
    /// that parent's to give.
    pub fn above(mut self) -> Self {
        self.elsewhere = Some(Elsewhere::Above);
        self
    }

    /// More of it is drawn above, and below, by others: here it has neither its room nor what stands
    /// before or after its children on that side, but for what runs along all of it. It is not for one
    /// with a ground or an edge.
    pub fn goes_on(mut self, above: bool, below: bool) -> Self {
        self.goes_on = [above, below];
        self
    }

    /// A number for what the rules see of it: its sign, how it is by itself, and those in it.
    pub fn told(&self) -> u64 {
        let mut hash = DefaultHasher::new();
        self.sign.hash(&mut hash);
        self.states.0.hash(&mut hash);
        for own in &self.said {
            own.value.hash(&mut hash);
        }
        for child in &self.children {
            if let Child::El(el) = child {
                el.told().hash(&mut hash);
            }
        }
        hash.finish()
    }

    /// A number for all that it shows, itself and what is in it, and for all that it tells assistive technology where
    /// that `listens`: one made the same again comes out the same, and is drawn for nothing. None where something in it
    /// is drawn by itself or is told how to be as it is laid out, of which nothing is known here.
    pub fn shows(&self, listens: bool) -> Option<u64> {
        let mut hash = FxHasher::default();
        self.adds_to(&mut hash, listens).then(|| hash.finish())
    }

    /// Adds that to `hash`, and answers whether all of it is known.
    fn adds_to(&self, hash: &mut FxHasher, listens: bool) -> bool {
        let is_told_later = self.adjust.is_some() || self.laid.is_some() || self.scrolls;
        let draws_itself = !self.still.is_empty() || !self.beneath.is_empty();
        if is_told_later || draws_itself || self.placed.is_some() {
            return false;
        }
        self.sign.hash(hash);
        self.states.hash(hash);
        for own in &self.said {
            (&own.what, &own.value, own.important).hash(hash);
        }
        (&self.key, &self.says, &self.title, &self.hint).hash(hash);
        // A drawing is read once, and is the same for as long as the window is.
        self.drawing.as_ref().map(Rc::as_ptr).hash(hash);
        self.thumb.map(f32::to_bits).hash(hash);
        self.comes_out
            .map(|wide| wide.as_f32().to_bits())
            .hash(hash);
        (self.rows, self.tab, self.points, self.goes_on, self.hushed).hash(hash);
        (self.press.is_some(), self.leads, self.focus.is_some()).hash(hash);
        (self.lies.is_some(), self.elsewhere).hash(hash);
        self.apart.as_ref().map(Apart::number).hash(hash);
        if let Some(own) = self.interactivity.as_ref().filter(|_| listens) {
            use gpui_kit::accesskit::{Node, Role};
            let mut node = Node::new(own.a11y_role().unwrap_or(Role::GenericContainer));
            own.write_a11y_info(&mut node);
            format!("{node:?}").hash(hash);
        }
        self.children.len().hash(hash);
        self.children.iter().all(|child| match child {
            Child::El(el) => {
                0_u8.hash(hash);
                el.adds_to(hash, listens)
            }
            Child::Text(text) => {
                (1_u8, text).hash(hash);
                true
            }
            Child::Any(_) => false,
        })
    }

    /// Has the checks told where it lies, by `number` (`notes::taken`).
    pub fn note(mut self, number: u32) -> Self {
        self.note = Some(number);
        self
    }

    fn is_empty(&self) -> bool {
        self.children.iter().all(|child| match child {
            Child::Text(text) => text.is_empty(),
            _ => false,
        })
    }

    /// Finds out where it stands, among what is being laid out.
    fn place(&mut self, window: &mut Window, cx: &mut App) -> Rc<Placed> {
        if let Some(placed) = &self.placed {
            return placed.clone();
        }
        let key = self.key.as_ref().map(|key| {
            let mut hash = DefaultHasher::new();
            key.hash(&mut hash);
            hash.finish()
        });
        let usable = !self.states.has(States::DISABLED);
        let answers = self.press.is_some() && !self.points || self.tab.is_some();
        let mut focus = self.focus.clone();
        let mut own = None;
        let mut touched = |path, asks: crate::css::Asks, window: &mut Window, cx: &mut App| {
            let within = asks.states & States::FOCUS_WITHIN.0 != 0;
            let known = asks.states & BY_POINTER != 0 || answers || within || self.points;
            own = known.then(|| touch(path, window));
            if let Some(own) = own.as_ref().filter(|_| answers || within)
                && focus.is_none()
            {
                focus = Some(own.focus(cx));
            }
            let pointed = own.as_ref().filter(|_| asks.states & BY_POINTER != 0);
            touches(pointed, asks, focus.as_ref(), usable, window, cx)
        };
        let holds = |asked: u128, sheet: &Sheet| held(asked, sheet, self);
        let hinted = self.drawing.as_ref().map(|drawing| drawing.hinted.clone());
        let placed = place(
            New {
                sign: &self.sign,
                states: self.states,
                key,
                empty: self.is_empty(),
                hinted: hinted.as_deref().unwrap_or_default(),
                said: &self.said,
                holds: &holds,
                apart: self.apart.as_ref(),
                touched: &mut touched,
            },
            window,
            cx,
        );
        self.placed = Some(placed.clone());
        #[cfg(feature = "rules")]
        let title = self.title.clone();
        if placed.is_apart() {
            // What is told of it is told by what it stands in.
            (self.interactivity, self.focus, self.press) = (None, None, None);
        } else {
            #[cfg(feature = "rules")]
            {
                self.presses = self.press.is_some();
            }
            self.answer(own.as_ref(), focus, usable, window, cx);
            self.touch = own;
            #[cfg(feature = "rules")]
            {
                self.part = crate::rules::part(|| self.as_part(&placed, answers, title));
            }
        }
        placed
    }

    /// Notes in the frame that it begins, where it is one to be known there.
    #[cfg(feature = "rules")]
    fn notes(&self, path: u64, bounds: Bounds<Pixels>, window: &mut Window) -> bool {
        use crate::rules::Noted;
        let draws = self.drawing.is_some();
        let key = match (&self.key, draws) {
            (Some(key), _) => key.to_string(),
            // Each is read once.
            (None, true) => format!(
                "{:p}",
                self.drawing.as_ref().map_or(std::ptr::null(), Rc::as_ptr)
            ),
            (None, false) if self.may.is_empty() && !self.presses => return false,
            (None, false) => String::new(),
        };
        let kind = match (draws, self.presses) {
            (true, _) => Noted::Draws,
            (false, true) => Noted::Presses,
            (false, false) => Noted::Holds,
        };
        crate::rules::begins(&key, path, kind, &self.may, bounds, window)
    }

    #[cfg(feature = "rules")]
    fn as_part(
        &self,
        placed: &Placed,
        answers: bool,
        title: Option<SharedString>,
    ) -> crate::rules::Part {
        let node = self.interactivity.as_ref().map(|own| {
            let role = own
                .a11y_role()
                .unwrap_or(gpui_kit::accesskit::Role::GenericContainer);
            let mut node = gpui_kit::accesskit::Node::new(role);
            own.write_a11y_info(&mut node);
            node
        });
        let name = node
            .as_ref()
            .and_then(|node| node.label().map(str::to_owned));
        let is_on = |node: &gpui_kit::accesskit::Node| {
            node.toggled() == Some(gpui_kit::accesskit::Toggled::True)
                || node.is_selected() == Some(true)
        };
        let chosen = node.as_ref().is_some_and(is_on);
        crate::rules::Part {
            path: placed.path,
            around: placed.around(),
            sign: self.sign.to_string(),
            key: self.key.clone(),
            text: self.words(false).trim().to_owned(),
            name,
            title,
            role: self.interactivity.as_ref().and_then(|own| own.a11y_role()),
            presses: answers,
            does: self.press.is_some() && !self.points,
            points: self.points,
            disabled: self.states.has(States::DISABLED),
            chosen,
            scrolls: self.scrolls,
            draws: self.drawing.is_some(),
            flows: false,
            may: self.may.clone(),
            painted: None,
            bounds: None,
            shows: Bounds::default(),
            looks: None,
        }
    }

    /// Has it answer a press and the keyboard, and say what it is, as it was told to.
    fn answer(
        &mut self,
        touch: Option<&Touch>,
        focus: Option<FocusHandle>,
        usable: bool,
        window: &Window,
        cx: &App,
    ) {
        let given = self.focus.is_some();
        let path = self.placed.as_ref().map_or(0, |placed| placed.path);
        let placed = self.placed.clone();
        let press = self.press.take();
        let presses = press.is_some() && !self.points;
        if let (Some(focus), false) = (&focus, given) {
            // One that only asks whether what is in it has the keyboard is no stop of Tab's.
            let comes = usable && (presses && self.tab != Some(-1) || self.tab == Some(0));
            let focus = focus.clone().tab_stop(comes).tab_index(0);
            let _ = By(self.interactivity()).track_focus(&focus);
        }
        self.focus = focus;
        let role = self.interactivity.as_ref().and_then(|own| own.a11y_role());
        let listens = window.is_a11y_active();
        // News and the like are called by the text they hold themselves, where they say nothing else.
        let holds = || listens && self.says.is_none() && self.tells().is_some();
        let called = presses || role.is_some_and(|role| is_called_by_its_text(role) || holds());
        // It is called by the text in it, and a mark alone by what shows as the pointer rests on it.
        let says = self.says.clone().or_else(|| {
            let words = (called && listens).then(|| self.words(true));
            let words = words
                .as_deref()
                .map(str::trim)
                .filter(|words| !words.is_empty());
            words.map(|words| words.to_owned().into())
        });
        let says = says.or(self.title.clone());
        self.hushes = self.hushed || called || role.is_some_and(|_| self.says_all());
        // Text that nothing around it is called by is told of by itself, and a mark without any by what
        // it says.
        let alone = listens && !self.hushes && role.is_none() && self.elsewhere.is_none();
        let tells = alone.then(|| self.tells()).flatten();
        if let Some(text) = tells.clone().or(says.clone().filter(|_| alone)) {
            self.hushes = tells.is_some();
            let _ = By(self.interactivity()).role(gpui_kit::accesskit::Role::Label);
            is_called(self.interactivity(), text);
            self.says = None;
            if self.title.is_none() {
                return;
            }
        }
        let says = says.filter(|_| role.is_some() || called);
        if let Some(own) = &mut self.interactivity {
            if presses && own.a11y_role().is_none() {
                let _ = By(own).role(gpui_kit::accesskit::Role::Button);
            }
            if presses && !usable {
                let _ = By(own).aria_disabled(true);
            }
            if let Some(says) = says {
                is_called(own, says);
            }
            if let (Some(press), Some(touch), true) = (press, touch, usable) {
                self.hears = true;
                hear(own, touch, placed, press);
                if self.keeps {
                    keep(own, touch);
                }
            }
            if let Some(title) = self.title.take() {
                if (called || alone) && listens && says_other(own, &title) {
                    let _ = By(own).aria_description(title.clone());
                }
                says_at_rest(own, path, title, window, cx);
            }
        } else if let Some(says) = self.says.take() {
            is_called(self.interactivity(), says);
        }
    }

    /// Whether what it says of itself is all there is in it, as of news.
    fn says_all(&self) -> bool {
        use gpui_kit::accesskit::Role;
        let role = self.interactivity.as_ref().and_then(|own| own.a11y_role());
        self.says.is_some() && matches!(role, Some(Role::Alert | Role::Status | Role::Image))
    }

    /// The text of its own that it shows, with that of the elements within its lines.
    fn tells(&self) -> Option<SharedString> {
        const INLINE: [&str; 11] = [
            "b", "i", "em", "strong", "code", "small", "span", "kbd", "time", "mark", "u",
        ];
        let writes = |child: &Child| matches!(child, Child::Text(text) if !text.trim().is_empty());
        let within_lines = |child: &Child| match child {
            Child::Text(_) => true,
            Child::El(el) => {
                let tag = el.sign.tag.is_some_and(|tag| INLINE.contains(&tag.text()));
                tag && el.interactivity.is_none()
            }
            Child::Any(_) => false,
        };
        let computed = self.placed.as_ref()?.computed();
        // What is there for its room alone.
        if !computed.letters.visible {
            return None;
        }
        let flows = computed.style.display == Some(gpui_kit::Display::Block);
        let direct = self.children.iter().any(writes);
        let lines = flows && self.children.iter().all(within_lines);
        if !direct && !lines {
            return None;
        }
        let words = self.words(true);
        let words = words.trim();
        (!words.is_empty()).then(|| words.to_owned().into())
    }

    /// The text in it, with that of the elements in it or without.
    pub fn words(&self, all: bool) -> String {
        let mut words = String::new();
        let mut after = false;
        for child in &self.children {
            // What stands beside another is a word of its own.
            let joins = |words: &str, text: &str| {
                let ends = words.chars().next_back().is_some_and(char::is_alphanumeric);
                ends && text.chars().next().is_some_and(char::is_alphanumeric)
            };
            match child {
                Child::Text(text) => {
                    if after && joins(&words, text) {
                        words.push(' ');
                    }
                    words.push_str(text);
                }
                Child::El(el) if all && el.drawing.is_none() => {
                    if !words.is_empty() && !words.ends_with(' ') {
                        words.push(' ');
                    }
                    match &el.says {
                        Some(says) => words.push_str(says),
                        None => words.push_str(&el.words(true)),
                    }
                }
                _ => {}
            }
            after = !matches!(child, Child::Text(_));
        }
        words
    }

    /// How many children it has of each tag, for `:nth-child()` and its kin.
    fn kinds(&self) -> Kinds {
        let mut kinds = Kinds::new();
        for child in &self.children {
            let tag = match child {
                Child::El(el) => el.sign.tag,
                Child::Any(_) => None,
                Child::Text(_) => continue,
            };
            match kinds.iter_mut().find(|(kind, _)| *kind == tag) {
                Some((_, count)) => *count += 1,
                None => kinds.push((tag, 1)),
            }
        }
        kinds
    }
}

/// Its sign, with the text in it.
impl std::fmt::Display for El {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.sign, self.words(true))
    }
}

/// Whether `own` is called otherwise than `title`.
fn says_other(own: &Interactivity, title: &str) -> bool {
    let mut node = gpui_kit::accesskit::Node::new(gpui_kit::accesskit::Role::Button);
    own.write_a11y_info(&mut node);
    node.label().is_some_and(|label| label != title)
}

/// Has assistive technology call `own` so. Text is what it holds rather than what it is called, and one of a
/// label alone is read out as nothing.
fn is_called(own: &mut Interactivity, says: SharedString) {
    let _ = match own.a11y_role() {
        Some(gpui_kit::accesskit::Role::Label) => By(own).aria_value(says),
        _ => By(own).aria_label(says),
    };
}

/// Whether something of this role is called by the text in it, which is told of with it.
fn is_called_by_its_text(role: gpui_kit::accesskit::Role) -> bool {
    use gpui_kit::accesskit::Role;
    matches!(
        role,
        Role::Button
            | Role::CheckBox
            | Role::Heading
            | Role::Label
            | Role::Link
            | Role::ListBoxOption
            | Role::MenuItem
            | Role::MenuItemCheckBox
            | Role::MenuItemRadio
            | Role::RadioButton
            | Role::Switch
            | Role::Tab
            | Role::Tooltip
            | Role::TreeItem
    )
}

impl Inside for El {
    fn sign(&self) -> &Sign {
        &self.sign
    }

    fn states(&self) -> States {
        self.states
    }

    fn each_child(&self, each: &mut dyn FnMut(&dyn Inside, Among)) {
        let kinds = self.kinds();
        let of = kinds.iter().map(|(_, count)| count).sum();
        let mut seen = Kinds::new();
        let mut at = 0;
        for child in &self.children {
            let tag = match child {
                Child::El(el) => el.sign.tag,
                Child::Any(_) => None,
                Child::Text(_) => continue,
            };
            let index = seen
                .iter()
                .position(|(kind, _)| *kind == tag)
                .unwrap_or_else(|| {
                    seen.push((tag, 0));
                    seen.len() - 1
                });
            if let Child::El(el) = child {
                let of_kind = kinds.iter().find(|(kind, _)| *kind == tag);
                let among = Among {
                    at,
                    of,
                    at_kind: seen[index].1,
                    of_kind: of_kind.map_or(1, |(_, count)| *count),
                };
                each(el.as_ref(), among);
            }
            seen[index].1 += 1;
            at += 1;
        }
    }
}

impl InteractiveElement for El {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.interactivity.get_or_insert_with(Box::default)
    }
}

impl StatefulInteractiveElement for El {}

// ---------- laid out and drawn ----------
/// One of what an element lays out: a child, or a stretch of text.
struct Kid {
    /// It stands still while the rest is scrolled.
    still: bool,
    element: AnyElement,
    order: i32,
    /// What lies further up is drawn later.
    above: i32,
    /// The how manieth of its siblings it is, for what the window draws by itself.
    at: u32,
    /// It is no element of the sheet's, such as a view.
    foreign: bool,
}

impl Kid {
    fn plain(element: AnyElement) -> Self {
        Self {
            still: false,
            element,
            order: 0,
            above: 0,
            at: 0,
            foreign: false,
        }
    }

    fn of(computed: &Computed, element: AnyElement) -> Self {
        // What is placed by itself lies over what is not, as far up as the sheet has it.
        let over = computed.positioned && computed.above >= 0;
        Self {
            still: false,
            element,
            order: computed.order,
            above: computed.above * 2 + i32::from(over),
            at: 0,
            foreign: false,
        }
    }
}

pub struct Laid {
    placed: Rc<Placed>,
    computed: Rc<Computed>,
    kids: Vec<Kid>,
    /// In which order they are drawn, the lowest first.
    drawn: SmallVec<[u16; 8]>,
    kinds: Kinds,
    shown: Option<Rc<Shown>>,
    /// The color those in it take from it, while that is on its way.
    tint: Option<(gpui_kit::Hsla, gpui_kit::Hsla)>,
    pulse: Option<gpui_kit::TimedTransformation>,
    /// It holds nothing, but for boxes the sheet puts there.
    bare: bool,
    /// How what colors its letters passes over them, and how they pulse with it.
    passes: Option<gpui_kit::LightPasses>,
    fades: Option<Fades>,
    /// How text is set in it, for a view in it: one that is kept is drawn anew only as it is placed.
    text: Option<gpui_kit::TextStyleRefinement>,
    ids: SmallVec<[LayoutId; 8]>,
}

pub struct Spot {
    bounds: Bounds<Pixels>,
    hitbox: Option<Hitbox>,
    touch: Option<Hitbox>,
}

/// What of an element's own children goes into its lines, and what is a box of its own.
struct Sorting<'a> {
    path: u64,
    kids: Vec<Kid>,
    line: Vec<Piece>,
    around: &'a Computed,
    /// Whether its children stand below one another, or are items of a row or a grid.
    flows: bool,
    /// It is told of with the text in them (`El::hushes`).
    hushes: bool,
}

/// Whether a piece of a line shows anything by itself.
fn shows(piece: &Piece) -> bool {
    match piece {
        Piece::Text(text, letters, _) => {
            let kept = matches!(letters.white, White::Pre | White::PreWrap);
            match kept {
                true => !text.is_empty(),
                false => !text.trim().is_empty(),
            }
        }
        Piece::Box(..) => true,
        Piece::Begin(computed, _) => !computed.layers.is_empty(),
        Piece::End => false,
    }
}

impl Sorting<'_> {
    /// Adds text to the line, to what stands before it where that is set alike: letters are set by
    /// those beside them.
    fn put_text(&mut self, text: SharedString, letters: Rc<crate::computed::Letters>, raised: f32) {
        if let Some(Piece::Text(before, own, up)) = self.line.last_mut()
            && Rc::ptr_eq(own, &letters)
            && *up == raised
        {
            *before = format!("{before}{text}").into();
            return;
        }
        self.line.push(Piece::Text(text, letters, raised));
    }

    /// Puts what gathered for a line into a box of its own.
    fn end_line(&mut self) {
        let mut line = std::mem::take(&mut self.line);
        if !line.iter().any(shows) {
            return;
        }
        let letters = &self.around.letters;
        let is_plain = |own: &Rc<_>| own == letters && letters.visible && !letters.backwards;
        // Words of one kind are GPUI's own text.
        let element = match line.as_slice() {
            [Piece::Text(_, own, raised)] if is_plain(own) && *raised == 0. => {
                let Some(Piece::Text(text, ..)) = line.pop() else {
                    unreachable!("there is one");
                };
                let mut after_space = true;
                let shown = collapsed(&text, letters.white, &mut after_space);
                let shown = match letters.white {
                    White::Pre | White::PreWrap => shown.as_str(),
                    _ => shown.trim_end(),
                };
                let text = match shown == text.as_ref() {
                    true => text,
                    false => shown.to_owned().into(),
                };
                text.into_any_element()
            }
            _ => {
                let (ellipsis, most) = (self.around.ellipsis, self.around.lines);
                Inline::new(line, letters.clone(), ellipsis, most).into_any_element()
            }
        };
        self.kids.push(Kid::plain(element));
    }

    /// Puts what the sheet has stand before or after the children.
    fn put_beside(&mut self, computed: Option<&Rc<Computed>>) {
        let Some(own) = computed else {
            return;
        };
        if self.flows && !own.absolute && own.kind == Kind::Inline {
            let text = own.content.clone().unwrap_or_default();
            self.line.push(Piece::Begin(own.clone(), Known::default()));
            self.line
                .push(Piece::Text(text, own.letters.clone(), own.stands.raised()));
            return self.line.push(Piece::End);
        }
        self.end_line();
        let beside = Beside {
            path: stirred(self.path, 2 + self.kids.len() as u64),
            computed: own.clone(),
            thumb: None,
        };
        self.kids.push(Kid::of(own, beside.into_any_element()));
    }

    /// Puts a slider's thumb where `share` of its way is.
    fn put_thumb(&mut self, computed: &Rc<Computed>, share: f32) {
        let beside = Beside {
            path: stirred(self.path, 3),
            computed: computed.clone(),
            thumb: Some(share),
        };
        self.kids.push(Kid::of(computed, beside.into_any_element()));
    }

    fn put(&mut self, child: Child, window: &mut Window, cx: &mut App) {
        match child {
            Child::Text(text) => {
                // All of it up to the next element is one text, an item of a row or a grid too.
                self.put_text(text, self.around.letters.clone(), 0.);
            }
            Child::Any(element) => {
                self.end_line();
                let at = pass_over();
                self.kids.push(Kid {
                    at,
                    foreign: true,
                    ..Kid::plain(element)
                });
            }
            Child::El(mut el) => {
                el.hushed |= self.hushes;
                let placed = el.place(window, cx);
                let computed = placed.computed();
                if computed.kind == Kind::None {
                    return;
                }
                if let Some(elsewhere) = el.elsewhere {
                    if elsewhere == Elsewhere::Above && !computed.absolute {
                        self.end_line();
                        let nothing = gpui_kit::div().into_any_element();
                        self.kids.push(Kid::plain(nothing));
                    }
                    return;
                }
                let in_line = self.flows
                    && !computed.absolute
                    && matches!(computed.kind, Kind::Inline | Kind::InlineBox);
                if in_line {
                    return self.put_in_line(*el, &placed, window, cx);
                }
                self.end_line();
                self.kids.push(Kid::of(computed, el.into_any_element()));
            }
        }
    }

    fn put_in_line(&mut self, el: El, placed: &Rc<Placed>, window: &mut Window, cx: &mut App) {
        let computed = placed.computed().clone();
        let answers = el.interactivity.is_some() || el.lies.is_some();
        let has_views = el
            .children
            .iter()
            .any(|child| matches!(child, Child::Any(_)));
        let is_box = has_views || el.drawing.is_some() || el.hint.is_some();
        if computed.kind == Kind::InlineBox || answers || is_box {
            // What cuts what does not fit stands on its foot, but for a button.
            let is_button = el.sign.tag.map(Name::text) == Some("button");
            let hides = computed
                .style
                .overflow
                .y
                .is_some_and(|over| over != Overflow::Visible);
            let on_foot = hides && !is_button || el.drawing.is_some();
            #[cfg(feature = "rules")]
            crate::rules::flows(el.part);
            let piece = Piece::Box(el.into_any_element(), computed, on_foot);
            return self.line.push(piece);
        }
        let known = Known::of(el.note, &el, placed.path);
        self.line.push(Piece::Begin(computed.clone(), known));
        within(placed, el.kinds(), || {
            for child in el.children {
                match child {
                    Child::Text(text) => {
                        self.put_text(text, computed.letters.clone(), computed.stands.raised());
                    }
                    Child::El(mut el) => {
                        let placed = el.place(window, cx);
                        if placed.computed().kind != Kind::None {
                            self.put_in_line(*el, &placed, window, cx);
                        }
                    }
                    Child::Any(_) => {}
                }
            }
        });
        self.line.push(Piece::End);
    }
}

/// Whether what the sheet has stand before or after an element's children runs along all of it, from its
/// top to its foot, as a line down its side: each part that is drawn of one has as much of that.
fn runs_along(own: &Computed) -> bool {
    let is_set = |side| matches!(side, Some(gpui_kit::Length::Definite(_)));
    let inset = &own.style.inset;
    own.absolute && is_set(inset.top) && is_set(inset.bottom)
}

/// How far `translate` moves a box.
fn moved(computed: &Computed, bounds: Bounds<Pixels>) -> Point<Pixels> {
    point(
        length_within(computed.moved.0, bounds.size.width),
        length_within(computed.moved.1, bounds.size.height),
    )
}

/// Whether what is in it stands in the middle of its height, as in a button or a field of one line.
fn centers(sign: &Sign, computed: &Computed) -> bool {
    let tag = sign.tag.map(Name::text);
    matches!(tag, Some("button" | "input"))
        && computed.style.display == Some(gpui_kit::Display::Block)
}

/// Where a box grows from and shrinks to.
fn origin(computed: &Computed, bounds: Bounds<Pixels>) -> Point<Pixels> {
    let (across, down) = computed.origin;
    bounds.origin + point(bounds.size.width * across, bounds.size.height * down)
}

/// Draws `draw` as large as `scale` has it, and as much of it as `opacity` does, as one picture. A `bare` box,
/// which holds nothing, fades by itself: a picture of its own would have the window drawn in parts, and what
/// moves near it drawn with all else.
pub(crate) fn changed(
    computed: &Computed,
    bounds: Bounds<Pixels>,
    bare: bool,
    window: &mut Window,
    draw: impl FnOnce(&mut Window),
) {
    if computed.opacity <= 0. {
        // Nothing of it shows, and the keyboard and assistive technology find it there as in a browser.
        let nothing = ContentMask {
            bounds: Bounds::new(bounds.origin, gpui_kit::Size::default()),
        };
        return window.with_content_mask(Some(nothing), draw);
    }
    // What stands out of the box fades with it: its shadows, a hint.
    let around = bounds.dilate(px(64.));
    let faded = |window: &mut Window| match bare {
        true => window.with_element_opacity(Some(computed.opacity), draw),
        false => window.with_group_opacity(computed.opacity, around, draw),
    };
    match computed.scale == 1. {
        true => faded(window),
        false => window.with_scale(origin(computed, bounds), computed.scale, faded),
    }
}

/// The light that the letters in an element stand in, if any: what its sheet colors them by, or their own
/// color, where they pulse with it.
fn light_in(
    computed: &Computed,
    bounds: Bounds<Pixels>,
    passes: &mut Option<gpui_kit::LightPasses>,
    fades: Option<Fades>,
) -> Option<(Pixels, LetterLight)> {
    let own = || {
        let light = pulses_in(tinted(computed.letters.color), fades);
        fades.map(|_| (bounds.left(), light))
    };
    let (from, mut light) = paint::letters_in(computed, bounds).or_else(own)?;
    (light.passes, light.fades) = (passes.take(), fades);
    Some((from, light))
}

/// What of an element shows while an animation uncovers it.
fn cut(computed: &Computed, bounds: Bounds<Pixels>) -> Option<ContentMask<Pixels>> {
    let [top, right, bottom, left] = computed.cut?;
    let of = |sum, whole| length_within(crate::value::Length::Of(sum), whole);
    let (wide, high) = (bounds.size.width, bounds.size.height);
    let seen = Bounds::from_corners(
        point(bounds.left() + of(left, wide), bounds.top() + of(top, high)),
        point(
            bounds.right() - of(right, wide),
            bounds.bottom() - of(bottom, high),
        ),
    );
    Some(ContentMask { bounds: seen })
}

/// What of an element's children shows, if not all: up to the nearest pixel of the display.
fn clip(computed: &Computed, bounds: Bounds<Pixels>, scale: f32) -> Option<ContentMask<Pixels>> {
    let hides = |over: Option<Overflow>| over.is_some_and(|over| over != Overflow::Visible);
    let over = &computed.style.overflow;
    let (x, y) = (hides(over.x), hides(over.y));
    if !x && !y {
        return None;
    }
    let far = px(1e5);
    let whole = |side: Pixels| px((side.as_f32() * scale).round() / scale);
    let mut mask = Bounds::from_corners(
        point(whole(bounds.left()), whole(bounds.top())),
        point(whole(bounds.right()), whole(bounds.bottom())),
    );
    if !x {
        mask.origin.x -= far;
        mask.size.width += far * 2.;
    }
    if !y {
        mask.origin.y -= far;
        mask.size.height += far * 2.;
    }
    Some(ContentMask { bounds: mask })
}

impl Element for El {
    type RequestLayoutState = Laid;
    type PrepaintState = Spot;

    fn id(&self) -> Option<ElementId> {
        let known = self.known.get_or_init(|| {
            let path = self.placed.as_ref().map(|placed| placed.path);
            // One that no other lays out, as the outermost of a view, is the only one of that. Whether
            // it answers or tells something is known only as it is placed. One with a key has those in
            // it known by that too: they may be called as others elsewhere are.
            if path.is_some() && self.key.is_none() {
                self.interactivity.as_ref()?;
            }
            let own = self.key.clone().or(path.map(ElementId::Integer));
            Some(own.unwrap_or(ElementId::Name("root".into())))
        });
        known.clone()
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn a11y_role(&self) -> Option<gpui_kit::accesskit::Role> {
        let own = self.interactivity.as_ref()?;
        let role = own.a11y_role();
        role.filter(|role| *role != gpui_kit::accesskit::Role::GenericContainer)
    }

    fn write_a11y_info(&self, node: &mut gpui_kit::accesskit::Node) {
        if let Some(own) = &self.interactivity {
            own.write_a11y_info(node);
        }
    }

    fn a11y_bounds(&self, bounds: Bounds<Pixels>, laid: &Laid) -> Bounds<Pixels> {
        bounds + moved(&laid.computed, bounds)
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Laid) {
        let placed = self.place(window, cx);
        if let Some(wide) = self.comes_out {
            know_room(&placed, wide, window, cx);
        }
        let computed = placed.computed().clone();
        let kinds = self.kinds();
        let writes = |own: &Option<Rc<Computed>>| {
            let text = own.as_ref().and_then(|own| own.content.as_ref());
            text.is_some_and(|text| !text.is_empty())
        };
        let beside = [&placed.worked.before, &placed.worked.after];
        let bare = self.children.is_empty() && self.drawing.is_none() && self.hint.is_none();
        let bare = bare && self.still.is_empty() && self.beneath.is_empty();
        let bare = bare && self.thumb.is_none() && !beside.into_iter().any(writes);
        let children = std::mem::take(&mut self.children);
        let mut sorting = Sorting {
            path: placed.path,
            kids: Vec::with_capacity(children.len() + 2),
            line: Vec::new(),
            around: &computed,
            flows: computed.style.display == Some(gpui_kit::Display::Block),
            hushes: self.hushes,
        };
        let shown = self
            .drawing
            .as_ref()
            .map(|drawing| drawing.shown(&placed, window, cx));
        within(&placed, kinds.clone(), || {
            if computed.kind != Kind::None {
                let [above, below] = self.goes_on;
                let before = placed.worked.before.as_ref();
                sorting.put_beside(before.filter(|own| !above || runs_along(own)));
                for child in children {
                    sorting.put(child, window, cx);
                }
                if let Some(hint) = self.hint.take() {
                    let letters = placed
                        .worked
                        .hint
                        .as_ref()
                        .unwrap_or(&computed)
                        .letters
                        .clone();
                    sorting.line.push(Piece::Text(hint, letters, 0.));
                }
                let after = placed.worked.after.as_ref();
                sorting.put_beside(after.filter(|own| !below || runs_along(own)));
                sorting.end_line();
                if let (Some(share), Some(thumb)) = (self.thumb, &placed.worked.thumb) {
                    sorting.put_thumb(thumb, share);
                }
            }
        });
        let mut kids = sorting.kids;
        if kids.iter().any(|kid| kid.order != 0) {
            kids.sort_by_key(|kid| kid.order);
        }
        kids.extend(self.still.drain(..).map(|element| Kid {
            still: true,
            above: i32::MAX,
            ..Kid::plain(element)
        }));
        kids.extend(self.beneath.drain(..).map(|element| Kid {
            still: true,
            above: i32::MIN,
            ..Kid::plain(element)
        }));
        let mut drawn: SmallVec<[u16; 8]> = (0..kids.len() as u16).collect();
        if kids.iter().any(|kid| kid.above != 0) {
            drawn.sort_by_key(|at| kids[*at as usize].above);
        }
        // What it shows of that now, which may be on its way.
        let target = computed;
        let now = shown_now(placed.path, &target, window, cx);
        let computed = now.computed;
        let (to, own) = (target.letters.color, computed.letters.color);
        let tint = (to != own).then_some((to, own));
        let mut laid = Laid {
            tint,
            pulse: now.pulse,
            bare,
            passes: now.passes,
            fades: now.fades,
            text: None,
            ids: SmallVec::new(),
            placed: placed.clone(),
            computed: computed.clone(),
            kids,
            drawn,
            kinds,
            shown,
        };
        let mut refinement = computed.style.clone();
        let [above, below] = self.goes_on;
        if above || below {
            let none = Some(px(0.).into());
            if above {
                refinement.padding.top = none;
                refinement.margin.top = Some(px(0.).into());
            }
            if below {
                refinement.padding.bottom = none;
                refinement.margin.bottom = Some(px(0.).into());
            }
            refinement.min_size.height = None;
        }
        if let Some(drawing) = &self.drawing {
            sized(drawing, &mut refinement);
        }
        if let Some(rows) = self.rows
            && refinement.size.height.is_none()
        {
            let line = computed.letters.line_px(window.scale_factor());
            let of = |length: &Option<gpui_kit::DefiniteLength>| {
                length.map_or(px(0.), |length| {
                    length.to_pixels(px(0.).into(), window.rem_size())
                })
            };
            let padding = &refinement.padding;
            let high = px(line * rows as f32) + of(&padding.top) + of(&padding.bottom);
            refinement.size.height = Some(high.into());
        }
        if centers(&self.sign, &computed) {
            refinement.display = Some(gpui_kit::Display::Flex);
            refinement.flex_direction = Some(gpui_kit::FlexDirection::Column);
            refinement.justify_content = Some(gpui_kit::AlignContent::Center);
        }
        if let Some(adjust) = self.adjust.take() {
            adjust(&mut refinement);
        }
        if laid.kids.iter().any(|kid| kid.foreign) {
            let mut text = refinement.text.clone();
            text.color = Some(tinted(computed.letters.color));
            laid.text = Some(text);
        }
        if !placed.in_view && sets_nothing(&computed) {
            refinement.text = Default::default();
        } else if tint.is_none() {
            refinement.text.color = Some(tinted(computed.letters.color));
        }
        let lay = |style: Style, laid: &mut Laid, window: &mut Window, cx: &mut App| {
            let text = style.text_style().cloned();
            window.with_text_style(text, |window| {
                let kids = &mut laid.kids;
                let ids: SmallVec<[LayoutId; 8]> = in_tint(tint, || {
                    within(&placed, laid.kinds.clone(), || {
                        let kids = kids.iter_mut();
                        kids.map(|kid| {
                            stands_in(kid.at);
                            kid.element.request_layout(window, cx)
                        })
                        .collect()
                    })
                });
                laid.ids = ids.clone();
                window.request_layout(style, ids, cx)
            })
        };
        let layout = match &mut self.interactivity {
            Some(own) => {
                *own.base_style = refinement;
                let laid = &mut laid;
                own.request_layout(id, inspector, window, cx, |style, window, cx| {
                    lay(style, laid, window, cx)
                })
            }
            None => {
                let mut style = Style::default();
                style.refine(&refinement);
                lay(style, &mut laid, window, cx)
            }
        };
        (layout, laid)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        laid: &mut Laid,
        window: &mut Window,
        cx: &mut App,
    ) -> Spot {
        let (computed, placed) = (laid.computed.clone(), laid.placed.clone());
        let by = moved(&computed, bounds);
        let bounds = bounds + by;
        if computed.contains {
            // Of what is in it, as `@container` measures.
            let inside = paint::inside(&computed, bounds, window).size.width;
            note_room(&placed, inside.as_f32(), computed.letters.size, window, cx);
        }
        note(self.note, bounds);
        #[cfg(feature = "rules")]
        crate::rules::lies(self.part, bounds, &computed, window);
        if let Some(lies) = &self.lies {
            lies(bounds, window, cx);
        }
        if let Some(touch) = &self.touch {
            touch.lies.set(bounds);
            touch.passed.set(!computed.letters.touchable);
            if touch.passed.get() {
                leaves(touch, window, cx);
                // One out of sight is pressed so by assistive technology anyway.
                let in_sight = window.content_mask().bounds.contains(&bounds.center());
                if let Some(own) = self
                    .interactivity
                    .as_mut()
                    .filter(|_| self.hears && in_sight)
                {
                    named(own, touch, window);
                }
            }
        }
        if let (Some(key), Some(hooks)) = (&self.key, cx.try_global::<Hooks>().copied()) {
            let focus = self.focus.as_ref();
            let shown = focus.is_some_and(|focus| focus.is_focused(window))
                && window.last_press_was_keyboard();
            (hooks.lies)(key, bounds, shown, cx);
        }
        let pointed = placed.asks.states & BY_POINTER != 0 && computed.letters.touchable;
        let pointed = pointed && self.touch.is_some();
        // Over its own area and all that is in it, any of which may keep the pointer from what lies beneath, as
        // the thumb of a scrollbar does: a pointer on something in an element is on that too, as in a page.
        let touches = move |window: &mut Window| {
            pointed.then(|| window.insert_hitbox(bounds, HitboxBehavior::Normal))
        };
        let mask = clip(&computed, bounds, window.scale_factor());
        // How far what is in it reaches, but for what stands still over it.
        let size = match self.scrolls {
            true => {
                let mut reach = None::<Bounds<Pixels>>;
                let mut each = Vec::new();
                for (id, kid) in laid.ids.iter().zip(&laid.kids) {
                    if !kid.still {
                        let own = window.layout_bounds(*id);
                        reach = Some(reach.map_or(own, |reach| reach.union(&own)));
                        if self.laid.is_some() {
                            each.push(own);
                        }
                    }
                }
                let inside = paint::inside(&computed, bounds - by, window);
                if let Some(told) = &self.laid {
                    told(inside, &each, window, cx);
                }
                let from = |reach: Bounds<Pixels>| reach.bottom_right() - inside.origin;
                reach.map_or(bounds.size, |reach| {
                    let far = from(reach);
                    gpui_kit::size(far.x.max(px(0.)), far.y.max(px(0.)))
                })
            }
            false => bounds.size,
        };
        let (tint, scrolled) = (laid.tint, self.scrolled);
        let mut draw = |offset: Point<Pixels>, window: &mut Window, cx: &mut App| {
            window.with_content_mask(mask, |window| {
                in_tint(tint, || {
                    within(&placed, laid.kinds.clone(), || {
                        let (drawn, kids) = (&laid.drawn, &mut laid.kids);
                        window.prepaint_in_order(drawn, cx, |at, window, cx| {
                            let kid = &mut kids[at as usize];
                            stands_in(kid.at);
                            let offset = if kid.still {
                                by
                            } else {
                                by + offset - scrolled
                            };
                            let text = laid.text.clone().filter(|_| kid.foreign);
                            window.with_text_style(text, |window| {
                                window.with_element_offset(offset, |window| {
                                    kid.element.prepaint(window, cx);
                                });
                            });
                        });
                    })
                })
            })
        };
        // As it was laid out with, for what the window draws in it by itself.
        let text = written(&computed, laid.tint);
        let (hitbox, touch) = match &mut self.interactivity {
            Some(own) => own.prepaint(
                id,
                inspector,
                bounds,
                size,
                window,
                cx,
                |_, offset, hitbox, window, cx| {
                    // By whole pixels of the display, so that nothing in it moves against the rest.
                    draw(window.pixel_snap_point(offset), window, cx);
                    (hitbox, touches(window))
                },
            ),
            None => {
                window.with_text_style(text, |window| draw(Point::default(), window, cx));
                (None, touches(window))
            }
        };
        Spot {
            bounds,
            hitbox,
            touch,
        }
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        laid: &mut Laid,
        lies: &mut Spot,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (computed, placed) = (laid.computed.clone(), laid.placed.clone());
        if computed.kind == Kind::None {
            return;
        }
        #[cfg(feature = "rules")]
        let _picture =
            (self.apart.is_some()).then(|| crate::rules::Picture::begins(lies.bounds, window));
        #[cfg(feature = "rules")]
        let is_noted = !placed.is_apart() && {
            crate::rules::paints(self.part);
            self.notes(placed.path, lies.bounds, window)
        };
        if let (Some(touch), Some(hitbox)) = (&self.touch, &lies.touch) {
            follow(touch, hitbox, window, cx);
        }
        if let Some(focus) = &self.focus {
            comes_into_view(focus, lies.bounds, window, cx);
        }
        let bounds = lies.bounds;
        let mask = clip(&computed, bounds, window.scale_factor());
        let round = mask.is_some().then(|| paint::radii(&computed, bounds));
        let (tint, pulse, bare) = (laid.tint, laid.pulse, laid.bare);
        let seen = cut(&computed, bounds);
        let own_color = tinted(computed.letters.color);
        let fades = laid.fades.or_else(|| fading(own_color)).filter(|_| !bare);
        let light = light_in(&computed, bounds, &mut laid.passes, fades);
        let fades = fades.map(|fades| (fades, own_color));
        let mut draw = |window: &mut Window, cx: &mut App| {
            window.with_content_mask(mask, |window| {
                paint::in_round(bounds, round, || {
                    in_tint(tint, || {
                        within(&placed, laid.kinds.clone(), || {
                            let (drawn, kids) = (&laid.drawn, &mut laid.kids);
                            let mut each = |window: &mut Window| {
                                window.paint_in_order(drawn, cx, |at, window, cx| {
                                    kids[at as usize].element.paint(window, cx);
                                });
                            };
                            in_fading(fades, || match &light {
                                Some((from, light)) => {
                                    window.with_letter_light(*from, light, each);
                                }
                                None => each(window),
                            });
                        })
                    })
                })
            })
        };
        let text = written(&computed, laid.tint);
        let interactivity = &mut self.interactivity;
        let shown = self.drawing.as_ref().zip(laid.shown.as_ref());
        let whole = |window: &mut Window| {
            changed(&computed, bounds, bare, window, |window| {
                paint::beneath(&computed, bounds, window);
                if let Some((drawing, shown)) = shown.filter(|_| computed.letters.visible) {
                    let cut = clip(&computed, bounds, 1.).is_some();
                    let inside = paint::inside(&computed, bounds, window);
                    let corners = paint::radii(&computed, bounds);
                    let how = Lies {
                        bounds: inside,
                        corners,
                        turned: computed.turned,
                        cut,
                        zoom: computed.zoom,
                    };
                    shown.paint(drawing, how, window);
                }
                match interactivity {
                    Some(own) => {
                        let hitbox = lies.hitbox.as_ref();
                        own.paint(
                            id,
                            inspector,
                            bounds,
                            hitbox,
                            window,
                            cx,
                            |_, window, cx| draw(window, cx),
                        );
                    }
                    None => window.with_text_style(text, |window| draw(window, cx)),
                }
                paint::over(&computed, bounds, window);
            })
        };
        in_pulse(pulse, || {
            paint::in_cells(&computed, bounds, || window.with_content_mask(seen, whole))
        });
        #[cfg(feature = "rules")]
        if is_noted {
            crate::rules::ends(bounds, window);
        }
    }
}

/// Whether text in an element is set as it is around that, so that it says nothing of it. What a view
/// between the two sets is not known here.
fn sets_nothing(computed: &Computed) -> bool {
    let around = around();
    let same = around.is_some_and(|around| {
        let around = around.computed();
        // The same ones may have been worked out more than once.
        let as_around =
            Rc::ptr_eq(&around.letters, &computed.letters) || around.letters == computed.letters;
        as_around && !around.cuts_text()
    });
    same && !computed.cuts_text() && computed.underline.is_none() && !computed.strikes
}

/// How text in an element is set, for whatever draws some of its own in it.
fn written(
    computed: &Computed,
    tint: Option<(gpui_kit::Hsla, gpui_kit::Hsla)>,
) -> Option<gpui_kit::TextStyleRefinement> {
    (!sets_nothing(computed)).then(|| {
        let mut text = computed.style.text.clone();
        if tint.is_none() {
            text.color = Some(tinted(computed.letters.color));
        }
        text
    })
}

// ---------- before and after ----------
/// What the sheet has stand before or after what is in an element.
struct Beside {
    path: u64,
    computed: Rc<Computed>,
    /// It is a slider's thumb, which stands at this share of its way.
    thumb: Option<f32>,
}

impl Element for Beside {
    type RequestLayoutState = (Option<AnyElement>, Option<gpui_kit::TimedTransformation>);
    type PrepaintState = Bounds<Pixels>;

    fn id(&self) -> Option<ElementId> {
        None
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
    ) -> (LayoutId, Self::RequestLayoutState) {
        let now = shown_now(self.path, &self.computed, window, cx);
        self.computed = now.computed;
        let text = self.computed.content.clone();
        let text = text.filter(|text| !text.is_empty());
        let mut text = text.map(IntoElement::into_any_element);
        let mut style = Style::default();
        style.refine(&self.computed.style);
        if let Some(share) = self.thumb {
            let of = |length: gpui_kit::Length| match length {
                gpui_kit::Length::Definite(length) => {
                    length.to_pixels(px(0.).into(), window.rem_size())
                }
                gpui_kit::Length::Auto => px(0.),
            };
            style.position = gpui_kit::Position::Absolute;
            style.inset.left = gpui_kit::relative(share).into();
            style.margin.left = (of(style.size.width) * -share).into();
            style.inset.top = gpui_kit::relative(0.5).into();
            style.margin.top = (of(style.size.height) * -0.5).into();
        }
        let set = Some(self.computed.style.text.clone());
        let layout = window.with_text_style(set, |window| {
            let text = text.as_mut().map(|text| text.request_layout(window, cx));
            window.request_layout(style, text, cx)
        });
        (layout, (text, now.pulse))
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (text, _): &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Bounds<Pixels> {
        let by = moved(&self.computed, bounds);
        if let Some(text) = text {
            window.with_element_offset(by, |window| text.prepaint(window, cx));
        }
        bounds + by
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (text, pulse): &mut Self::RequestLayoutState,
        bounds: &mut Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let computed = self.computed.clone();
        let bare = text.is_none();
        let whole = |window: &mut Window| {
            changed(&computed, *bounds, bare, window, |window| {
                paint::beneath(&computed, *bounds, window);
                if let Some(text) = text {
                    let set = Some(computed.style.text.clone());
                    window.with_text_style(set, |window| text.paint(window, cx));
                }
                paint::over(&computed, *bounds, window);
            })
        };
        let seen = cut(&computed, *bounds);
        in_pulse(*pulse, || {
            paint::in_cells(&computed, *bounds, || window.with_content_mask(seen, whole))
        });
    }
}
