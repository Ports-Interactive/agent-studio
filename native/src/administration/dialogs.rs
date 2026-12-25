//! The dialog of a workspace: its name and role, its key, and what is asked before it changes hands,
//! gets another key or is closed.
use super::{
    Administration, NAME, Step,
    relay::{Change, Role},
};
use crate::kit::{
    self, Child, Choice, Dialog, El, cancel, dialog, el, field, go, opt, pick, soft, switch,
};
use gpui_kit::{
    AppContext as _, ClipboardItem, Context, Entity, Focusable as _, IntoElement, Render,
    SharedString, Window,
    base::input::{InputEvent, InputState},
};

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
fn naming(before: &'static str, name: &SharedString, after: &'static str) -> El {
    el("p")
        .child(before)
        .child(el("b").child(name.clone()))
        .child(after)
}

impl Administration {
    fn name_field(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let begins = self.begins.take();
        let name = self.name.get_or_insert_with(|| {
            let name = cx.new(|cx| InputState::new(window, cx).placeholder("Name"));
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

    /// What a press does with it.
    fn does(
        cx: &Context<Self>,
        act: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl Fn(&kit::Press, &mut Window, &mut gpui_kit::App) + 'static {
        let own = cx.weak_entity();
        move |_, _, cx| {
            let _ = own.update(cx, |own, cx| act(own, cx));
        }
    }

    /// The form of a workspace, new or known.
    fn form(&mut self, shell: Dialog, window: &mut Window, cx: &mut Context<Self>) -> Dialog {
        let creates = self.step == Some(Step::Create);
        let name = self.name_field(window, cx);
        let mut form: Vec<Child> = vec![
            el("label.f")
                .child(el("span").child("Name"))
                .child(field(&name, "Name").key("administration/name"))
                .into(),
        ];
        if let Some(workspace) = self.chosen().cloned().filter(|_| !creates) {
            let own = self.selected == self.own();
            let roles = [Role::Admin, Role::Member];
            let roles = roles.map(|role| Choice::new(role, role.name())).into();
            let choose = cx.processor(|this: &mut Self, role, _, cx| {
                this.role = role;
                cx.notify();
            });
            let picks = pick("Role", self.role, roles, choose)
                .off(self.busy || !workspace.enabled || own)
                .draw();
            let why = own.then(|| "Make another one administrator first".into());
            form.push(opt("Role", why, vec![picks.key("administration/role").into()]).into());
            let kept = self.keeps_its_key();
            let why: Option<SharedString> = kept.then(|| match &*self.selected == super::OWNER {
                true => "Kept in the server’s own configuration".into(),
                false => "Hand the administration over first".into(),
            });
            let rotate = soft("Make a new one")
                .key("administration/rotate")
                .disabled(!self.can_change() || kept)
                .press(Self::does(cx, |this, cx| this.go(Step::Rotate, cx)));
            form.push(opt("Key", why, vec![rotate.into()]).into());
            if !kept {
                let own = cx.weak_entity();
                // One that is closed opens with a new key, since its old one is gone.
                let may = move |may: bool, _: &mut Window, cx: &mut gpui_kit::App| {
                    let step = if may { Step::Rotate } else { Step::Disable };
                    let _ = own.update(cx, |this, cx| this.go(step, cx));
                };
                let may = switch(
                    "May sign in",
                    None,
                    workspace.enabled,
                    self.can_change(),
                    may,
                );
                form.push(may.key("administration/may-sign-in").into());
            }
        }
        let saves = match (self.busy, creates) {
            (true, _) => "Saves…",
            (false, true) => "Create",
            (false, false) => "Save",
        };
        let save = go(saves)
            .key("administration/save")
            .disabled(!self.can_change() || self.written(cx).is_empty())
            .press(Self::does(cx, |this, cx| this.save(cx)));
        let own = cx.weak_entity();
        let leaves = cancel("Cancel", move |_, cx| {
            let _ = own.update(cx, |own, cx| own.leave(cx));
        });
        let shell = shell.first(&name.focus_handle(cx)).children(form);
        shell.foot(leaves.disabled(self.busy)).foot(save)
    }

    /// The new key, to be copied now or never.
    fn key(&mut self, shell: Dialog, cx: &mut Context<Self>) -> Dialog {
        let Some(issued) = &self.issued else {
            return shell;
        };
        let key = issued.key.clone();
        let copied = key.clone();
        let own = cx.weak_entity();
        let copy = soft(if self.copied { "Copied" } else { "Copy" })
            .key("administration/copy")
            .press(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copied.to_string()));
                let _ = own.update(cx, |own, cx| {
                    own.copied = true;
                    cx.notify();
                });
            });
        let done = go("Done")
            .key("administration/done")
            .press(Self::does(cx, |this, cx| this.leave(cx)));
        shell
            .child(el("p").child("It is shown this once. Whoever has it can open the workspace."))
            .child(
                el("code.key")
                    .key("administration/key")
                    .says(key.clone())
                    .child(key),
            )
            .foot(copy)
            .foot(done)
    }

