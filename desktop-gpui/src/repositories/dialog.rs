use super::*;
use gpui_kit::base::SelectableText;
use model::{Dialog, Switch, Trees, Worktree};

impl Repositories {
    pub fn read_folder(&mut self, cx: &mut Context<Self>) {
        self.controller.read_folder();
        self.drain(cx);
    }
    /// The parent mounts this section only in desktop Settings.
    pub fn settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let state = &self.controller.settings;
        if !state.busy && state.destination.is_none() && state.error.is_none() {
            self.read_folder(cx);
        }
        let state = &self.controller.settings;
        let p = palette();
        let mut section = col().w_full().min_w_0().gap(zoom_px(12.)).child(
            row()
                .gap(zoom_px(8.))
                .child(worktree_glyph(18., p.sub))
                .child(title("Worktrees", 15., p.txt))
                .when(state.busy, |d| {
                    d.child(spinning(!cx.reduce_motion(), p.muted))
                }),
        );
        if let Some(dest) = &state.destination {
            let path = dest.path.clone();
            let chosen = dest.chosen.is_some();
            let change = text_button("repo-change", "Change", ButtonKind::Secondary)
                .relative()
                .children(self.marks.at("change"));
            let reset = text_button("repo-reset", "Default", ButtonKind::Secondary)
                .relative()
                .children(self.marks.at("default"));
            section = section.child(
                row()
                    .min_w_0()
                    .w_full()
                    .gap(zoom_px(8.))
                    .flex_wrap()
                    .child(
                        label(path.clone(), 13., p.sub)
                            .id("repo-folder")
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .tooltip(move |w, cx| Tooltip::new(path.clone()).build(w, cx)),
                    )
                    .child(if state.busy {
                        disabled(change)
                    } else {
                        change.on_click(cx.listener(|s, _, _, cx| {
                            s.controller.choose_folder();
                            s.drain(cx);
                        }))
                    })
                    .when(chosen, |d| {
                        d.child(if state.busy {
                            disabled(reset)
                        } else {
                            reset.on_click(cx.listener(|s, _, _, cx| {
                                s.controller.set_folder(None);
                                s.drain(cx);
                            }))
                        })
                    }),
            );
        }
        if let Some(err) = &state.error {
            section = section.child(
                row()
                    .w_full()
                    .gap(zoom_px(8.))
                    .child(
                        label(err.clone(), 13., token("danger"))
                            .id("repo-settings-error")
                            .flex_1()
                            .min_w_0()
                            .role(Role::Alert),
                    )
                    .child(
                        text_button("repo-reload", "Retry", ButtonKind::Secondary)
                            .relative()
                            .children(self.marks.at("reload"))
                            .on_click(cx.listener(|s, _, _, cx| s.read_folder(cx))),
                    ),
            );
        }
        section.into_any_element()
    }

    fn actions(&self, dialog: &Dialog, cx: &Context<Self>) -> Div {
        use ButtonKind::{Danger, Primary, Secondary};
        use Decision::*;
        let mut actions = row()
            .gap(zoom_px(8.))
            .w_full()
            .flex_wrap()
            .justify_end()
            .flex_none();
        let discard = matches!(&dialog.kind, DialogKind::Switch(s) if s.discarding);
        if !discard {
            let cancel = text_button("repo-cancel", "Cancel", Secondary)
                .relative()
                .children(self.marks.at("cancel"));
            actions = actions.child(if dialog.can_close() {
                cancel.on_click(cx.listener(|s, _, _, cx| {
                    s.dismiss(cx);
                }))
            } else {
                disabled(cancel)
            });
        }
        let button = |action, id: &'static str, name: &'static str, pending: &'static str, kind| {
            let text = if dialog.busy == Some(action) {
                pending
            } else {
                name
            };
            let control = text_button(id, text, kind)
                .relative()
                .children(self.marks.at(id));
            if dialog.enabled(action) {
                control.on_click(cx.listener(move |s, _, _, cx| {
                    if s.controller.act(action) {
                        s.drain(cx)
                    }
                }))
            } else {
                disabled(control)
            }
        };
        match &dialog.kind {
            DialogKind::Switch(_) if discard => actions
                .child(button(Back, "back", "Back", "Back", Secondary))
                .child(button(
                    Discard,
                    "discard",
                    "Discard changes",
                    "Discarding…",
                    Danger,
                )),
            DialogKind::Switch(s) if s.changes.is_some() => actions
                .child(button(
                    Discard,
                    "discard",
                    "Discard changes",
                    "Discard changes",
                    Secondary,
                ))
                .child(button(
                    Commit,
                    "commit",
                    "Commit as WIP",
                    "Committing…",
                    Secondary,
                ))
                .child(button(
                    Stash,
                    "stash",
                    "Stash changes",
                    "Stashing…",
                    Primary,
                )),
            DialogKind::Switch(_) => actions.child(button(
                Decision::Switch,
                "switch",
                "Switch",
                "Switching…",
                Primary,
            )),
            dialog_kind => {
                if dialog.error.is_some() && dialog.enabled(Check) {
                    actions =
                        actions.child(button(Check, "check", "Retry", "Checking…", Secondary));
                }
                if matches!(dialog_kind, DialogKind::Comparison(t) if t.apply.is_some()) {
                    actions.child(button(Confirm, "accept", "Apply", "Applying…", Primary))
                } else {
                    actions.child(button(Confirm, "accept", "Remove", "Removing…", Danger))
                }
            }
        }
    }

    pub(super) fn modal(&self, w: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let dialog = self.controller.dialog()?;
        let p = palette();
        let visible = w.fully_visible_bounds();
        let (width, height) = (visible.size.width, visible.size.height);
        let compact = width < ui_px(500.) || height < ui_px(460.);
        let edge = zoom_px(if compact { 8. } else { 20. });
        let room = (height - edge * 2.).min(ui_px(720.)).max(px(1.));
        let (heading, mut body) = match &dialog.kind {
            DialogKind::Switch(s) => (format!("Switch to {}", s.branch), switch_body(s)),
            DialogKind::Worktree(tree) => {
                ("Remove worktree".to_string(), worktree_body(tree, dialog))
            }
            DialogKind::Comparison(trees) => (
                if trees.apply.is_some() {
                    "Apply to folder"
                } else {
                    "Remove worktrees"
                }
                .to_string(),
                comparison_body(trees, dialog, room),
            ),
        };
        if let Some(error) = &dialog.error {
            body = body.child(
                div()
                    .id("repo-dialog-error")
                    .role(Role::Alert)
                    .w_full()
                    .p(zoom_px(10.))
                    .rounded(radius(8.))
                    .bg(rgba(token_rgba("danger-soft")))
                    .border_1()
                    .border_color(rgba(token_rgba("danger-border")))
                    .child(label(error.clone(), 13., token("danger"))),
            );
        }
        let close = glyph_button(
            "repo-close",
            format!("Close {}", heading.to_lowercase()),
            "x",
        )
        .relative()
        .children(self.marks.at("close-dialog"));
        let panel = col()
            .id("repository-dialog")
            .role(Role::Dialog)
            .aria_label(heading.clone())
            .occlude()
            .tab_group()
            .track_focus(&self.modal_focus)
            .tab_stop(false)
            .bg(rgb(p.overlay))
            .rounded(radius(16.))
            .border_1()
            .border_color(rgb(p.strong))
            .shadow_lg()
            .w((width - edge * 2.).min(ui_px(560.)).max(px(1.)))
            .max_h(room)
            .p(zoom_px(if compact { 12. } else { 22. }))
            .gap(zoom_px(if compact { 10. } else { 16. }))
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" {
                    s.dismiss(cx);
                    w.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .child(
                row()
                    .w_full()
                    .flex_none()
                    .gap(zoom_px(12.))
                    .child(
                        title(heading.clone(), 16., p.txt)
                            .id("repo-heading")
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .tooltip(move |w, cx| Tooltip::new(heading.clone()).build(w, cx)),
                    )
                    .child(if dialog.can_close() {
                        close.on_click(cx.listener(|s, _, _, cx| {
                            s.dismiss(cx);
                        }))
                    } else {
                        disabled(close)
                    }),
            )
            .child(
                col()
                    .id("repo-body")
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .gap(zoom_px(15.))
                    .child(body.flex_none())
                    .child(self.actions(dialog, cx)),
            );
        let backdrop = div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(token_rgba("backdrop")))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| {
                    s.dismiss(cx);
                    cx.stop_propagation();
                }),
            );
        let overlay = center().w(width).h(height).child(backdrop).child(panel);
        Some(
            deferred(anchored().position(visible.origin).child(appear(
                overlay,
                "repo-overlay",
                !cx.reduce_motion(),
            )))
            .with_priority(5)
            .into_any_element(),
        )
    }
}

