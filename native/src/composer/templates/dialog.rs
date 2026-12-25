//! The dialog of templates: their list, one being written, and one whose blanks are filled in over the
//! message it would make.
use super::{change, fields};
use crate::{
    composer,
    kit::{
        El, area, cancel, dialog, el, field, go, ib_of, icon, open_dialog, shut_dialog, soft, sure,
        typed_area,
    },
    model::{HasModel, new_id, settings::InputTemplate},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, InteractiveElement as _,
    IntoElement, MouseButton, Render, SharedString, Window,
    base::input::{InputEvent, InputState, TextareaState},
    px,
};
use std::collections::BTreeMap;

/// What lies over the window is called this.
const NAME: &str = "templates-dialog";
/// How high a blank grows with what is written in it.
const BLANK: f32 = 160.;

/// Opens the templates over the chat the window shows.
pub fn open(window: &mut Window, cx: &mut App) {
    let templates = cx.new(|cx| Templates::new(window, cx));
    open_dialog(NAME, templates.clone(), window, cx);
    templates.update(cx, |templates, cx| {
        templates.show(Shows::Library, window, cx)
    });
}

/// Writes the template `id` into the message, once its blanks are filled in where it has any.
pub fn fill(id: &str, window: &mut Window, cx: &mut App) {
    let kept = Templates::kept(cx)
        .iter()
        .find(|template| *template.id == *id)
        .cloned();
    let Some(template) = kept else { return };
    if names(&template).is_empty() {
        return composer::insert(&template.body, cx);
    }
    let templates = cx.new(|cx| Templates::new(window, cx));
    open_dialog(NAME, templates.clone(), window, cx);
    templates.update(cx, |templates, cx| {
        templates.alone = true;
        templates.fill(template, window, cx);
    });
}

fn close(cx: &mut App) {
    shut_dialog(NAME, cx);
    composer::focus(cx);
}

fn names(template: &InputTemplate) -> Vec<String> {
    fields::names(&template.body).unwrap_or_default()
}

/// A blank being filled in: its name, and what is written for it.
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
    /// It was opened to fill in one of them alone, and shows no list.
    alone: bool,
    error: Option<&'static str>,
    /// The button that goes on, which has the keyboard where there is nothing to write in.
    goes_on: FocusHandle,
}

/// `name` over its field.
fn labelled(name: impl Into<SharedString>, field: El) -> El {
    el("label.f")
        .child(el("span").child(name.into()))
        .child(field)
}

fn trouble(text: &'static str) -> El {
    el("p.error")
        .key("template-error")
        .role("alert")
        .child(text)
}