    /// What is asked before a change that cannot be taken back alone.
    fn confirms(&mut self, step: Step, shell: Dialog, cx: &mut Context<Self>) -> Dialog {
        let name = self.chosen().map(|workspace| workspace.name.clone());
        let name = name.unwrap_or_default();
        let (does, asks) = match step {
            Step::Transfer => {
                let name = self.written(cx);
                (
                    "Hand it over",
                    naming(
                        "",
                        &name,
                        " administers from then on. This workspace becomes a member.",
                    ),
                )
            }
            Step::Rotate => {
                let after = " get a new key? Its devices sign in again with it.";
                ("Make a new key", naming("Should ", &name, after))
            }
            _ => {
                let after = "? Its devices disconnect. Its chats and settings stay.";
                ("Close it", naming("Close ", &name, after))
            }
        };
        let confirm = go(if self.busy { "Saves…" } else { does })
            .class_if(step == Step::Disable, "danger")
            .key("administration/confirm")
            .disabled(!self.can_change())
            .press(Self::does(cx, move |this, cx| {
                let id = this.selected.clone();
                match step {
                    Step::Transfer => this.save(cx),
                    Step::Rotate if !this.keeps_its_key() => this.change(Change::Rotate(id), cx),
                    Step::Disable if !this.keeps_its_key() => this.change(Change::Disable(id), cx),
                    _ => {}
                }
            }));
        let own = cx.weak_entity();
        let back = cancel("Back", move |_, cx| {
            let _ = own.update(cx, |own, cx| own.go(Step::Manage, cx));
        });
        let back = back.key("administration/back").disabled(self.busy);
        shell.child(asks).foot(back).foot(confirm)
    }
}

impl Render for Dialogs {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.of.update(cx, |this, cx| {
            let step = this.step.unwrap_or(Step::Create);
            let name = this
                .chosen()
                .map(|own| own.name.clone())
                .unwrap_or_default();
            let title: SharedString = match step {
                Step::Create => "New workspace".into(),
                Step::Manage => name,
                Step::Key => {
                    let issued = this.issued.as_ref().map(|own| own.workspace.clone());
                    format!("Key of {}", issued.unwrap_or_default()).into()
                }
                Step::Transfer => "Hand the administration over?".into(),
                Step::Rotate => "Make a new key?".into(),
                Step::Disable => format!("Close {name}?").into(),
            };
            let own = cx.weak_entity();
            let close = move |_: &mut Window, cx: &mut gpui_kit::App| {
                let _ = own.update(cx, |this, cx| match step {
                    Step::Transfer | Step::Rotate | Step::Disable => this.go(Step::Manage, cx),
                    _ => this.leave(cx),
                });
            };
            let shell = dialog(NAME, title)
                .size("small")
                .busy(this.busy)
                .on_close(close);
            let shell = match step {
                Step::Create | Step::Manage => this.form(shell, window, cx),
                Step::Key => this.key(shell, cx),
                step => this.confirms(step, shell, cx),
            };
            let error = this.error.clone().map(|error| {
                el("p.error")
                    .key(SharedString::from(format!("alert: {error}")))
                    .role("alert")
                    .child(error)
            });
            shell
                .children(error)
                .children(this.warned(cx))
                .draw(window, cx)
        })
    }
}
