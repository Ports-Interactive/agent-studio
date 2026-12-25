//! What is typed in: GPUI Kit's text editing, in the letters, the colors and the box its element has of
//! the sheets.
use super::{Child, El, around, el};
use crate::{
    look::HasLook,
    ui::{self, TakesText as _},
};
use gpui_kit::{
    App, Edges, Entity, Focusable as _, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _,
    Pixels, RenderOnce, Role, SharedString, Styled as _, Window,
    base::input::{Input, InputAccessibility, InputState, Textarea, TextareaState},
    canvas, div,
    prelude::FluentBuilder as _,
    px,
};

use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// One line to type in, called `label`.
pub fn field(state: &Entity<InputState>, label: impl Into<SharedString>) -> El {
    let focuses = state.clone();
    el("input.field")
        .key(("field", state.entity_id()))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            focuses.focus_handle(cx).focus(window, cx);
            // The box around it has the keyboard only through its text.
            window.prevent_default();
        })
        .child(typed(state, label))
}

/// Several lines to type in: `rows` of them, or as many as are written up to `most` high.
pub fn area(state: &Entity<TextareaState>, label: impl Into<SharedString>, rows: usize) -> El {
    let focuses = state.clone();
    el("textarea.field")
        .key(("area", state.entity_id()))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            focuses.focus_handle(cx).focus(window, cx);
            // The box around it has the keyboard only through its text.
            window.prevent_default();
        })
        .child(typed_area(state, label).rows(rows))
}

/// The text of a field alone, for one whose box is an element of its own.
pub fn typed(state: &Entity<InputState>, label: impl Into<SharedString>) -> Child {
    let typed = Typed {
        state: state.clone(),
        label: label.into(),
    };
    Child::Any(typed.into_any_element())
}

#[derive(IntoElement)]
struct Typed {
    state: Entity<InputState>,
    label: SharedString,
}

/// How the text around is set.
struct Set {
    font: gpui_kit::Font,
    size: Pixels,
    line: Pixels,
    color: gpui_kit::Hsla,
}

fn set(window: &Window, cx: &App) -> Set {
    let scale = window.scale_factor();
    match around() {
        Some(around) => {
            let letters = &around.computed().letters;
            Set {
                font: letters.font(),
                size: px(letters.size),
                line: px(letters.line_px(scale)),
                color: letters.color,
            }
        }
        None => {
            let look = cx.look();
            Set {
                font: look.interface.font(gpui_kit::FontWeight(400.)),
                size: look.text_base,
                line: look.line(look.text_base),
                color: look.text,
            }
        }
    }
}

impl RenderOnce for Typed {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let Set {
            font,
            size,
            line,
            color,
        } = set(window, cx);
        let menu = ui::field_menu(&self.state);
        self.state.update(cx, |state, _| {
            let mut colors = ui::editor_colors(&look);
            colors.foreground = color;
            state.set_editor_style(colors);
            state.on_context_menu(menu);
            let read = InputAccessibility::new(Some(Role::TextInput));
            state.set_accessibility(read.with_label(Some(self.label)));
        });
        let disabled = self.state.read(cx).presentation().is_disabled();
        div()
            .takes_text(&self.state)
            .w_full()
            .min_w(px(0.))
            .font(font)
            .text_size(size)
            .line_height(line)
            .text_color(color)
            .cursor_text()
            .child(ui::told_disabled(disabled, Input::new(&self.state)))
    }
}

/// The text of an area alone.
pub fn typed_area(state: &Entity<TextareaState>, label: impl Into<SharedString>) -> TypedArea {
    TypedArea {
        state: state.clone(),
        label: label.into(),
        rows: 1,
        most: None,
        spelled: false,
        tabs: false,
        hint: None,
    }
}

#[derive(IntoElement)]
pub struct TypedArea {
    state: Entity<TextareaState>,
    label: SharedString,
    rows: usize,
    most: Option<Pixels>,
    spelled: bool,
    tabs: bool,
    hint: Option<SharedString>,
}

impl From<TypedArea> for Child {
    fn from(area: TypedArea) -> Self {
        Self::Any(area.into_any_element())
    }
}

impl TypedArea {
    /// How many lines it has at rest.
    pub fn rows(mut self, rows: usize) -> Self {
        self.rows = rows;
        self
    }

    /// Grows with what is written in it up to this high, and scrolls from there on.
    pub fn grows(mut self, most: Pixels) -> Self {
        self.most = Some(most);
        self
    }

