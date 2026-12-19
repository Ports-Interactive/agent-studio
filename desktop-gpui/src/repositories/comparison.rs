//! The comparison view borrows chats for a frame. Each column owns its own
//! scroll handle and presents the parent's ordinary interactive message body.
use super::*;
use gpui_kit::base::{Scrollbar, SelectableText};
use metrics::Stats;
use std::sync::Weak;
use studio_domain::{Message, Provider, Role as Author, Status, millis};

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

struct Column<'a> {
    run: &'a model::Run,
    chat: Option<&'a Chat>,
    label: RunLabel,
    status: Option<Status>,
    repeat: Option<usize>,
}

impl<'a> Column<'a> {
    fn name(
        chat: Option<&Chat>,
        fleet: &Fleet,
        colors: &[Value],
        display: &impl Fn(&Settings, Option<&Message>) -> String,
    ) -> RunLabel {
        let Some(chat) = chat else {
            return RunLabel {
                model: String::new(),
                provider: Provider::Claude,
                label: "Deleted run".into(),
                account: None,
            };
        };
        let first = chat
            .messages
            .iter()
            .find(|m| m.role == Author::Assistant)
            .map(Arc::as_ref);
        let settings = first
            .and_then(|m| m.settings.as_ref())
            .unwrap_or(&chat.settings);
        RunLabel::with_fleet(settings, &display(settings, first), fleet, colors)
    }
    fn key(&self) -> (&str, Option<&str>) {
        (
            &self.label.label,
            self.chat.and_then(|c| c.settings.connection_id.as_deref()),
        )
    }
}

/// The caller supplies the same model labels it uses in the composer and
/// history. Without a catalog, fall back to the run's saved model identifier.
pub struct ComparisonView<'a> {
    comparison: &'a Comparison,
    fleet: &'a Fleet,
    installation: Option<&'a str>,
    columns: Vec<Column<'a>>,
}
impl<'a> ComparisonView<'a> {
    pub fn new(
        comparison: &'a Comparison,
        fleet: &'a Fleet,
        installation: Option<&'a str>,
        lookup: impl Fn(&str) -> Option<&'a Chat>,
    ) -> Self {
        let columns = comparison
            .runs
            .iter()
            .map(|run| {
                let chat = lookup(&run.conversation_id);
                let status = chat
                    .and_then(|c| {
                        c.messages
                            .iter()
                            .rev()
                            .find(|m| m.role == Author::Assistant)
                    })
                    .map(|m| m.status);
                let label = Column::name(chat, fleet, &[], &|_, _| String::new());
                Column {
                    run,
                    chat,
                    label,
                    status,
                    repeat: None,
                }
            })
            .collect();
        Self {
            comparison,
            fleet,
            installation,
            columns,
        }
    }
    pub fn names(
        mut self,
        colors: &[Value],
        display: impl Fn(&Settings, Option<&Message>) -> String,
    ) -> Self {
        for column in &mut self.columns {
            column.label = Column::name(column.chat, self.fleet, colors, &display);
        }
        self
    }
    fn repeats(&mut self) {
        let mut counts = HashMap::new();
        for column in &self.columns {
            *counts.entry(column.key()).or_insert(0usize) += 1;
        }
        let mut seen = HashMap::new();
        let numbers: Vec<_> = self
            .columns
            .iter()
            .map(|column| {
                if counts[&column.key()] < 2 {
                    return None;
                }
                let index = seen.entry(column.key()).or_insert(0usize);
                *index += 1;
                Some(*index)
            })
            .collect();
        for (column, number) in self.columns.iter_mut().zip(numbers) {
            column.repeat = number
        }
    }
}

struct Owner {
    comparison: Comparison,
    fleet: Fleet,
    installation: String,
}

#[derive(Default)]
pub(super) struct Grid {
    id: String,
    owner: Option<Owner>,
    task: Option<Prompt>,
    pub expanded: bool,
    pub columns: Vec<String>,
    pub scrolls: HashMap<String, ScrollHandle>,
    pub stats: HashMap<String, Stats>,
    pub horizontal: ScrollHandle,
    clock: Option<Task<()>>,
}

struct Prompt {
    source: Weak<Message>,
    text: SharedString,
    toggle: bool,
}
impl Prompt {
    fn new(task: &Arc<Message>) -> Self {
        let mut text = task
            .blocks
            .iter()
            .map(|b| b.text())
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_owned();
        let toggle = text.len() > 240 || text.lines().count() > 3;
        let images = task.list("images").len();
        if images > 0 {
            if !text.is_empty() {
                text.push_str(" · ")
            }
            text.push_str(&format!(
                "{images} {}",
                if images == 1 { "image" } else { "images" }
            ));
        }
        Self {
            source: Arc::downgrade(task),
            text: text.into(),
            toggle,
        }
    }
}

