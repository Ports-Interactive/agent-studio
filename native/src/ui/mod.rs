//! Agent Studio's own controls (docs/DESIGN-SYSTEM.md), drawn with the look's tokens on GPUI Kit's
//! unstyled ones, which bring the keyboard, focus and what assistive technology reads. Each looks
//! and moves as the 1.x component or class it names does; native/pictures sets the two side by
//! side.
mod browser_box;
mod button;
mod choice_slider;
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
mod isolated;
mod kept;
mod layer;
mod marks;
mod menu;
mod model_mark;
mod picker;
mod popover;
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
pub use button::{Button, DISABLED};
pub use choice_slider::slider_width;
pub use code_lines::{
    Code, Line, Lines, Numbers, Set, code_leading, code_lines, longest, syntax_color,
};
pub use color_picker::color_body;
pub use dialog::dialog;
pub(crate) use dialog::{Standing, stands_with};
pub use edited::{TakesText, drop_text, told_disabled};
pub use fade::faded;
pub(crate) use field::colors as editor_colors;
pub use field::{field, hanging, typing};
pub use field_menu::opens as field_menu;
use gpui_kit::{
    AnyElement, App, Bounds, BoxShadow, Div, Element, ElementId, FontWeight, Global,
    GlobalElementId, InspectorElementId, IntoElement, LayoutId, Pixels, SharedString, Styled, Text,
    Window, div, px, relative,
};
pub use held::{Held, part};
pub use hint::{Hinted, hint_view};
pub use icon::{Icon, icon};
pub use isolated::isolated;
#[cfg(any(test, feature = "checks"))]
pub use kept::drawn;
pub use kept::{counts_on_the_model, draws, kept, kept_but_for, made_of, sliding_but_for};
pub use layer::{layered, opaque};
pub use marks::{account_color, account_mark, glyph_font, provider_color, provider_glyph, spinner};
pub use menu::{Item, Menu, asks_menu, menu, pointed};
pub use model_mark::{MarkShape, ModelMark, model_mark};
pub use picker::{Choice, Picker, picker};
pub use popover::{Room, popover, popover_surface};
pub use ring::{ringed, shows_focus};
pub use rows::{Rows, rows};
pub use scroll::{
    ScrollBox, Scrolls, ScrollsBy, scroll_area, scroll_box, scroll_column, scroll_list, scrolls,
    show_within,
};
pub(crate) use scroll::{bring_into_view, of_text as scrolls_text};
pub use slider::value_slider;
pub use spoken::{spoken, spoken_state};
use std::collections::BTreeMap;
pub use suggestions::Offered;
pub use title_bar::{Drags, MACOS_BUTTONS};
pub use touch::{Touch, Touchable, Touching, at_scale, scaled, touch};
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

    /// Text of `size` in lines `times` as high, cut as a browser cuts them (`code_leading`).
    fn lined(self, size: Pixels, times: f32, look: &Tokens) -> Self {
        self.text_size(size)
            .line_height(code_leading(size, times, look.scale))
    }

    /// Letters `em` further apart, or closer together below zero.
    fn letter_spacing(self, em: f32, look: &Tokens) -> Self {
        self.font_features(look.interface.spaced(em))
    }

    fn weight(self, weight: f32) -> Self {
        self.font_weight(FontWeight(weight))
    }

    /// Lines `times` as high as their text.
    fn leading(self, times: f32) -> Self {
        self.line_height(relative(times))
    }

    /// Text in one line, cut short with an ellipsis where it has no room.
    fn one_line(self) -> Self {
        self.min_w(px(0.))
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
    }
}

impl<E: Styled + Sized> TextStyles for E {}

/// What `inset` shadows draw in a box with a border of a pixel: CSS has them start inside the
/// border, where GPUI has them start beneath it. The box must be placed relatively.
pub fn shine(shadows: &[BoxShadow], radius: Pixels) -> Option<Div> {
    (!shadows.is_empty()).then(|| {
        div()
            .absolute()
            .inset_0()
            .rounded((radius - px(1.)).max(px(0.)))
            .shadow(shadows.to_vec())
    })
}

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
        self.child.paint(window, cx);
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
    picker::bind_keys(cx);
    crate::kit::init(cx);
}
