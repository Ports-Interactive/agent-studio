//! The dialog of a workspace: its name and role, its key, and what is asked before it changes hands,
//! gets another key or is closed.
use super::{
    Administration, NAME, Step,
    relay::{Change, Role},
};
use crate::{
    look::HasLook,
    ui::{
        Button, Choice, CodeStyles, Kind, TextStyles, dialog, dialog_actions, dialog_error,
        dialog_text, field, hairline, icon, measured, picker, selectable,
    },
};
use gpui_kit::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, Div, Entity, FontWeight,
    HighlightStyle, IntoElement, ParentElement, Render, SharedString, Styled, StyledText, Window,
    base::input::{InputEvent, InputState},
    div,
    prelude::*,
    px,
};
use std::rc::Rc;

/// The dialog, for as long as the administrator is in it.
pub(super) struct Dialogs {
    of: Entity<Administration>,
}

impl Dialogs {
    pub fn new(of: Entity<Administration>, cx: &mut Context<Self>) -> Self {
        cx.observe(&of, |_, _, cx| cx.notify()).detach();
        Self { of }
    }
}

/// A sentence with a name in it that stands out.
fn naming(before: &str, name: &str, after: &str, cx: &App) -> Div {
    let bold = HighlightStyle {
        color: Some(cx.look().text),
        font_weight: Some(FontWeight(600.)),
        ..HighlightStyle::default()
    };
    let named = before.len()..before.len() + name.len();
    let text = StyledText::new(format!("{before}{name}{after}")).with_highlights([(named, bold)]);
    dialog_text(cx).child(text)
}

/// Fields and what is said of them, one under another.
fn stack(gap: f32) -> Div {
    div().flex().flex_col().gap(px(gap))
}

impl Administration {
    fn name_field(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let begins = self.begins.take();
        let name = self.name.get_or_insert_with(|| {
            let name = cx.new(|cx| InputState::new(window, cx));
            cx.subscribe(&name, |this, _, event, cx| match event {
                InputEvent::PressEnter { .. } => this.save(cx),
                _ => cx.notify(),
            })
            .detach();
            name
        });
        let name = name.clone();
        if let Some(begins) = begins {
            name.update(cx, |name, cx| name.set_value(begins, window, cx));
        }
        let busy = self.busy;
        name.update(cx, |name, cx| name.set_disabled(busy, cx));
        name
    }

