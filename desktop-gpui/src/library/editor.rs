use super::*;

pub(super) struct Editor {
    pub computer: String,
    pub error: Option<String>,
    pub busy: bool,
    pub left: bool,
    pub with_screen: Option<String>,
    parent: Option<String>,
    place: String,
    renaming: Option<(String, String)>,
    label: String,
    back: Key,
}

impl Editor {
    pub fn rename(&self) -> bool {
        self.renaming.is_some()
    }
    pub fn anchor(&self, row: &Row) -> bool {
        self.computer == row.computer
            && if let Some((id, _)) = &self.renaming {
                row.kind == Kind::Group && id == &row.id
            } else if let Some(parent) = &self.parent {
                row.kind == Kind::Group && parent == &row.id
            } else {
                row.kind == Kind::Computer
            }
    }
    pub fn valid(&self, controller: &Controller) -> bool {
        controller.shelf(&self.computer).is_some_and(|s| {
            s.computer.online
                && s.groupable
                && s.computer.owns(&self.place)
                && self.parent.as_ref().is_none_or(|id| s.group(id).is_some())
                && self
                    .renaming
                    .as_ref()
                    .is_none_or(|(id, _)| s.group(id).is_some())
                && self
                    .with_screen
                    .as_ref()
                    .is_none_or(|id| s.screen(id).is_some())
        })
    }
    fn edit(&self, name: String) -> Option<Edit> {
        if name.is_empty() {
            return None;
        }
        if let Some((id, old)) = &self.renaming {
            return (&name != old).then(|| Edit::Rename {
                group: id.clone(),
                name,
            });
        }
        Some(Edit::Create {
            name,
            parent: self.parent.clone(),
            environment: Some(self.place.clone()),
            screen: self.with_screen.clone(),
        })
    }
}

impl Library {
    pub(super) fn add_group(&mut self, row: Row, w: &mut Window, cx: &mut Context<Self>) {
        let parent = match row.kind {
            Kind::Computer => None,
            Kind::Group => Some(row.id.clone()),
            Kind::Screen => row.parent.clone(),
        };
        let Some(host) = self.model.shelf(&row.computer).filter(|s| s.available()) else {
            return;
        };
        let label = if let Some(g) = parent.as_ref().and_then(|id| host.group(id)) {
            format!("New group in {}", g.name)
        } else {
            format!("New group on {}", host.computer.name)
        };
        self.model.reveal(&row.computer, parent.as_deref());
        self.save_folds(cx);
        self.edit_name(
            Editor {
                back: Key::row(&row),
                computer: row.computer,
                place: row.environment,
                label,
                with_screen: (row.kind == Kind::Screen).then_some(row.id),
                parent,
                renaming: None,
                busy: false,
                left: false,
                error: None,
            },
            w,
            cx,
        );
    }

    pub(super) fn rename(&mut self, row: Row, w: &mut Window, cx: &mut Context<Self>) {
        if row.kind != Kind::Group
            || !self
                .model
                .shelf(&row.computer)
                .is_some_and(|s| s.available())
        {
            return;
        }
        self.edit_name(
            Editor {
                back: Key::row(&row),
                computer: row.computer,
                place: row.environment,
                label: format!("Rename {}", row.title),
                parent: row.parent,
                renaming: Some((row.id, row.title)),
                with_screen: None,
                busy: false,
                left: false,
                error: None,
            },
            w,
            cx,
        );
    }

    fn edit_name(&mut self, editor: Editor, w: &mut Window, cx: &mut Context<Self>) {
        if self.editor.as_ref().is_some_and(|e| e.busy) {
            return;
        }
        self.cancel_drag();
        self.menu = None;
        self.overlay_changed(cx);
        let initial = editor
            .renaming
            .as_ref()
            .map(|(_, name)| name.clone())
            .unwrap_or_default();
        self.editor = Some(editor);
        self.focus_next = None;
        self.focus_name = true;
        self.name.update(cx, |input, cx| {
            input.set_value(initial, w, cx);
            input.focus(w, cx);
            input.select_all(w, cx);
        });
        self.rebuild(cx);
    }

    pub(super) fn cancel_name(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = self.editor.take_if(|e| !e.busy) {
            self.focus_name = false;
            self.focus_next = Some(editor.back);
            self.rebuild(cx);
        }
    }

    pub(super) fn commit_name(&mut self, left: bool, _w: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.as_mut().filter(|e| !e.busy) else {
            return;
        };
        let value = self.name.read(cx).value().trim().to_owned();
        let Some(edit) = editor.edit(value) else {
            if left {
                self.editor = None;
                self.focus_name = false;
                self.rebuild(cx);
            } else {
                self.cancel_name(cx);
            }
            return;
        };
        editor.left = left;
        match self.model.change(&editor.computer, edit) {
            Ok(()) => {
                editor.busy = true;
                editor.error = None;
                self.drain(true, cx);
            }
            Err(message) => {
                editor.error = Some(message);
                self.focus_name = true;
                self.rebuild(cx);
            }
        }
    }

    pub(super) fn name_field(&self, left: Pixels) -> Div {
        let Some(editor) = &self.editor else {
            return div();
        };
        let p = palette();
        row().w_full().h(height()).pl(left).child(
            row()
                .relative()
                .flex_1()
                .min_w_0()
                .h(height() - zoom_px(2.))
                .bg(rgb(p.sunken))
                .rounded(radius(7.))
                .px(zoom_px(8.))
                .border_1()
                .border_color(rgba(token_rgba(if editor.error.is_some() {
                    "danger-border"
                } else {
                    "accent-border"
                })))
                .in_focus(|d| {
                    d.shadow(vec![BoxShadow {
                        color: rgba(token_rgba("focus-ring")).into(),
                        offset: Point::default(),
                        blur_radius: px(0.),
                        spread_radius: zoom_px(2.),
                        inset: false,
                    }])
                })
                .children(self.marks.at("name"))
                .child(
                    div().flex_1().min_w_0().child(
                        Input::new(&self.name)
                            .appearance(false)
                            .bordered(false)
                            .readonly(editor.busy)
                            .aria_label(editor.label.clone())
                            .with_size(ControlSize::Size(ui_px(13.) / 0.875)),
                    ),
                )
                .when(editor.busy, |d| d.child(icon("clock", 13., p.muted))),
        )
    }
}
