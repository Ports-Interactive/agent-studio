//! Agent Studio's own controls (docs/DESIGN-SYSTEM.md), drawn with the look's tokens on GPUI Kit's
//! unstyled ones, which bring the keyboard, focus and what assistive technology reads. Each looks
//! and moves as the 1.x component or class it names does; native/pictures sets the two side by
//! side.
mod brand;
mod button;
mod card;
mod checkbox;
mod choice_slider;
mod color_picker;
mod dialog;
mod disclosure;
mod fade;
mod field;
mod held;
mod hint;
mod icon;
mod marks;
mod menu;
mod picker;
mod popover;
mod ring;
mod scroll;
mod segmented;
mod slider;
mod stepper;
mod tabs;
#[cfg(test)]
mod tests;
mod title_bar;
mod touch;

pub use brand::{BrandMark, Wordmark, brand_mark};
pub use button::{Button, DISABLED, Kind};
pub use card::{Card, card, card_text, page};
pub use checkbox::{Checkbox, checkbox};
pub use choice_slider::{ChoiceSlider, choice_slider, slider_width};
pub use color_picker::{ColorPicker, color_picker};
pub use dialog::{Dialog, Width, dialog, dialog_actions};
pub use disclosure::{Disclosure, Heading, disclosure};
pub use fade::{Faded, faded};
pub use field::{Field, TextArea, editing, field, field_box, glowing, text_area};
pub use held::{Held, part};
pub use hint::Hinted;
pub use icon::{Icon, icon};
pub use marks::{
    account_dot, account_mark, connection_badge, error_banner, notice, provider_icon, spinner,
};
pub use menu::{Item, Menu, MenuView, menu};
pub use picker::{Choice, Picker, picker};
pub use popover::{Popover, Room, popover, popover_surface};
pub use ring::{Ringed, ringed, shows_focus};
pub use scroll::{ScrollBox, ScrollList, scroll_box, scroll_list};
pub use segmented::{Segment, Segmented, segmented};
pub use slider::{ValueSlider, value_slider};
pub use stepper::{Stepper, stepper, tidy};
pub use tabs::{TabStyle, Tabs, tabs};
pub use title_bar::{Drags, MACOS_BUTTONS, TITLE_BAR, TitleBar, title_bar};
pub use touch::{Touch, Touchable, scaled, touch};

use crate::look::{HasLook, Tokens};
use gpui_kit::{
    AnyElement, App, Bounds, BoxShadow, Div, Element, ElementId, FontWeight, Global,
    GlobalElementId, InspectorElementId, IntoElement, LayoutId, Pixels, SharedString, Styled,
    Window, div, px, relative,
};
use std::collections::BTreeMap;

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

/// Where the elements a picture names are, for native/pictures.
#[derive(Default)]
pub struct Measures(pub BTreeMap<SharedString, Bounds<Pixels>>);

impl Global for Measures {}

/// Notes where what `name` names is, while pictures are taken.
fn measure(name: impl FnOnce() -> String, bounds: Bounds<Pixels>, cx: &mut App) {
    if cx.has_global::<Measures>() {
        cx.global_mut::<Measures>().0.insert(name().into(), bounds);
    }
}

/// An id as a picture's scene names it: a part after what it is a part of.
fn name_of(id: &ElementId) -> String {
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
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

/// Sets up what the controls share, once, before a window opens: they are laid out as 1.x's page is.
pub fn init(cx: &mut App) {
    debug_assert!(cx.look().text_base > px(0.));
    gpui_kit::use_browser_layout();
    gpui_kit::base::init(cx);
}
