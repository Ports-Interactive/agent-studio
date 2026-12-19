use super::*;
use controls::{Choice, FooterPressed, Opened, Picked, Picker};
use studio_domain::Provider;

pub(super) type Notes = Rc<std::cell::RefCell<HashMap<SharedString, SharedString>>>;

pub(super) fn picker(
    trigger: Rc<Cell<(bool, bool)>>,
    notes: Notes,
    w: &mut Window,
    cx: &mut Context<Repositories>,
) -> Entity<Picker> {
    let entity = cx.new(|cx| {
        Picker::new("Branch", w, cx)
            .searchable(true)
            .icon_only(true)
            .fallback_to_first(false)
            .heading("Find a branch")
            .empty_message("No branches")
            .width(380.)
            .render_aside(96., move |choice, _| {
                label(
                    notes.borrow().get(&choice.id).cloned().unwrap_or_default(),
                    12.,
                    palette().muted,
                )
                .truncate()
                .into_any_element()
            })
            .render_trigger(move |_, _| {
                let (apart, accent) = trigger.get();
                let p = palette();
                let color = if accent { p.accent_text } else { p.sub };
                if apart {
                    worktree_glyph(16., color)
                } else {
                    icon("git-branch", 16., color)
                }
                .into_any_element()
            })
    });
    cx.subscribe(&entity, |s, _, _: &Opened, cx| s.refresh(cx))
        .detach();
    cx.subscribe(&entity, |s, _, e: &Picked, cx| {
        let Some(scope) = &mut s.scope else { return };
        let Some(repo) = &s.showing else { return };
        if !repo
            .branches
            .iter()
            .any(|b| b.name.as_str() == e.id.as_ref())
        {
            return;
        }
        scope.choice.branch =
            (repo.current.as_deref() != Some(e.id.as_ref())).then(|| e.id.to_string());
        s.changed(false, cx);
    })
    .detach();
    cx.subscribe(&entity, |s, _, _: &FooterPressed, cx| {
        let Some(scope) = &mut s.scope else { return };
        if scope.start_folder().is_none() {
            return;
        }
        scope.choice.worktree = Some(!scope.apart());
        s.changed(true, cx);
    })
    .detach();
    cx.observe(&entity, |s, _, cx| s.overlay_changed(cx))
        .detach();
    entity
}

#[derive(PartialEq, Eq, Hash)]
pub(super) struct LabelKey(Provider, Option<String>, String, String, bool, bool);
impl LabelKey {
    fn from(s: &Settings) -> Self {
        Self(
            s.provider,
            s.connection_id.clone(),
            s.model.clone(),
            s.reasoning.clone(),
            s.flag("persistent"),
            s.flag("fastMode"),
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RunLabel {
    pub model: String,
    pub provider: Provider,
    pub label: String,
    pub account: Option<(String, String)>,
}

fn effort(value: &str) -> String {
    match value {
        "xhigh" => "Extra high".into(),
        "max" => "Max".into(),
        _ => {
            let mut chars = value.chars();
            chars
                .next()
                .map(|first| format!("{}{}", first.to_uppercase(), chars.as_str()))
                .unwrap_or_default()
        }
    }
}

impl RunLabel {
    pub fn new(s: &Settings, display: &str, account: Option<(String, String)>) -> Self {
        let model = if !display.is_empty() {
            display
        } else if !s.model.is_empty() {
            &s.model
        } else {
            s.provider.name()
        };
        let effort = if s.flag("persistent") {
            "Persistent".into()
        } else {
            effort(&s.reasoning)
        };
        let mut label = model.to_owned();
        if !effort.is_empty() {
            label.push_str(" · ");
            label.push_str(&effort)
        }
        if s.flag("fastMode") {
            label.push_str(" · Fast")
        }
        Self {
            model: model.into(),
            provider: s.provider,
            label,
            account,
        }
    }
    pub fn with_fleet(s: &Settings, display: &str, fleet: &Fleet, colors: &[Value]) -> Self {
        let account = s
            .connection_id
            .as_deref()
            .and_then(|id| fleet.owner(id))
            .map(|account| {
                let color = colors
                    .iter()
                    .find(|v| v["accountId"] == account.id)
                    .and_then(|v| v["color"].as_str())
                    .unwrap_or("gray");
                (account.name.clone(), color.to_string())
            });
        Self::new(s, display, account)
    }
    pub(super) fn mark(&self, shape: MarkShape) -> Div {
        model_mark(&self.model, self.provider.id(), None, shape)
    }
    pub(super) fn dot(&self, id: impl Into<ElementId>) -> Option<Stateful<Div>> {
        let (name, color) = self.account.as_ref()?;
        let name = name.clone();
        let token_name = match color.as_str() {
            "red" | "orange" | "yellow" | "green" | "teal" | "blue" | "violet" | "pink"
            | "brown" => color.as_str(),
            _ => "gray",
        };
        let tint = token(&format!("account-{token_name}"));
        Some(
            div()
                .id(id)
                .flex_none()
                .rounded_full()
                .size(control_px(9.))
                .bg(rgb(tint))
                .border_1()
                .border_color(rgb(mix_oklab(tint, palette().txt, 0.14)))
                .aria_label(name.clone())
                .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx)),
        )
    }
}

impl Repositories {
    pub fn set_names(
        &mut self,
        meta: &Meta,
        display: impl Fn(&Settings) -> String,
        cx: &mut Context<Self>,
    ) {
        let mut labels = HashMap::new();
        if let Some(scope) = &self.scope {
            for s in scope.selections().chain(std::iter::once(&scope.settings)) {
                labels.entry(LabelKey::from(s)).or_insert_with(|| {
                    RunLabel::with_fleet(s, &display(s), &meta.fleet, meta.list("accountColors"))
                });
            }
        }
        if labels != self.labels {
            self.labels = labels;
            cx.notify();
        }
    }