fn capital(name: &str) -> String {
    let mut letters = name.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

impl Templates {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let line = |placeholder: &'static str, window: &mut Window, cx: &mut Context<Self>| {
            let line = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
            cx.observe(&line, |_, _, cx| cx.notify()).detach();
            line
        };
        let query = line("Find", window, cx);
        let name = line("", window, cx);
        cx.subscribe_in(&name, window, |templates, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                templates.save(window, cx);
            }
        })
        .detach();
        let body = Self::area(window, cx);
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
            alone: false,
            error: None,
            goes_on: cx.focus_handle().tab_stop(true),
        }
    }

    fn area(window: &mut Window, cx: &mut Context<Self>) -> Entity<TextareaState> {
        let area = cx.new(|cx| TextareaState::new(window, cx));
        cx.observe(&area, |_, _, cx| cx.notify()).detach();
        area
    }

    /// What of it has the keyboard first.
    fn first(&self, cx: &App) -> FocusHandle {
        match &self.shows {
            Shows::Library => self.query.focus_handle(cx),
            Shows::Edit(_) => self.name.focus_handle(cx),
            Shows::Fill(_, blanks) => match blanks.first() {
                Some((_, blank)) => blank.focus_handle(cx),
                None => self.goes_on.clone(),
            },
        }
    }

    fn show(&mut self, shows: Shows, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.shows = shows;
        self.first(cx).focus(window, cx);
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
        // A new one begins with what is written in the message.
        let written = template.clone().unwrap_or_else(|| InputTemplate {
            body: composer::written(cx)
                .map(|own| own.text.clone())
                .unwrap_or_default(),
            ..InputTemplate::default()
        });
        self.name
            .update(cx, |name, cx| name.set_value(written.name, window, cx));
        self.body
            .update(cx, |body, cx| body.set_value(written.body, window, cx));
        self.show(Shows::Edit(template), window, cx);
    }

    /// Goes on with `template`: to its blanks, or right into the message where it has none.
    fn take(&mut self, template: InputTemplate, window: &mut Window, cx: &mut Context<Self>) {
        if !names(&template).is_empty() {
            return self.fill(template, window, cx);
        }
        composer::insert(&template.body, cx);
        close(cx);
    }

    fn fill(&mut self, template: InputTemplate, window: &mut Window, cx: &mut Context<Self>) {
        let blanks = names(&template).into_iter();
        let blanks = blanks.map(|name| (SharedString::from(name), Self::area(window, cx)));
        let blanks = blanks.collect();
        self.show(Shows::Fill(template, blanks), window, cx);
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
            Ok(()) => {
                self.query
                    .update(cx, |query, cx| query.set_value("", window, cx));
                self.show(Shows::Library, window, cx);
            }
            Err(error) => self.error = Some(error),
        }
        cx.notify();
    }

    /// Adds a blank where the caret is, its name selected to be written over.
    fn add_blank(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.body.update(cx, |body, cx| {
            let name = fields::another(&body.value());
            let at = body.selected_range().start + 2;
            body.replace(format!("{{{{{name}}}}}"), window, cx);
            body.set_selected_range(at..at + name.len(), cx);
            body.focus(window, cx);
        });
    }

    /// What the template being filled in comes to. `shown`: a blank nothing is written for yet shows as
    /// dots.
    fn filled(&self, shown: bool, cx: &App) -> Result<String, &'static str> {
        let Shows::Fill(template, blanks) = &self.shows else {
            return Ok(String::new());
        };
        let values: BTreeMap<String, String> = blanks
            .iter()
            .map(|(name, blank)| {
                let value = blank.read(cx).value().to_string();
                let value = if shown && value.is_empty() {
                    "…".into()
                } else {
                    value
                };
                (name.to_string(), value)
            })
            .collect();
        fields::filled(&template.body, &values)
    }

    /// Whether a blank has nothing written in it.
    fn misses(&self, cx: &App) -> bool {
        let Shows::Fill(_, blanks) = &self.shows else {
            return true;
        };
        blanks
            .iter()
            .any(|(_, blank)| blank.read(cx).value().trim().is_empty())
    }

    fn insert(&mut self, cx: &mut Context<Self>) {
        if self.misses(cx) {
            return;
        }
        if let Ok(text) = self.filled(false, cx) {
            composer::insert(&text, cx);
            close(cx);
        }
    }

    fn does(
        cx: &Context<Self>,
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> impl Fn(&crate::kit::Press, &mut Window, &mut App) + 'static {
        let own = cx.weak_entity();
        move |_, window, cx| {
            let _ = own.update(cx, |own, cx| act(own, window, cx));
        }
    }

    fn row(&self, template: InputTemplate, cx: &mut Context<Self>) -> El {
        let key = |part: &str| SharedString::from(format!("template/{}{part}", template.id));
        let words = el("span.name")
            .child(el("span").child(template.name.clone()))
            .child(el("small").child(template.body.replace('\n', " ")));
        let (taken, edited) = (template.clone(), template.clone());
        let takes = Self::does(cx, move |own, window, cx| {
            own.take(taken.clone(), window, cx)
        });
        let edits = Self::does(cx, move |own, window, cx| {
            own.edit(Some(edited.clone()), window, cx);
        });
        el("div.line")
            .key(key(""))
            .child(
                el("button.line-in")
                    .key(key("/use"))
                    .says(template.name.clone())
                    .child(words)
                    .press(takes),
            )
            .child(
                ib_of("pencil", 14., "Edit")
                    .says(format!("Edit {}", template.name))
                    .key(key("/edit"))
                    .press(edits),
            )
    }

    fn library(&self, cx: &mut Context<Self>) -> Vec<El> {
        let kept = Self::kept(cx).to_vec();
        let sought = self.query.read(cx).value().to_lowercase();
        let none = match kept.is_empty() {
            true => "No templates yet.",
            false => "No template by that name.",
        };
        let holds = |template: &InputTemplate| {
            let text = format!("{}{}", template.name, template.body).to_lowercase();
            text.contains(&sought)
        };
        let found = kept.into_iter().filter(holds);
        let rows: Vec<El> = found.map(|template| self.row(template, cx)).collect();
        let none = rows.is_empty().then(|| el("p.none").child(none));
        let find = field(&self.query, "Find a template").key("template-search");
        [find].into_iter().chain(rows).chain(none).collect()
    }

    fn editor(&self, cx: &mut Context<Self>) -> Vec<El> {
        let wrong = fields::names(&self.body.read(cx).value())
            .err()
            .or(self.error);
        let name = field(&self.name, "Name").key("template-name");
        let text = area(&self.body, "Text", 7).key("template-text");
        let fields = [labelled("Name", name), labelled("Text", text)];
        fields.into_iter().chain(wrong.map(trouble)).collect()
    }

    fn filling(&self, blanks: &[Filled], cx: &mut Context<Self>) -> Vec<El> {
        let fields = blanks.iter().map(|(name, blank)| {
            let focuses = blank.clone();
            let own = typed_area(blank, name.clone())
                .rows(1)
                .grows(px(BLANK))
                .spelled();
            let own = el("textarea.field")
                .key(SharedString::from(format!("template-field/{name}")))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    focuses.focus_handle(cx).focus(window, cx);
                    window.prevent_default();
                })
                .child(own);
            labelled(capital(name), own)
        });
        let shown = match self.filled(true, cx) {
            Ok(text) => el("p.d-preview").key("template-preview").child(text),
            Err(wrong) => trouble(wrong),
        };
        fields.chain([shown]).collect()
    }

    /// What it can do, at its foot.
    fn foot(&self, cx: &mut Context<Self>) -> Vec<El> {
        match &self.shows {
            Shows::Library => {
                let new = el("button.soft")
                    .key("new-template")
                    .child(icon("plus", 14.));
                let writes = Self::does(cx, |own, window, cx| own.edit(None, window, cx));
                vec![new.child("New template").press(writes)]
            }
            Shows::Edit(previous) => {
                let ready = !self.name.read(cx).value().trim().is_empty()
                    && !self.body.read(cx).value().trim().is_empty();
                let mut foot = Vec::new();
                if let Some(template) = previous.clone() {
                    let own = cx.entity();
                    let delete = soft("Delete").class("danger").key("delete-template");
                    foot.push(delete.press(move |_, window, cx| {
                        let (own, template) = (own.clone(), template.clone());
                        let title = format!("Delete “{}”?", template.name);
                        let deletes = move |window: &mut Window, cx: &mut App| {
                            own.update(cx, |own, cx| {
                                match change(None, Some(&template), cx) {
                                    Ok(()) => own.show(Shows::Library, window, cx),
                                    Err(error) => own.error = Some(error),
                                }
                                cx.notify();
                            });
                        };
                        sure(title, "Delete").danger().ask(deletes, window, cx);
                    }));
                    foot.push(el("span.gap"));
                }
                let blank = Self::does(cx, |own, window, cx| own.add_blank(window, cx));
                foot.push(soft("Add a blank").key("add-field").press(blank));
                let saves = Self::does(cx, |own, window, cx| own.save(window, cx));
                foot.push(
                    go("Save")
                        .key("save-template")
                        .disabled(!ready)
                        .press(saves),
                );
                foot
            }
            Shows::Fill(..) => {
                let off = self.misses(cx) || self.filled(false, cx).is_err();
                let inserts = Self::does(cx, |own, _, cx| own.insert(cx));
                vec![
                    cancel("Cancel", |_, cx| close(cx)),
                    go("Into the message")
                        .key("insert-template")
                        .focused_by(&self.goes_on)
                        .disabled(off)
                        .press(inserts),
                ]
            }
        }
    }
}

impl Render for Templates {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, body) = match &self.shows {
            Shows::Library => ("Templates".into(), self.library(cx)),
            Shows::Edit(None) => ("New template".into(), self.editor(cx)),
            Shows::Edit(Some(_)) => ("Template".into(), self.editor(cx)),
            Shows::Fill(template, blanks) => (template.name.clone(), self.filling(blanks, cx)),
        };
        let first = self.first(cx);
        let mut whole = dialog(NAME, title)
            .first(&first)
            .on_close(|_, cx| close(cx));
        if !matches!(self.shows, Shows::Library) && !self.alone {
            let own = cx.weak_entity();
            whole = whole.back(move |window, cx| {
                let _ = own.update(cx, |own, cx| own.show(Shows::Library, window, cx));
            });
        }
        let foot = self.foot(cx);
        let whole = whole.children(body);
        foot.into_iter()
            .fold(whole, |whole, own| whole.foot(own))
            .draw(window, cx)
    }
}
