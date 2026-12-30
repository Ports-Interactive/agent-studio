//! What a press of an element does, whether the pointer, a key or assistive technology made it, what
//! the element is called there, and what the app it stands in does for it.
use crate::{page::Placed, touch::Touch};
use gpui_kit::{
    AnyView, App, Bounds, ClickEvent, ElementId, FocusHandle, Global, InteractiveElement,
    Interactivity, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, PlatformInput, SharedString,
    StatefulInteractiveElement, Window, WindowId,
    accesskit::{Action, Role, Toggled},
};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// A press of an element.
pub struct Press<'a> {
    /// Where the element lies, which a menu opens at.
    pub bounds: Bounds<Pixels>,
    /// The same for the same element with every frame.
    pub path: u64,
    pub focus: FocusHandle,
    pub event: &'a ClickEvent,
}

impl Press<'_> {
    /// How far along the element it is, from 0 at its left to 1, for one the pointer made.
    pub fn along(&self) -> Option<f32> {
        let at = (!self.by_keys()).then(|| self.event.position())?;
        let wide = self.bounds.size.width.as_f32().max(1.);
        Some(((at.x - self.bounds.left()).as_f32() / wide).clamp(0., 1.))
    }

    /// Whether a key or assistive technology pressed it, rather than the pointer.
    pub fn by_keys(&self) -> bool {
        matches!(self.event, ClickEvent::Keyboard(_))
    }
}

pub(crate) type Pressed = Rc<dyn Fn(&Press, &mut Window, &mut App)>;

/// What an element says while the pointer rests on it.
#[derive(Clone)]
pub struct Title(Rc<RefCell<SharedString>>);

impl Title {
    pub fn new(words: SharedString) -> Self {
        Self(Rc::new(RefCell::new(words)))
    }

    /// Its words as of the frame being drawn.
    pub fn words(&self) -> SharedString {
        self.0.borrow().clone()
    }
}

/// The title that shows, or did last, and the element it is of, by its window and its path.
struct Rests {
    on: (WindowId, u64),
    title: Title,
}

impl Global for Rests {}

/// Has `own`, the element at `path`, say `words` while the pointer rests on it. What shows already
/// takes them over: a button may do something else by now, as the one that sends does once it stops.
pub(crate) fn says_at_rest(
    own: &mut Interactivity,
    path: u64,
    words: SharedString,
    window: &Window,
    cx: &App,
) {
    let on = (window.window_handle().window_id(), path);
    if let Some(rests) = cx.try_global::<Rests>().filter(|rests| rests.on == on) {
        rests.title.0.replace(words.clone());
    }
    let _ = By(own).tooltip(move |window, cx| {
        let title = Title::new(words.clone());
        cx.set_global(Rests {
            on,
            title: title.clone(),
        });
        let hooks = *cx.global::<Hooks>();
        (hooks.title)(title, window, cx)
    });
}

/// What the app does for the elements it draws.
#[derive(Clone, Copy)]
pub struct Hooks {
    /// What shows while the pointer rests on an element with a `title`.
    pub title: fn(Title, &mut Window, &mut App) -> AnyView,
    /// Something at these bounds took the keyboard, where only so much as the second ones shows. The last
    /// says whether all of it does, though something may lie over that.
    pub into_view: fn(Bounds<Pixels>, Bounds<Pixels>, bool, &mut App),
    /// An element of this name lies here, with the keyboard's focus shown on it or not.
    pub lies: fn(&ElementId, Bounds<Pixels>, bool, &mut App),
}

impl Global for Hooks {}

/// An element's own way to answer, as the methods of GPUI's elements change it.
pub(crate) struct By<'a>(pub &'a mut Interactivity);

impl InteractiveElement for By<'_> {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.0
    }
}

impl StatefulInteractiveElement for By<'_> {}

/// What assistive technology takes a page's `role` for.
pub(crate) fn role_of(role: &str) -> Role {
    match role {
        "alert" => Role::Alert,
        "article" => Role::Article,
        "button" => Role::Button,
        "cell" => Role::Cell,
        "checkbox" => Role::CheckBox,
        "columnheader" => Role::ColumnHeader,
        "complementary" => Role::Complementary,
        "dialog" => Role::Dialog,
        "form" => Role::Form,
        "grid" => Role::Grid,
        "group" => Role::Group,
        "heading" => Role::Heading,
        "img" => Role::Image,
        "label" => Role::Label,
        "link" => Role::Link,
        "list" => Role::List,
        "listbox" => Role::ListBox,
        "listitem" => Role::ListItem,
        "log" => Role::Log,
        "main" => Role::Main,
        "menu" => Role::Menu,
        "menuitem" => Role::MenuItem,
        "menuitemcheckbox" => Role::MenuItemCheckBox,
        "menuitemradio" => Role::MenuItemRadio,
        "meter" => Role::Meter,
        "navigation" => Role::Navigation,
        "note" => Role::Note,
        "option" => Role::ListBoxOption,
        "paragraph" => Role::Paragraph,
        "progressbar" => Role::ProgressIndicator,
        "radio" => Role::RadioButton,
        "radiogroup" => Role::RadioGroup,
        "region" => Role::Region,
        "row" => Role::Row,
        "search" => Role::Search,
        "separator" => Role::Splitter,
        "slider" => Role::Slider,
        "status" => Role::Status,
        "tab" => Role::Tab,
        "table" => Role::Table,
        "tablist" => Role::TabList,
        "tabpanel" => Role::TabPanel,
        "tooltip" => Role::Tooltip,
        "tree" => Role::Tree,
        "treeitem" => Role::TreeItem,
        _ => Role::GenericContainer,
    }
}

