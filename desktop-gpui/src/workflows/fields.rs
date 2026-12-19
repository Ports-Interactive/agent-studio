//! Stable GPUI controls for an inspector or dialog. Persist selection, undo
//! and composition across refreshes, reject events queued by a previous view.
use super::*;
use gpui_kit::component::input::TextDecoration;
use inspector::StepEdit;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub(super) enum Edit {
    Name,
    Description,
    Driver,
    Continue(String),
    Automatic,
    Trigger,
    Argument(String),
    Title,
    Body,
    AlsoChats,
    Step(StepEdit),
}
impl From<StepEdit> for Edit {
    fn from(value: StepEdit) -> Self {
        Self::Step(value)
    }
}
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Scope {
    Page,
    Dialog,
}
enum Widget {
    Single(Entity<InputState>),
    Multi(Entity<TextareaState>),
    Choice(Entity<Picker>, Vec<Choice>, String),
}
impl Widget {
    fn entity(&self) -> EntityId {
        match self {
            Self::Single(f) => f.entity_id(),
            Self::Multi(f) => f.entity_id(),
            Self::Choice(f, _, _) => f.entity_id(),
        }
    }
}
#[derive(Default)]
pub(super) struct Fields {
    items: HashMap<Edit, Widget>,
    active: Option<Edit>,
    shown: HashSet<Edit>,
}
impl Fields {
    pub fn dismiss(&self, cx: &mut App) {
        for w in self.items.values() {
            if let Widget::Choice(p, _, _) = w
                && p.read(cx).is_open()
            {
                p.update(cx, |p, cx| p.dismiss(cx));
            }
        }
    }
    pub fn open(&self, cx: &App) -> bool {
        self.items
            .values()
            .any(|w| matches!(w,Widget::Choice(p,_,_) if p.read(cx).is_open()))
    }
    pub fn form<'a, 'b>(
        &'a mut self,
        scope: Scope,
        marks: &'a probe::Marks,
        w: &'a mut Window,
        cx: &'a mut Context<'b, Workflows>,
    ) -> Form<'a, 'b> {
        self.shown.clear();
        Form {
            scope,
            marks,
            fields: self,
            w,
            cx,
            known: HashSet::new(),
        }
    }
    pub fn insert(&self, path: &str, w: &mut Window, cx: &mut App) -> Option<(Edit, String)> {
        let edit = self.active.as_ref()?;
        let substitution = format!("{{{{{path}}}}}");
        let value = match self.items.get(edit)? {
            Widget::Single(f) => f.update(cx, |field, cx| {
                field.replace(substitution, w, cx);
                field.focus(w, cx);
                field.value()
            }),
            Widget::Multi(f) => f.update(cx, |field, cx| {
                field.replace(substitution, w, cx);
                field.focus(w, cx);
                field.value()
            }),
            _ => return None,
        };
        Some((edit.clone(), value.to_string()))
    }
}
pub(super) struct Form<'a, 'b> {
    pub marks: &'a probe::Marks,
    pub fields: &'a mut Fields,
    pub scope: Scope,
    pub w: &'a mut Window,
    pub cx: &'a mut Context<'b, Workflows>,
    pub known: HashSet<String>,
}
impl Drop for Form<'_, '_> {
    fn drop(&mut self) {
        self.fields
            .items
            .retain(|key, _| self.fields.shown.contains(key));
        if self
            .fields
            .active
            .as_ref()
            .is_some_and(|a| !self.fields.shown.contains(a))
        {
            self.fields.active = None;
        }
    }
}
/// Rows are the minimum visible extent. A growing text field has no truncation.
pub(super) struct Text<'a> {
    pub label: &'a str,
    pub value: &'a str,
    pub rows: usize,
    pub mono: bool,
    pub template: bool,
    pub placeholder: &'a str,
    pub inline: bool,
    pub invalid: bool,
    pub masked: bool,
}
impl<'a> Text<'a> {
    pub fn new(label: &'a str, value: &'a str) -> Self {
        Self {
            label,
            value,
            rows: 1,
            mono: false,
            template: false,
            placeholder: "",
            inline: false,
            invalid: false,
            masked: false,
        }
    }
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
    pub fn template(mut self) -> Self {
        self.template = true;
        self
    }
    pub fn inline(mut self) -> Self {
        self.inline = true;
        self
    }
    pub fn invalid(mut self, yes: bool) -> Self {
        self.invalid = yes;
        self
    }
    pub fn masked(mut self) -> Self {
        self.masked = true;
        self
    }
    pub fn rows(mut self, rows: usize) -> Self {
        self.rows = rows;
        self
    }
    pub fn hint(mut self, hint: &'a str) -> Self {
        self.placeholder = hint;
        self
    }
}
pub(super) fn group(name: &str, control: impl IntoElement) -> Div {
    let block = col().w_full().min_w_0().flex_none().gap(zoom_px(5.));
    if name.is_empty() {
        block.child(control)
    } else {
        block
            .child(label(name.to_string(), 12., palette().muted))
            .child(control)
    }
}
fn frame(invalid: bool) -> Div {
    col()
        .justify_center()
        .min_w_0()
        .w_full()
        .px((zoom_px(10.) - px(8.)).max(px(0.)))
        .py(zoom_px(6.))
        .min_h(controls::button_height())
        .bg(rgba(token_rgba("input-bg")))
        .border_1()
        .rounded(radius(7.))
        .border_color(rgba(token_rgba(if invalid {
            "danger-border"
        } else {
            "border-strong"
        })))
        .in_focus(|d| d.border_color(rgba(token_rgba("focus-ring"))))
}
pub(super) fn head_color(path: &str, known: &HashSet<String>) -> Option<u32> {
    Some(match path.trim().split('.').next()? {
        "input" => token("syntax-string"),
        "trigger" => token("syntax-number"),
        "previous" => token("syntax-type"),
        "item" | "index" => token("syntax-keyword"),
        "run" | "now" => palette().sub,
        key if !key.is_empty() && known.contains(key) => token("syntax-title"),
        _ => return None,
    })
}
fn parts(text: &str) -> Vec<(std::ops::Range<usize>, &str)> {
    // The grammar excludes nested braces. This single pass still finds the
    // innermost token in malformed pasted text and keeps UTF-8 byte offsets.
    let mut found = vec![];
    let mut start = None;
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'{' if b.get(i + 1) == Some(&b'{') => {
                start = Some(i);
            }
            b'{' if start != i.checked_sub(1) => {
                start = None;
            }
            b'}' if b.get(i + 1) == Some(&b'}') => {
                if let Some(at) = start.take() {
                    found.push((at..i + 2, text[at + 2..i].trim()));
                }
                i += 1;
            }
            b'}' => start = None,
            _ => {}
        }
        i += 1;
    }
    found
}
fn marks(text: &str, known: &HashSet<String>) -> Vec<TextDecoration> {
    parts(text)
        .into_iter()
        .map(|(range, path)| {
            let color = head_color(path, known);
            let tint: Hsla = rgb(color.unwrap_or_else(|| palette().alert)).into();
            TextDecoration::new(
                range,
                HighlightStyle {
                    color: Some(tint),
                    background_color: color.map(|_| tint.opacity(0.12)),
                    underline: color.is_none().then(|| UnderlineStyle {
                        thickness: zoom_px(1.),
                        color: Some(tint.opacity(0.7)),
                        wavy: true,
                    }),
                    ..Default::default()
                },
            )
        })
        .collect()
}
impl Form<'_, '_> {
    pub fn text(&mut self, key: impl Into<Edit>, t: Text<'_>) -> Div {
        let key = key.into();
        let scope = self.scope;
        self.fields.shown.insert(key.clone());
        let old = self.fields.items.get(&key);
        let name = t.label.to_string();
        let mark = match &key {
            Edit::Step(StepEdit::Title) => self.marks.at("step-title"),
            Edit::Step(StepEdit::Value(k)) if k == "question" => self.marks.at("step-question"),
            Edit::Name => self.marks.at("name"),
            Edit::Title => self.marks.at("note-title"),
            Edit::Body => self.marks.at("note-body"),
            _ => None,
        };
        // gpui-component scales Size::Size to 7/8 for input text.
        let font = if t.inline {
            ui_px(16.)
        } else if t.mono {
            code_px(13.)
        } else {
            ui_px(13.)
        };
        let size = ControlSize::Size(font / 0.875);
        let element = if t.rows > 1 {
            let widget = if let Some(Widget::Multi(input)) = old {
                input.clone()
            } else {
                let field = self.cx.new(|cx| {
                    TextareaState::new(self.w, cx)
                        .placeholder(t.placeholder.to_owned())
                        .rows(t.rows)
                        .submit_on_enter(false)
                        .default_value(t.value.to_owned())
                });
                let id = key.clone();
                let template = t.template;
                self.cx
                    .subscribe_in(
                        &field,
                        self.w,
                        move |s, input, event: &InputEvent, w, cx| {
                            let Some(edit) = s.target(scope, &id, input.entity_id()) else {
                                return;
                            };
                            match event {
                                InputEvent::Focus if template => {
                                    edit.active = Some(id.clone());
                                    cx.notify();
                                }
                                InputEvent::Change => s.edit(
                                    scope,
                                    id.clone(),
                                    Value::String(input.read(cx).value().into()),
                                    w,
                                    cx,
                                ),
                                InputEvent::Blur => cx.notify(),
                                _ => {}
                            }
                        },
                    )
                    .detach();
                self.fields.items.insert(key, Widget::Multi(field.clone()));
                field
            };
            widget.update(self.cx, |input, cx| {
                if input.value().as_ref() != t.value
                    && !input.is_composing()
                    && !input.focus_handle(cx).is_focused(self.w)
                {
                    input.set_value(t.value.to_owned(), self.w, cx);
                }
                if t.template {
                    input.set_decorations(marks(&input.value(), &self.known), cx);
                }
            });
            Textarea::new(&widget)
                .appearance(false)
                .bordered(false)
                .with_size(size)
                .aria_label(name)
                .into_any_element()
        } else {
            let widget = if let Some(Widget::Single(input)) = old {
                input.clone()
            } else {
                let field = self.cx.new(|cx| {
                    InputState::new(self.w, cx)
                        .placeholder(t.placeholder.to_owned())
                        .masked(t.masked)
                        .default_value(t.value.to_owned())
                });
                let id = key.clone();
                let template = t.template;
                self.cx
                    .subscribe_in(
                        &field,
                        self.w,
                        move |s, input, event: &InputEvent, w, cx| {
                            let Some(edit) = s.target(scope, &id, input.entity_id()) else {
                                return;
                            };
                            let rename = matches!(&id, Edit::Step(StepEdit::PairName(_, _)));
                            match event {
                                InputEvent::Focus if template => {
                                    edit.active = Some(id.clone());
                                    cx.notify();
                                }
                                InputEvent::Change if !rename => s.edit(
                                    scope,
                                    id.clone(),
                                    Value::String(input.read(cx).value().into()),
                                    w,
                                    cx,
                                ),
                                InputEvent::Blur | InputEvent::PressEnter { .. } if rename => s
                                    .edit(
                                        scope,
                                        id.clone(),
                                        Value::String(input.read(cx).value().into()),
                                        w,
                                        cx,
                                    ),
                                InputEvent::Blur => cx.notify(),
                                InputEvent::PressEnter { .. }
                                    if !input.read(cx).is_composing() && scope == Scope::Dialog =>
                                {
                                    s.confirm(w, cx)
                                }
                                _ => {}
                            }
                        },
                    )
                    .detach();
                self.fields.items.insert(key, Widget::Single(field.clone()));
                field
            };
            widget.update(self.cx, |input, cx| {
                if input.value().as_ref() != t.value
                    && !input.is_composing()
                    && !input.focus_handle(cx).is_focused(self.w)
                {
                    input.set_value(t.value.to_owned(), self.w, cx);
                }
                if t.template {
                    input.set_decorations(marks(&input.value(), &self.known), cx);
                }
            });
            Input::new(&widget)
                .appearance(false)
                .bordered(false)
                .with_size(size)
                .aria_label(name)
                .into_any_element()
        };
        if t.inline {
            return col()
                .flex_1()
                .min_w_0()
                .ml(-px(8.))
                .justify_center()
                .font_weight(FontWeight::SEMIBOLD)
                .relative()
                .children(mark)
                .child(element);
        }
        group(
            t.label,
            frame(t.invalid)
                .relative()
                .children(mark)
                .when(t.mono, |d| d.font_family(code_font()))
                .child(element),
        )
    }
    pub fn pick(
        &mut self,
        key: impl Into<Edit>,
        name: &str,
        selected: &str,
        choices: Vec<Choice>,
    ) -> Div {
        let key = key.into();
        let scope = self.scope;
        self.fields.shown.insert(key.clone());
        let mark = match &key {
            Edit::Step(StepEdit::Trigger) => self.marks.at("trigger"),
            Edit::Step(StepEdit::Active) => self.marks.at("active-hours"),
            Edit::Step(StepEdit::ScreenComputer) => self.marks.at("screen-computer"),
            Edit::Step(StepEdit::Value(k)) if k == "screenId" => self.marks.at("screen"),
            Edit::Step(StepEdit::Provider) => self.marks.at("step-provider"),
            Edit::Step(StepEdit::Account) => self.marks.at("step-account"),
            Edit::Step(StepEdit::Model) => self.marks.at("step-model"),
            Edit::Step(StepEdit::Reasoning) => self.marks.at("step-reasoning"),
            Edit::Step(StepEdit::Value(k)) if k == "overlap" => self.marks.at("overlap"),
            _ => None,
        };
        let picker =
            if let Some(Widget::Choice(widget, prev, chosen)) = self.fields.items.get_mut(&key) {
                if *prev != choices {
                    widget.update(self.cx, |p, cx| {
                        p.set_options(choices.clone(), selected, cx)
                    });
                    *prev = choices;
                    *chosen = selected.to_owned();
                } else if selected != chosen {
                    widget.update(self.cx, |p, cx| p.set_selected(selected, cx));
                    *chosen = selected.to_owned();
                }
                widget.clone()
            } else {
                let widget = self.cx.new(|cx| {
                    let mut p = Picker::new(name.to_owned(), self.w, cx)
                        .field(true)
                        .searchable(choices.len() > 7)
                        .fallback_to_first(false)
                        .placeholder("Choose…");
                    p.set_options(choices.clone(), selected, cx);
                    self.marks.picker(p)
                });
                let id = key.clone();
                self.cx
                    .subscribe_in(&widget, self.w, move |s, p, event: &Picked, w, cx| {
                        if s.target(scope, &id, p.entity_id()).is_some() {
                            s.edit(
                                scope,
                                id.clone(),
                                Value::String(event.id.to_string()),
                                w,
                                cx,
                            );
                        }
                    })
                    .detach();
                self.fields.items.insert(
                    key,
                    Widget::Choice(widget.clone(), choices, selected.to_owned()),
                );
                widget
            };
        group(name, picker).relative().children(mark)
    }
    pub fn check(&self, key: impl Into<Edit>, name: &str, yes: bool) -> Stateful<Div> {
        let key = key.into();
        let scope = self.scope;
        checkbox(
            SharedString::from(format!("workflow-check-{key:?}")),
            name.to_owned(),
            yes,
        )
        .children(if matches!(key, Edit::Automatic) {
            self.marks.at("automatic")
        } else {
            None
        })
        .on_click(
            self.cx
                .listener(move |s, _, w, cx| s.edit(scope, key.clone(), Value::Bool(!yes), w, cx)),
        )
    }
}
impl Workflows {
    fn target(&mut self, scope: Scope, key: &Edit, id: EntityId) -> Option<&mut Fields> {
        let fields = match scope {
            Scope::Dialog if self.modal.is_some() => &mut self.modal_fields,
            Scope::Page if self.modal.is_none() && self.page.visible => &mut self.fields,
            _ => return None,
        };
        (fields.items.get(key)?.entity() == id).then_some(fields)
    }
    pub(super) fn edit(
        &mut self,
        scope: Scope,
        key: Edit,
        value: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if scope == Scope::Dialog {
            self.edit_dialog(key, value, cx);
            return;
        }
        let Some(draft) = self.drafts.get_mut(&self.page.id) else {
            return;
        };
        let string = labels::string(&value);
        match key {
            Edit::Name => draft.body.name = labels::nonempty(string, "Workflow").into(),
            Edit::Description => draft.body.description = string.into(),
            Edit::Automatic => draft.automatic(value == true, millis()),
            Edit::Driver | Edit::Continue(_) => {
                let mut driver = self.catalog.driver_for(Some(&draft.body));
                dialog::adjust(&self.catalog, &mut driver, key, &value);
                draft.body.runs_on = driver.preferred;
                draft.body.elsewhere = driver.elsewhere;
                draft.body.continue_on = driver.continue_on;
            }
            Edit::Step(edit) => {
                self.edit_step(edit, value, w, cx);
                return;
            }
            _ => return,
        }
        self.changed(cx)
    }
}
#[cfg(test)]
mod tests {
    use super::parts;
    #[test]
    fn substitutions_follow_utf8_offsets_and_recover_at_the_next_token() {
        let text = "🪐 {{ user.output }} and {{bad { {{item}} ! {{x}x}} {{}}";
        let parts = parts(text);
        assert_eq!(parts.len(), 3);
        assert_eq!(&text[parts[0].0.clone()], "{{ user.output }}");
        assert_eq!(parts[0].1, "user.output");
        assert_eq!(parts[1].1, "item");
        assert_eq!(parts[2].1, "");
    }
}
