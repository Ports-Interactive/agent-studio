//! TemplateField.svelte: a text of a step, whose `{{…}}` values are colored by what they name and
//! underlined where they name no step. It grows with what is written in it.
use super::{
    follows::{Hears, follows},
    grounds,
};
use crate::{
    look::{HasLook, Tokens},
    ui::{TakesText, TextStyles, code_leading, field_box, field_menu, glowing, hairline, hanging},
};
use agent_studio_core::workflows::templates::placeholders;
use gpui_kit::{
    App, Edges, ElementId, Entity, Focusable, FontWeight, HighlightStyle, Hsla, InteractiveElement,
    IntoElement, ParentElement, RenderOnce, Role, SharedString, Styled, UnderlineStyle, Window,
    base::input::{
        Enter, IndentInline, InputAccessibility, InputEditorStyle, OutdentInline, TextDecoration,
        Textarea, TextareaMode, TextareaState,
    },
    div,
    prelude::*,
    px,
};
use std::{cell::RefCell, collections::HashSet, ops::Range, rc::Rc};

/// What a value of a text names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Input,
    Trigger,
    Previous,
    Loop,
    Run,
    Step,
    /// No step has the key it starts with.
    Unknown,
}

impl Kind {
    /// What the value at `path` names, `known` the keys the steps have.
    pub fn of(path: &str, known: &HashSet<String>) -> Self {
        match path.split('.').next().unwrap_or_default() {
            "input" => Self::Input,
            "trigger" => Self::Trigger,
            "previous" => Self::Previous,
            "item" | "index" => Self::Loop,
            "run" | "now" => Self::Run,
            key if known.contains(key) => Self::Step,
            _ => Self::Unknown,
        }
    }

    pub fn color(self, look: &Tokens) -> Hsla {
        match self {
            Self::Input => look.syntax_string,
            Self::Trigger => look.syntax_number,
            Self::Previous => look.syntax_type,
            Self::Loop => look.syntax_keyword,
            Self::Run => look.text_secondary,
            Self::Step => look.syntax_title,
            Self::Unknown => look.danger,
        }
    }

    /// The color behind it.
    fn ground(self, look: &Tokens) -> Option<Hsla> {
        let share = match self {
            Self::Run => 0.1,
            Self::Unknown => return None,
            _ => 0.12,
        };
        Some(self.color(look).opacity(share))
    }

    fn style(self, look: &Tokens) -> HighlightStyle {
        let color = self.color(look);
        HighlightStyle {
            color: Some(color),
            underline: (self == Self::Unknown).then(|| UnderlineStyle {
                thickness: px(1.),
                color: Some(color.opacity(0.7)),
                wavy: true,
            }),
            ..HighlightStyle::default()
        }
    }
}

/// The values a text names, each with where it stands (`templateParts`).
pub fn values(text: &str, known: &HashSet<String>) -> Vec<(Range<usize>, Kind)> {
    let found = placeholders(text);
    found
        .map(|(place, path)| (place, Kind::of(path, known)))
        .collect()
}

/// The text the keyboard was in last, which a value pressed below the fields goes into.
#[derive(Clone, Default)]
pub struct Last(Rc<RefCell<Option<Entity<TextareaState>>>>);

impl Last {
    /// Writes the value at `path` where the caret is, over what is selected.
    pub fn insert(&self, path: &str, window: &mut Window, cx: &mut App) {
        let Some(text) = self.0.borrow().clone() else {
            return;
        };
        let value = format!("{{{{{path}}}}}");
        text.update(cx, |text, cx| text.replace(value, window, cx));
        text.focus_handle(cx).focus(window, cx);
    }
}

#[derive(IntoElement)]
pub struct Template {
    id: ElementId,
    label: SharedString,
    value: SharedString,
    placeholder: SharedString,
    known: Rc<HashSet<String>>,
    last: Last,
    rows: usize,
    code: bool,
    hears: Hears,
}

/// A text named `label`, which shows `value`. `known` are the keys its values may name, and `last`
/// learns that the keyboard came to it.
pub fn template(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    known: &Rc<HashSet<String>>,
    last: &Last,
) -> Template {
    Template {
        id: id.into(),
        label: label.into(),
        value: value.into(),
        placeholder: SharedString::default(),
        known: known.clone(),
        last: last.clone(),
        rows: 1,
        code: false,
        hears: Hears::default(),
    }
}

impl Template {
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// How many lines it shows at least; one of a single line takes no other.
    pub fn rows(mut self, rows: usize) -> Self {
        self.rows = rows.max(1);
        self
    }

    /// Holds code, in its font and smaller.
    pub fn code(mut self) -> Self {
        self.code = true;
        self
    }

    /// Hears each change as it is typed.
    pub fn on_type(
        mut self,
        typed: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.hears.typed = Some(Rc::new(typed));
        self
    }
}

