//! Temporary inputs are owned by one modal in one chat. Definitions alone
//! enter metadata. A save checks the selected original again and rolls back
//! only its own version if the asynchronous store refuses a write.
use super::*;
mod view;
use super::template::{self, Pattern, Template};
use crate::controls::{self, ButtonKind};

#[derive(PartialEq, Eq)]
enum PageMode {
    Library,
    Edit,
    Fill,
}
pub(super) struct Dialog {
    owner: String,
    query: Entity<InputState>,
    name: Entity<InputState>,
    body: Entity<TextareaState>,
    pattern: Result<Pattern, String>,
    values: Vec<Entity<TextareaState>>,
    selected: Option<Template>,
    removing: Option<Template>,
    mode: PageMode,
    busy: Option<String>,
    error: Option<String>,
    scroll: ScrollHandle,
    first: FocusHandle,
}
impl Dialog {
    fn clear(&mut self) {
        self.mode = PageMode::Library;
        self.error = None;
        self.removing = None;
        self.values.clear();
        self.selected = None;
        self.scroll = ScrollHandle::new();
        self.pattern = Ok(Pattern::default());
    }
    fn title(&self) -> String {
        match self.mode {
            PageMode::Library => "Input templates".to_owned(),
            PageMode::Edit => (if self.selected.is_some() {
                "Edit template"
            } else {
                "New template"
            })
            .to_owned(),
            PageMode::Fill => self
                .selected
                .as_ref()
                .map(|s| s.name.clone())
                .unwrap_or_default(),
        }
    }
    fn valid(&self, cx: &App) -> bool {
        self.busy.is_none()
            && self.pattern.is_ok()
            && self
                .values
                .iter()
                .all(|v| !v.read(cx).value().trim().is_empty())
    }
    fn result(&self, cx: &App) -> Option<String> {
        let t = self.selected.as_ref()?;
        let p = self.pattern.as_ref().ok()?;
        if self.mode != PageMode::Fill || p.names.len() != self.values.len() {
            return None;
        }
        let fields = self
            .values
            .iter()
            .map(|v| v.read(cx).value())
            .collect::<Vec<_>>();
        Some(p.render(&t.body, |i| fields[i].to_string()))
    }
}
impl Studio {
    pub(in crate::workspace) fn open_templates(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let query = cx.new(|cx| InputState::new(w, cx).placeholder("Search templates"));
        let name = cx.new(|cx| InputState::new(w, cx).placeholder("e.g. Review a change"));
        let body = cx.new(|cx| {
            TextareaState::new(w, cx)
                .placeholder("Review {{change}}. Focus on {{areas to check}}.")
                .auto_grow(8, 8)
        });
        cx.subscribe_in(&query, w, |s, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(dialog) = &mut s.ws_mut().writing.templates
            {
                dialog.scroll.set_offset(Point::default());
            }
            cx.notify();
        })
        .detach();
        cx.subscribe_in(&name, w, |s, _, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::PressEnter { .. })
                && s.ws().panel == Some(Panel::Templates)
            {
                s.save_template(w, cx);
            }
            cx.notify();
        })
        .detach();
        cx.subscribe_in(&body, w, |s, editor, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(dialog) = &mut s.ws_mut().writing.templates
            {
                dialog.pattern = template::parse(&editor.read(cx).value());
                dialog.error = None;
            }
            cx.notify();
        })
        .detach();
        let ws = self.ws_mut();
        ws.writing.templates = Some(Dialog {
            owner: ws.active.clone(),
            query,
            name,
            body,
            mode: PageMode::Library,
            pattern: Ok(Pattern::default()),
            values: Vec::new(),
            selected: None,
            removing: None,
            busy: None,
            error: None,
            scroll: ScrollHandle::new(),
            first: cx.focus_handle(),
        });
        self.back_to_library(w, cx);
    }
    pub(in crate::workspace) fn leaving_templates(&mut self) -> bool {
        let ws = self.ws_mut();
        if ws.panel == Some(Panel::Templates)
            && ws
                .writing
                .templates
                .as_ref()
                .is_some_and(|d| d.busy.is_some())
        {
            return false;
        }
        ws.writing.templates = None;
        true
    }
    pub(super) fn trim_templates(&mut self) {
        let ws = self.ws_mut();
        if ws.panel != Some(Panel::Templates)
            || ws.page != Page::Chats
            || ws
                .writing
                .templates
                .as_ref()
                .is_none_or(|d| d.owner != ws.active)
        {
            ws.writing.templates = None;
            if ws.panel == Some(Panel::Templates) {
                ws.panel = None;
            }
        }
    }
    fn back_to_library(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        let Some(d) = ws.writing.templates.as_mut().filter(|d| d.busy.is_none()) else {
            return;
        };
        d.clear();
        if ws.store.meta.list("inputTemplates").is_empty() {
            d.first.focus(w, cx);
        } else {
            d.query.update(cx, |e, cx| e.focus(w, cx));
        }
        cx.notify();
    }
    fn template_mode(
        &mut self,
        item: Option<Template>,
        fill: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self
            .ws_mut()
            .writing
            .templates
            .as_mut()
            .filter(|d| d.busy.is_none())
        else {
            return;
        };
        d.clear();
        let body = item.as_ref().map_or("", |v| v.body.as_str());
        d.pattern = template::parse(body);
        if fill {
            d.mode = PageMode::Fill;
            if let Ok(pattern) = &d.pattern {
                for field in &pattern.names {
                    let state = cx.new(|cx| {
                        TextareaState::new(w, cx)
                            .placeholder(format!("Enter {field}"))
                            .auto_grow(2, 2)
                    });
                    cx.subscribe(&state, |_, _, _: &InputEvent, cx| cx.notify())
                        .detach();
                    d.values.push(state);
                }
            }
            if let Some(first) = d.values.first() {
                first.update(cx, |e, cx| e.focus(w, cx));
            } else {
                d.first.focus(w, cx);
            }
        } else {
            d.mode = PageMode::Edit;
            d.name.update(cx, |e, cx| {
                e.set_value(
                    item.as_ref().map(|t| t.name.clone()).unwrap_or_default(),
                    w,
                    cx,
                );
                e.focus(w, cx);
            });
            d.body.update(cx, |e, cx| {
                e.set_value(body.to_string(), w, cx);
                e.set_selected_range(body.len()..body.len(), cx);
            });
        }
        d.selected = item;
        cx.notify();
    }
    fn add_template_field(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self
            .ws_mut()
            .writing
            .templates
            .as_mut()
            .filter(|d| d.mode == PageMode::Edit && d.busy.is_none())
        else {
            return;
        };
        let name = d
            .pattern
            .as_ref()
            .map(|v| v.next_name())
            .unwrap_or_else(|_| "input 1".into());
        d.pattern = d.body.update(cx, |e, cx| {
            let pos = e.selected_range().start + 2;
            e.replace(format!("{{{{{name}}}}}"), w, cx);
            e.set_selected_range(pos..pos + name.len(), cx);
            e.focus(w, cx);
            template::parse(&e.value())
        });
        d.error = None;
        cx.notify();
    }
    fn template_problem(&mut self, e: String, cx: &mut Context<Self>) {
        if let Some(dialog) = &mut self.ws_mut().writing.templates {
            dialog.error = Some(e);
        }
        cx.notify();
    }
    fn save_template(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        let Some(d) = ws
            .writing
            .templates
            .as_ref()
            .filter(|d| d.owner == ws.active && d.busy.is_none())
        else {
            return;
        };
        if let Some(error) = &ws.sync.fault {
            self.template_problem(error.clone(), cx);
            return;
        }
        let writing = match d.mode {
            PageMode::Edit => Template::new(
                d.selected.as_ref(),
                &d.name.read(cx).value(),
                &d.body.read(cx).value(),
            )
            .map(|t| (d.selected.as_ref(), Some(t))),
            PageMode::Library if d.removing.is_some() => Ok((d.removing.as_ref(), None)),
            _ => return,
        };
        let prior = ws.store.meta.extra.get("inputTemplates").cloned();
        let next = writing.and_then(|(base, next)| {
            template::edit(ws.store.meta.list("inputTemplates"), base, next)
        });
        let next = match next {
            Ok(next) => next,
            Err(e) => {
                self.template_problem(e, cx);
                return;
            }
        };
        let ticket = new_id();
        let ws = self.ws_mut();
        if let Some(d) = &mut ws.writing.templates {
            d.busy = Some(ticket.clone());
            d.error = None;
        }
        ws.store
            .meta_mut()
            .extra
            .insert("inputTemplates".into(), next.clone());
        self.after_save(
            w,
            cx,
            Box::new(move |s, result, w, cx| {
                let ws = s.ws_mut();
                if result.is_err() && ws.store.meta.extra.get("inputTemplates") == Some(&next) {
                    let meta = ws.store.meta_mut();
                    if let Some(prior) = prior {
                        meta.extra.insert("inputTemplates".into(), prior);
                    } else {
                        meta.extra.remove("inputTemplates");
                    }
                }
                let Some(d) = ws
                    .writing
                    .templates
                    .as_mut()
                    .filter(|d| d.busy.as_ref() == Some(&ticket))
                else {
                    return;
                };
                d.busy = None;
                if let Err(e) = result {
                    d.error = Some(e);
                } else {
                    if d.mode == PageMode::Edit {
                        d.query
                            .update(cx, |e, cx| e.set_value(String::new(), w, cx));
                    }
                    s.back_to_library(w, cx);
                }
                cx.notify();
            }),
        );
    }
    fn insert_template(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        let Some(d) = ws
            .writing
            .templates
            .as_ref()
            .filter(|d| d.owner == ws.active && d.valid(cx))
        else {
            return;
        };
        let Some(content) = d.result(cx) else {
            return;
        };
        let current = ws.drafts.text(&ws.key());
        let start = current.len();
        let value = template::append(current, &content);
        self.dismiss_panel(w, cx);
        self.splice_text(start..start, &value[start..], value.len(), None, w, cx);
    }
}