fn section() -> Div {
    col().gap(zoom_px(13.)).w_full().min_w_0()
}

fn switch_body(s: &Switch) -> Div {
    let p = palette();
    let mut body = section();
    if s.discarding {
        return body.child(
            label(
                format!(
                    "The uncommitted changes on {} will be lost. This cannot be undone.",
                    s.current
                ),
                14.,
                p.txt,
            )
            .id("repo-discard-alert")
            .role(Role::Alert),
        );
    }
    if let Some(changes) = &s.changes {
        let text = format!(
            "{} has uncommitted changes in {} {}",
            s.current,
            changes.files,
            if changes.files == 1 { "file" } else { "files" }
        );
        body = body.child(
            row()
                .flex_wrap()
                .gap(zoom_px(6.))
                .w_full()
                .child(label(text, 14., p.sub).min_w_0())
                .when(changes.additions > 0 || changes.deletions > 0, |d| {
                    d.child(
                        label(
                            format!("+{}", changes.additions),
                            13.,
                            token("diff-add-text"),
                        )
                        .font_family(code_font()),
                    )
                    .child(
                        label(
                            format!("−{}", changes.deletions),
                            13.,
                            token("diff-remove-text"),
                        )
                        .font_family(code_font()),
                    )
                }),
        );
    }
    if s.working > 0 {
        let others = if s.working == 1 {
            "Another chat is".to_string()
        } else {
            format!("{} other chats are", s.working)
        };
        body = body.child(label(
            format!("{others} working in this folder."),
            14.,
            p.sub,
        ));
    }
    body
}

