//! How the dialog is drawn: where one is, the ways to elsewhere, and what can be done.
use super::{
    super::{NAME, paths, recent_in},
    FolderDialog, close,
    plain::Plain,
};
use crate::{
    look::{HasLook, Tokens},
    ui::{
        Button, Choice, Hinted, Kind, TextStyles, Width, checkbox, dialog, dialog_actions, editing,
        field, field_box, glowing, icon, measured, picker, scroll_box, spoken, spoken_heading,
    },
};
use gpui_kit::{
    AnyElement, Context, ElementId, Focusable, InteractiveElement, IntoElement, ParentElement,
    Render, Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
    base::input::InputAccessibility, div, px,
};
use std::rc::Rc;

impl FolderDialog {
    /// A button that opens the folder at `path`.
    pub(super) fn opens(
        &self,
        id: impl Into<SharedString>,
        path: SharedString,
        cx: &Context<Self>,
    ) -> Plain {
        let load = cx.processor(|this: &mut Self, path: SharedString, window, cx| {
            this.load(path, window, cx);
        });
        Plain {
            id: format!("folders/{}", id.into()).into(),
            name: SharedString::default(),
            hint: Some(path.clone()),
            usable: !self.busy(),
            colors: [[gpui_kit::transparent_black(); 2]; 2],
            radius: px(0.),
            lies: Box::new(|button, _| button),
            on_click: Rc::new(move |window, cx| load(path.clone(), window, cx)),
        }
    }

