//! The text fields of styles.css: `input` and `textarea`, on Kit's text editing.
use super::{
    Pass, TakesText, Touchable, code_leading, cut, field_menu, icon, measure, name_of, opaque,
    part, ring::ring_around, scroll, spelling, told_disabled, touch,
};
use crate::{
    look::{HasLook, Tokens},
    motion::{EASE, fading, moving},
};
use gpui_kit::{
    AnyElement, App, Bounds, CursorStyle, Div, Edges, Element, ElementId, Entity, Focusable, Font,
    FontWeight, GlobalElementId, HitboxBehavior, Hsla, InspectorElementId, InteractiveElement,
    IntoElement, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, PathBuilder, Pixels, RenderOnce, Role, SharedString, Stateful, Styled, Window,
    base::{
        ScrollbarHandle,
        input::{
            DiagnosticColors, EditorScrollbarContext, EditorScrollbarRenderer, IndentInline, Input,
            InputAccessibility, InputEditorStyle, InputState, OutdentInline, Textarea,
            TextareaState,
        },
    },
    canvas, div, point,
    prelude::*,
    px, red,
};
use std::rc::Rc;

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
pub(super) fn colors(look: &Tokens) -> InputEditorStyle {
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

/// The same in `color`, whose text ends in an ellipsis where it has no room, until it is edited
/// (`text-overflow`).
pub fn editing_cut(
    state: &Entity<InputState>,
    size: Pixels,
    color: Hsla,
    window: &Window,
    cx: &mut App,
) -> Div {
    let field = editing(state, size, cx);
    if state.focus_handle(cx).is_focused(window) {
        return field.text_color(color);
    }
    let text = cut(state.read(cx).value());
    let shown = div().absolute().inset_0().text_color(color).child(text);
    // Kit shows as much of its own as there is room for.
    field.relative().text_color(color.opacity(0.)).child(shown)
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
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    /// Keeps the text it holds and takes none, as while what it says is being saved.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = Some(disabled);
        self
    }

    /// Stands within its label, as a form's fields do, and takes the weight of its text.
    pub fn labelled(mut self) -> Self {
        self.labelled = true;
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

    /// Lets a press clear what is searched for, while the field is in use, as browsers do in theirs.
    pub fn clears(mut self) -> Self {
        self.clears = true;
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

#[derive(IntoElement)]
pub struct TextArea {
    id: ElementId,
    label: SharedString,
    state: Entity<TextareaState>,
    rows: usize,
    least: Pixels,
    invalid: bool,
    size: Option<Pixels>,
    leading: Option<f32>,
    fixed: bool,
    labelled: bool,
    code: bool,
    spelled: bool,
    placeholder: Option<SharedString>,
    most: Option<Pixels>,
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
        least: px(0.),
        invalid: false,
        size: None,
        leading: None,
        fixed: false,
        labelled: false,
        code: false,
        spelled: false,
        placeholder: None,
        most: None,
    }
}

impl TextArea {
    /// Stands within its label, as a form's fields do, and takes the weight of its text.
    pub fn labelled(mut self) -> Self {
        self.labelled = true;
        self
    }

    /// Its text's size, `--text-base` unless told otherwise. Its font is that of what holds it.
    pub fn size(mut self, size: Pixels) -> Self {
        self.size = Some(size);
        self
    }

    /// How high its lines are, a multiple of their text's size.
    pub fn leading(mut self, leading: f32) -> Self {
        self.leading = Some(leading);
        self
    }

    /// Keeps its height: it has no corner to stretch it by.
    pub fn fixed(mut self) -> Self {
        self.fixed = true;
        self
    }

    /// What it says while nothing is in it, on as many lines as that takes: Kit's own keeps to one.
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// Holds code, in its font and smaller.
    pub fn code(mut self) -> Self {
        self.code = true;
        self
    }

    /// Holds what the user writes in a language of theirs, whose spelling is checked.
    pub fn spelled(mut self) -> Self {
        self.spelled = true;
        self
    }

    /// How high it is at least, and how high the user makes it at most.
    pub fn between(mut self, least: Pixels, most: Pixels) -> Self {
        (self.least, self.most) = (least, Some(most));
        self
    }

    /// How many lines it shows until the user makes it another height.
    pub fn rows(mut self, rows: usize) -> Self {
        self.rows = rows;
        self
    }

    /// Is never lower than this.
    pub fn least(mut self, least: Pixels) -> Self {
        self.least = least;
        self
    }

    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }
}

/// What scrolls the text area `id`, which has a corner where it `stretches`, and whether it had more
/// lines than fit as it was laid out last.
fn scrolling(
    id: &ElementId,
    stretches: bool,
    window: &mut Window,
    cx: &mut App,
) -> (EditorScrollbarRenderer, bool) {
    let scrolls = scroll::of_text(id, stretches, window, cx);
    let kept = window.use_keyed_state((id.clone(), "overflows"), cx, |_, _| false);
    let overflows = *kept.read(cx);
    let tells = Rc::new(
        move |text: EditorScrollbarContext, window: &mut Window, cx: &mut App| {
            let now = text.content_size().height > text.viewport_bounds().size.height + px(0.5);
            if now != overflows {
                let kept = kept.clone();
                window.defer(cx, move |_, cx| {
                    kept.update(cx, |kept, cx| {
                        *kept = now;
                        cx.notify();
                    });
                });
            }
            scrolls(text, window, cx)
        },
    );
    (tells, overflows)
}

/// How much further than there is room a line of Kit's may go: Kit counts the space that ends one,
/// which a browser lets hang over.
pub fn hanging(font: &Font, size: Pixels, window: &Window) -> Pixels {
    let system = window.text_system();
    let space = system.advance(system.resolve_font(font), size, ' ');
    space.map_or(px(0.), |space| space.width)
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
        let (scrolls, overflows) = scrolling(&self.id, !self.fixed, window, cx);
        let (label, menu) = (self.label, field_menu::opens(&self.state));
        if self.spelled {
            spelling::checked(&self.state, cx);
        }
        let weighs = weight(self.labelled);
        let (size, font) = match self.code {
            true => (look.text_sm, look.code.font(weighs)),
            false => (look.text_base, look.interface.font(weighs)),
        };
        let size = self.size.unwrap_or(size);
        let hangs = hanging(&font, size, window);
        // Kit leaves as much beside its lines as a scrollbar takes, which only stands there once there
        // are more than fit.
        let (within, beside) = match overflows {
            true => (px(11.) - hangs, px(0.)),
            false => (px(0.), px(1.) - hangs),
        };
        self.state.update(cx, |state, _| {
            let read = InputAccessibility::new(Some(Role::MultilineTextInput));
            state.set_accessibility(read.with_label(Some(label)));
            state.on_context_menu(menu);
            state.set_editor_style(colors(&look));
            state.set_editor_paddings(Edges {
                top: px(8.),
                right: within,
                bottom: px(8.),
                left: px(11.),
            });
            state.set_scrollbar_renderer(Some(scrolls));
        });
        let stretch =
            window.use_keyed_state((self.id.clone(), "stretch"), cx, |_, _| Stretch::default());
        // The lines, its padding and its border, which is as many whole pixels of the display.
        let leading = self.leading.unwrap_or(look.leading_normal);
        let line = code_leading(size, leading, look.scale);
        let around = px(16. + 2. * look.scale.floor().max(1.) / look.scale);
        let height = line * self.rows as f32 + around;
        let height = stretch.read(cx).height.unwrap_or(height);
        let height = height
            .min(self.most.unwrap_or(px(f32::MAX)))
            .max(self.least);
        let empty = self.state.read(cx).value().is_empty();
        let placeholder = self.placeholder.filter(|_| empty).map(|placeholder| {
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .px(px(11.))
                .py(px(8.))
                .text_color(look.text_faint)
                .child(placeholder)
        });
        let disabled = self.state.read(cx).presentation().is_disabled();
        let text = div()
            .size_full()
            .pr(beside)
            .child(told_disabled(disabled, Textarea::new(&self.state)));
        // What scrolls on a ground of its own that nothing shows through is a layer, and an opaque one.
        let text = match overflows && look.input_bg.a >= 1. {
            true => opaque(text).into_any_element(),
            false => text.into_any_element(),
        };
        let (whole, glow) = field_box(&self.id, focus.is_focused(window), self.invalid, window, cx);
        let whole = whole
            .takes_text(&self.state)
            .w_full()
            .min_w(px(0.))
            .h(height)
            .when(self.code, |this| this.font_family(look.code.family.clone()))
            .text_size(size)
            .text_color(look.text)
            .line_height(line)
            .font_weight(weighs)
            // Tab goes on to what follows, as in a page, and does not indent.
            .capture_action(|_: &IndentInline, window, cx| {
                cx.stop_propagation();
                window.focus_next(cx);
            })
            .capture_action(|_: &OutdentInline, window, cx| {
                cx.stop_propagation();
                window.focus_prev(cx);
            })
            .children(placeholder)
            .child(text)
            .children(
                (!self.fixed).then(|| corner(&stretch, height, (line + around).max(self.least))),
            );
        glowing(&self.id, whole, glow, look.radius_md)
    }
}