fn worktree_body(tree: &Worktree, dialog: &Dialog) -> Div {
    let p = palette();
    let info = |name: &'static str, value: &str| {
        row()
            .items_start()
            .gap(zoom_px(12.))
            .w_full()
            .child(label(name, 13., p.muted).w(ui_px(54.)).flex_none())
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .text_size(ui_px(13.))
                    .line_height(ui_px(19.))
                    .font_family(code_font())
                    .text_color(rgb(p.txt))
                    .child(SelectableText::new(name, value.to_owned())),
            )
    };
    let mut body = section().child(
        col()
            .w_full()
            .gap(zoom_px(6.))
            .child(info("Branch", &tree.branch))
            .child(info("Folder", &tree.path)),
    );
    if let Some(held) = &tree.held {
        if held.dirty() {
            body = body.child(
                label(
                    format!("{} will be lost.", held.lost_work()),
                    14.,
                    token("danger"),
                )
                .id("repo-lost-alert")
                .role(Role::Alert),
            );
        } else if !tree.delete {
            body = body.child(label("The chat's next message makes it again.", 14., p.sub));
        }
    } else if dialog.busy == Some(Decision::Check) {
        body = body.child(
            label("Checking the worktree…", 14., p.sub)
                .id("repo-checking")
                .role(Role::Status),
        );
    }
    body
}

fn comparison_body(trees: &Trees, dialog: &Dialog, height: Pixels) -> Div {
    let p = palette();
    if trees.apply.is_none() {
        return section().child(label(format!("The worktrees of {} runs and their branches are removed, with every change in them.",trees.chats.len()),14.,p.sub));
    }
    let mut body = section().child(label(
        format!(
            "The picked run's changes go into {} as uncommitted changes.",
            trees.folder
        ),
        14.,
        p.sub,
    ));
    if dialog.busy == Some(Decision::Check) {
        return body.child(
            label("Checking the run's worktree…", 14., p.sub)
                .id("repo-preview-check")
                .role(Role::Status),
        );
    }
    if trees.files.is_empty() {
        if dialog.error.is_none() {
            body = body.child(
                label("This run changed no files.", 14., p.sub)
                    .id("repo-no-change")
                    .role(Role::Status),
            );
        }
        return body;
    }
    let files = col()
        .id("change-preview")
        .aria_label("Files to change")
        .w_full()
        .max_h(height * 0.46)
        .overflow_y_scroll()
        .gap(zoom_px(4.))
        .children(trees.files.iter().enumerate().map(|(i, file)| {
            let color = match file.status.as_str() {
                "A" | "Added" => token("diff-add-text"),
                "D" | "Deleted" => token("diff-remove-text"),
                _ => p.muted,
            };
            row()
                .w_full()
                .items_start()
                .gap(zoom_px(6.))
                .flex_none()
                .font_family(code_font())
                .child(label(file.status.clone(), 12., color).flex_none())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(ui_px(12.))
                        .line_height(ui_px(18.))
                        .text_color(rgb(p.txt))
                        .child(SelectableText::new(("repo-file", i), file.path.clone())),
                )
        }));
    body.child(files)
}
