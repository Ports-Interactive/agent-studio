//! The dialog of templates: their list, one being written, and one whose fields are filled in over
//! the message it would make.
use super::{change, fields};
use crate::{
    composer,
    look::{HasLook, Tokens},
    model::{HasModel, new_id, settings::InputTemplate},
    motion::fading,
    ui::{
        Button, Held, Kind, TextStyles, Touchable, Width, dialog, dialog_actions, field, icon,
        measured, ringed, scroll_box, text_area,
    },
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, ElementId, Entity, FocusHandle, Focusable as _,
    IntoElement, ParentElement, Render, Role, SharedString, Styled, Window,
    base::input::{InputEvent, InputState, TextareaState},
    div,
    prelude::*,
    px,
};
use std::collections::BTreeMap;

/// What lies over the window is called this.
const NAME: &str = "input-templates";
const TITLE: &str = "Input templates";

/// Opens the templates over the chat the window shows.
pub fn open(window: &mut Window, cx: &mut App) {
    let templates = cx.new(|cx| Templates::new(window, cx));
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.open(NAME, templates, cx));
}

fn close(cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.close(NAME, cx));
    composer::focus(cx);
}

/// A field being filled in: its name, and what is written for it.
type Filled = (SharedString, Entity<TextareaState>);

enum Shows {
    Library,
    /// The template being written, as it was when it was opened: none for a new one.
    Edit(Option<InputTemplate>),
    Fill(InputTemplate, Vec<Filled>),
}

struct Templates {
    shows: Shows,
    query: Entity<InputState>,
    name: Entity<InputState>,
    body: Entity<TextareaState>,
    /// The template whose deletion waits to be confirmed.
    deleting: Option<InputTemplate>,
    error: Option<&'static str>,
    /// The button that goes on, which has the keyboard where there is nothing to write in.
    goes_on: FocusHandle,
}

/// `name` over its field.
fn labelled(name: impl Into<SharedString>, field: impl IntoElement, look: &Tokens) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(7.))
        .sized(look.text_sm, look)
        .weight(500.)
        .text_color(look.text_secondary)
        .child(name.into())
        .child(field)
        .into_any_element()
}

fn trouble(text: &'static str, look: &Tokens) -> AnyElement {
    let line = div()
        .id("template-error")
        .role(Role::Alert)
        .aria_label(text)
        .flex_none()
        .text_color(look.danger)
        .text_size(look.text_sm)
        .leading(look.leading_snug)
        .child(text);
    measured("template-error", line).into_any_element()
}

/// What the dialog shows, down a column that scrolls between its title and its buttons.
fn body(children: Vec<AnyElement>) -> AnyElement {
    let column = div()
        .flex()
        .flex_col()
        .gap(px(14.))
        // The ring around a focused control is wider than the control.
        .p(px(6.))
        .pb(px(12.))
        .children(children);
    let scrolls = scroll_box("template-body").gutter().flex_1().min_h(px(0.));
    measured("template-body", scrolls.mx(px(-6.)).child(column)).into_any_element()
}