/// How wide Windows's own scrollbars are, which the corner of a text area goes by.
const SCROLLBAR: f32 = 17.;

/// The corner a text area is stretched by, as Chromium draws it: two lines across it, light over
/// dark, so that they show on any background.
fn corner(stretch: &Entity<Stretch>, height: Pixels, least: Pixels) -> impl IntoElement + use<> {
    let stretch = stretch.clone();
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::BlockMouse),
        move |bounds, hitbox, window, _| {
            window.set_cursor_style(CursorStyle::ResizeUpDown, &hitbox);
            let scale = window.scale_factor();
            // In whole pixels of the display, across a corner as wide as the system's scrollbars.
            let pixels = |count: f32| px(count / scale);
            let wide = scale.ceil();
            let end = bounds.bottom_right() - point(pixels(1.), pixels(1.));
            for (color, nearer) in [
                (gpui_kit::black().opacity(0.6), 0.),
                (gpui_kit::white().opacity(0.6), wide),
            ] {
                for share in [0.5, 0.25] {
                    let far = pixels((SCROLLBAR * scale * share).ceil() - nearer);
                    let mut path = PathBuilder::stroke(pixels(wide));
                    path.move_to(end - point(pixels(wide), far));
                    path.line_to(end - point(far, pixels(wide)));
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