    fn run_label(&self, s: &Settings) -> RunLabel {
        self.labels
            .get(&LabelKey::from(s))
            .cloned()
            .unwrap_or_else(|| RunLabel::new(s, "", None))
    }

    fn changed(&mut self, remember: bool, cx: &mut Context<Self>) {
        if let Some(scope) = &self.scope {
            cx.emit(RepositoryEvent::Changed {
                draft: scope.draft.clone(),
                choice: scope.choice.clone(),
                runs: scope.runs.clone(),
                remember,
            });
        }
        self.drain(cx);
    }

    pub(super) fn sync_picker(&mut self, cx: &mut Context<Self>) {
        let current = self
            .scope
            .as_ref()
            .and_then(Scope::start_folder)
            .and_then(|f| self.controller.at(f))
            .filter(|repo| repo.repository)
            .cloned();
        let (Some(scope), Some(repository)) = (&self.scope, current) else {
            if self.showing.take().is_some() {
                self.notes.borrow_mut().clear();
                self.picker.update(cx, |p, cx| {
                    p.dismiss(cx);
                    p.set_options(vec![], "", cx);
                    p.set_tooltip(None, cx);
                });
            }
            return;
        };
        let apart = scope.apart();
        let selected = repository.starting(&scope.choice);
        let accent = apart || (selected.is_some() && selected != repository.current.as_deref());
        self.trigger.set((apart, accent));
        let replace = self
            .showing
            .as_ref()
            .is_none_or(|prev| !Arc::ptr_eq(prev, &repository));
        let disabled = self.preparing(&scope.draft).is_some() || self.dialog_visible();
        self.picker.update(cx, |p, cx| {
            if replace {
                let mut notes = self.notes.borrow_mut();
                notes.clear();
                let options = repository
                    .branches
                    .iter()
                    .map(|branch| {
                        let mut choice = Choice::new(branch.name.clone(), branch.name.clone());
                        let note = branch.note(&repository);
                        if !note.is_empty() {
                            notes.insert(choice.id.clone(), note.to_owned().into());
                        }
                        if let Some(path) = &branch.worktree {
                            choice = choice.title(path.clone());
                        }
                        choice
                    })
                    .collect();
                p.set_options(options, selected.unwrap_or_default(), cx);
            } else if p.selected().map(|c| c.id.as_ref()) != selected {
                p.set_selected(selected.unwrap_or_default(), cx);
            }
            p.set_tooltip(Some(repository.tip(&scope.choice, apart).into()), cx);
            p.set_footer_toggle("Worktree", apart, cx);
            p.set_disabled(disabled, cx);
            p.set_accent(accent, cx);
        });
        self.showing = Some(repository);
    }

    pub fn tool_count(&self) -> usize {
        usize::from(self.showing.is_some()) + usize::from(self.scope.is_some())
    }