    /// The computer, and which of its environments.
    fn scope(&self, look: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let environments = self.ask.environments.iter();
        let environments =
            environments.map(|place| Choice::new(place.id.clone(), place.name.clone()));
        let choose = cx.processor(|this: &mut Self, id: SharedString, window, cx| {
            this.choose_environment(id, window, cx);
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .mt(px(-8.))
            .sized(look.text_sm, look)
            .text_color(look.text_muted)
            .child(
                spoken("folders/computer", format!("On {}", self.ask.computer))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child("On")
                    .child(
                        div()
                            .weight(500.)
                            .text_color(look.text)
                            .child(self.ask.computer.clone()),
                    ),
            )
            .child(
                picker(
                    "folders/environment",
                    "Folder environment",
                    Rc::new(environments.collect()),
                    self.environment.clone(),
                )
                .icon(icon("hard-drive", 14.))
                .disabled(self.saving.is_some() || self.ask.environments.is_empty())
                .on_change(move |id, window, cx| choose(id.clone(), window, cx)),
            )
    }

    fn place(
        &self,
        mark: &'static str,
        name: SharedString,
        path: SharedString,
        look: &Tokens,
        cx: &Context<Self>,
    ) -> Plain {
        let open = self.listing.as_ref().map(|listing| &listing.path);
        let active = !path.is_empty() && open == Some(&path);
        let (background, color) = match active {
            true => ([look.selected; 2], [look.text; 2]),
            false => (
                [look.hover.opacity(0.), look.hover],
                [look.text_secondary, look.text],
            ),
        };
        let marked = if active {
            look.accent_strong
        } else {
            look.text_muted
        };
        Plain {
            name: name.clone(),
            colors: [background, color],
            radius: look.radius_md,
            lies: Box::new(move |button, look| {
                button
                    .w_full()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(6.))
                    .border_1()
                    .border_color(gpui_kit::transparent_black())
                    .sized(look.text_base, look)
                    .child(icon(mark, 14.).color(marked))
                    .child(div().one_line().child(name))
            }),
            ..self.opens(format!("place/{path}"), path, cx)
        }
    }

    /// Where one goes to most: the folders chosen last, and the computer's own places.
    fn quick_access(&self, look: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let heading = |mark: Option<&'static str>, name: &'static str| {
            spoken_heading(name)
                .flex()
                .items_center()
                .gap(px(5.))
                .pt(px(6.))
                .px(px(8.))
                .pb(px(4.))
                .text_color(look.text_faint)
                .sized(look.text_xs, look)
                .weight(500.)
                .children(mark.map(|mark| icon(mark, 11.).color(look.text_faint)))
                .child(name)
        };
        let group = |places: Vec<Plain>| {
            let places = div().flex().flex_col().gap(px(1.)).children(places);
            places.mb(px(10.))
        };
        let recent = self.environment();
        let recent = recent.map(|place| recent_in(&self.recent, place));
        let recent: Vec<Plain> = recent
            .unwrap_or_default()
            .into_iter()
            .map(|(name, path)| Plain {
                id: format!("folders/recent/{path}").into(),
                ..self.place("folder", name, path, look, cx)
            })
            .collect();
        let home = self.home().cloned();
        let hint = home.clone().unwrap_or("Home folder".into());
        let load = cx.processor(|this: &mut Self, (), window, cx| {
            this.load(SharedString::default(), window, cx);
        });
        let home = Plain {
            id: "folders/home".into(),
            hint: Some(hint),
            usable: !self.busy() && !self.environment.is_empty(),
            on_click: Rc::new(move |window, cx| load((), window, cx)),
            ..self.place("house", "Home".into(), home.unwrap_or_default(), look, cx)
        };
        let places = self.places.get(&self.environment);
        let others = places.into_iter().flatten();
        let others = others.filter(|place| place.kind != "home").map(|place| {
            let mark = match place.kind.as_ref() {
                "folder" => "folder-open",
                _ => "hard-drive",
            };
            self.place(mark, place.name.clone(), place.path.clone(), look, cx)
        });
        let places: Vec<Plain> = std::iter::once(home).chain(others).collect();
        let recents = (!recent.is_empty()).then(|| {
            div()
                .child(heading(Some("clock"), "Recent"))
                .child(group(recent))
        });
        div()
            .id("folders/places")
            .role(Role::Complementary)
            .aria_label("Quick access")
            .flex()
            .flex_col()
            .flex_none()
            .w(look.text_px(188.))
            .min_h(px(0.))
            .child(
                scroll_box("folders/places/scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .border_r_1()
                    .border_color(look.border)
                    .child(
                        div()
                            .pr(px(10.))
                            .children(recents)
                            .child(heading(None, "Places"))
                            .child(group(places)),
                    ),
            )
    }

    /// The way to the folder, each on it to open.
    fn crumbs(&self, look: &Tokens, cx: &Context<Self>) -> impl IntoElement {
        let segments = paths::segments(&self.path);
        let count = segments.len();
        let current = |name: SharedString| {
            spoken("folders/current", name.clone())
                .max_w(look.text_px(240.))
                .px(px(6.))
                .py(px(3.))
                .one_line()
                .child(name)
        };
        let mut crumbs: Vec<AnyElement> = Vec::with_capacity(count * 2);
        for (at, segment) in segments.into_iter().enumerate() {
            let (name, path) = (SharedString::from(segment.name), segment.path);
            if at + 1 == count {
                let last = current(name).hint(path).text_color(look.text).weight(600.);
                crumbs.push(last.into_any_element());
                continue;
            }
            let crumb = Plain {
                name: name.clone(),
                colors: [
                    [look.hover.opacity(0.), look.hover],
                    [look.text_muted, look.text],
                ],
                radius: look.radius_sm,
                lies: Box::new(move |button, look| {
                    button
                        .max_w(look.text_px(240.))
                        .px(px(6.))
                        .py(px(3.))
                        .sized(look.text_base, look)
                        .child(div().one_line().child(name))
                }),
                ..self.opens(format!("crumb/{path}"), path.into(), cx)
            };
            crumbs.push(crumb.into_any_element());
            let line = icon("chevron-right", 12.).color(look.text_faint);
            crumbs.push(line.into_any_element());
        }
        if count == 0 {
            let says = match self.loading.is_some() {
                true => "Opening…",
                false => "No folder",
            };
            let none = current(says.into()).text_color(look.text_muted);
            crumbs.push(none.into_any_element());
        }
        div()
            .id("folders/crumbs")
            .role(Role::Navigation)
            .aria_label("Current folder")
            .flex()
            .flex_1()
            .flex_wrap()
            .items_center()
            .min_w(px(0.))
            .gap(px(1.))
            .p(px(2.))
            .sized(look.text_base, look)
            .children(crumbs)
    }

    fn location_bar(&self, look: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let small = |id: &'static str, mark: &'static str, size: f32, name: &'static str| {
            Button::icon(id, icon(mark, size), name).side(look.control_sm)
        };
        let up = small("folders/parent", "arrow-up", 15., "Parent folder")
            .hint("Parent folder (Backspace in the list)")
            .disabled(self.parent().is_none())
            .on_click(cx.listener(|this, _, window, cx| {
                if let Some(parent) = this.parent() {
                    this.load(parent, window, cx);
                }
            }));
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .min_h(px(38.))
            .px(px(3.))
            .py(px(2.))
            .border_1()
            .border_color(look.border_strong)
            .rounded(look.radius_lg)
            .bg(look.input_bg)
            .child(up);
        if !self.editing {
            let edit = small("folders/edit", "pencil", 14., "Edit path")
                .hint("Edit path (Ctrl+L)")
                .disabled(self.busy())
                .on_click(cx.listener(|this, _, window, cx| this.edit_path(window, cx)));
            return bar.child(self.crumbs(look, cx)).child(edit);
        }
        let empty = self.typed.read(cx).value().trim().is_empty();
        let go = Button::new("folders/go", "Go")
            .slim()
            .disabled(self.busy() || empty)
            .on_click(cx.listener(|this, _, window, cx| this.submit_path(window, cx)));
        let stop = self.listing.is_some().then(|| {
            small("folders/stop", "x", 15., "Stop editing path")
                .disabled(self.saving.is_some())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.editing = false;
                    cx.notify();
                }))
        });
        let path = field("folders/path", "Folder path", &self.typed)
            .slim(look.text_sm)
            .disabled(self.saving.is_some());
        let form = div()
            .flex()
            .flex_1()
            .min_w(px(0.))
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .font_family(look.code.family.clone())
                    .capture_key_down(cx.listener(Self::path_key))
                    .child(path),
            )
            .child(go)
            .children(stop);
        bar.child(form)
    }

    fn filter_bar(
        &self,
        look: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = ElementId::from("folders/filter");
        let focus = self.filter.focus_handle(cx);
        let focused = focus.is_focused(window);
        self.filter.update(cx, |filter, _| {
            let named = InputAccessibility::new(Some(Role::TextInput));
            filter.set_accessibility(named.with_label(Some("Filter folders".into())));
        });
        let (whole, glow) = field_box(&id, focused, false, window, cx);
        let faint = if focused {
            look.text_muted
        } else {
            look.text_faint
        };
        let clear = (!self.query.is_empty()).then(|| {
            Button::icon("folders/clear", icon("x", 13.), "Clear filter")
                .side(look.control_px(26.))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.filter
                        .update(cx, |filter, cx| filter.set_value("", window, cx));
                    this.filter.focus_handle(cx).focus(window, cx);
                }))
        });
        let whole = whole
            .flex()
            .items_center()
            .gap(px(8.))
            .w_full()
            .min_h(look.control_lg)
            .pl(px(10.))
            .pr(px(4.))
            .leading(1.45)
            .weight(500.)
            .cursor_text()
            .on_click(move |_, window, cx| focus.focus(window, cx))
            .child(icon("search", 14.).color(faint))
            .child(editing(&self.filter, look.text_base, cx).py(px(6.)))
            .children(clear);
        let show = cx.processor(|this: &mut Self, hidden: bool, _, cx| {
            this.show_hidden(hidden, cx);
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .capture_key_down(cx.listener(Self::filter_key))
                    .child(glowing(&id, whole, glow, look.radius_md)),
            )
            .child(
                checkbox("folders/hidden", "Show hidden", self.hidden)
                    .small()
                    .disabled(self.saving.is_some())
                    .on_change(move |hidden, window, cx| show(hidden, window, cx)),
            )
    }
}

