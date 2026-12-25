//! The text fields of styles.css: `input` and `textarea`, on Kit's text editing.
use super::{
    Pass, TakesText, Touchable, code_leading, field_menu, icon, measure, name_of, part,
    ring::ring_around, told_disabled, touch,
};
use crate::{
    look::{HasLook, Tokens},
    motion::{EASE, fading, moving},
};
use gpui_kit::{
    AnyElement, App, Bounds, Div, Element, ElementId, Entity, Focusable, Font, FontWeight,
    GlobalElementId, InspectorElementId, InteractiveElement, IntoElement, LayoutId, ParentElement,
    Pixels, RenderOnce, Role, SharedString, Stateful, Styled, Window,
    base::input::{DiagnosticColors, Input, InputAccessibility, InputEditorStyle, InputState},
    div,
    prelude::*,
    px, red,
};
/// A field's box, whose edge answers the pointer and glows while `focused`: a field's own, or that
/// of a control with one in it. The glow, how much of it shows, goes around it (`glowing`).
pub fn field_box(
    id: &ElementId,
    focused: bool,
    invalid: bool,
    window: &mut Window,
    cx: &mut App,
) -> (Stateful<Div>, f32) {
    let look = cx.look();
    let touched = touch(id, window, cx);
    let border = match () {
        () if focused => look.accent_border,
        () if invalid => look.danger_border,
        () if touched.read(cx).hovered => look.border_hover,
        () => look.border_strong,
    };
    let border = fading(id, "border", border, window, cx);
    let share = if focused { 1. } else { 0. };
    let share = moving(id, "glow", share, look.duration_fast, EASE, window, cx);
    let whole = div()
        .id(id.clone())
        .touches(&touched)
        .relative()
        .border_1()
        .border_color(border)
        .rounded(look.radius_md)
        .bg(look.input_bg);
    (whole, share)
}

/// `child`, the field `id`, with `share` of the glow around it that a field in use has: `0 0 0 3px
/// var(--focus-glow)`, none of which shows through the field, as no shadow does in CSS.
pub fn glowing(id: &ElementId, child: impl IntoElement, share: f32, radius: Pixels) -> Glowing {
    Glowing {
        id: id.clone(),
        child: child.into_any_element(),
        share,
        radius,
    }
}

pub struct Glowing {
    id: ElementId,
    child: AnyElement,
    share: f32,
    radius: Pixels,
}

impl Element for Glowing {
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
        measure(|| name_of(&self.id), bounds, cx);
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
        if self.share > 0. {
            let color = cx.look().focus_glow.opacity(self.share);
            ring_around(bounds, self.radius, px(0.), px(3.), color, window);
        }
        self.child.paint(window, cx);
    }
}

/// The colors text is edited in.
pub(crate) fn colors(look: &Tokens) -> InputEditorStyle {
    InputEditorStyle {
        foreground: look.text,
        muted_foreground: look.text_faint,
        background: look.input_bg.opacity(0.),
        border: look.border,
        selection: look.selection,
        caret: look.text,
        // What Chromium draws beneath a word spelled wrong, whatever a page looks like.
        diagnostics: DiagnosticColors {
            error: red(),
            ..DiagnosticColors::default()
        },
        ..Default::default()
    }
}

/// How bold the text of a field is, by itself or within its label.
fn weight(labelled: bool) -> FontWeight {
    FontWeight(if labelled { 500. } else { 400. })
}

/// Whether a field has the keyboard, whose keys are then its own.
pub fn typing(window: &Window) -> bool {
    let within = window.context_stack();
    within.iter().any(|context| context.contains("Input"))
}

/// Text to edit in the look's colors and `size`.
pub fn editing(state: &Entity<InputState>, size: Pixels, cx: &mut App) -> Div {
    let look = cx.look();
    let menu = field_menu::opens(state);
    state.update(cx, |state, _| {
        state.set_editor_style(colors(&look));
        state.on_context_menu(menu);
    });
    let disabled = state.read(cx).presentation().is_disabled();
    div()
        .takes_text(state)
        .flex_1()
        .min_w(px(0.))
        .text_size(size)
        .text_color(look.text)
        .child(told_disabled(disabled, Input::new(state)))
}