    /// The phone composer fits the command row to the available width. Keep
    /// the picker trigger, hit area and comparison action in the same grid.
    pub fn set_compact_size(&mut self, requested: Option<Size<Pixels>>, cx: &mut Context<Self>) {
        let height = controls::button_height();
        let compact = requested.unwrap_or_else(|| size(height, height));
        if self.compact_size == Some(compact) {
            return;
        }
        self.compact_size = Some(compact);
        self.picker
            .update(cx, |p, cx| p.set_compact_size(Some(compact), cx));
        cx.notify();
    }

    pub fn branch_button(&self, _cx: &Context<Self>) -> Option<AnyElement> {
        self.showing.as_ref()?;
        Some(
            div()
                .relative()
                .size(controls::button_height())
                .when_some(self.compact_size, |d, s| d.w(s.width).h(s.height))
                .flex_none()
                .child(self.picker.clone())
                .children(self.marks.at("branch"))
                .into_any_element(),
        )
    }

    pub fn worktree_indicator(chat: &Chat, phone: bool) -> Option<AnyElement> {
        if phone {
            return None;
        }
        let tree = ChatWorktree::read(chat)?;
        let location = chat.location.as_ref()?;
        let tip = format!("{} · {}", tree.branch, location.path);
        Some(
            center()
                .id("chat-tree")
                .aria_label(tip.clone())
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                .size(controls::button_height())
                .flex_none()
                .child(worktree_glyph(16., palette().muted))
                .into_any_element(),
        )
    }

    pub fn toggle_compare(&mut self, cx: &mut Context<Self>) {
        let Some(scope) = self.scope.as_mut() else {
            return;
        };
        if self.controller.preparing(&scope.draft).is_some() {
            return;
        }
        scope.runs = scope.runs.is_none().then(|| Runs::new(&scope.settings));
        if let Some(folder) = scope.start_folder() {
            self.controller.refresh(folder);
        }
        self.changed(false, cx);
    }

    pub fn compare_button(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let scope = self.scope.as_ref()?;
        let p = palette();
        let on = scope.runs.is_some();
        let button = command("compare", "Compare", ButtonKind::Quiet)
            .relative()
            .size(controls::button_height())
            .when_some(self.compact_size, |d, s| d.w(s.width).h(s.height))
            .flex_none()
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .when(on, |d| d.bg(rgba(token_rgba("accent-soft"))))
            .child(compare_glyph(16., if on { p.accent_text } else { p.sub }))
            .children(self.marks.at("compare"))
            .tooltip(|w, cx| Tooltip::new("Compare").build(w, cx));
        Some(
            if self.preparing(&scope.draft).is_some() {
                disabled(button)
            } else {
                button.on_click(cx.listener(|s, _, _, cx| s.toggle_compare(cx)))
            }
            .into_any_element(),
        )
    }

    fn edit_runs(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Runs, &Settings)) {
        let Some(scope) = self.scope.as_mut() else {
            return;
        };
        if self.controller.preparing(&scope.draft).is_some() {
            return;
        }
        let Some(runs) = scope.runs.as_mut() else {
            return;
        };
        edit(runs, &scope.settings);
        self.changed(false, cx);
    }

