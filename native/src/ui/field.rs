//! The text fields of styles.css: `input` and `textarea`, on Kit's text editing.
use super::{Pass, TextStyles, Touchable, measure, name_of, ring::ring_around, scroll, touch};
use crate::{
    look::{HasLook, Tokens},
    motion::{EASE, fading, moving},
};
use gpui_kit::{
    AnyElement, App, Bounds, CursorStyle, Div, Edges, Element, ElementId, Entity, Focusable,
    FontWeight, GlobalElementId, HitboxBehavior, InspectorElementId, InteractiveElement,
    IntoElement, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, PathBuilder, Pixels, RenderOnce, SharedString, Stateful, Styled, Window,
    base::input::{
        Input, InputAccessibility, InputEditorStyle, InputState, Textarea, TextareaState,
    },
    canvas, div, point,
    prelude::*,
    px,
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
fn colors(look: &Tokens) -> InputEditorStyle {
    InputEditorStyle {
        foreground: look.text,
        muted_foreground: look.text_faint,
        background: look.input_bg.opacity(0.),
        border: look.border,
        selection: look.selection,
        caret: look.text,
        ..Default::default()
    }
}

/// Text to edit in the look's colors and `size`.
pub fn editing(state: &Entity<InputState>, size: Pixels, cx: &mut App) -> Div {
    let look = cx.look();
    state.update(cx, |state, _| state.set_editor_style(colors(&look)));
    div()
        .flex_1()
        .min_w(px(0.))
        .text_size(size)
        .text_color(look.text)
        .child(Input::new(state))
}

#[derive(IntoElement)]
pub struct Field {
    id: ElementId,
    label: SharedString,
    state: Entity<InputState>,
    invalid: bool,
    disabled: bool,
    before: Option<AnyElement>,
    slim: Option<Pixels>,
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
        disabled: false,
        before: None,
        slim: None,
    }
}

impl Field {
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Less high, with text of `size`, beside smaller controls.
    pub fn slim(mut self, size: Pixels) -> Self {
        self.slim = Some(size);
        self
    }

    /// Stands before the text, such as a search field's icon.
    pub fn before(mut self, before: impl IntoElement) -> Self {
        self.before = Some(before.into_any_element());
        self
    }
}

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let focus = self.state.focus_handle(cx);
        let focused = focus.is_focused(window);
        let label = self.label;
        self.state.update(cx, |state, _| {
            state.set_accessibility(InputAccessibility::new(None).with_label(Some(label)));
        });
        let (whole, glow) = field_box(&self.id, focused, self.invalid, window, cx);
        let whole = whole
            .flex()
            .items_center()
            .gap(px(8.))
            .w_full()
            .min_w(px(0.))
            .map(|this| match self.slim {
                Some(_) => this.px(px(9.)).py(px(5.)),
                None => this.px(px(11.)).py(px(8.)),
            })
            .leading(1.45)
            .font_weight(FontWeight(400.))
            .cursor_text()
            .on_click(move |_, window, cx| focus.focus(window, cx))
            .children(self.before)
            .child(editing(
                &self.state,
                self.slim.unwrap_or(look.text_base),
                cx,
            ))
            .when(self.disabled, |this| this.opacity(0.5));
        glowing(&self.id, whole, glow, look.radius_md)
    }
}

#[derive(IntoElement)]
pub struct TextArea {
    id: ElementId,
    label: SharedString,
    state: Entity<TextareaState>,
    rows: usize,
    invalid: bool,
}

/// Several lines to type in, named `label` for assistive technology: `textarea`, which the user
/// makes higher or lower by its corner.
pub fn text_area(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    state: &Entity<TextareaState>,
) -> TextArea {
    TextArea {
        id: id.into(),
        label: label.into(),
        state: state.clone(),
        rows: 2,
        invalid: false,
    }
}

impl TextArea {
    /// How many lines it shows until the user makes it another height.
    pub fn rows(mut self, rows: usize) -> Self {
        self.rows = rows;
        self
    }

    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }
}

/// How high the user made it, and where they hold its corner: how high it was and where the
/// pointer was as they took it.
#[derive(Clone, Copy, Default)]
struct Stretch {
    height: Option<Pixels>,
    held: Option<(Pixels, Pixels)>,
}

impl RenderOnce for TextArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let focus = self.state.focus_handle(cx);
        let scrolls = scroll::of_text(&self.id, window, cx);
        let label = self.label;
        self.state.update(cx, |state, _| {
            state.set_accessibility(InputAccessibility::new(None).with_label(Some(label)));
            state.set_editor_style(colors(&look));
            state.set_editor_paddings(Edges {
                top: px(8.),
                right: px(11.),
                bottom: px(8.),
                left: px(11.),
            });
            state.set_scrollbar_renderer(Some(scrolls));
        });
        let stretch =
            window.use_keyed_state((self.id.clone(), "stretch"), cx, |_, _| Stretch::default());
        // The lines, its padding and its border, which is as many whole pixels of the display.
        let line = look.text_base * look.leading_normal;
        let around = px(16. + 2. * look.scale.floor().max(1.) / look.scale);
        let height = line * self.rows as f32 + around;
        let height = stretch.read(cx).height.unwrap_or(height);
        let (whole, glow) = field_box(&self.id, focus.is_focused(window), self.invalid, window, cx);
        let whole = whole
            .w_full()
            .min_w(px(0.))
            .h(height)
            .text_size(look.text_base)
            .text_color(look.text)
            .leading(look.leading_normal)
            .font_weight(FontWeight(400.))
            .child(div().size_full().child(Textarea::new(&self.state)))
            .child(corner(&stretch, height, line + around));
        glowing(&self.id, whole, glow, look.radius_md)
    }
}

/// The corner a text area is stretched by, as Chromium draws it: two lines across it, light over
/// dark, so that they show on any background.
fn corner(stretch: &Entity<Stretch>, height: Pixels, least: Pixels) -> impl IntoElement + use<> {
    let stretch = stretch.clone();
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::BlockMouse),
        move |bounds, hitbox, window, _| {
            window.set_cursor_style(CursorStyle::ResizeUpDown, &hitbox);
            for (color, aside) in [
                (gpui_kit::black().opacity(0.55), -0.67),
                (gpui_kit::white().opacity(0.6), 0.),
            ] {
                for length in [8., 4.] {
                    let end = bounds.bottom_right() - point(px(1.4), px(1.9));
                    let mut path = PathBuilder::stroke(px(1.));
                    path.move_to(end + point(px(aside - length), px(0.)));
                    path.line_to(end + point(px(aside), px(-length)));
                    if let Ok(path) = path.build() {
                        window.paint_path(path, color);
                    }
                }
            }
            let held = stretch.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase.bubble() && event.button == MouseButton::Left && hitbox.is_hovered(window)
                {
                    window.prevent_default();
                    cx.stop_propagation();
                    held.update(cx, |stretch, _| {
                        stretch.held = Some((height, event.position.y));
                    });
                }
            });
            let moved = stretch.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase.bubble()
                    && let Some((from, at)) = moved.read(cx).held
                {
                    moved.update(cx, |stretch, cx| {
                        stretch.height = Some((from + event.position.y - at).max(least));
                        cx.notify();
                    });
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| {
                if stretch.read(cx).held.is_some() {
                    stretch.update(cx, |stretch, _| stretch.held = None);
                }
            });
        },
    )
    .absolute()
    .right_0()
    .bottom_0()
    .size(px(11.))
}