impl Render for FolderDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let saving = self.saving.is_some();
        let shown = self.environment().map(|place| place.name.clone());
        let error = self.error.clone().map(|error| {
            let error = div()
                .id("folders/error")
                .role(Role::Alert)
                .aria_label(error.clone())
                .flex_none()
                .px(px(12.))
                .py(px(9.))
                .rounded(look.radius_md)
                .border_1()
                .border_color(look.danger_border)
                .bg(look.danger_soft)
                .text_color(look.danger)
                .text_size(look.text_sm)
                .leading(look.leading_normal)
                .child(error);
            measured("folders/error", error)
        });
        let status = self.listing.as_ref().map(|listing| {
            let holds = paths::described(&listing.entries);
            match listing.truncated {
                true => format!("{holds} · first 1,000 shown"),
                false => holds,
            }
        });
        let main = div()
            .id("folders/main")
            .role(Role::Region)
            .aria_label(format!(
                "Folders in {}",
                shown.unwrap_or("the selected environment".into())
            ))
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .gap(px(8.))
            .child(self.location_bar(&look, cx))
            .child(self.filter_bar(&look, window, cx))
            .children(error)
            .child(self.entries(&look, window, cx))
            .child(
                spoken("folders/status", status.clone().unwrap_or_default())
                    .flex_none()
                    .min_h(px(16.))
                    .text_size(look.text_xs)
                    .leading(look.leading_normal)
                    .text_color(look.text_muted)
                    .children(status),
            );
        let body = div()
            .flex()
            .flex_1()
            .min_h(px(0.))
            .gap(px(14.))
            .child(self.quick_access(&look, cx))
            .child(main);
        let actions = dialog_actions(cx)
            .flex_none()
            .items_center()
            .mt(px(2.))
            .child(
                Button::new("folders/cancel", "Cancel")
                    .disabled(saving)
                    .on_click(|_, _, cx| close(cx)),
            )
            .child(
                Button::new(
                    "folders/use",
                    if saving {
                        "Selecting…"
                    } else {
                        "Use this folder"
                    },
                )
                .kind(Kind::Primary)
                .disabled(self.usable().is_none())
                .on_click(cx.listener(Self::accept)),
            );
        dialog(NAME, "Choose a folder")
            .width(Width::Wide)
            .busy(saving)
            .first(&self.filter.focus_handle(cx))
            .on_close(|_, cx| close(cx))
            .child(
                div()
                    .id("folders/content")
                    .on_key_down(cx.listener(Self::key))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .gap(px(12.))
                    .child(self.scope(&look, cx))
                    .child(body)
                    .child(actions),
            )
    }
}