impl RenderOnce for Template {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let rows = self.rows;
        let own: Rc<RefCell<Option<Entity<TextareaState>>>> = Rc::default();
        let (held, last) = (own.clone(), self.last);
        let hears = Hears {
            entered: Some(Rc::new(move |_, _| {
                *last.0.borrow_mut() = held.borrow().clone();
            })),
            ..self.hears
        };
        let text = follows::<TextareaMode>(
            &self.id,
            &self.value,
            &self.placeholder,
            hears,
            move |window, cx| TextareaState::new(window, cx).auto_grow(rows, usize::MAX),
            window,
            cx,
        );
        *own.borrow_mut() = Some(text.clone());
        let (label, menu) = (self.label, field_menu(&text));
        let written = text.read(cx).value();
        let values = values(&written, &self.known);
        let decorations = values
            .iter()
            .map(|(place, kind)| TextDecoration::new(place.clone(), kind.style(&look)))
            .collect();
        text.update(cx, |text, cx| {
            let read = InputAccessibility::new(Some(match rows {
                1 => Role::TextInput,
                _ => Role::MultilineTextInput,
            }));
            text.set_accessibility(read.with_label(Some(label)));
            text.on_context_menu(menu);
            text.set_editor_style(InputEditorStyle {
                foreground: look.text,
                muted_foreground: look.text_faint,
                background: look.input_bg.opacity(0.),
                border: look.border,
                selection: look.selection,
                caret: look.text,
                ..InputEditorStyle::default()
            });
            text.set_editor_paddings(Edges::default());
            text.set_decorations(decorations, cx);
        });
        let focus = text.focus_handle(cx);
        let focused = focus.is_focused(window);
        let (size, font) = match self.code {
            true => (look.text_sm, look.code.font(FontWeight(400.))),
            false => (look.text_base, look.interface.font(FontWeight(400.))),
        };
        let hangs = hanging(&font, size, window);
        let line = code_leading(size, 1.45, look.scale);
        let values = values.into_iter();
        let grounds = values.filter_map(|(place, kind)| Some((place, kind.ground(&look)?)));
        let grounds = grounds::grounds(&text, grounds.collect());
        let pixel = px(1. / window.scale_factor());
        let border = hairline(&look);
        let (whole, glow) = field_box(&self.id, focused, false, window, cx);
        let whole = whole
            .takes_text(&text)
            .w_full()
            .min_w(px(0.))
            .when(self.code, |this| {
                this.font(look.code.font(FontWeight(400.)))
            })
            .weight(400.)
            .text_size(size)
            .line_height(line)
            .text_color(look.text)
            .cursor_text()
            .flex()
            .flex_col()
            .pt(px(8.))
            // Kit makes the lines whole pixels high together, which the least it takes does not.
            .pb(px(8.) - pixel)
            .min_h(line * rows as f32 + px(16.) + border * 2.)
            .pl(px(11.))
            // Kit keeps room for a scrollbar beside the lines, which a text that grows needs none of.
            .pr(px(1.) - hangs)
            .on_click(move |_, window, cx| focus.focus(window, cx))
            // A text of one line takes no other.
            .when(rows == 1, |this| {
                this.capture_action(|_: &Enter, _, cx| cx.stop_propagation())
            })
            // Tab goes on to what follows, as in a page, and does not indent.
            .capture_action(|_: &IndentInline, window, cx| {
                cx.stop_propagation();
                window.focus_next(cx);
            })
            .capture_action(|_: &OutdentInline, window, cx| {
                cx.stop_propagation();
                window.focus_prev(cx);
            })
            .child(div().relative().child(grounds).child(Textarea::new(&text)));
        glowing(&self.id, whole, glow, look.radius_md)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{click, keys, place, stage};
    use gpui_kit::{TestAppContext, VisualTestContext};

    #[gpui_kit::test]
    fn one_line_takes_no_breaks_and_more_grow_with_their_text(cx: &mut TestAppContext) {
        let typed: Rc<RefCell<[SharedString; 2]>> = Rc::default();
        let held = typed.clone();
        let (_, cx) = stage(cx, move |_, _| {
            let text = |at: usize, id: &'static str| {
                let (value, held) = (held.borrow()[at].clone(), held.clone());
                let known = Rc::default();
                template(id, id, value, &known, &Last::default())
                    .on_type(move |text, _, _| held.borrow_mut()[at] = text.clone())
            };
            let both = div().child(text(0, "line")).child(text(1, "lines").rows(2));
            both.into_any_element()
        });
        click("line", cx);
        cx.simulate_input("one");
        keys("enter", cx);
        cx.simulate_input("two");
        assert_eq!(typed.borrow()[0], "onetwo");
        let high = |cx: &mut VisualTestContext| place("lines", cx).unwrap().size.height;
        let rest = high(cx);
        click("lines", cx);
        for _ in 0..3 {
            cx.simulate_input("a");
            keys("enter", cx);
        }
        assert_eq!(typed.borrow()[1], "a\na\na\n");
        assert!(high(cx) > rest * 1.4);
    }

    #[test]
    fn a_texts_values_are_told_apart_by_what_they_name() {
        let known = HashSet::from(["research".to_owned()]);
        let text = "From {{input.topic}}, {{ trigger.text }} and {{previous.output}}: {{research.json.title}}";
        let found = values(text, &known);
        let shown: Vec<(&str, Kind)> = found
            .iter()
            .map(|(place, kind)| (&text[place.clone()], *kind))
            .collect();
        assert_eq!(
            shown,
            [
                ("{{input.topic}}", Kind::Input),
                ("{{ trigger.text }}", Kind::Trigger),
                ("{{previous.output}}", Kind::Previous),
                ("{{research.json.title}}", Kind::Step),
            ]
        );
        // Loop items and the run's own values, and a step no key names.
        let text = "{{item.name}}{{index}} {{run.title}} {{now}} {{gone.output}}{{}}";
        let kinds: Vec<Kind> = values(text, &known).iter().map(|(_, kind)| *kind).collect();
        assert_eq!(
            kinds,
            [
                Kind::Loop,
                Kind::Loop,
                Kind::Run,
                Kind::Run,
                Kind::Unknown,
                Kind::Unknown
            ]
        );
        assert!(values("Plain {text}", &known).is_empty());
    }
}