    /// The form of a workspace, new or known.
    fn form(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (&'static str, Div) {
        let look = cx.look();
        let creates = self.step == Some(Step::Create);
        let labelled = |label: &'static str, field: AnyElement| {
            stack(7.)
                .min_w(px(0.))
                .sized(look.text_sm, &look)
                .weight(500.)
                .text_color(look.text_secondary)
                .child(label)
                .child(field)
        };
        let name = self.name_field(window, cx);
        let name = field("administration/name", "Workspace name", &name)
            .labelled()
            .into_any_element();
        let mut form = stack(18.).child(labelled("Workspace name", name));
        if let Some(workspace) = self.chosen().cloned().filter(|_| !creates) {
            let own = self.selected == self.own();
            let roles = [Role::Member, Role::Admin];
            let roles = roles.map(|role| Choice::new(role.id(), role.name()));
            let choose = cx.processor(|this: &mut Self, id: SharedString, _, cx| {
                this.role = if id == Role::Admin.id() {
                    Role::Admin
                } else {
                    Role::Member
                };
                cx.notify();
            });
            let role = picker(
                "administration/role",
                "Workspace role",
                Rc::new(roles.into()),
                self.role.id(),
            )
            .field()
            .disabled(self.busy || !workspace.enabled || own)
            .on_change(move |id, window, cx| choose(id.clone(), window, cx));
            let kept = self.keeps_its_key();
            let rotate = Button::new("administration/rotate", "Rotate key")
                .disabled(!self.can_change() || kept)
                .on_click(cx.listener(|this, _, _, cx| this.go(Step::Rotate, cx)));
            let disable = Button::new("administration/disable", "Disable workspace")
                .kind(Kind::Text)
                .disabled(!self.can_change() || kept || !workspace.enabled)
                .on_click(cx.listener(|this, _, _, cx| this.go(Step::Disable, cx)));
            let why = match &*self.selected == super::OWNER {
                true => "Its key is managed in the server configuration.",
                false => "Transfer administration first.",
            };
            let line = |says: &'static str| dialog_text(cx).w_full().child(says);
            form = form
                .child(labelled("Role", role.into_any_element()))
                .when(own, |this| {
                    this.child(line(
                        "To transfer administration, manage another workspace.",
                    ))
                })
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(12.))
                        .pt(px(16.))
                        .border_t_1()
                        .border_color(look.border)
                        .when(kept, |this| this.child(line(why)))
                        .child(rotate)
                        .child(disable)
                        .when(!workspace.enabled, |this| {
                            this.child(line("Rotate its key to enable it again."))
                        }),
                );
        }
        let saves = match (self.busy, creates) {
            (true, _) => "Saving…",
            (false, true) => "Create workspace",
            (false, false) => "Save changes",
        };
        let cancel = Button::new("administration/cancel", "Cancel")
            .disabled(self.busy)
            .on_click(cx.listener(|this, _, _, cx| this.leave(cx)));
        let save = Button::new("administration/save", saves)
            .kind(Kind::Primary)
            .disabled(!self.can_change() || self.written(cx).is_empty())
            .on_click(cx.listener(|this, _, _, cx| this.save(cx)));
        let title = if creates {
            "Create workspace"
        } else {
            "Manage workspace"
        };
        let form = form.child(dialog_actions(cx).child(cancel).child(save));
        (title, form)
    }

    /// The new key, to be copied now or never.
    fn key(&mut self, cx: &mut Context<Self>) -> Div {
        let look = cx.look();
        let Some(issued) = &self.issued else {
            return div();
        };
        let after = " is ready. Copy its key now; it won’t be shown again.";
        let ready = naming("", &issued.workspace, after, cx);
        let key = issued.key.clone();
        let copied = key.clone();
        let copy = Button::new("administration/copy", "Copy key")
            .leading(icon("copy", 15.))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copied.to_string()));
                this.copied = true;
                cx.notify();
            }));
        let done = Button::new("administration/done", "Done")
            .kind(Kind::Primary)
            .on_click(cx.listener(|this, _, _, cx| this.leave(cx)));
        let size = look.code_px(12.);
        let shown = div()
            .min_h(size * (1.6 * 3.) + px(16.) + hairline(&look) * 2.)
            .px(px(11.))
            .py(px(8.))
            .border_1()
            .border_color(look.border_strong)
            .rounded(look.radius_md)
            .bg(look.input_bg)
            .code(size, &look)
            .leading(1.6)
            .text_color(look.text)
            .child(selectable("administration/key", key));
        stack(16.)
            .child(ready)
            .child(
                stack(7.)
                    .sized(look.text_sm, &look)
                    .weight(500.)
                    .text_color(look.text_secondary)
                    .child("New workspace key")
                    .child(measured("administration/key/box", shown)),
            )
            .when(self.copied, |this| {
                this.child(dialog_text(cx).child("Key copied."))
            })
            .child(dialog_actions(cx).child(copy).child(done))
    }

    /// What is asked before a change that cannot be taken back alone.
    fn confirms(&mut self, step: Step, cx: &mut Context<Self>) -> (&'static str, Div) {
        let name = self.chosen().map(|workspace| workspace.name.clone());
        let name = name.unwrap_or_default();
        let (title, does, asks) = match step {
            Step::Transfer => {
                let name = self.written(cx);
                let after = "? Your current workspace will become a member.";
                let asks = naming("Transfer administration to ", &name, after, cx);
                ("Transfer administration", "Transfer administration", asks)
            }
            Step::Rotate => {
                let after = "? Its devices must pair again.";
                let asks = naming("Replace the key for ", &name, after, cx);
                ("Rotate workspace key", "Rotate key", asks)
            }
            _ => {
                let after = "? Its devices disconnect; saved chats and settings are kept.";
                let asks = naming("Disable access to ", &name, after, cx);
                ("Disable workspace", "Disable workspace", asks)
            }
        };
        let back = Button::new("administration/back", "Back")
            .disabled(self.busy)
            .on_click(cx.listener(|this, _, _, cx| this.go(Step::Manage, cx)));
        let confirm = Button::new(
            "administration/confirm",
            if self.busy { "Saving…" } else { does },
        )
        .kind(Kind::Primary)
        .disabled(!self.can_change())
        .on_click(cx.listener(move |this, _, _, cx| {
            let id = this.selected.clone();
            match step {
                Step::Transfer => this.save(cx),
                Step::Rotate if !this.keeps_its_key() => this.change(Change::Rotate(id), cx),
                Step::Disable if !this.keeps_its_key() => this.change(Change::Disable(id), cx),
                _ => {}
            }
        }));
        let asks = stack(16.).child(asks);
        (
            title,
            asks.child(dialog_actions(cx).child(back).child(confirm)),
        )
    }
}

impl Render for Dialogs {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.of.update(cx, |this, cx| {
            let step = this.step.unwrap_or(Step::Create);
            let (title, content) = match step {
                Step::Create | Step::Manage => this.form(window, cx),
                Step::Key => ("Workspace key", this.key(cx)),
                step => this.confirms(step, cx),
            };
            let close = cx.processor(move |this: &mut Administration, _: (), _, cx| match step {
                Step::Transfer | Step::Rotate | Step::Disable => this.go(Step::Manage, cx),
                _ => this.leave(cx),
            });
            let error = this.error.clone();
            let warned = this.warned(cx);
            dialog(NAME, title)
                .busy(this.busy)
                .on_close(move |window, cx| close((), window, cx))
                .children(error.map(|error| dialog_error(error, cx)))
                .children(warned.map(|warned| div().mb(px(16.)).child(warned)))
                .child(content)
        })
    }
}