impl Grid {
    fn sync(&mut self, view: &ComparisonView<'_>, cx: &mut Context<Repositories>) {
        let cmp = view.comparison;
        if self.id != cmp.id {
            *self = Self {
                id: cmp.id.clone(),
                ..Default::default()
            };
        }
        if self.columns.iter().map(String::as_str).ne(cmp.ids()) {
            self.columns = cmp.ids().map(String::from).collect();
            let kept: std::collections::HashSet<_> = cmp.ids().collect();
            self.scrolls.retain(|k, _| kept.contains(k.as_str()));
            self.stats.retain(|k, _| kept.contains(k.as_str()));
        }
        if cmp.managed_here(view.fleet, view.installation) {
            let installation = view.installation.unwrap_or_default();
            if self
                .owner
                .as_ref()
                .is_none_or(|o| o.comparison != *cmp || o.installation != installation)
            {
                let environments = cmp
                    .location
                    .as_ref()
                    .and_then(|loc| view.fleet.environment(&loc.environment_id))
                    .into_iter()
                    .cloned()
                    .collect();
                self.owner = Some(Owner {
                    comparison: cmp.clone(),
                    fleet: Fleet {
                        environments,
                        ..Default::default()
                    },
                    installation: installation.to_owned(),
                });
            }
        } else {
            self.owner = None;
        }

        if let Some(task) = view
            .columns
            .first()
            .and_then(|c| c.chat)
            .and_then(|c| c.messages.first())
        {
            if self
                .task
                .as_ref()
                .is_none_or(|old| !std::ptr::eq(old.source.as_ptr(), Arc::as_ptr(task)))
            {
                self.task = Some(Prompt::new(task));
            }
        } else {
            self.task = None;
        }
        let mut running = false;
        for column in &view.columns {
            let id = &column.run.conversation_id;
            self.scrolls.entry(id.clone()).or_default();
            if let Some(chat) = column.chat {
                running |= column.status == Some(Status::Running);
                self.stats.entry(id.clone()).or_default().request(chat, cx);
            } else {
                self.stats.remove(id);
            }
        }
        if !running {
            self.clock = None
        } else if self.clock.is_none() {
            // One shot, rescheduled only by a render of the visible comparison.
            self.clock = Some(cx.spawn(async move |weak, cx| {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let _ = weak.update(cx, |s, cx| {
                    s.grid.clock = None;
                    cx.notify();
                });
            }));
        }
    }
}

impl Repositories {
    fn manage(&mut self, apply: bool, cx: &mut Context<Self>) {
        let Some(owner) = &self.grid.owner else {
            return;
        };
        if let Err(message) = self.controller.comparison(
            &owner.comparison,
            &owner.fleet,
            Some(&owner.installation),
            apply,
        ) {
            cx.emit(RepositoryEvent::Flash(message));
        }
        self.drain(cx);
    }

    fn comparison_header(&self, cmp: &Comparison, cx: &Context<Self>) -> Div {
        let p = palette();
        let mut detail = format!("{} runs", cmp.runs.len());
        if let Some(location) = &cmp.location
            && !location.path.is_empty()
        {
            let name = location
                .path
                .rsplit(['\\', '/'])
                .find(|s| !s.is_empty())
                .unwrap_or(&location.path);
            detail.push_str(" · ");
            detail.push_str(name)
        }
        if cmp.one_at_a_time {
            detail.push_str(" · One at a time")
        }
        let mut actions = row().flex_wrap().gap(zoom_px(8.)).min_w_0();
        if cmp.applied.is_some() {
            actions = actions.child(
                row()
                    .gap(zoom_px(5.))
                    .child(icon("check", 14., p.green))
                    .child(label("Applied", 13., p.green)),
            );
        }
        if self.grid.owner.is_some() {
            if cmp.picked.is_some() {
                actions = actions.child(
                    text_button("apply-comparison", "Apply to folder", ButtonKind::Secondary)
                        .relative()
                        .children(self.marks.at("apply"))
                        .on_click(cx.listener(|s, _, _, cx| s.manage(true, cx))),
                );
            }
            actions = actions.child(
                glyph_button("remove-comparison", "Remove worktrees", "trash")
                    .relative()
                    .children(self.marks.at("remove"))
                    .on_click(cx.listener(|s, _, _, cx| s.manage(false, cx))),
            );
        }
        row()
            .flex_wrap()
            .w_full()
            .min_w_0()
            .flex_none()
            .justify_between()
            .gap_x(zoom_px(16.))
            .gap_y(zoom_px(8.))
            .py(zoom_px(10.))
            .px(zoom_px(14.))
            .border_b_1()
            .border_color(rgb(p.line))
            .child(
                row()
                    .gap(zoom_px(8.))
                    .min_w_0()
                    .child(compare_glyph(16., p.muted))
                    .child(label(detail, 13., p.muted).min_w_0().truncate()),
            )
            .child(actions)
    }

