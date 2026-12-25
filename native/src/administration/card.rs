//! The relay's workspaces on the page Sync and data: how each stands, and managing them.
use super::{Administration, Step, relay::Workspace};
use crate::kit::{El, el, icon};
use gpui_kit::{Context, IntoElement, Render, SharedString, Window};

impl Administration {
    /// Why nothing can be changed now, and asking again.
    pub(super) fn warned(&self, cx: &mut Context<Self>) -> Option<El> {
        let warning = self.warning.clone()?;
        let own = cx.weak_entity();
        let again = el("button.quiet")
            .key("administration/verify")
            .disabled(self.refreshing)
            .child("Ask again")
            .press(move |_, _, cx| {
                let _ = own.update(cx, |own, cx| own.refresh(cx));
            });
        let warned = el("p.error").role("alert").key("administration/warning");
        Some(warned.child(warning).child(" ").child(again))
    }

    fn row(&self, workspace: &Workspace, cx: &mut Context<Self>) -> El {
        let mut says = workspace.role.name().to_owned();
        if !workspace.enabled {
            says += ", disabled";
        }
        if workspace.id == self.own() {
            says += ", this one";
        }
        let (own, managed) = (cx.weak_entity(), workspace.clone());
        let id = SharedString::from(format!("administration/{}/manage", workspace.id));
        el("button.line")
            .key(id)
            .disabled(!self.can_change())
            .child(icon("layers", 16.))
            .child(
                el("span.name")
                    .child(el("span").child(workspace.name.clone()))
                    .child(el("small").child(says)),
            )
            .child(icon("chevron-right", 14.))
            .press(move |_, window, cx| {
                let _ = own.update(cx, |own, cx| {
                    own.begin(Step::Manage, Some(&managed), window, cx);
                });
            })
    }
}

impl Render for Administration {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let section = el("div.sections").key("administration");
        let feedback = self.feedback.clone();
        let feedback = feedback.map(|says| el("p.none").key("administration/feedback").child(says));
        if !self.is_admin() {
            // It says what became of it once, where it stood.
            return section.children(feedback);
        }
        let workspaces = self.workspaces().to_vec();
        let rows: Vec<El> = workspaces.iter().map(|own| self.row(own, cx)).collect();
        let own = cx.weak_entity();
        let create = el("button.soft")
            .child(icon("plus", 14.))
            .child("New workspace")
            .key("administration/create")
            .disabled(!self.can_change())
            .press(move |_, window, cx| {
                let _ = own.update(cx, |own, cx| own.begin(Step::Create, None, window, cx));
            });
        // A dialog over it says it there.
        let warned = self.warned(cx).filter(|_| self.step.is_none());
        section
            .child(el("h4").child("Workspaces"))
            .children(rows)
            .child(el("div.acts").child(create))
            .children(feedback)
            .children(warned)
    }
}
