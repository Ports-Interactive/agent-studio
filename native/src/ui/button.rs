//! The buttons of styles.css: `.primary`, `.secondary`, `.danger`, `.text-button` and
//! `.icon-button`.
use super::{Held, Hinted, Icon, TextStyles, Touchable, faded, ringed, scaled, shine};
use crate::{
    look::HasLook,
    motion::{EASE, fading, moving},
};
use gpui_kit::{
    App, ClickEvent, ElementId, FocusHandle, Hsla, IntoElement, ParentElement, Pixels, RenderOnce,
    SharedString, Styled, Window, base, div, prelude::*, px,
};
use std::rc::Rc;

/// How much of a button shows while it cannot be used.
pub const DISABLED: f32 = 0.45;

/// What a button is for, which decides how it looks.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Kind {
    /// The page's main action, filled with the accent.
    Primary,
    #[default]
    Secondary,
    /// Confirmed destruction, filled with red.
    Danger,
    /// An action within text.
    Text,
    /// An icon alone in a square.
    Icon,
}

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    kind: Kind,
    label: Option<SharedString>,
    name: Option<SharedString>,
    icon: Option<Icon>,
    trailing: Option<Icon>,
    disabled: bool,
    on: bool,
    side: Option<Pixels>,
    focus: Option<FocusHandle>,
    on_click: Option<OnClick>,
    inherits: Option<Hsla>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            kind: Kind::default(),
            label: Some(label.into()),
            name: None,
            icon: None,
            trailing: None,
            disabled: false,
            on: false,
            side: None,
            focus: None,
            on_click: None,
            inherits: None,
        }
    }

    /// An icon in a square, whose `name` its hover text and assistive technology say.
    pub fn icon(id: impl Into<ElementId>, icon: Icon, name: impl Into<SharedString>) -> Self {
        Self {
            kind: Kind::Icon,
            label: None,
            name: Some(name.into()),
            icon: Some(icon),
            ..Self::new(id, "")
        }
    }

    pub fn kind(mut self, kind: Kind) -> Self {
        self.kind = kind;
        self
    }

    /// Takes the color of the text it stands in, underlined, as in a banner.
    pub fn inherits(mut self, color: Hsla) -> Self {
        self.inherits = Some(color);
        self
    }

    /// Stands before the label.
    pub fn leading(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Stands after the label.
    pub fn trailing(mut self, icon: Icon) -> Self {
        self.trailing = Some(icon);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Whether what it opens or turns on is so now, which it shows and says.
    pub fn pressed(mut self, on: bool) -> Self {
        self.on = on;
        self
    }

    /// The side of an icon button's square, `--control-md` unless told otherwise.
    pub fn side(mut self, side: Pixels) -> Self {
        self.side = Some(side);
        self
    }

    pub fn track_focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    pub fn on_click(
        mut self,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(on_click));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let held = Held::new(self.id, self.focus.as_ref(), !self.disabled, window, cx);
        let (id, hovered, pressed) = (held.id.clone(), held.hovered(), held.pressed());

        let clear = gpui_kit::transparent_black();
        let (background, border, color) = match self.kind {
            Kind::Primary if hovered => (look.accent_hover, look.accent_hover, look.accent_fg),
            Kind::Primary => (look.accent, look.accent, look.accent_fg),
            Kind::Secondary if hovered => (look.surface_3, look.border_hover, look.text),
            Kind::Secondary => (look.surface_2, look.border_strong, look.text),
            Kind::Danger if hovered => {
                let solid = look.danger_solid_hover;
                (solid, solid, look.on_solid)
            }
            Kind::Danger => (look.danger_solid, look.danger_solid, look.on_solid),
            Kind::Text if self.inherits.is_some() => {
                (clear, clear, self.inherits.unwrap_or_default())
            }
            Kind::Text if hovered => (clear, clear, look.accent_hover),
            Kind::Text => (clear, clear, look.accent_text),
            Kind::Icon if self.on => (look.selected, clear, look.text),
            Kind::Icon if pressed => (look.active, clear, look.text),
            Kind::Icon if hovered => (look.hover, clear, look.text),
            Kind::Icon => (clear, clear, look.text_muted),
        };
        let background = fading(&id, "background", background, window, cx);
        let border = fading(&id, "border", border, window, cx);
        let color = fading(&id, "color", color, window, cx);
        let filled = matches!(self.kind, Kind::Primary | Kind::Secondary | Kind::Danger);
        let radius = match self.kind {
            Kind::Text => look.radius_xs,
            _ => look.radius_md,
        };
        let shine_of = match self.kind {
            Kind::Primary => look.shine.clone(),
            _ => Vec::new(),
        };

        let button = base::Button::new(id.clone())
            .track_focus(&held.focus)
            .disabled(self.disabled)
            .touches(&held.touch)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .relative()
            .rounded(radius)
            .bg(background)
            .text_color(color)
            .when(!self.disabled, |button| button.cursor_pointer())
            .when(self.disabled, |button| button.cursor_not_allowed())
            .when(filled, |button| {
                button
                    .min_h(look.control_md)
                    .px(px(13.))
                    .py(px(6.))
                    .border_1()
                    .border_color(border)
                    .gap(px(7.))
                    .text_size(look.text_base)
                    .weight(500.)
                    .leading(1.3)
                    .whitespace_nowrap()
            })
            .when(self.kind == Kind::Text, |button| {
                let button = button.sized(look.text_sm, &look);
                let button = match self.inherits {
                    // In a banner its lines are as high as the banner's.
                    Some(_) => button.leading(look.leading_snug),
                    None => button,
                };
                button.px(px(2.)).py(px(3.)).gap(px(5.)).weight(500.)
            })
            .when(self.kind == Kind::Icon, |button| {
                button.size(self.side.unwrap_or(look.control_md))
            })
            .when_some(self.name.clone(), |button, name| button.hint(name))
            .when_some(self.name.or(self.label.clone()), |button, name| {
                button.accessibility_label(name)
            })
            .when_some(self.on_click, |button, on_click| {
                button.on_click(move |event, window, cx| on_click(event, window, cx))
            })
            .children(shine(&shine_of, radius))
            .children(self.icon.map(|icon| icon.color(color)))
            .children(self.label.map(|label| {
                let label = div().child(label);
                if self.inherits.is_some() {
                    label.underline()
                } else {
                    label
                }
            }))
            .children(self.trailing.map(|icon| icon.color(color)));
        let gives = match self.kind {
            Kind::Icon => 0.93,
            Kind::Text => 1.0,
            _ => 0.97,
        };
        let opacity = if self.disabled { DISABLED } else { 1.0 };
        let opacity = moving(
            &id,
            "opacity",
            opacity,
            look.duration_fast,
            EASE,
            window,
            cx,
        );
        let button = faded(ringed(button, &held, radius), opacity);
        scaled(&id, if pressed { gives } else { 1.0 }, button, window, cx)
    }
}
