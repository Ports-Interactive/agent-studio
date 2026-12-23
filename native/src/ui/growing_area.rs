//! Text that grows with what is written in it, as the composer's does (`.composer textarea`): some
//! lines at rest, more as they are written up to a height, and then it scrolls. It has no box of its
//! own.
use super::{
    TakesText, code_leading,
    field::{colors, hanging},
    field_menu, scroll, spelling, told_disabled,
};
use crate::look::HasLook;
use gpui_kit::{
    App, Edges, ElementId, Entity, Font, IntoElement, ParentElement, Pixels, RenderOnce, Role,
    SharedString, Styled, Window,
    base::input::{InputAccessibility, Textarea, TextareaState},
    div,
    prelude::*,
    px,
};

/// How much of its width text never uses, beside what stands there in a browser: Kit keeps it for a
/// scrollbar whether or not one shows.
const KEPT: f32 = 10.;
/// What a page's text area leaves beside its text.
const BESIDE: f32 = 6.;

#[derive(IntoElement)]
pub struct GrowingArea {
    id: ElementId,
    label: SharedString,
    state: Entity<TextareaState>,
    least: usize,
    most: Pixels,
    font: Font,
    size: Pixels,
    leading: f32,
    expanded: Option<bool>,
}

/// The text `state`, named `label` for assistive technology, set in `font` at `size` with lines
/// `leading` times as high.
pub fn growing_area(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    state: &Entity<TextareaState>,
    font: Font,
    size: Pixels,
    leading: f32,
) -> GrowingArea {
    GrowingArea {
        id: id.into(),
        label: label.into(),
        state: state.clone(),
        least: 1,
        most: px(400.),
        font,
        size,
        leading,
        expanded: None,
    }
}

impl GrowingArea {
    /// How many lines it has at rest, and how high it gets.
    pub fn grows(mut self, least: usize, most: Pixels) -> Self {
        self.least = least;
        self.most = most;
        self
    }

    /// Whether the list it offers shows, for assistive technology.
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = Some(expanded);
        self
    }
}

impl RenderOnce for GrowingArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let line = code_leading(self.size, self.leading, look.scale);
        let above = px(2.);
        // Whole lines, of which there are at least those it has at rest.
        let fits = ((self.most - above) / line).floor().max(0.) as usize;
        let fits = fits.max(self.least);
        let held = (self.id.clone(), "lines");
        let kept = window.use_keyed_state(held, cx, |_, _| (0, 0));
        if *kept.read(cx) != (self.least, fits) {
            kept.update(cx, |kept, _| *kept = (self.least, fits));
            let state = self.state.clone();
            state.update(cx, |state, cx| state.set_auto_grow(self.least, fits, cx));
        }
        spelling::checked(&self.state, cx);
        let menu = field_menu::opens(&self.state);
        let lines = self.state.read(cx).display_map().wrap_row_count();
        let scrolls = lines > fits;
        let lines = lines.clamp(self.least, fits);
        let bars = scroll::of_text(&self.id, false, window, cx);
        let hangs = hanging(&self.font, self.size, window);
        self.state.update(cx, |state, _| {
            let read = InputAccessibility::new(Some(Role::MultilineTextInput));
            let read = read
                .with_label(Some(self.label))
                .with_expanded(self.expanded);
            state.set_accessibility(read);
            state.on_context_menu(menu);
            state.set_editor_style(colors(&look));
            state.set_editor_paddings(Edges {
                right: if scrolls { px(BESIDE) - hangs } else { px(0.) },
                ..Edges::default()
            });
            state.set_scrollbar_renderer(Some(bars));
        });
        let disabled = self.state.read(cx).presentation().is_disabled();
        div()
            .id(self.id)
            .takes_text(&self.state)
            .flex()
            .flex_col()
            .w_full()
            .min_w(px(0.))
            .pt(above)
            .font(self.font)
            .text_size(self.size)
            .line_height(line)
            .text_color(look.text)
            .cursor_text()
            .map(|this| match scrolls {
                true => this.h(self.most.max(line * self.least as f32 + above)),
                // As high as its lines, which Kit rounds up to the display's pixels, and as wide as a
                // page's text is, into the room kept for the scrollbar.
                false => this
                    .h(line * lines as f32 + above)
                    .pr(px(BESIDE - KEPT) - hangs),
            })
            .child(told_disabled(disabled, Textarea::new(&self.state)))
    }
}
