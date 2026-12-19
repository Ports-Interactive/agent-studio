use super::*;

fn tile(name: &str, side: f32, color: u32) -> AnyElement {
    icons::draw(glyphs::glyph(name), side, color)
}
fn field(id: &'static str, name: &'static str, input: &Entity<InputState>, ws: &Workspace) -> Div {
    row()
        .min_w_0()
        .flex_1()
        .relative()
        .when_some(ws.inspect.as_ref(), |d, p| d.child(p.bounds(id.into())))
        .child(
            Input::new(input)
                .appearance(false)
                .with_size(ControlSize::Size(ui_px(13.)))
                .aria_label(name),
        )
}
impl Studio {
    pub(in crate::workspace) fn folder_dialog(
        &self,
        width: f32,
        height: f32,
        cx: &Context<Self>,
    ) -> Div {
        let Some(d) = self.browser() else {
            return div();
        };
        let small = width < f32::from(ui_px(720.));
        let short = height < f32::from(ui_px(490.));
        let p = palette();
        let pad = zoom_px(if short {
            8.
        } else if small {
            18.
        } else {
            24.
        });
        let gap = zoom_px(if short { 4. } else { 12. });
        let heading = row()
            .w_full()
            .flex_none()
            .gap(zoom_px(4.))
            .child(
                label("Choose a folder", 18., p.txt)
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM),
            )
            .child(
                self.symbol("close-panel", "Close", "x", cx, Self::dismiss_panel)
                    .track_focus(&self.ws().dialog_focus.close),
            );
        let location = row()
            .w_full()
            .flex_none()
            .gap(zoom_px(6.))
            .child(label("On", 12., p.muted).flex_none())
            .child(label(d.name.clone(), 12., p.txt).min_w_0().truncate())
            .child(
                div()
                    .max_w(ui_px(230.))
                    .min_w_0()
                    .relative()
                    .when_some(self.ws().inspect.as_ref(), |v, p| {
                        v.child(p.bounds("folder-environment".into()))
                    })
                    .child(d.environments.clone()),
            );
        let main = col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap(zoom_px(if short { 4. } else { 8. }))
            .child(self.path_editor(d, cx))
            .child(self.filter_field(d, cx))
            .when(!d.error.is_empty(), |v| {
                v.child(label(d.error.clone(), 13., p.alert))
            })
            .child(self.folder_list(d, cx))
            .when(!short, |v| {
                v.child(
                    label(
                        d.listing
                            .as_ref()
                            .map(|l| l.description.clone())
                            .unwrap_or_default(),
                        11.,
                        p.muted,
                    )
                    .min_h(ui_px(16.))
                    .truncate(),
                )
            });
        let body = div()
            .flex()
            .when(small, |v| v.flex_col())
            .min_h_0()
            .flex_1()
            .w_full()
            .gap(gap)
            .child(self.places(d, small, cx))
            .child(main);
        let accept = d.selected().is_some();
        let footer = row()
            .w_full()
            .justify_end()
            .gap(zoom_px(8.))
            .flex_none()
            .border_t_1()
            .border_color(rgb(p.line))
            .pt(gap)
            .child(self.pill("cancel-folder", "Cancel", false, cx, Self::dismiss_panel))
            .child(if accept {
                self.pill(
                    "folder-use",
                    "Use this folder",
                    true,
                    cx,
                    Self::accept_folder,
                )
                .into_any_element()
            } else {
                controls::text_button(
                    "folder-use-disabled",
                    "Use this folder",
                    ButtonKind::Primary,
                )
                .opacity(0.42)
                .into_any_element()
            });
        let panel = col()
            .id("choose-folder-dialog")
            .role(Role::Dialog)
            .aria_label("Choose a folder")
            .relative()
            .occlude()
            .size_full()
            .overflow_hidden()
            .rounded(radius(16.))
            .border_1()
            .border_color(rgba(token_rgba("border-strong")))
            .bg(rgb(p.overlay))
            .shadow_xl()
            .px(pad)
            .py(if short { pad } else { zoom_px(18.) })
            .gap(gap)
            .when(short, |v| v.overflow_y_scroll())
            .child(heading)
            .child(location)
            .child(body.when(short, |v| v.min_h(ui_px(250.))))
            .child(footer);
        let width = (px(width) - pad * 2.).max(px(1.)).min(ui_px(940.));
        let height = (px(height) - zoom_px(if short { 12. } else { 36. }))
            .max(px(1.))
            .min(ui_px(720.));
        center()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(token_rgba("backdrop")))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .id("folder-dismiss")
                    .on_click(cx.listener(|s, _, w, cx| s.dismiss_panel(w, cx))),
            )
            .child(
                div().w(width).h(height).child(fade(
                    self.ws()
                        .dialog_focus
                        .enclose("choose-folder-dialog", panel),
                    "folder-open",
                    self.motion,
                )),
            )
    }
    fn places(&self, d: &Browser, small: bool, cx: &Context<Self>) -> Stateful<Div> {
        let p = palette();
        let mut group = div()
            .id("folder-places")
            .role(Role::Group)
            .aria_label("Quick access")
            .flex()
            .flex_none()
            .gap(zoom_px(4.))
            .border_color(rgb(p.line))
            .when(small, |g| {
                g.overflow_x_scroll()
                    .border_b_1()
                    .pb(zoom_px(6.))
                    .w_full()
                    .items_center()
            })
            .when(!small, |g| {
                g.overflow_y_scroll()
                    .border_r_1()
                    .pr(zoom_px(12.))
                    .w(ui_px(188.))
                    .flex_col()
            });
        let heading = |title: &'static str| {
            label(title, 11., p.dim)
                .flex_none()
                .px(zoom_px(4.))
                .when(!small, |l| l.py(zoom_px(6.)))
        };
        let button = |id: String, name: &str, path: String, mark: AnyElement| {
            let hint = path.clone();
            let selected = d.path == path;
            self.action(id, name.to_string(), cx, move |s, w, cx| {
                s.load_folder(path.clone(), w, cx)
            })
            .h(control_px(30.))
            .gap(zoom_px(8.))
            .px(zoom_px(10.))
            .flex_none()
            .when(small, |b| {
                b.rounded_full()
                    .border_1()
                    .border_color(rgb(p.strong))
                    .max_w(ui_px(185.))
            })
            .when(selected, |b| b.bg(rgb(p.fill)))
            .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
            .child(mark)
            .child(
                label(name.to_string(), 12., if selected { p.txt } else { p.sub })
                    .min_w_0()
                    .truncate(),
            )
        };
        for (i, item) in d
            .recent
            .iter()
            .filter(|item| item.environment_id == d.environment && item.computer_id == d.computer)
            .enumerate()
        {
            if i == 0 {
                group = group.child(heading("Recent"));
            }
            group = group.child(button(
                format!("folder-recent-{i}"),
                paths::name(&item.path),
                item.path.clone(),
                self.ws().folder_icon(Some(item), 14., p.muted),
            ));
        }
        group = group.child(heading("Places")).child(button(
            "folder-home".into(),
            "Home",
            d.home().unwrap_or_default().into(),
            tile("house", 14., p.muted),
        ));
        for (i, item) in d
            .places()
            .iter()
            .filter(|item| item.kind != "home")
            .enumerate()
        {
            let glyph = if item.kind == "drive" {
                "hard-drive"
            } else {
                "folder-open"
            };
            group = group.child(button(
                format!("folder-place-{i}"),
                &item.name,
                item.path.clone(),
                tile(
                    glyph,
                    14.,
                    if d.path == item.path {
                        p.accent
                    } else {
                        p.muted
                    },
                ),
            ));
        }
        group
    }
    fn path_editor(&self, d: &Browser, cx: &Context<Self>) -> Div {
        let p = palette();
        let mut field_row = row()
            .w_full()
            .flex_none()
            .h(control_px(38.))
            .rounded(radius(10.))
            .bg(rgb(p.layer))
            .gap(zoom_px(3.))
            .border_1()
            .border_color(rgb(p.strong))
            .child(
                self.symbol("folder-up", "Parent folder", "arrow-up", cx, |s, w, cx| {
                    if let Some(path) = s.browser().and_then(Browser::parent) {
                        s.load_folder(path, w, cx);
                    }
                })
                .when(d.parent().is_none(), |b| b.opacity(0.45)),
            );
        if d.editing {
            return field_row
                .child(field("folder-editor", "Folder path", &d.editor, self.ws()))
                .child(self.symbol("folder-go", "Go", "check", cx, Self::jump_or_open))
                .child(self.symbol(
                    "folder-cancel-edit",
                    "Stop editing path",
                    "x",
                    cx,
                    Self::stop_editing,
                ));
        }
        let parts = paths::segments(&d.path);
        // Reverse the flex direction so the active folder stays in view. All
        // ancestors remain reachable via horizontal scrolling.
        let mut crumbs = row()
            .id("folder-crumbs")
            .role(Role::Group)
            .aria_label("Current folder")
            .flex_1()
            .min_w_0()
            .overflow_x_scroll()
            .gap(zoom_px(2.));
        for (i, item) in parts.into_iter().rev().enumerate() {
            let path = item.path;
            let hint = path.clone();
            if i == 0 {
                crumbs = crumbs.child(
                    label(item.name, 13., p.txt)
                        .px(zoom_px(6.))
                        .truncate()
                        .max_w(ui_px(230.))
                        .flex_none(),
                );
            } else {
                crumbs = crumbs.child(icon("chevron-right", 12., p.dim)).child(
                    self.action(
                        format!("folder-crumb-{i}"),
                        item.name.clone(),
                        cx,
                        move |s, w, cx| s.load_folder(path.clone(), w, cx),
                    )
                    .h(control_px(26.))
                    .px(zoom_px(6.))
                    .max_w(ui_px(190.))
                    .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                    .child(label(item.name, 13., p.muted).min_w_0().truncate()),
                );
            }
        }
        if d.path.is_empty() {
            crumbs = crumbs.child(label(
                if d.pending.is_some() {
                    "Opening…"
                } else {
                    "No folder"
                },
                12.,
                p.dim,
            ));
        }
        field_row = field_row.child(crumbs.flex_row_reverse().justify_end());
        field_row.child(self.symbol("folder-path", "Edit path", "pencil", cx, Self::edit_path))
    }
    fn filter_field(&self, d: &Browser, cx: &Context<Self>) -> Div {
        let p = palette();
        let hidden = self.ws().writing.header.prefs.hidden;
        row()
            .w_full()
            .flex_none()
            .gap(zoom_px(8.))
            .child(
                row()
                    .h(control_px(36.))
                    .min_w_0()
                    .flex_1()
                    .rounded(radius(8.))
                    .bg(rgb(p.layer))
                    .px(zoom_px(8.))
                    .gap(zoom_px(6.))
                    .border_1()
                    .border_color(rgb(p.strong))
                    .child(icon("search", 14., p.muted))
                    .child(field(
                        "folder-filter",
                        "Filter folders",
                        &d.filter,
                        self.ws(),
                    ))
                    .when(!d.query.is_empty(), |r| {
                        r.child(
                            self.symbol(
                                "folder-clear",
                                "Clear filter",
                                "x",
                                cx,
                                Self::clear_filter,
                            )
                            .size(control_px(21.)),
                        )
                    }),
            )
            .child(
                self.action(
                    "folder-hidden",
                    "Show hidden",
                    cx,
                    Self::toggle_hidden_folders,
                )
                .h(control_px(34.))
                .gap(zoom_px(8.))
                .aria_value(if hidden { "Checked" } else { "Unchecked" })
                .child(
                    center()
                        .size(control_px(18.))
                        .border_1()
                        .border_color(rgb(if hidden { p.accent } else { p.strong }))
                        .rounded(radius(5.))
                        .bg(rgb(if hidden { p.accent } else { p.layer }))
                        .when(hidden, |c| c.child(icon("check", 13., p.accent_fg))),
                )
                .child(label("Show hidden", 12., p.sub)),
            )
    }
    fn folder_list(&self, d: &Browser, cx: &Context<Self>) -> Stateful<Div> {
        let p = palette();
        let height = control_px(if touch_controls() { 44. } else { 34. });
        let mut list = col()
            .id("folder-items")
            .w_full()
            .min_h_0()
            .flex_1()
            .rounded(radius(10.))
            .bg(rgb(p.sunken))
            .overflow_hidden()
            .role(Role::Group)
            .aria_label("Folders")
            .p(zoom_px(5.))
            .track_focus(&d.focus)
            .tab_index(0)
            .focus_visible(controls::focus_ring);
        let target = d.jump();
        if let Some(path) = target.as_ref() {
            let next = path.clone();
            list = list.child(
                self.action(
                    "folder-jump",
                    format!("Open {path}"),
                    cx,
                    move |s, w, cx| s.load_folder(next.clone(), w, cx),
                )
                .h(height)
                .w_full()
                .gap(zoom_px(8.))
                .px(zoom_px(8.))
                .child(icon("folder-open", 15., p.accent))
                .child(
                    label(format!("Open {path}"), 13., p.txt)
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                )
                .child(icon("chevron-right", 14., p.dim)),
            );
        }
        if !d.visible.is_empty() {
            let items = uniform_list(
                "folder-rows",
                d.visible.len(),
                cx.processor(move |s, range: std::ops::Range<usize>, w, cx| {
                    range
                        .map(|index| s.folder_row(index, height, w, cx))
                        .collect()
                }),
            )
            .size_full()
            .track_scroll(&d.scroll);
            list = list.child(
                div()
                    .min_h_0()
                    .flex_1()
                    .w_full()
                    .relative()
                    .child(items)
                    .child(base::Scrollbar::vertical(&d.scroll)),
            );
        } else {
            let empty = if d.pending.is_some() {
                "Loading folders…".to_owned()
            } else if d.filter_task.is_some() || target.is_some() || !d.error.is_empty() {
                String::new()
            } else if !d.query.is_empty() {
                format!("No folders match “{}”.", d.query.trim())
            } else if let Some(listing) = &d.listing {
                if listing.entries.is_empty() {
                    "No subfolders.".into()
                } else {
                    format!("All {} subfolders are hidden.", listing.entries.len())
                }
            } else {
                "Choose a place or enter a path.".into()
            };
            list = list.child(label(empty, 13., p.muted).p(zoom_px(10.)));
        }
        list
    }
    fn folder_row(&self, index: usize, height: Pixels, w: &Window, cx: &Context<Self>) -> Div {
        let p = palette();
        let Some(d) = self.browser() else {
            return div();
        };
        let Some(item) = d.entry(index) else {
            return div();
        };
        let target = item.path.clone();
        let git = item.repository;
        let hint = format!("{target}{}", if git { " · Git repository" } else { "" });
        let active = d.cursor == Some(index) && d.focus.is_focused(w);
        let entry = self
            .action(
                format!("folder-entry-{index}"),
                item.name.clone(),
                cx,
                move |s, w, cx| s.load_folder(target.clone(), w, cx),
            )
            .size_full()
            .gap(zoom_px(9.))
            .px(zoom_px(10.))
            .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
            .when(item.hidden, |button| button.opacity(0.64))
            .when(active, |b| {
                b.bg(rgb(p.fill)).border_1().border_color(rgb(p.accent))
            })
            .child(tile(
                if git { "folder-git-2" } else { "folder" },
                17.,
                if git { p.accent } else { p.muted },
            ))
            .child(
                label(item.name.clone(), 13., p.sub)
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            )
            .when(git, |b| {
                b.child(
                    label("git", 10., p.accent)
                        .font_family(code_font())
                        .px(zoom_px(6.))
                        .rounded_full()
                        .border_1()
                        .border_color(rgb(p.strong))
                        .flex_none(),
                )
            })
            .child(icon("chevron-right", 14., p.dim));
        div().w_full().h(height).child(entry)
    }
}
