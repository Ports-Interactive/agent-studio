//! What a press of an element does, whether the pointer, a key or assistive technology made it, what
//! the element is called there, and what the app it stands in does for it.
use crate::touch::Touch;
use gpui_kit::{
    AnyView, App, Bounds, ClickEvent, ElementId, FocusHandle, Global, InteractiveElement,
    Interactivity, Pixels, SharedString, StatefulInteractiveElement, Window, WindowId,
    accesskit::{Role, Toggled},
};
use std::{collections::HashMap, rc::Rc};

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

/// What the app does for the elements it draws.
#[derive(Clone, Copy)]
pub struct Hooks {
    /// What shows while the pointer rests on an element with a `title`.
    pub title: fn(SharedString, &mut Window, &mut App) -> AnyView,
    /// Something at these bounds took the keyboard, of which only so much as the second ones shows.
    pub into_view: fn(Bounds<Pixels>, Bounds<Pixels>, &mut App),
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
        "dialog" => Role::Dialog,
        "form" => Role::Form,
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
        "option" => Role::ListBoxOption,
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

/// Has a press of `touch`'s element do `pressed`.
pub(crate) fn hear(own: &mut Interactivity, touch: &Touch, path: u64, pressed: Pressed) {
    let touch = touch.clone();
    own.on_click(move |event, window, cx| {
        let press = Press {
            bounds: touch.lies.get(),
            path,
            focus: touch.focus(cx),
            event,
        };
        pressed(&press, window, cx);
    });
}

/// The element that last came into view by itself, until it lets the keyboard go: one for each window,
/// each of which has something with the keyboard.
#[derive(Default)]
struct Came {
    by: HashMap<WindowId, FocusHandle>,
    /// One that is to take the keyboard without it.
    stays: Option<FocusHandle>,
}

impl Global for Came {}

/// `focus` takes the keyboard next without coming into view for it: its reader has the pointer on what
/// shows, which stays under it.
pub fn stays_out_of_view(focus: &FocusHandle, cx: &mut App) {
    cx.default_global::<Came>().stays = Some(focus.clone());
}

/// What takes the keyboard out of sight comes into view, once, as in a browser.
pub(crate) fn comes_into_view(
    focus: &FocusHandle,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let own = window.window_handle().window_id();
    let all = cx.default_global::<Came>();
    let (here, stays) = (all.by.get(&own) == Some(focus), all.stays.as_ref() == Some(focus));
    if !focus.is_focused(window) {
        if here {
            all.by.remove(&own);
        }
        if stays {
            all.stays = None;
        }
        return;
    }
    let came = here || stays;
    if came || !(window.last_input_was_keyboard() || window.is_a11y_active()) {
        return;
    }
    cx.default_global::<Came>().by.insert(own, focus.clone());
    let seen = window.sight();
    if seen.contains(&bounds.origin) && seen.contains(&bounds.bottom_right()) {
        return;
    }
    if let Some(hooks) = cx.try_global::<Hooks>().copied() {
        window.defer(cx, move |_, cx| (hooks.into_view)(bounds, seen, cx));
    }
}