impl Templates {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let line = |placeholder: &'static str, window: &mut Window, cx: &mut Context<Self>| {
            let line = cx.new(|cx| {
                let mut line = InputState::new(window, cx);
                line.set_placeholder(placeholder, window, cx);
                line
            });
            cx.observe(&line, |_, _, cx| cx.notify()).detach();
            line
        };
        let query = line("Search templates", window, cx);
        let name = line("e.g. Review a change", window, cx);
        cx.subscribe_in(&name, window, |templates, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                templates.save(window, cx);
            }
        })
        .detach();
        let example = "Review {{change}}. Focus on {{areas to check}}.";
        let body = Self::area(example, window, cx);
        let workspace = cx.model().workspace.clone();
        cx.observe(&workspace, |_, _, cx| cx.notify()).detach();
        // It goes with the chat whose message it fills in.
        let nav = cx.model().nav.clone();
        let place = nav.read(cx).place().clone();
        cx.observe(&nav, move |_, nav, cx| {
            if *nav.read(cx).place() != place {
                nav.update(cx, |nav, cx| nav.close(NAME, cx));
            }
        })
        .detach();
        Self {
            shows: Shows::Library,
            query,
            name,
            body,
            deleting: None,
            error: None,
            goes_on: cx.focus_handle(),
        }
    }

    fn area(
        placeholder: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextareaState> {
        let placeholder = placeholder.into();
        let area = cx.new(|cx| {
            let mut area = TextareaState::new(window, cx);
            area.set_placeholder(placeholder, window, cx);
            area
        });
        cx.observe(&area, |_, _, cx| cx.notify()).detach();
        area
    }

    fn show(&mut self, shows: Shows, window: &mut Window, cx: &mut Context<Self>) {
        (self.deleting, self.error) = (None, None);
        let first = match &shows {
            Shows::Library if Self::kept(cx).is_empty() => self.goes_on.clone(),
            Shows::Library => self.query.focus_handle(cx),
            Shows::Edit(_) => self.name.focus_handle(cx),
            Shows::Fill(_, fields) => match fields.first() {
                Some((_, field)) => field.focus_handle(cx),
                None => self.goes_on.clone(),
            },
        };
        self.shows = shows;
        first.focus(window, cx);
        cx.notify();
    }

    fn kept(cx: &App) -> &[InputTemplate] {
        &cx.model().workspace.read(cx).settings().input_templates
    }

    fn edit(
        &mut self,
        template: Option<InputTemplate>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let written = template.clone().unwrap_or_default();
        self.name.update(cx, |name, cx| {
            name.set_value(written.name, window, cx);
        });
        self.body.update(cx, |body, cx| {
            body.set_value(written.body, window, cx);
        });
        self.show(Shows::Edit(template), window, cx);
    }

    fn fill(&mut self, template: InputTemplate, window: &mut Window, cx: &mut Context<Self>) {
        let names = fields::names(&template.body).unwrap_or_default();
        let fields = names.into_iter().map(|name| {
            let field = Self::area(format!("Enter {name}"), window, cx);
            (SharedString::from(name), field)
        });
        let fields = fields.collect();
        self.show(Shows::Fill(template, fields), window, cx);
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Shows::Edit(previous) = &self.shows else {
            return;
        };
        let (name, body) = (self.name.read(cx).value(), self.body.read(cx).value());
        if let Some(wrong) = fields::wrong(&name, &body) {
            self.error = Some(wrong);
            let wants = match name.trim().is_empty() {
                true => self.name.focus_handle(cx),
                false => self.body.focus_handle(cx),
            };
            wants.focus(window, cx);
            return cx.notify();
        }
        let id = previous.as_ref().map(|it| it.id.clone());
        let template = InputTemplate {
            id: id.unwrap_or_else(new_id),
            name: name.trim().to_owned().into(),
            body,
        };
        match change(Some(template), previous.as_ref(), cx) {
            Ok(()) => self.goes_back(window, cx),
            Err(error) => self.error = Some(error),
        }
        cx.notify();
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(template) = &self.deleting else {
            return;
        };
        match change(None, Some(template), cx) {
            Ok(()) => self.show(Shows::Library, window, cx),
            Err(error) => self.error = Some(error),
        }
        cx.notify();
    }

    /// Back to the whole list, after a template was saved.
    fn goes_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.query
            .update(cx, |query, cx| query.set_value("", window, cx));
        self.show(Shows::Library, window, cx);
    }

    /// Adds a field where the caret is, its name selected to be written over.
    fn add_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.body.update(cx, |body, cx| {
            let name = fields::another(&body.value());
            let at = body.selected_range().start + 2;
            body.replace(format!("{{{{{name}}}}}"), window, cx);
            body.set_selected_range(at..at + name.len(), cx);
            body.focus(window, cx);
        });
    }

    /// The template being filled in, with what is written for its fields.
    fn filled(&self, cx: &App) -> Result<String, &'static str> {
        let Shows::Fill(template, fields) = &self.shows else {
            return Ok(String::new());
        };
        let values: BTreeMap<String, String> = fields
            .iter()
            .map(|(name, field)| (name.to_string(), field.read(cx).value().to_string()))
            .collect();
        fields::filled(&template.body, &values)
    }

    /// Whether a field has nothing written in it.
    fn misses(&self, cx: &App) -> bool {
        let Shows::Fill(_, fields) = &self.shows else {
            return true;
        };
        let mut fields = fields.iter();
        fields.any(|(_, field)| field.read(cx).value().trim().is_empty())
    }

    fn insert(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.misses(cx) {
            return;
        }
        if let Ok(text) = self.filled(cx) {
            composer::insert(&text, cx);
            close(cx);
        }
    }

    fn library(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let kept = Self::kept(cx).to_vec();
        if kept.is_empty() {
            let none = div()
                .text_color(look.text)
                .text_size(look.text_md)
                .leading(look.leading_normal)
                .weight(600.)
                .child("No templates yet");
            return div()
                .flex()
                .flex_col()
                .flex_1()
                .items_center()
                .justify_center()
                .gap(px(10.))
                .p(px(24.))
                .child(icon("file-text", 28.).color(look.text_faint))
                .child(measured("templates-empty", none))
                .into_any_element();
        }
        let written = self.query.read(cx).value().to_lowercase();
        let found = kept.into_iter();
        let found = found.filter(|template| template.name.to_lowercase().contains(&written));
        let rows = found.map(|template| self.row(template, window, cx));
        let rows: Vec<AnyElement> = rows.collect();
        let none = rows.is_empty().then(|| {
            div()
                .text_color(look.text_muted)
                .text_size(look.text_base)
                .leading(look.leading_normal)
                .child("No templates match your search.")
        });
        let list = div()
            .id("template-list")
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(4.))
            .children(rows)
            .children(none);
        let search = field("template-search", "Find a template", &self.query)
            .clears()
            .labelled();
        let mut shown = vec![
            labelled("Find a template", search, &look),
            list.into_any_element(),
        ];
        shown.extend(self.deletion(cx));
        shown.extend(self.error.map(|error| trouble(error, &look)));
        body(shown)
    }

    fn row(
        &self,
        template: InputTemplate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let id = ElementId::from(SharedString::from(format!("template/{}", template.id)));
        let inputs = fields::names(&template.body).unwrap_or_default().len();
        let name = template.name.clone();
        let uses = Held::new((id.clone(), "use"), None, true, window, cx);
        let ground = match uses.hovered() {
            true => look.hover,
            false => look.hover.opacity(0.),
        };
        let ground = fading(&uses.id, "background", ground, window, cx);
        let words = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .min_w(px(0.))
            .child(
                div()
                    .sized(look.text_base, &look)
                    .weight(500.)
                    .child(name.clone()),
            )
            .child(
                div()
                    .text_color(look.text_muted)
                    .sized(look.text_xs, &look)
                    .child(format!("{inputs} inputs")),
            );
        let filled = template.clone();
        let use_it = div()
            .id(uses.id.clone())
            .role(Role::Button)
            .aria_label(format!("Use {name}"))
            .touches(&uses.touch)
            .track_focus(&uses.focus.clone().tab_stop(true))
            .flex()
            .items_center()
            .gap(px(12.))
            .w_full()
            .px(px(10.))
            .py(px(8.))
            .rounded(look.radius_md)
            .bg(ground)
            .cursor_pointer()
            .on_click(cx.listener(move |templates, _, window, cx| {
                templates.fill(filled.clone(), window, cx);
            }))
            .child(icon("file-text", 18.).color(look.accent_strong))
            .child(words);
        let edited = template.clone();
        let edit = Button::icon(
            (id.clone(), "edit"),
            icon("pencil", 16.),
            format!("Edit {name}"),
        );
        let edit = edit.on_click(cx.listener(move |templates, _, window, cx| {
            templates.edit(Some(edited.clone()), window, cx);
        }));
        let delete = Button::icon(
            (id.clone(), "delete"),
            icon("trash", 16.),
            format!("Delete {name}"),
        );
        let delete = delete.on_click(cx.listener(move |templates, _, _, cx| {
            (templates.deleting, templates.error) = (Some(template.clone()), None);
            cx.notify();
        }));
        let row = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .p(px(2.))
            .pr(px(4.))
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_lg)
            .bg(look.hover)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .child(ringed(use_it, &uses, look.radius_md)),
            )
            .child(measured(format!("{id}/edit"), edit))
            .child(measured(format!("{id}/delete"), delete));
        measured(id.to_string(), row).into_any_element()
    }

    /// Asks whether to delete a template.
    fn deletion(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let template = self.deleting.as_ref()?;
        let keep = Button::new("keep-template", "Cancel deletion");
        let keep = keep.on_click(cx.listener(|templates, _, _, cx| {
            templates.deleting = None;
            cx.notify();
        }));
        let delete = Button::new("delete-template", "Delete template").kind(Kind::Danger);
        let delete =
            delete.on_click(cx.listener(|templates, _, window, cx| templates.delete(window, cx)));
        let asks = div()
            .id("confirm-deletion")
            .role(Role::Group)
            .aria_label("Confirm template deletion")
            .flex_none()
            .p(px(14.))
            .border_1()
            .border_color(look.danger_border)
            .rounded(look.radius_lg)
            .bg(look.danger_soft)
            .child(
                div()
                    .mb(px(12.))
                    .text_size(look.text_base)
                    .leading(look.leading_normal)
                    .child(format!("Delete “{}”?", template.name)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(keep)
                    .child(delete),
            );
        Some(measured("confirm-deletion", asks).into_any_element())
    }

    fn editor(&self, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let name = field("template-name", "Template name", &self.name).labelled();
        let text = text_area("template-text", "Template text", &self.body).rows(8);
        let text = text.labelled().spelled().between(px(64.), px(320.));
        let add = Button::new("add-field", "Add input field").leading(icon("plus", 14.));
        let add =
            add.on_click(cx.listener(|templates, _, window, cx| templates.add_field(window, cx)));
        let mut shown = vec![
            labelled("Template name", name, &look),
            labelled("Template text", text, &look),
            div().flex().flex_none().child(add).into_any_element(),
        ];
        match fields::names(&self.body.read(cx).value()) {
            Err(wrong) => shown.push(trouble(wrong, &look)),
            Ok(names) if names.is_empty() => {}
            Ok(names) => {
                let names = names.into_iter().map(|name| {
                    div()
                        .px(px(8.))
                        .py(px(2.))
                        .border_1()
                        .border_color(look.accent_border)
                        .rounded(look.radius_full)
                        .bg(look.accent_soft)
                        .text_color(look.accent_text)
                        .font_family(look.code.family.clone())
                        .sized(look.text_xs, &look)
                        .child(name)
                });
                let inputs = div()
                    .id("template-inputs")
                    .role(Role::Group)
                    .aria_label("Template inputs")
                    .flex()
                    .flex_none()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(names);
                shown.push(measured("template-inputs", inputs).into_any_element());
            }
        }
        shown.extend(self.error.map(|error| trouble(error, &look)));
        body(shown)
    }

    fn filling(&self, fields: &[Filled], cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let inputs = fields.iter().map(|(name, field)| {
            let id = SharedString::from(format!("template-field/{name}"));
            let area = text_area(id, name.clone(), field).labelled().spelled();
            labelled(name.clone(), area.between(px(64.), px(320.)), &look)
        });
        let mut shown: Vec<AnyElement> = inputs.collect();
        let (preview, wrong) = match self.filled(cx) {
            Ok(text) => (composer::with_draft(&text, cx), None),
            Err(wrong) => (String::new(), Some(wrong)),
        };
        let text = div()
            .px(px(12.))
            .py(px(10.))
            .text_size(look.text_base)
            .leading(look.leading_normal)
            .child(preview);
        let text = scroll_box("template-preview")
            .max_h(px(220.))
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_md)
            .bg(look.hover)
            .child(text);
        let preview = div()
            .flex_none()
            .pt(px(14.))
            .border_t_1()
            .border_color(look.border)
            .child(
                div()
                    .mb(px(8.))
                    .text_color(look.text_muted)
                    .sized(look.text_xs, &look)
                    .weight(600.)
                    .letter_spacing(look.tracking_tight, &look)
                    .child("Message preview"),
            )
            .child(measured("template-preview", text));
        shown.push(preview.into_any_element());
        shown.extend(wrong.map(|wrong| trouble(wrong, &look)));
        body(shown)
    }

    /// What it can do, at its foot.
    fn actions(&self, cx: &mut Context<Self>) -> Div {
        let actions = dialog_actions(cx).flex_none().mt(px(6.));
        let back = |cx: &mut Context<Self>| {
            Button::new("templates/cancel", "Cancel").on_click(cx.listener(
                |templates, _, window, cx| {
                    templates.show(Shows::Library, window, cx);
                },
            ))
        };
        match &self.shows {
            Shows::Library => {
                let new = Button::new("new-template", "New template")
                    .kind(Kind::Primary)
                    .leading(icon("plus", 16.))
                    .track_focus(&self.goes_on);
                actions
                    .child(Button::new("templates/done", "Close").on_click(|_, _, cx| close(cx)))
                    .child(new.on_click(cx.listener(|templates, _, window, cx| {
                        templates.edit(None, window, cx);
                    })))
            }
            Shows::Edit(_) => {
                let wrong = fields::names(&self.body.read(cx).value()).is_err();
                let save = Button::new("save-template", "Save template")
                    .kind(Kind::Primary)
                    .disabled(wrong);
                actions.child(back(cx)).child(save.on_click(cx.listener(
                    |templates, _, window, cx| {
                        templates.save(window, cx);
                    },
                )))
            }
            Shows::Fill(..) => {
                let insert = Button::new("insert-template", "Insert into message")
                    .kind(Kind::Primary)
                    .disabled(self.misses(cx) || self.filled(cx).is_err())
                    .track_focus(&self.goes_on);
                actions.child(back(cx)).child(insert.on_click(cx.listener(
                    |templates, _, window, cx| {
                        templates.insert(window, cx);
                    },
                )))
            }
        }
    }
}

impl Render for Templates {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, shown) = match &self.shows {
            Shows::Library => (TITLE.into(), self.library(window, cx)),
            Shows::Edit(None) => ("New template".into(), self.editor(cx)),
            Shows::Edit(Some(_)) => ("Edit template".into(), self.editor(cx)),
            Shows::Fill(template, fields) => (template.name.clone(), self.filling(fields, cx)),
        };
        let actions = self.actions(cx);
        let dialog = dialog(NAME, title)
            .width(Width::Tall)
            .close_name("Close input templates")
            .on_close(|_, cx| close(cx))
            .child(shown)
            .child(actions);
        if matches!(self.shows, Shows::Library) {
            return dialog;
        }
        let back = Button::icon(
            "templates/back",
            icon("arrow-left", 18.),
            "Back to templates",
        );
        dialog.before(back.on_click(cx.listener(|templates, _, window, cx| {
            templates.show(Shows::Library, window, cx);
        })))
    }
}
