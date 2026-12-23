//! The buttons of styles.css: `.primary`, `.secondary`, `.danger`, `.text-button` and
//! `.icon-button`.
use super::{Held, Hinted, Icon, TextStyles, Touchable, faded, ringed, scaled, shine};
use crate::{
    look::HasLook,
    motion::{EASE, fading, moving},
};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, Hsla, IntoElement, ParentElement, Pixels,
    RenderOnce, SharedString, Styled, Window, base, div, prelude::*, px,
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
    /// One within text that takes something away: red, and underlined while it is pointed at.
    Removes,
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
    says: Option<SharedString>,
    hint: Option<SharedString>,
    icon: Option<Icon>,
    trailing: Option<Icon>,
    after: Option<AnyElement>,
    floats: bool,
    disabled: bool,
    on: bool,
    small: bool,
    expanded: Option<bool>,
    accent: bool,
    side: Option<Pixels>,
    gap: Option<Pixels>,
    slim: bool,
    tiny: bool,
    focus: Option<FocusHandle>,
    on_click: Option<OnClick>,
    inherits: Option<Hsla>,
    quiet: bool,
    inert: bool,
    compact: bool,
    wide: bool,
    colored: Option<Hsla>,
    rests: Option<Hsla>,
    lines: Option<f32>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            kind: Kind::default(),
            label: Some(label.into()),
            name: None,
            says: None,
            hint: None,
            icon: None,
            trailing: None,
            after: None,
            floats: false,
            disabled: false,
            on: false,
            small: false,
            expanded: None,
            accent: false,
            side: None,
            gap: None,
            slim: false,
            tiny: false,
            focus: None,
            on_click: None,
            inherits: None,
            quiet: false,
            inert: false,
            compact: false,
            wide: false,
            colored: None,
            rests: None,
            lines: None,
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

    /// What it says once the pointer rests on it: its name unless told.
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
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

    /// Is as quiet as what it stands beside until it is pointed at, for an action within text.
    pub fn quiet(mut self) -> Self {
        self.quiet = true;
        self
    }

    /// Answers nothing yet, and looks no different for it.
    pub fn inert(mut self, inert: bool) -> Self {
        self.inert = inert;
        self
    }

    /// What assistive technology reads in place of its label, where that alone does not tell what it
    /// acts on.
    pub fn says(mut self, name: impl Into<SharedString>) -> Self {
        self.says = Some(name.into());
        self
    }

    /// Says `why` once the pointer rests on it, such as what keeps it from being used.
    pub fn because(mut self, why: Option<impl Into<SharedString>>) -> Self {
        self.hint = why.map(Into::into).or(self.hint);
        self
    }

    /// Less high, with smaller text, beside what it is about.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    /// As wide as what holds it.
    pub fn wide(mut self) -> Self {
        self.wide = true;
        self
    }

    /// Draws an icon in `color` whatever the pointer does, as one that says what its press did.
    pub fn colored(mut self, color: Hsla) -> Self {
        self.colored = Some(color);
        self
    }

    /// Draws an icon in `color` until the pointer comes, as one that says something goes on.
    pub fn rests(mut self, color: Hsla) -> Self {
        self.rests = Some(color);
        self
    }

    /// Has lines `times` as high as its text, as the words an action stands among have them.
    pub fn lines(mut self, times: f32) -> Self {
        self.lines = Some(times);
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

    /// Stands after everything else in it, such as a count.
    pub fn after(mut self, after: impl IntoElement) -> Self {
        self.after = Some(after.into_any_element());
        self
    }

    /// Lies over something else, on the surface of what does.
    pub fn floats(mut self) -> Self {
        self.floats = true;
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

    /// Its label at the size of small print (`.small`).
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// Whether what it opens is open, which it says and does not show.
    pub fn expanded(mut self, open: bool) -> Self {
        self.expanded = Some(open);
        self
    }

    /// Wears the accent while it is on, as a toggle that stays on does.
    pub fn accent(mut self) -> Self {
        self.accent = true;
        self
    }

    /// The side of an icon button's square, `--control-md` unless told otherwise.
    pub fn side(mut self, side: Pixels) -> Self {
        self.side = Some(side);
        self
    }

    /// The room between its icon and its label, where that is another than its kind's.
    pub fn gap(mut self, gap: Pixels) -> Self {
        self.gap = Some(gap);
        self
    }

    /// Less high, beside a slim field.
    pub fn slim(mut self) -> Self {
        self.slim = true;
        self
    }

    /// Smaller still, with a label of small print, among what an entry of a history shows.
    pub fn tiny(mut self) -> Self {
        self.tiny = true;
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
        let usable = !self.disabled && !self.inert;
        let held = Held::new(self.id, self.focus.as_ref(), usable, window, cx);
        let (id, hovered, pressed) = (held.id.clone(), held.hovered(), held.pressed());

        let clear = gpui_kit::transparent_black();
        let (background, border, color) = match self.kind {
            Kind::Primary if hovered => (look.accent_hover, look.accent_hover, look.accent_fg),
            Kind::Primary => (look.accent, look.accent, look.accent_fg),
            Kind::Secondary if self.on && self.accent && hovered => (
                look.accent_soft_hover,
                look.accent_border,
                look.accent_hover,
            ),
            Kind::Secondary if self.on && self.accent => {
                (look.accent_soft, look.accent_border, look.accent_text)
            }
            Kind::Secondary if hovered => (look.surface_3, look.border_hover, look.text),
            Kind::Secondary if self.floats => (look.surface_overlay, look.border_strong, look.text),
            Kind::Secondary => (look.surface_2, look.border_strong, look.text),
            Kind::Danger if hovered => {
                let solid = look.danger_solid_hover;
                (solid, solid, look.on_solid)
            }
            Kind::Danger => (look.danger_solid, look.danger_solid, look.on_solid),
            Kind::Text if self.inherits.is_some() => {
                (clear, clear, self.inherits.unwrap_or_default())
            }
            Kind::Text if self.quiet && hovered => (clear, clear, look.text),
            Kind::Text if self.quiet => (clear, clear, look.text_muted),
            Kind::Text if hovered => (clear, clear, look.accent_hover),
            Kind::Text => (clear, clear, look.accent_text),
            Kind::Removes => (clear, clear, look.danger),
            Kind::Icon if self.on && self.accent && hovered => {
                (look.accent_soft_hover, clear, look.accent_hover)
            }
            Kind::Icon if self.on && self.accent => (look.accent_soft, clear, look.accent_text),
            Kind::Icon if self.on => (look.selected, clear, look.text),
            Kind::Icon if pressed => (look.active, clear, look.text),
            Kind::Icon if hovered => (look.hover, clear, look.text),
            Kind::Icon => (clear, clear, self.rests.unwrap_or(look.text_muted)),
        };
        let background = fading(&id, "background", background, window, cx);
        let border = fading(&id, "border", border, window, cx);
        let color = self.colored.unwrap_or(color);
        let color = fading(&id, "color", color, window, cx);
        let filled = matches!(self.kind, Kind::Primary | Kind::Secondary | Kind::Danger);
        let within_text = matches!(self.kind, Kind::Text | Kind::Removes);
        let underlined = self.inherits.is_some() || (self.kind == Kind::Removes && hovered);
        let radius = match self.kind {
            Kind::Text | Kind::Removes => look.radius_xs,
            _ => look.radius_md,
        };
        let shine_of = match self.kind {
            Kind::Primary => look.shine.clone(),
            _ => Vec::new(),
        };

        let button = base::Button::new(id.clone())
            .track_focus(&held.focus)
            .disabled(!usable)
            .touches(&held.touch)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .relative()
            .rounded(radius)
            .bg(background)
            .text_color(color)
            .when(self.floats, |button| button.shadow(look.shadow_sm.clone()))
            .when(usable, |button| button.cursor_pointer())
            .when(self.disabled, |button| button.cursor_not_allowed())
            .when(filled, |button| {
                let (high, beside, above) = match (self.compact, self.slim) {
                    _ if self.tiny => (px(26.), 8., 2.),
                    (true, _) => (px(30.), 11., 4.),
                    (_, true) => (px(28.), 12., 3.),
                    _ => (look.control_md, 13., 6.),
                };
                let button = button.min_h(high).px(px(beside)).py(px(above));
                let size = match (self.small || self.tiny, self.compact) {
                    (true, _) => look.text_xs,
                    (_, true) => look.text_sm,
                    _ => look.text_base,
                };
                button
                    .border_1()
                    .border_color(border)
                    .gap(self.gap.unwrap_or(px(if self.tiny { 5. } else { 7. })))
                    .text_size(size)
                    .weight(500.)
                    .leading(1.3)
                    .whitespace_nowrap()
            })
            .when(within_text, |button| {
                let button = button.sized(look.text_sm, &look);
                // In a banner its lines are as high as the banner's.
                let lines = self.lines.or(self.inherits.map(|_| look.leading_snug));
                let button = match lines {
                    Some(times) => button.lined(look.text_sm, times, &look),
                    None => button,
                };
                let gap = self.gap.unwrap_or(px(5.));
                button.px(px(2.)).py(px(3.)).gap(gap).weight(500.)
            })
            .when(self.wide, |button| button.w_full())
            .when(self.kind == Kind::Icon, |button| {
                button.size(self.side.unwrap_or(look.control_md))
            })
            .when_some(self.hint.or(self.name.clone()), |button, hint| {
                button.hint(hint)
            })
            .when_some(
                self.says.or(self.name).or(self.label.clone()),
                |button, name| button.accessibility_label(name),
            )
            .when_some(self.expanded, |button, open| button.aria_expanded(open))
            .when_some(self.on_click, |button, on_click| {
                button.on_click(move |event, window, cx| on_click(event, window, cx))
            })
            .children(shine(&shine_of, radius))
            .children(self.icon.map(|icon| icon.color(color)))
            .children(self.label.map(|label| {
                let label = div().child(label);
                if underlined { label.underline() } else { label }
            }))
            .children(self.trailing.map(|icon| icon.color(color)))
            .children(self.after);
        let gives = match self.kind {
            Kind::Icon => 0.93,
            Kind::Text | Kind::Removes => 1.0,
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