    /// Holds what is written in a language, whose spelling is checked.
    pub fn spelled(mut self) -> Self {
        self.spelled = true;
        self
    }

    /// Tab indents in it, as where code is written, rather than going on to what follows.
    pub fn tabs(mut self) -> Self {
        self.tabs = true;
        self
    }

    /// What it says while nothing is in it, on as many lines as that takes.
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

/// How much of its width GPUI Kit never uses, for a scrollbar that lies over the text here.
const KEPT: f32 = 10.;

impl RenderOnce for TypedArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use gpui_kit::base::input::{IndentInline, OutdentInline};
        let look = cx.look();
        let Set {
            font,
            size,
            line,
            color,
        } = set(window, cx);
        let id = gpui_kit::ElementId::from(("typed", self.state.entity_id()));
        let line = window.pixel_snap(line);
        let fits = self.most.map(|most| (most / line).floor().max(1.) as usize);
        let fits = fits.map(|fits| fits.max(self.rows));
        let kept = window.use_keyed_state((id.clone(), "lines"), cx, |_, _| (0, 0));
        let own = (self.rows, fits.unwrap_or(self.rows));
        if *kept.read(cx) != own {
            kept.update(cx, |kept, _| *kept = own);
            let state = self.state.clone();
            state.update(cx, |state, cx| state.set_auto_grow(own.0, own.1, cx));
        }
        if self.spelled {
            ui::spelling::checked(&self.state, cx);
        }
        let menu = ui::field_menu(&self.state);
        let bars = ui::scrolls_text(&id, false, window, cx);
        let hangs = ui::hanging(&font, size, window);
        self.state.update(cx, |state, _| {
            let mut colors = ui::editor_colors(&look);
            colors.foreground = color;
            let read = InputAccessibility::new(Some(Role::MultilineTextInput));
            state.set_accessibility(read.with_label(Some(self.label)));
            state.on_context_menu(menu);
            state.set_editor_style(colors);
            state.set_editor_paddings(Edges::default());
            state.set_scrollbar_renderer(Some(bars));
        });
        let rows = self.state.read(cx).display_map().wrap_row_count();
        let lines = rows.clamp(own.0, own.1);
        let empty = self.state.read(cx).value().is_empty();
        let hint = self.hint.filter(|_| empty).map(|hint| {
            let hint = div().absolute().inset_0().overflow_hidden().child(hint);
            hint.text_color(look.text_faint)
        });
        let disabled = self.state.read(cx).presentation().is_disabled();
        div()
            .id(id)
            .takes_text(&self.state)
            .relative()
            .w_full()
            .min_w(px(0.))
            .h(line * lines as f32)
            .font(font)
            .text_size(size)
            .line_height(line)
            .text_color(color)
            .cursor_text()
            .when(!self.tabs, |this| {
                // Tab goes on to what follows, as in a page, and does not indent.
                this.capture_action(|_: &IndentInline, window, cx| {
                    cx.stop_propagation();
                    window.focus_next(cx);
                })
                .capture_action(|_: &OutdentInline, window, cx| {
                    cx.stop_propagation();
                    window.focus_prev(cx);
                })
            })
            .children(hint)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .right(px(-KEPT) - hangs)
                    .child(ui::told_disabled(disabled, Textarea::new(&self.state))),
            )
            .child(as_high(&self.state, rows, window, cx))
    }
}

/// How long a text was, and how often it was drawn again for each width of its field.
type Drawn = Rc<RefCell<(usize, HashMap<u32, u8>)>>;

/// Has a text whose field was drawn for `rows` lines drawn again where it takes others, which only shows
/// once it is laid out as wide as it is. It stands after the text.
pub(crate) fn as_high(
    state: &Entity<TextareaState>,
    rows: usize,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    // How long the text was, and how often it was drawn again for each width: one that is laid out in two
    // places at once would never come to an end.
    let known = ("as-high", state.entity_id());
    let known = window.use_keyed_state(known, cx, |_, _| Drawn::default());
    let (known, state) = (known.read(cx).clone(), state.clone());
    canvas(
        move |bounds, _, cx| {
            let own = state.read(cx);
            if own.display_map().wrap_row_count() == rows {
                return;
            }
            let (long, wide) = (own.value().len(), bounds.size.width.as_f32().to_bits());
            let mut known = known.borrow_mut();
            if known.0 != long {
                *known = (long, HashMap::new());
            }
            let times = known.1.entry(wide).or_default();
            if *times < 2 {
                *times += 1;
                cx.defer(move |cx| state.update(cx, |_, cx| cx.notify()));
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}
