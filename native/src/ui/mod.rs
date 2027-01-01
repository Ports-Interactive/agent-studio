//! Agent Studio's own controls (docs/standards/design-system.md), drawn with the look's tokens on
//! GPUI Kit's unstyled ones, which bring the keyboard, focus and what assistive technology reads.
//! Each looks and moves as the 1.x component or class it names does; native/pictures sets the two
//! side by side.
mod browser_box;
mod choice;
mod code_lines;
mod color_picker;
mod dialog;
mod edited;
mod fade;
mod field;
mod field_menu;
mod held;
mod hint;
mod icon;
mod kept;
mod layer;
mod marks;
mod menu;
mod model_mark;
mod ring;
mod rows;
mod scroll;
mod slider;
pub mod spelling;
mod spoken;
mod suggestions;
#[cfg(test)]
mod tests;
mod title_bar;
mod touch;
mod tracks;

use crate::look::{HasLook, Tokens};
pub use crate::text::selectable;
pub use browser_box::{BrowserBox, browser_gray};
pub use choice::Choice;
pub use code_lines::{
    Code, Line, Lines, Numbers, Set, code_leading, code_lines, longest, syntax_color,
};
pub use color_picker::color_body;
pub use dialog::is_covered;
pub(crate) use dialog::{Standing, stands_with};
pub use edited::{TakesText, drop_text, told_disabled};
pub use fade::faded;
pub(crate) use field::colors as editor_colors;
pub use field::{field, hanging, typing};
pub use field_menu::{
    ends_with as field_menu_ends_with, is_open_at as has_its_menu, opens as field_menu,
};
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, FontWeight, Global, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Pixels, SharedString, Styled, Text, Window, px,
    relative,
};
pub use held::{Held, part};
pub use hint::{Hinted, hint_view};
pub use icon::icon;
#[cfg(any(test, feature = "checks"))]
pub use kept::drawn;
pub use kept::{
    counted_on, counts_on_the_model, draws, kept, kept_but_for, kept_in, made_of, sliding_but_for,
    sliding_in, sliding_up_to,
};
pub use layer::layered;
pub use marks::{account_color, glyph_font, provider_glyph};
#[cfg(test)]
pub use menu::LIES_OVER;
pub use menu::{Item, Menu, asks_menu, menu, pointed};
pub use model_mark::ModelMark;
pub use ring::{ringed, shows_focus};
pub use rows::{Rows, rows};
#[cfg(test)]
pub use scroll::SCROLLS;
pub use scroll::{
    Mover, ScrollBox, Scrolls, ScrollsBy, scroll_area, scroll_box, scroll_column, scroll_list,
    scrolls, show_within,
};
pub(crate) use scroll::{bring_into_view, has_the_keyboard, of_text as scrolls_text};
pub use slider::value_slider;
pub use spoken::spoken;
use std::collections::BTreeMap;
pub use suggestions::Offered;
pub use title_bar::Drags;
pub use touch::{Touch, Touchable, Touching, touch};
pub use tracks::container_width_of;

/// Text as the sheet sets it.
pub trait TextStyles: Styled + Sized {
    /// Interface text, which everything in a window starts from: 14px in the look's font, lines
    /// as high as the font asks for.
    fn interface_text(self, look: &Tokens) -> Self {
        self.font(look.interface.font(FontWeight(400.)))
            .sized(look.text_md, look)
            .text_color(look.text)
    }

    /// Text of `size` whose lines are as high as its font asks for, CSS's `normal`.
    fn sized(self, size: Pixels, look: &Tokens) -> Self {
        self.text_size(size).line_height(look.line(size))
    }

    /// Lines `times` as high as their text.
    fn leading(self, times: f32) -> Self {
        self.line_height(relative(times))
    }
}

impl<E: Styled + Sized> TextStyles for E {}

/// Text that assistive technology reads too, as it reads all of a page's. GPUI tells it only of
/// text with an id, which here is what it says: a control says its own words by its label instead.
pub fn aloud(text: impl Into<SharedString>) -> Text {
    let text = text.into();
    Text::new(ElementId::Name(text.clone()), text)
}

/// Where the elements a picture names are, for native/pictures.
#[derive(Default)]
pub struct Measures(pub BTreeMap<SharedString, Bounds<Pixels>>);

impl Global for Measures {}

/// Notes where what `name` names is, while pictures are taken.
pub(crate) fn measure(name: impl FnOnce() -> String, bounds: Bounds<Pixels>, cx: &mut App) {
    if cx.has_global::<Measures>() {
        cx.global_mut::<Measures>().0.insert(name().into(), bounds);
    }
}

/// An id as a picture's scene names it: a part after what it is a part of.
pub(crate) fn name_of(id: &ElementId) -> String {
    match id {
        ElementId::NamedChild(whole, part) => format!("{}/{part}", name_of(whole)),
        id => id.to_string(),
    }
}

/// Where an element that only passes its child through was made: it has nothing to show there.
pub(crate) type Pass = Option<&'static std::panic::Location<'static>>;

/// `child` as it is, whose place a picture measures under `name` (native/pictures).
pub fn measured(name: impl Into<SharedString>, child: impl IntoElement) -> Measured {
    Measured {
        name: name.into(),
        child: child.into_any_element(),
    }
}

pub struct Measured {
    name: SharedString,
    child: AnyElement,
}

impl Element for Measured {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Pass {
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
    ) {
        measure(|| self.name.to_string(), bounds, cx);
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // Of a frame that kept it as it was drawn before too (testing.rs).
        #[cfg(any(test, feature = "pictures"))]
        window.record_debug_bounds(self.name.to_string(), bounds);
        #[cfg(not(any(test, feature = "pictures")))]
        let _ = bounds;
        #[cfg(test)]
        let is_noted = {
            use agent_studio_markup::rules::{Noted, begins};
            begins(&self.name, 0, Noted::Holds, &[], bounds, window)
        };
        self.child.paint(window, cx);
        #[cfg(test)]
        if is_noted {
            agent_studio_markup::rules::ends(bounds, window);
        }
    }
}

/// Sets up what the controls share, once, before a window opens: they are laid out as 1.x's page is.
pub fn init(cx: &mut App) {
    debug_assert!(cx.look().text_base > px(0.));
    gpui_kit::use_browser_layout();
    gpui_kit::base::init(cx);
    crate::text::init(cx);
    scroll::pan::init(cx);
    field_menu::init(cx);
    crate::kit::init(cx);
}