/// `on` as assistive technology is told that something is chosen or pressed.
pub(crate) fn toggled(on: bool) -> Toggled {
    match on {
        true => Toggled::True,
        false => Toggled::False,
    }
}

thread_local! {
    /// What answered the press of the pointer that is being told of.
    static ANSWERED: RefCell<Option<Rc<Placed>>> = const { RefCell::new(None) };
}

/// Whether `own` hears a press of the pointer, which is told of from the topmost element down: that one does,
/// and what it stands in, as in a browser, and nothing that only lies beneath it.
fn is_told(own: &Rc<Placed>, cx: &mut App) -> bool {
    ANSWERED.with_borrow_mut(|answered| match answered {
        Some(first) => first.stands_in(own.path),
        None => {
            *answered = Some(own.clone());
            // The next press is another.
            cx.defer(|_| ANSWERED.set(None));
            true
        }
    })
}

/// Has a press of `touch`'s element, which lies at `placed`, do `pressed`.
pub(crate) fn hear(
    own: &mut Interactivity,
    touch: &Touch,
    placed: Option<Rc<Placed>>,
    pressed: Pressed,
) {
    let down = touch.clone();
    // Another button that goes down while that one is held is no press of it.
    own.capture_any_mouse_down(move |event, _, _| {
        if event.button == MouseButton::Left {
            down.answers.set(!down.passed.get());
        }
    });
    let touch = touch.clone();
    let path = placed.as_ref().map_or(0, |placed| placed.path);
    own.on_click(move |event, window, cx| {
        let by_pointer = matches!(event, ClickEvent::Mouse(_));
        // One that answers no pointer leaves it to what lies beneath, and so does one that did not as that went
        // down: it may show by now, under a pointer that pressed what was there before.
        if by_pointer
            && (!touch.answers.get() || placed.as_ref().is_some_and(|placed| !is_told(placed, cx)))
        {
            return;
        }
        let press = Press {
            bounds: touch.lies.get(),
            path,
            focus: touch.focus(cx),
            event,
        };
        pressed(&press, window, cx);
    });
}

/// Has assistive technology press `touch`'s element by its name while it answers no pointer. It presses in the middle of
/// what it names, as a pointer would, and that counts though none rests there.
pub(crate) fn named(own: &mut Interactivity, touch: &Touch, window: &Window) {
    if !window.is_a11y_active() {
        return;
    }
    let touch = touch.clone();
    let _ = By(own).on_a11y_action(Action::Click, move |_, window, cx| {
        let (button, position) = (MouseButton::Left, touch.lies.get().center());
        let down = MouseDownEvent {
            button,
            position,
            click_count: 1,
            ..MouseDownEvent::default()
        };
        let up = MouseUpEvent {
            button,
            position,
            click_count: 1,
            ..MouseUpEvent::default()
        };
        touch.passed.set(false);
        window.dispatch_event(PlatformInput::MouseDown(down), cx);
        window.dispatch_event(PlatformInput::MouseUp(up), cx);
    });
}

/// Has what `touch`'s element stands in hear nothing of the pointer that goes down on it, while it answers that.
pub(crate) fn keep(own: &mut Interactivity, touch: &Touch) {
    let touch = touch.clone();
    own.on_mouse_down(MouseButton::Left, move |_, _, cx| {
        if !touch.passed.get() {
            cx.stop_propagation();
        }
    });
}

/// The element of each window that last came into view by itself, until it lets the keyboard go.
#[derive(Default)]
struct Came(HashMap<WindowId, FocusHandle>);

impl Global for Came {}

/// `focus` takes the keyboard next without coming into view for it: its reader has the pointer on what
/// shows, which stays under it.
pub fn stays_out_of_view(focus: &FocusHandle, window: &Window, cx: &mut App) {
    let came = cx.default_global::<Came>();
    came.0
        .insert(window.window_handle().window_id(), focus.clone());
}

/// Whether the pointer, and not the keyboard, is on what lies at `bounds`: it is where its reader looks already, also
/// while assistive technology listens.
pub fn is_pointed_at(bounds: Bounds<Pixels>, window: &Window) -> bool {
    !window.last_input_was_keyboard() && bounds.contains(&window.mouse_position())
}

/// Whether `focus` was given the keyboard so (`stays_out_of_view`), for what draws itself. It is told once.
pub fn takes_out_of_view(focus: &FocusHandle, window: &Window, cx: &mut App) -> bool {
    let came = &mut cx.default_global::<Came>().0;
    let id = window.window_handle().window_id();
    came.get(&id) == Some(focus) && came.remove(&id).is_some()
}

/// What takes the keyboard out of sight comes into view, once, as in a browser. What lies in a box
/// that is out of sight itself comes there from the outside in, a frame for each.
pub(crate) fn comes_into_view(
    focus: &FocusHandle,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let id = window.window_handle().window_id();
    let came = cx.default_global::<Came>().0.get(&id) == Some(focus);
    if !focus.is_focused(window) {
        if came {
            cx.default_global::<Came>().0.remove(&id);
        }
        return;
    }
    if came || !(window.last_input_was_keyboard() || window.is_a11y_active()) {
        return;
    }
    if is_pointed_at(bounds, window) {
        cx.default_global::<Came>().0.insert(id, focus.clone());
        return;
    }
    if !window.sight().is_empty() {
        cx.default_global::<Came>().0.insert(id, focus.clone());
    }
    let seen = window.sight_around();
    let whole = seen.contains(&bounds.origin) && seen.contains(&bounds.bottom_right());
    if let Some(hooks) = cx.try_global::<Hooks>().copied() {
        window.defer(cx, move |_, cx| (hooks.into_view)(bounds, seen, whole, cx));
    }
}