    pub fn runs_row(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let scope = self.scope.as_ref()?;
        let runs = scope.runs.as_ref()?;
        let p = palette();
        let busy = self.preparing(&scope.draft).is_some();
        let mut list = row().flex_wrap().gap(zoom_px(6.)).w_full().min_w_0();
        let height = control_px(if touch_controls() { 40. } else { 28. });
        for (i, choice) in runs.choices.iter().enumerate() {
            let run = self.run_label(&choice.settings);
            let count = choice.count;
            let change = |more: bool| {
                let (glyph, name, mark) = if more {
                    ("plus", "One run more", "plus")
                } else {
                    ("minus", "One run fewer", "minus")
                };
                let control = command(
                    (glyph, i),
                    format!("{name} of {}", run.label),
                    ButtonKind::Quiet,
                )
                .relative()
                .size(height - zoom_px(3.))
                .flex_none()
                .child(icon(glyph, 12., p.sub))
                .children(self.marks.item(mark, i));
                if busy {
                    return disabled(control);
                }
                let id = choice.id.clone();
                control.on_click(cx.listener(move |s, _, _, cx| {
                    s.edit_runs(cx, |runs, _| {
                        if let Some(choice) = runs.choices.iter().find(|c| c.id == id) {
                            let next = if more {
                                choice.count.saturating_add(1)
                            } else {
                                choice.count.saturating_sub(1)
                            };
                            runs.set_count(&id, next);
                        }
                    })
                }))
            };
            list = list.child(
                row()
                    .max_w_full()
                    .min_w_0()
                    .h(height)
                    .px(zoom_px(5.))
                    .gap(zoom_px(5.))
                    .rounded(radius(7.))
                    .border_1()
                    .bg(rgb(p.sheet))
                    .border_color(rgb(p.line))
                    .child(run.mark(MarkShape::Chip))
                    .child(label(run.label.clone(), 12., p.txt).min_w_0().truncate())
                    .children(run.dot(("compare-account", i)))
                    .child(
                        row()
                            .flex_none()
                            .child(change(false))
                            .child(label(format!("×{count}"), 12., p.sub))
                            .child(change(true)),
                    ),
            );
        }
        let next = self.run_label(&scope.settings);
        let add = command(
            "compare-add",
            format!("Add {}", next.label),
            ButtonKind::Secondary,
        )
        .relative()
        .h(height)
        .max_w_full()
        .gap(zoom_px(6.))
        .px(zoom_px(8.))
        .child(icon("plus", 13., p.sub))
        .child(next.mark(MarkShape::Chip))
        .child(label(next.label, 12., p.sub).min_w_0().truncate())
        .children(self.marks.at("add"));
        list = list.child(if busy {
            disabled(add)
        } else {
            add.on_click(
                cx.listener(|s, _, _, cx| s.edit_runs(cx, |runs, current| runs.add(current))),
            )
        });
        let sequence = runs.one_at_a_time;
        let toggle = command("comparison-serial", "One at a time", ButtonKind::Quiet)
            .role(Role::CheckBox)
            .aria_toggled(if sequence {
                Toggled::True
            } else {
                Toggled::False
            })
            .gap(zoom_px(7.))
            .relative()
            .min_h(height)
            .child(
                center()
                    .size(control_px(15.))
                    .flex_none()
                    .rounded(radius(4.))
                    .border_1()
                    .border_color(rgb(if sequence { p.accent_strong } else { p.dim }))
                    .when(sequence, |d| {
                        d.bg(rgb(p.accent)).child(icon("check", 12., p.accent_fg))
                    }),
            )
            .child(label("One at a time", 12., p.sub))
            .children(self.marks.at("serial"));
        let toggle = if busy {
            disabled(toggle)
        } else {
            toggle.on_click(cx.listener(|s, _, _, cx| {
                s.edit_runs(cx, |runs, _| runs.one_at_a_time = !runs.one_at_a_time)
            }))
        };
        let total = runs.total();
        Some(
            col()
                .w_full()
                .min_w_0()
                .gap(zoom_px(6.))
                .px(zoom_px(10.))
                .pt(zoom_px(8.))
                .pb(zoom_px(6.))
                .border_b_1()
                .border_color(rgb(p.line))
                .child(list)
                .child(
                    row()
                        .w_full()
                        .flex_wrap()
                        .gap(zoom_px(8.))
                        .justify_between()
                        .child(toggle)
                        .child(label(
                            format!("{total} {}", if total == 1 { "run" } else { "runs" }),
                            12.,
                            if total < 2 { p.orange } else { p.muted },
                        )),
                )
                .into_any_element(),
        )
    }

    pub fn starting(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let draft = self.scope.as_ref()?.draft.clone();
        let start = self.preparing(&draft)?;
        let p = palette();
        let status = start.status();
        if status.is_empty() {
            return None;
        }
        Some(
            row()
                .w_full()
                .min_w_0()
                .gap(zoom_px(6.))
                .px(zoom_px(10.))
                .child(spinning(!cx.reduce_motion(), p.muted))
                .child(label(status, 12., p.sub).min_w_0().truncate())
                .when(start.scope.apart(), |d| {
                    d.child(
                        text_button("cancel-start", "Cancel", ButtonKind::Quiet)
                            .relative()
                            .children(self.marks.at("cancel-start"))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.cancel(&draft, cx);
                            })),
                    )
                })
                .into_any_element(),
        )
    }
}
