//! Several lines of a workflow's settings: a command, a description or a list of one thing per line.
use super::follows::{Hears, follows};
use crate::{look::HasLook, ui::text_area};
use gpui_kit::{
    App, ElementId, FontWeight, IntoElement, ParentElement, RenderOnce, SharedString, Styled,
    Window,
    base::input::{TextareaMode, TextareaState},
    div,
    prelude::*,
    px,
};
use std::rc::Rc;

#[derive(IntoElement)]
pub struct Area {
    id: ElementId,
    label: SharedString,
    value: SharedString,
    placeholder: SharedString,
    rows: usize,
    code: bool,
    labelled: bool,
    hears: Hears,
}

/// Several lines named `label` for assistive technology, which show `value`.
pub fn area(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
) -> Area {
    Area {
        id: id.into(),
        label: label.into(),
        value: value.into(),
        placeholder: SharedString::default(),
        rows: 2,
        code: false,
        labelled: false,
        hears: Hears::default(),
    }
}

impl Area {
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// How many lines it shows until the user makes it another height.
    pub fn rows(mut self, rows: usize) -> Self {
        self.rows = rows;
        self
    }

    /// Stands within its label, as a dialog's fields do, and takes the weight of its text.
    pub fn labelled(mut self) -> Self {
        self.labelled = true;
        self
    }

    /// In the font code is in.
    pub fn code(mut self) -> Self {
        self.code = true;
        self
    }

    /// Hears each change as it is typed.
    pub fn on_type(
        mut self,
        typed: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.hears.typed = Some(Rc::new(typed));
        self
    }
}

impl RenderOnce for Area {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let text = follows::<TextareaMode>(
            &self.id,
            &self.value,
            &self.placeholder,
            self.hears,
            TextareaState::new,
            window,
            cx,
        );
        let lines = text_area(self.id, self.label, &text).rows(self.rows);
        let lines = match self.labelled {
            true => lines.labelled(),
            false => lines,
        };
        let lines = match self.code {
            true => lines,
            false => lines.spelled(),
        };
        div()
            .w_full()
            .min_w(px(0.))
            .when(self.code, |this| {
                this.font(look.code.font(FontWeight(400.)))
            })
            .child(lines)
    }
}
