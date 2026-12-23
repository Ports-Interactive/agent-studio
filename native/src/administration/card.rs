//! The card on the settings page: the relay's workspaces, how each stands, and managing them.
use super::{Administration, Step, relay::Workspace};
use crate::{
    look::HasLook,
    ui::{Button, Kind, TextStyles, icon, measured},
};
use gpui_kit::{
    AnyElement, Context, IntoElement, ParentElement, Render, SharedString, Styled, Window, div,
    prelude::*, px,
};

impl Administration {
    /// Why nothing can be changed now, and asking again.
    pub(super) fn warned(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let warning = self.warning.clone()?;
        let look = cx.look();
        let again = Button::new("administration/verify", "Check administrator access")
            .kind(Kind::Text)
            .disabled(self.refreshing)
            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)));
        let warned = div()
            .text_size(look.text_base)
            .leading(look.leading_normal)
            .text_color(look.danger)
            .child(warning)
            .child(div().flex().child(again));
        Some(measured("administration/warning", warned).into_any_element())
    }

    /// The workspace `workspace`, `at` its place in the list, with a line above every one but the first
    /// and the list's corners on the first and the last.
    fn row(
        &self,
        workspace: &Workspace,
        at: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let look = cx.look();
        let last = at + 1 == self.workspaces().len();
        // Within the line around the list.
        let corner = look.radius_lg - px(1.);
        let state = if workspace.enabled {
            "Enabled"
        } else {
            "Disabled"
        };
        let own = match workspace.id == self.own() {
            true => " · This workspace",
            false => "",
        };
        let managed = workspace.clone();
        let id = SharedString::from(format!("administration/{}/manage", workspace.id));
        let manage = Button::new(id, "Manage")
            .kind(Kind::Text)
            .leading(icon("settings-2", 15.))
            .says(format!("Manage workspace {}", workspace.name))
            .disabled(!self.can_change())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.begin(Step::Manage, Some(&managed), cx);
            }));
        let row = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .px(px(14.))
            .py(px(10.))
            .bg(look.hover)
            .when(at > 0, |this| this.border_t_1().border_color(look.border))
            .when(at == 0, |this| this.rounded_tl(corner).rounded_tr(corner))
            .when(last, |this| this.rounded_bl(corner).rounded_br(corner))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .min_w(px(0.))
                    .child(
                        div()
                            .sized(look.text_base, &look)
                            .weight(600.)
                            .text_color(look.text)
                            .child(workspace.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(look.text_xs)
                            .leading(look.leading_snug)
                            .text_color(look.text_muted)
                            .child(format!("{} · {state}{own}", workspace.role.name())),
                    ),
            )
            .child(div().flex_none().child(manage));
        measured(format!("workspace/{}", workspace.id), row)
    }
}

impl Render for Administration {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let feedback = self.feedback.clone().map(|says| {
            let says = div().my(px(6.)).child(says);
            let says = says
                .text_size(look.text_base)
                .leading(look.leading_normal)
                .text_color(look.text_muted);
            measured("administration/feedback", says)
        });
        if !self.is_admin() {
            // It says what became of it once, where its card stood.
            return div().children(feedback).into_any_element();
        }
        let again = Button::icon(
            "administration/again",
            icon("refresh-cw", 16.),
            "Refresh workspaces",
        )
        .disabled(self.refreshing || self.busy)
        .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)));
        let workspaces = self.workspaces().to_vec();
        let rows = workspaces.iter().enumerate();
        let rows: Vec<_> = rows
            .map(|(at, workspace)| self.row(workspace, at, cx))
            .collect();
        let create = Button::new("administration/create", "Create workspace")
            .leading(icon("plus", 15.))
            .disabled(!self.can_change())
            .on_click(cx.listener(|this, _, _, cx| this.begin(Step::Create, None, cx)));
        // A dialog over it says it there.
        let warned = self.warned(cx).filter(|_| self.step.is_none());
        div()
            .min_w(px(0.))
            .px(px(20.))
            .pt(px(18.))
            .pb(px(20.))
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_xl)
            .bg(look.surface_1)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(9.))
                            .mb(px(6.))
                            .text_size(look.text_md)
                            .leading(look.leading_tight)
                            .letter_spacing(look.tracking_tight, &look)
                            .weight(600.)
                            .child(icon("shield-check", 18.).color(look.text_muted))
                            .child("Workspace administration"),
                    )
                    .child(again),
            )
            .child(
                div()
                    .mt(px(14.))
                    .mb(px(16.))
                    .border_1()
                    .border_color(look.border)
                    .rounded(look.radius_lg)
                    .children(rows),
            )
            .child(div().flex().child(create))
            .children(feedback)
            .children(warned)
            .into_any_element()
    }
}