    fn task(&self, w: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let task = self.grid.task.as_ref().filter(|t| !t.text.is_empty())?;
        let p = palette();
        let expanded = self.grid.expanded;
        let max = (w.fully_visible_bounds().size.height * 0.27).max(ui_px(28.));
        let text = div()
            .id("compare-text")
            .min_w_0()
            .flex_1()
            .text_size(ui_px(13.))
            .line_height(ui_px(19.))
            .text_color(rgb(p.txt))
            .when(expanded, |d| d.max_h(max).overflow_y_scroll())
            .when(!expanded, |d| {
                d.line_clamp(3).max_h(ui_px(57.)).overflow_hidden()
            })
            .child(SelectableText::new("compare-prompt", task.text.clone()));
        let toggle = task.toggle
            || w.fully_visible_bounds().size.width < ui_px(560.)
                && task.text.chars().take(96).count() >= 96;
        Some(
            row()
                .items_start()
                .w_full()
                .min_w_0()
                .flex_none()
                .gap(zoom_px(12.))
                .px(zoom_px(14.))
                .py(zoom_px(10.))
                .bg(rgb(p.sheet))
                .border_b_1()
                .border_color(rgb(p.line))
                .child(text)
                .when(toggle, |d| {
                    d.child(
                        command(
                            "expand-task",
                            if expanded { "Show less" } else { "Show all" },
                            ButtonKind::Quiet,
                        )
                        .min_h(control_px(if touch_controls() { 36. } else { 22. }))
                        .flex_none()
                        .relative()
                        .px(zoom_px(5.))
                        .aria_expanded(expanded)
                        .child(if expanded { "Show less" } else { "Show all" })
                        .children(self.marks.at("expand"))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.grid.expanded = !s.grid.expanded;
                            cx.notify()
                        })),
                    )
                })
                .into_any_element(),
        )
    }

    fn run_heading(
        &self,
        index: usize,
        column: &Column<'_>,
        cmp: &Comparison,
        cx: &Context<Self>,
    ) -> Div {
        let p = palette();
        let run = &column.run;
        let id = run.conversation_id.clone();
        let picked = cmp.picked.as_deref() == Some(&id);
        let label_text = column.label.label.clone();
        let repeat = column.repeat;
        let heading = row()
            .gap(zoom_px(8.))
            .w_full()
            .min_w_0()
            .child(column.label.mark(MarkShape::Pill))
            .child(
                title(label_text.clone(), 13., p.txt)
                    .id(("run-label", index))
                    .min_w_0()
                    .truncate()
                    .tooltip(move |w, cx| Tooltip::new(label_text.clone()).build(w, cx)),
            )
            .when_some(repeat, |d, i| d.child(label(format!("#{i}"), 13., p.muted)))
            .children(column.label.dot(("run-dot", index)));
        let (status, tint) = match column.status {
            None => ("Waiting", p.muted),
            Some(Status::Running) => ("Running", p.accent_text),
            Some(Status::Complete) => ("Done", p.muted),
            Some(Status::Error) => ("Failed", token("danger")),
            Some(Status::Cancelled) => ("Stopped", p.muted),
        };
        let name = if picked { "Picked" } else { "Pick" };
        let pick = command(("pick-run", index), name, ButtonKind::Secondary)
            .relative()
            .min_h(control_px(if touch_controls() { 36. } else { 26. }))
            .px(zoom_px(10.))
            .gap(zoom_px(5.))
            .text_size(ui_px(12.))
            .aria_toggled(if picked {
                Toggled::True
            } else {
                Toggled::False
            })
            .child(icon(
                "check",
                14.,
                if picked { p.accent_text } else { p.sub },
            ))
            .child(name)
            .when(picked, |d| {
                d.bg(rgba(token_rgba("accent-soft")))
                    .border_color(rgba(token_rgba("accent-border")))
                    .text_color(rgb(p.accent_text))
            })
            .children(self.marks.item("pick", index));
        let pick = if column.status.is_none() {
            disabled(pick)
        } else {
            let comparison = cmp.id.clone();
            let chat = (!picked).then(|| id.clone());
            pick.on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(RepositoryEvent::Pick {
                    comparison: comparison.clone(),
                    chat: chat.clone(),
                })
            }))
        };
        let controls = row()
            .w_full()
            .min_w_0()
            .gap(zoom_px(10.))
            .flex_wrap()
            .child(
                row()
                    .gap(zoom_px(5.))
                    .flex_1()
                    .min_w_0()
                    .when(column.status == Some(Status::Running), |d| {
                        d.child(spinning(!cx.reduce_motion(), tint))
                    })
                    .child(label(status, 12., tint).truncate()),
            )
            .child(pick)
            .when(column.chat.is_some(), |d| {
                let id = id.clone();
                d.child(
                    command(("open-run", index), "Open chat", ButtonKind::Quiet)
                        .relative()
                        .min_h(control_px(if touch_controls() { 36. } else { 26. }))
                        .text_size(ui_px(12.))
                        .px(zoom_px(4.))
                        .child("Open chat")
                        .children(self.marks.item("open", index))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(RepositoryEvent::OpenChat(id.clone()))
                        })),
                )
            });
        let mut header = col()
            .flex_none()
            .w_full()
            .min_w_0()
            .gap(zoom_px(8.))
            .px(zoom_px(14.))
            .pt(zoom_px(8.))
            .pb(zoom_px(10.))
            .border_t_2()
            .border_color(rgb(if picked { p.accent } else { p.bg }))
            .bg(rgb(p.bg))
            .child(heading)
            .child(controls);
        if let Some(stats) = self.grid.stats.get(&id) {
            let entries = ["Time", "Tokens", "Cost", "Files"]
                .into_iter()
                .zip(stats.labels(millis()));
            header = header.child(row().w_full().min_w_0().gap(zoom_px(8.)).children(
                entries.enumerate().map(|(metric, (name, value))| {
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(zoom_px(2.))
                        .child(label(name, 11., p.muted))
                        .child(
                            label(value.clone(), 12., p.txt)
                                .id(("metric", index * 4 + metric))
                                .font_family(code_font())
                                .w_full()
                                .min_w_0()
                                .truncate()
                                .tooltip(move |w, cx| Tooltip::new(value.clone()).build(w, cx)),
                        )
                }),
            ));
        }
        if let Some(branch) = &run.branch
            && cmp.removed.is_none()
        {
            let branch = branch.clone();
            header = header.child(
                row()
                    .w_full()
                    .min_w_0()
                    .gap(zoom_px(5.))
                    .child(icon("git-branch", 12., p.muted))
                    .child(
                        label(branch.clone(), 12., p.muted)
                            .id(("branch", index))
                            .font_family(code_font())
                            .min_w_0()
                            .truncate()
                            .tooltip(move |w, cx| Tooltip::new(branch.clone()).build(w, cx)),
                    ),
            );
        }
        header
    }

    fn column(
        &self,
        index: usize,
        run: &Column<'_>,
        cmp: &Comparison,
        body: Option<AnyElement>,
        short: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = palette();
        let id = &run.run.conversation_id;
        let scroll = &self.grid.scrolls[id];
        let picked = cmp.picked.as_ref() == Some(id);
        let heading = self.run_heading(index, run, cmp, cx);
        let mut content = col().w_full().min_w_0().flex_none().children(body);
        if run.status.is_none() {
            let chat = id.clone();
            content = content.child(
                col()
                    .w_full()
                    .items_center()
                    .flex_none()
                    .gap(zoom_px(10.))
                    .py(zoom_px(28.))
                    .child(label("Waiting", 13., p.muted))
                    .when(run.chat.is_some(), |d| {
                        d.child(
                            command(("run-now", index), "Start now", ButtonKind::Secondary)
                                .min_h(controls::button_height())
                                .px(zoom_px(12.))
                                .gap(zoom_px(6.))
                                .relative()
                                .child(icon("play", 14., p.sub))
                                .child("Start now")
                                .children(self.marks.item("start", index))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.emit(RepositoryEvent::StartNow(chat.clone()))
                                })),
                        )
                    }),
            );
        }
        let mut name = run.label.label.clone();
        if let Some(n) = run.repeat {
            name.push_str(&format!(" #{n}"));
        }
        let wrap = |heading: Div| {
            div()
                .w_full()
                .min_w_0()
                .flex_none()
                .border_b_1()
                .border_color(rgb(p.line))
                .child(heading)
        };
        let mut panel = col()
            .id(("comparison-column", index))
            .role(Role::Group)
            .aria_label(name.clone())
            .relative()
            .h_full()
            .min_h_0()
            .min_w(ui_px(360.))
            .flex_1()
            .overflow_hidden()
            .when(index + 1 < cmp.runs.len(), |d| {
                d.border_r_1().border_color(rgb(p.line))
            })
            .when(picked, |d| d.bg(rgba(token_rgba("accent-soft"))));
        if short {
            content = col()
                .w_full()
                .flex_none()
                .child(wrap(heading))
                .child(content)
        } else {
            panel = panel.child(wrap(heading))
        }
        let keys = scroll.clone();
        let area = div()
            .id(("run-body", index))
            .track_scroll(scroll)
            .tab_index(0)
            .role(Role::Group)
            .aria_label(format!("{name} messages"))
            .overflow_y_scroll()
            .overflow_x_hidden()
            .size_full()
            .on_key_down(move |e, _, cx| scroll_keys(false, &keys, e, cx))
            .child(content);
        panel.child(
            div()
                .relative()
                .min_h_0()
                .w_full()
                .flex_1()
                .overflow_hidden()
                .child(area)
                .child(Scrollbar::vertical(scroll))
                .children(self.marks.item("column", index)),
        )
    }

    pub fn comparison(
        &mut self,
        mut view: ComparisonView<'_>,
        bodies: Vec<(String, AnyElement)>,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        view.repeats();
        self.grid.sync(&view, cx);
        let cmp = view.comparison;
        let accessible = view
            .columns
            .first()
            .and_then(|r| r.chat)
            .map(|c| c.title.as_str())
            .unwrap_or_default();
        let mut bodies: HashMap<_, _> = bodies.into_iter().collect();
        let short = w.fully_visible_bounds().size.height < ui_px(575.);
        let horizontal = &self.grid.horizontal;
        let keys = horizontal.clone();
        let columns = div()
            .id("comparison-list")
            .size_full()
            .flex()
            .flex_row()
            .track_scroll(horizontal)
            .overflow_x_scroll()
            .overflow_y_hidden()
            .tab_index(0)
            .role(Role::Group)
            .aria_label("Runs")
            .on_key_down(move |e, _, cx| scroll_keys(true, &keys, e, cx))
            .children(view.columns.iter().enumerate().map(|(i, run)| {
                self.column(
                    i,
                    run,
                    cmp,
                    bodies.remove(&run.run.conversation_id),
                    short,
                    cx,
                )
            }));
        col()
            .id("comparison")
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .role(Role::Group)
            .aria_label(format!("Comparison {accessible}"))
            .child(self.comparison_header(cmp, cx))
            .children(self.task(w, cx))
            .child(
                div()
                    .relative()
                    .w_full()
                    .min_h_0()
                    .flex_1()
                    .overflow_hidden()
                    .child(columns)
                    .children(crate::controls::pan::horizontal(horizontal))
                    .child(Scrollbar::horizontal(horizontal))
                    .children(self.marks.at("grid")),
            )
            .into_any_element()
    }
}

fn scroll_keys(horizontal: bool, handle: &ScrollHandle, event: &KeyDownEvent, cx: &mut App) {
    if event.keystroke.modifiers.modified() {
        return;
    }
    let mut pos = handle.offset();
    let end = handle.max_offset();
    let page = handle.bounds().size.height.max(zoom_px(30.));
    match (horizontal, event.keystroke.key.as_str()) {
        (true, "left") => pos.x += ui_px(360.),
        (true, "right") => pos.x -= ui_px(360.),
        (false, "up") => pos.y += zoom_px(36.),
        (false, "down") => pos.y -= zoom_px(36.),
        (false, "pageup") => pos.y += page,
        (false, "pagedown") => pos.y -= page,
        (false, "home") => pos.y = px(0.),
        (false, "end") => pos.y = -end.y,
        _ => return,
    }
    pos.x = pos.x.clamp(-end.x, px(0.));
    pos.y = pos.y.clamp(-end.y, px(0.));
    if pos != handle.offset() {
        handle.set_offset(pos);
        cx.stop_propagation();
        cx.refresh_windows();
    }
}
