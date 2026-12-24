//! The chat's toolbar: the computer, the folder and the agent of what the window shows (pickers.rs),
//! then what can be done with it (actions.rs). Where a chat is only read, its model and reasoning
//! stand there too, since it has no composer to hold them.
mod actions;
mod options;
mod pickers;
mod related;

use super::ChatPage;
use crate::{look::HasLook, ui::measured};
pub use actions::Actions;
use gpui_kit::{
    AnyElement, Context, IntoElement, ParentElement, Pixels, Role, Styled, Window, div, prelude::*,
    px,
};
pub use options::Offered;
pub use pickers::Pickers;
pub(super) use related::ran_agents;

/// What decides how the toolbar lies.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    /// How wide the chat is.
    pub width: Pixels,
    /// The window is narrow, up to 1100 pixels: its names get less room.
    pub narrow: bool,
    /// The chat is a card beside a workflow's graph.
    pub card: bool,
    /// The interface's text is large enough that names need lines of their own.
    pub larger: bool,
}

impl Shape {
    /// What it is told apart from another by.
    pub fn key(&self) -> (u32, [bool; 3]) {
        let width = self.width.as_f32().to_bits();
        (width, [self.narrow, self.card, self.larger])
    }

    /// Whether the settings take another line rather than give way to each other.
    fn wraps(&self) -> bool {
        self.larger || self.card
    }

    /// Whether the actions fold into a menu: `@container chat-area`, in `em` of its text.
    fn folds(&self, em: Pixels) -> bool {
        let least = if self.larger { 55. } else { 40. };
        self.width <= em * least
    }
}

impl ChatPage {
    pub(super) fn toolbar(
        &mut self,
        shape: Shape,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let settings = self.pickers(shape, cx);
        let count = settings.len() as u16;
        let settings = settings.into_iter().enumerate().map(|(at, setting)| {
            let divider = (at > 0).then(|| {
                let agent = at == 2;
                let line = div()
                    .flex_none()
                    .w(px(1.))
                    .h(px(if agent { 20. } else { 16. }))
                    .bg(look.border_strong);
                // On a line of its own it would stand before nothing: the edge cuts it off there.
                match shape.larger {
                    true => line.absolute().left(px(-5.)),
                    false => line.mx(px(if agent { 6. } else { 3. })),
                }
            });
            div()
                .relative()
                .flex()
                .items_center()
                .min_w(px(0.))
                .when(shape.wraps(), |this| this.flex_none().max_w_full())
                .children(divider)
                .child(setting)
        });
        let configuration = div()
            .flex_1()
            .min_w(px(0.))
            .py(px(6.))
            .map(|this| match () {
                () if shape.larger => this
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x(px(9.))
                    .gap_y(px(2.)),
                () if shape.card => this.flex().flex_wrap().items_center().gap(px(2.)),
                // Short of room, the longest names give way first and short ones stay whole.
                () => this
                    .grid()
                    .grid_cols_max_content(count)
                    .justify_start()
                    .items_center()
                    .gap(px(2.)),
            })
            .children(settings.collect::<Vec<_>>());
        let actions = self.actions(shape, window, cx);
        let close = self.close_button();
        let lowered = |element: AnyElement| {
            div()
                .flex_none()
                .when(shape.larger, |this| this.mt(px(6.)))
                .child(element)
        };
        let (before, after, gap) = match shape.narrow {
            true => (10., 8., 6.),
            false => (14., 12., 12.),
        };
        let bar = div()
            .id("toolbar")
            .role(Role::Toolbar)
            .aria_label("Conversation settings")
            .flex()
            .flex_none()
            .map(|this| match shape.larger {
                true => this.items_start(),
                false => this.items_center(),
            })
            .justify_between()
            .gap(px(gap))
            .min_h(px(48.))
            .pl(px(before))
            .pr(px(after))
            .border_b_1()
            .border_color(look.border)
            .child(configuration)
            .child(lowered(actions))
            .children(close.map(lowered));
        measured("toolbar", bar).into_any_element()
    }
}
