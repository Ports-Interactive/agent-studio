//! Compute exact response and whole-chat diffs off the render pass, retaining
//! counts when panels close. Lists and open hunks are independent per scope.
mod diff;
use super::{
    View,
    changes::{self, Changes, File, Hunk, Indexed, Kind, Summary},
    field,
    state::{Flag, Readers, Scope},
    tool_icon,
    ui::*,
};
use crate::appearance::*;
use gpui_kit::{base::SelectableText, prelude::FluentBuilder as _, *};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};
use studio_domain::{Message, Properties};
use studio_usage::{file_type_icon, relative_file_path};

const FIRST: usize = 5;
#[derive(Default, Clone, Copy)]
pub(super) struct Counts {
    pub recorded: bool,
    pub files: usize,
    pub memory: usize,
}
struct Work {
    ticket: u64,
    sources: Vec<Weak<Message>>,
    counts: Option<Counts>,
    content: Option<Arc<Changes>>,
    readers: Readers,
}
#[derive(Default)]
pub(super) struct Diffs {
    responses: HashMap<Scope, Work>,
    by_chat: HashMap<String, Work>,
}
impl Diffs {
    pub fn trim(&mut self) {
        self.by_chat.retain(|_, work| work.readers.open());
        self.responses.retain(|_, work| {
            if !work.readers.open() {
                work.content = None;
            }
            work.sources.iter().all(|source| source.strong_count() > 0)
        });
    }
    pub fn forget(&mut self, id: &str) {
        self.responses.retain(|k, _| k.chat != id);
        self.by_chat.remove(id);
    }
    fn entry(&mut self, scope: &Scope, all: bool) -> Option<&mut Work> {
        if all {
            self.by_chat.get_mut(&scope.chat)
        } else {
            self.responses.get_mut(scope)
        }
    }
    fn insert(&mut self, scope: &Scope, all: bool, item: Work) {
        if all {
            self.by_chat.insert(scope.chat.clone(), item);
        } else {
            self.responses.insert(scope.clone(), item);
        }
    }
    fn settle(
        &mut self,
        scope: &Scope,
        all: bool,
        ticket: u64,
        changes: Changes,
        want_body: bool,
    ) -> bool {
        let Some(work) = self.entry(scope, all).filter(|w| w.ticket == ticket) else {
            return false;
        };
        work.counts = Some(Counts {
            recorded: changes.files.recorded,
            files: changes.files.files.len(),
            memory: changes.memory.files.len(),
        });
        work.content = (want_body && work.readers.open()).then(|| Arc::new(changes));
        true
    }
}
impl View<'_, '_> {
    pub(super) fn changes(
        &mut self,
        all: bool,
        body: bool,
    ) -> (Option<Counts>, Option<Arc<Changes>>) {
        let lease = body.then(|| {
            self.history.reader(
                SharedString::from(
                    self.scope
                        .id(if all { "chat-edits" } else { "reply-edits" }),
                ),
                self.w,
                self.cx,
            )
        });
        let messages = if all {
            &self.chat.messages[..]
        } else {
            std::slice::from_ref(self.message)
        };
        if let Some(work) = self.history.diffs.entry(&self.scope, all)
            && work.sources.len() == messages.len()
            && work
                .sources
                .iter()
                .zip(messages)
                .all(|(left, right)| left.as_ptr() == Arc::as_ptr(right))
        {
            if let Some(lease) = &lease {
                work.readers.add(lease.clone());
            }
            if work.counts.is_none() || !body || work.content.is_some() {
                return (work.counts, work.content.clone());
            }
        }
        let scope = self.scope.clone();
        let ticket = self.history.ticket();
        let mut readers = Readers::default();
        if let Some(lease) = lease {
            readers.add(lease);
        }
        self.history.diffs.insert(
            &scope,
            all,
            Work {
                ticket,
                sources: messages.iter().map(Arc::downgrade).collect(),
                counts: None,
                content: None,
                readers,
            },
        );
        // Most replies have no edits. Avoid a background task and an extra
        // layout pass when the visible log already proves that.
        let recorded = self.message.get("fileChanges");
        if !all
            && ((recorded.is_object() && recorded["edits"].as_array().is_some_and(Vec::is_empty))
                || (recorded.is_null()
                    && !self
                        .message
                        .blocks
                        .iter()
                        .filter_map(|b| b.tool())
                        .any(|t| t["operation"] == "edit" && t["status"] == "complete")))
        {
            let changes = changes::summarize([self.message.as_ref()]);
            self.history
                .diffs
                .settle(&scope, false, ticket, changes, body);
            let work = self.history.diffs.entry(&scope, false).unwrap();
            return (work.counts, work.content.clone());
        }
        let source = messages.to_vec();
        let task = self
            .cx
            .background_executor()
            .spawn(async move { changes::summarize(source.iter().map(Arc::as_ref)) });
        self.cx
            .spawn(async move |weak, cx| {
                let changes = task.await;
                let _ = weak.update(cx, |state, cx| {
                    if state.diffs.settle(&scope, all, ticket, changes, body) {
                        if body {
                            state.resize(&scope, cx);
                        }
                        state.changed(&scope, cx);
                    }
                });
            })
            .detach();
        (None, None)
    }
    pub(super) fn file_panel(&mut self, response: Option<Arc<Changes>>, memory: bool) -> Div {
        let all = self.opened(&Flag::Chat(memory));
        // Both scopes use a single base derived from all the chat's changes.
        let combined = self.changes(true, true).1;
        let base = combined
            .as_ref()
            .and_then(|d| d.base(self.folder()))
            .or_else(|| self.folder().map(str::to_owned));
        let changes = if all { combined } else { response };
        let chosen = changes.as_ref().map(|changes| changes.for_scope(memory));
        let mut panel = body();
        let mut toolbar = row()
            .w_full()
            .justify_between()
            .flex_wrap()
            .gap(zoom_px(8.))
            .p(zoom_px(6.))
            .pr(zoom_px(8.))
            .border_b_1()
            .border_color(rgb(palette().line))
            .child(self.scope_tabs(memory, all));
        if let Some(files) = chosen {
            let n = files.files.len();
            let totals = files.totals();
            let count = if n == 0 && !files.recorded {
                "—".to_owned()
            } else {
                format!("{n} {}", if n == 1 { "file" } else { "files" })
            };
            let mut numbers = row()
                .max_w_full()
                .flex_wrap()
                .gap(zoom_px(8.))
                .child(small(count));
            if totals != (0, 0) {
                numbers = numbers.children(counts(totals.0, totals.1));
            }
            toolbar = toolbar.child(numbers);
            panel = panel
                .child(toolbar)
                .child(self.file_list(files, all, memory, base.as_deref()));
        } else {
            panel = panel
                .child(toolbar)
                .child(note("Loading changes…").p(zoom_px(10.)));
        }
        panel
    }
    fn scope_tabs(&mut self, memory: bool, all: bool) -> Stateful<Div> {
        let p = palette();
        let id = SharedString::from(self.scope.id(&format!("tabs:{memory}")));
        let focus = self
            .w
            .use_keyed_state(id.clone(), self.cx, |_, cx| cx.focus_handle());
        let handle = focus.read(self.cx).clone();
        let scope = self.scope.clone();
        let mut tabs = row()
            .id(id)
            .role(Role::TabList)
            .aria_label(if memory {
                "Memory change scope"
            } else {
                "File change scope"
            })
            .max_w_full()
            .flex_wrap()
            .p(zoom_px(2.))
            .gap(zoom_px(2.))
            .bg(rgba(p.hover))
            .rounded(radius(8.))
            .on_key_down(self.cx.listener(move |state, event: &KeyDownEvent, _, cx| {
                let target = match event.keystroke.key.as_str() {
                    "home" => false,
                    "end" => true,
                    "left" | "right" => !all,
                    _ => return,
                };
                cx.stop_propagation();
                if all != target {
                    state.toggle(&scope, Flag::Chat(memory), cx);
                }
            }));
        for (target, title) in [(false, "This response"), (true, "All chat changes")] {
            let scope = self.scope.clone();
            tabs = tabs.child(
                button(title, title)
                    .role(Role::Tab)
                    .px(zoom_px(9.))
                    .py(zoom_px(4.))
                    .min_h(control_px(if touch_controls() { 28. } else { 22. }))
                    .line_height(ui_px(14.))
                    .rounded(radius(6.))
                    .aria_selected(target == all)
                    .relative()
                    .children(
                        self.history
                            .mark(&self.scope, if target { "ChatScope" } else { "ReplyScope" }),
                    )
                    .when(target == all, |d| {
                        d.track_focus(&handle)
                            .bg(rgb(p.fill))
                            .shadow_sm()
                            .text_color(rgb(p.txt))
                    })
                    .when(target != all, |d| {
                        d.tab_stop(false).text_color(rgb(p.muted))
                    })
                    .text_size(ui_px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(title)
                    .on_click(self.cx.listener(move |state, _, _, cx| {
                        cx.stop_propagation();
                        if target != all {
                            state.toggle(&scope, Flag::Chat(memory), cx);
                        }
                    })),
            );
        }
        tabs
    }
    fn file_list(
        &mut self,
        summary: &Summary,
        all: bool,
        memory: bool,
        base: Option<&str>,
    ) -> Stateful<Div> {
        let key = Flag::List(memory, all);
        let expanded = self.opened(&key);
        let mut rows = body()
            .id(SharedString::from(
                self.scope.id(&format!("changes:{memory}")),
            ))
            .role(Role::TabPanel)
            .aria_label(if all {
                "All chat changes"
            } else {
                "This response"
            })
            .tab_index(0)
            .p(zoom_px(8.))
            .gap(zoom_px(6.));
        let n = summary.files.len();
        if n == 0 {
            let text = if summary.recorded {
                if memory {
                    "No net memory changes recorded."
                } else {
                    "No net file changes recorded."
                }
            } else if memory {
                "Memory changes were not recorded for this response."
            } else {
                "File changes were not recorded for this response."
            };
            rows = rows.child(note(text));
        }
        for file in &summary.files[..if expanded { n } else { FIRST.min(n) }] {
            rows = rows.child(self.file(file, all, memory, base));
        }
        if n > FIRST {
            let title = if expanded {
                "Show fewer files".to_owned()
            } else {
                format!("Show all {n} files")
            };
            rows = rows.child(
                row().child(
                    self.action(key, title.clone(), expanded)
                        .mt(zoom_px(2.))
                        .px(zoom_px(10.))
                        .py(zoom_px(5.))
                        .min_h(control_px(if touch_controls() { 30. } else { 24. }))
                        .text_size(ui_px(11.))
                        .line_height(ui_px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .rounded(radius(6.))
                        .border_1()
                        .border_color(rgba(token_rgba("border-strong")))
                        .bg(rgb(palette().layer))
                        .hover(|s| s.border_color(rgba(token_rgba("border-hover"))))
                        .child(title),
                ),
            );
        }
        if summary.limited {
            rows = rows.child(note(
                "The recording limit was reached. Some file changes are unavailable.",
            ));
        }
        rows
    }
    fn file(&mut self, file: &File, all: bool, memory: bool, base: Option<&str>) -> Div {
        let p = palette();
        let identity = format!("{all}/{:?}/{:?}", file.previous_path, file.path);
        let key = Flag::File(memory, identity.clone());
        let open = self.opened(&key);
        let title = changes::label(&file.path, base);
        let previous = file
            .previous_path
            .as_ref()
            .map(|path| format!("{} → ", changes::label(path, base)))
            .unwrap_or_default();
        let muted = (!previous.is_empty()).then(|| {
            (
                0..previous.len(),
                HighlightStyle {
                    color: Some(rgb(p.muted).into()),
                    ..Default::default()
                },
            )
        });
        let title = previous + &title;
        let added = file.kind == Kind::Added;
        let mut head = self
            .action(key, format!("{} {title}", file.kind.label()), open)
            .justify_start()
            .w_full()
            .flex_wrap()
            .gap(zoom_px(7.))
            .px(zoom_px(10.))
            .py(zoom_px(7.))
            .child(icon(
                if open {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                13.,
                p.dim,
            ))
            .child(tool_icon(file_type_icon(&file.path), 14., p.muted))
            .child(
                div()
                    .flex_basis(ui_px(160.))
                    .flex_grow(1.)
                    .min_w_0()
                    .font_family(code_font())
                    .font_features(code_features())
                    .text_size(ui_px(11.))
                    .line_height(ui_px(16.))
                    .text_color(rgb(p.txt))
                    .child(StyledText::new(title).with_highlights(muted)),
            )
            .child(
                div()
                    .flex_none()
                    .px(zoom_px(6.))
                    .rounded_full()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(ui_px(10.))
                    .line_height(ui_px(17.))
                    .text_color(rgb(if added { p.green } else { p.muted }))
                    .bg(rgba(if added {
                        token_rgba("success-soft")
                    } else {
                        p.hover
                    }))
                    .child(file.kind.label()),
            );
        if let Some(added) = file.added {
            if file.kind != Kind::Added {
                head = head.children(counts(added, file.removed.unwrap_or_default()));
            }
        } else {
            head = head.child(small("Diff unavailable"));
        }
        let mut view = body()
            .bg(rgb(p.bg))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(radius(8.))
            .overflow_hidden()
            .child(show_hint(head, Some(file.path.clone())));
        if open {
            let diff = match &file.hunks {
                Some(hunks) if !hunks.is_empty() => self.hunks(&identity, &file.path, hunks),
                _ => note(file.unavailable.unwrap_or(if file.kind == Kind::Renamed {
                    "File renamed without recorded text changes."
                } else {
                    "Empty file. No text diff."
                }))
                .p(zoom_px(10.)),
            };
            view = view.child(diff);
        }
        view
    }
    pub(super) fn patch(&mut self, file: &Value, id: &str, index: usize, heading: bool) -> Div {
        let mut view = body().gap(zoom_px(5.));
        let Some(kind) = Kind::parse(field(file, "kind")) else {
            return note(changes::UNAVAILABLE);
        };
        if heading {
            let path = field(file, "path");
            view = view.child(
                row()
                    .min_w_0()
                    .gap(zoom_px(8.))
                    .child(line(relative_file_path(path, self.folder())).flex_1())
                    .child(small(kind.label())),
            );
        }
        if file["hunks"].as_array().is_some_and(|h| !h.is_empty()) {
            let panel = self.raw_patch(id, index, kind, field(file, "path"));
            view.child(panel)
        } else {
            view.child(note(match kind {
                Kind::Renamed => "File renamed without recorded text changes.",
                Kind::Deleted => "File deleted.",
                _ => "No text diff recorded.",
            }))
        }
    }
}

fn counts(added: u64, removed: u64) -> [Div; 2] {
    [
        line(format!("+{added}"))
            .flex_none()
            .text_color(rgb(palette().green)),
        line(format!("−{removed}"))
            .flex_none()
            .text_color(rgb(token("danger"))),
    ]
}
fn valid(h: &Hunk) -> bool {
    let (mut old, mut new, mut may_mark) = (0u64, 0u64, false);
    for row in &h.lines {
        if row == changes::NO_NEWLINE && may_mark {
            may_mark = false;
            continue;
        }
        match row.as_bytes().first() {
            Some(b' ') => {
                old += 1;
                new += 1;
            }
            Some(b'+') => new += 1,
            Some(b'-') => old += 1,
            _ => return false,
        }
        may_mark = true;
    }
    old == h.old_lines && new == h.new_lines
}

#[cfg(test)]
mod tests {
    use super::{Arc, Changes, Diffs, Readers, Scope, Work};
    #[test]
    fn comparison_columns_do_not_cancel_each_other_and_retire_only_after_the_last_reader() {
        let mut diffs = Diffs::default();
        let first = Scope::reply("first", "response");
        let second = Scope::reply("second", "response");
        let reader = Arc::new(());
        let another = Arc::new(());
        for (ticket, scope) in [(1, &first), (2, &second)] {
            let mut readers = Readers::default();
            readers.add(Arc::downgrade(&reader));
            diffs.insert(
                scope,
                true,
                Work {
                    ticket,
                    sources: Vec::new(),
                    counts: None,
                    content: None,
                    readers,
                },
            );
        }
        diffs
            .entry(&second, true)
            .unwrap()
            .readers
            .add(Arc::downgrade(&another));
        assert!(diffs.settle(&first, true, 1, Changes::default(), true));
        assert!(diffs.settle(&second, true, 2, Changes::default(), true));
        assert!(!diffs.settle(&second, true, 1, Changes::default(), true));
        assert!(diffs.entry(&first, true).unwrap().content.is_some());
        drop(reader);
        diffs.trim();
        assert!(diffs.entry(&first, true).is_none());
        assert!(diffs.entry(&second, true).unwrap().content.is_some());
        drop(another);
        diffs.trim();
        assert!(diffs.by_chat.is_empty());
    }
}