#[derive(IntoElement)]
pub struct Field {
    id: ElementId,
    label: SharedString,
    state: Entity<InputState>,
    invalid: bool,
    disabled: Option<bool>,
    before: Option<AnyElement>,
    clears: bool,
    slim: Option<Pixels>,
    labelled: bool,
}

/// A single line to type in, named `label` for assistive technology.
pub fn field(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    state: &Entity<InputState>,
) -> Field {
    Field {
        id: id.into(),
        label: label.into(),
        state: state.clone(),
        invalid: false,
        disabled: None,
        before: None,
        clears: false,
        slim: None,
        labelled: false,
    }
}

impl Field {
    /// Less high, with text of `size`, beside smaller controls.
    pub fn slim(mut self, size: Pixels) -> Self {
        self.slim = Some(size);
        self
    }
}

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let size = self.slim.unwrap_or(look.text_base);
        let disabled = self.disabled == Some(true);
        let focus = self.state.focus_handle(cx).tab_stop(!disabled);
        let focused = focus.is_focused(window) && !disabled;
        let label = self.label;
        self.state.update(cx, |state, cx| {
            let read = InputAccessibility::new(Some(Role::TextInput));
            state.set_accessibility(read.with_label(Some(label)));
            if self.disabled.is_some() {
                state.set_readonly(disabled, cx);
            }
        });
        let clears = self.clears && !disabled && !self.state.read(cx).value().is_empty();
        let clear = clears.then(|| {
            let id = part(&self.id, "clear");
            let over = touch(&id, window, cx);
            let shows = focused || touch(&self.id, window, cx).read(cx).hovered;
            let color = match over.read(cx).hovered {
                true => look.text,
                false => look.text_muted,
            };
            let (state, focus) = (self.state.clone(), focus.clone());
            div()
                .id(id)
                .touches(&over)
                .role(Role::Button)
                .aria_label("Clear")
                .flex_none()
                .cursor_pointer()
                .opacity(if shows { 1. } else { 0. })
                .child(icon("x", 14.).color(color))
                .on_click(move |_, window, cx| {
                    state.update(cx, |state, cx| state.set_value("", window, cx));
                    focus.focus(window, cx);
                    cx.stop_propagation();
                })
        });
        let (whole, glow) = field_box(&self.id, focused, self.invalid, window, cx);
        let whole = whole
            .takes_text(&self.state)
            .flex()
            .items_center()
            .gap(px(8.))
            .w_full()
            .min_w(px(0.))
            .map(|this| match self.slim {
                Some(_) => this.px(px(9.)).py(px(5.)),
                None => this.px(px(11.)).py(px(8.)),
            })
            .line_height(code_leading(size, 1.45, look.scale))
            .font_weight(weight(self.labelled))
            .map(|this| match disabled {
                true => this,
                false => this
                    .cursor_text()
                    .on_click(move |_, window, cx| focus.focus(window, cx)),
            })
            .children(self.before)
            .child(told_disabled(disabled, editing(&self.state, size, cx)))
            .children(clear)
            // Nothing in it answers the pointer then.
            .when(disabled, |this| {
                this.relative()
                    .child(div().absolute().inset_0().block_mouse_except_scroll())
            });
        glowing(&self.id, whole, glow, look.radius_md)
    }
}

/// How much further than there is room a line of Kit's may go: Kit counts the space that ends one,
/// which a browser lets hang over.
pub fn hanging(font: &Font, size: Pixels, window: &Window) -> Pixels {
    let system = window.text_system();
    let space = system.advance(system.resolve_font(font), size, ' ');
    space.map_or(px(0.), |space| space.width)
}
