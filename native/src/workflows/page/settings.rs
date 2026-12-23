//! A workflow's own settings, at the right of its graph (`.workflow-settings`): what it is for, where
//! it runs, whether its triggers start runs by themselves, and what keeps it from running.
use super::{
    editor::Editor,
    panel::{boxed, heading, panel},
    side::Side,
};
use crate::{
    look::{HasLook, Tokens},
    model::HasModel,
    ui::{
        Button, Held, TextStyles, Touchable, checkbox, icon, measured, ringed, room_before,
        scroll_box, spoken_item,
    },
    workflows::form::{area, driver_picker, named},
};
use gpui_kit::{
    AnyElement, App, Context, Entity, InteractiveElement, IntoElement, ParentElement, Pixels,
    Point, Render, Role, StatefulInteractiveElement, Styled, Subscription, Window, div, px,
};
use std::rc::Rc;

/// The settings of the workflow `editor` holds.
pub struct Settings {
    editor: Entity<Editor>,
    /// Asks to delete it.
    deletes: Rc<dyn Fn(&mut App)>,
    into: Point<Pixels>,
    _hears: [Subscription; 3],
}

impl Settings {
    pub fn new(
        editor: &Entity<Editor>,
        deletes: impl Fn(&mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        let model = cx.model();
        let (flows, workspace) = (model.flows.clone(), model.workspace.clone());
        // They are drawn as they were while the graph beside them moves, but for what these tell.
        let hears = [
            cx.observe(editor, |_, _, cx| cx.notify()),
            cx.observe(&flows, |_, _, cx| cx.notify()),
            cx.observe(&workspace, |_, _, cx| cx.notify()),
        ];
        Self {
            editor: editor.clone(),
            deletes: Rc::new(deletes),
            into: Point::default(),
            _hears: hears,
        }
    }
}

impl Side for Settings {
    fn begins(&mut self) -> &mut Point<Pixels> {
        &mut self.into
    }
}

/// What a workflow has wrong, or could have better, each after a dot.
fn issues(editor: &Editor, look: &Tokens) -> Option<AnyElement> {
    let issues = editor.issues();
    if issues.is_empty() {
        return None;
    }
    let size = look.text_xs;
    let reach = size * 2. / 3.;
    let rows = issues.iter().enumerate().map(|(at, issue)| {
        let color = if issue.blocking {
            look.danger
        } else {
            look.text_muted
        };
        let dot = div()
            .absolute()
            .left(px(18.) - reach - px(8.))
            .top(size / 2.)
            .size((reach + px(1.)) / 2.)
            .rounded_full()
            .bg(color);
        spoken_item(("issue", at), issue.message.clone())
            .relative()
            .flex_none()
            .pl(px(18.))
            .sized(size, look)
            .text_color(color)
            .child(dot)
            .child(issue.message.clone())
    });
    Some(
        div()
            .id("issues-list")
            .role(Role::List)
            .flex()
            .flex_col()
            .flex_none()
            .children(rows)
            .into_any_element(),
    )
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let editor = &self.editor;
        let (description, driver, paused, issues) = {
            let editor = editor.read(cx);
            let draft = editor.draft();
            (
                draft
                    .map(|draft| draft.description.clone())
                    .unwrap_or_default(),
                editor.driver(cx),
                editor.is_paused(),
                issues(editor, &look),
            )
        };
        let closes = editor.clone();
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .child(heading("Workflow", &look))
            .child(
                Button::icon("close-settings", icon("x", 16.), "Close workflow settings").on_click(
                    move |_, _, cx| closes.update(cx, |editor, cx| editor.show_settings(false, cx)),
                ),
            );
        let describes = editor.clone();
        let about = area("description", "Description", description)
            .rows(4)
            .on_type(move |text, _, cx| {
                let text = text.to_string();
                describes.update(cx, |editor, cx| {
                    editor.edit(|draft| draft.description = text, cx)
                });
            });
        let drives = editor.clone();
        let runs_on = driver_picker("driver", driver, move |driver, _, cx| {
            drives.update(cx, |editor, cx| {
                editor.edit(
                    |draft| {
                        draft.runs_on = driver.preferred;
                        draft.elsewhere = driver.elsewhere;
                        draft.continue_on = driver.continue_on;
                    },
                    cx,
                );
            });
        });
        let starts = editor.clone();
        let automatic =
            checkbox("automatic", "Automatic runs", !paused).on_change(move |on, _, cx| {
                starts.update(cx, |editor, cx| editor.set_automatic(on, cx))
            });
        let content = div()
            .flex()
            .flex_col()
            .min_h(gpui_kit::relative(1.))
            .gap(px(12.))
            .p(px(14.))
            .child(header)
            .child(named("Description", about, cx))
            .child(runs_on)
            .child(div().flex().flex_none().child(automatic))
            .children(issues)
            .child(delete(self.deletes.clone(), window, cx));
        // The panel scrolls itself, on its own ground, where text keeps its colored edges.
        let scrolls = scroll_box("settings-scroll").size_full().child(content);
        let whole = panel("Workflow settings").child(boxed(&look).child(scrolls));
        room_before(self.into).child(measured("workflow-settings", whole))
    }
}

/// Asks to delete the workflow, at the panel's end.
fn delete(act: Rc<dyn Fn(&mut App)>, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let look = cx.look();
    let held = Held::new("delete-workflow", None, true, window, cx);
    let words = div().child("Delete workflow");
    let button = div()
        .id(held.id.clone())
        .touches(&held.touch)
        .track_focus(&held.focus)
        .role(Role::Button)
        .aria_label("Delete workflow")
        .flex()
        .items_center()
        .gap(px(6.))
        .py(px(4.))
        .sized(look.text_sm, &look)
        .text_color(look.danger)
        .cursor_pointer()
        .on_click(move |_, _, cx| act(cx))
        .child(icon("trash", 15.).color(look.danger))
        .child(if held.hovered() {
            words.underline()
        } else {
            words
        });
    div()
        .flex()
        .flex_none()
        .mt_auto()
        .child(ringed(button, &held, px(0.)))
}
