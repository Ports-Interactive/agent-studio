//! Code by itself, in its colors and of any length, for whoever shows a file: the lines of
//! `ui::code_lines`, of which only those in sight are made, with what `highlight` finds in them.
use super::{
    code::{Colors, Paints},
    code_block::colors,
    highlight,
    tree::Code,
};
use crate::{
    look::HasLook,
    ui::{self, Set, code_leading, code_lines},
};
use gpui_kit::{App, ElementId, FontWeight, IntoElement, RenderOnce, SharedString, Window, px};
use std::{rc::Rc, sync::Arc};

/// Code as wide as its longest line and as high as all of them, with no room around it: what holds it
/// scrolls it.
#[derive(IntoElement)]
pub struct Source {
    id: ElementId,
    language: Option<&'static str>,
    text: SharedString,
}

/// `text` in the colors of `language`, which may be anything a fence is called, or nothing.
pub fn source(id: impl Into<ElementId>, language: &str, text: impl Into<SharedString>) -> Source {
    Source {
        id: id.into(),
        language: highlight::language(&language.to_lowercase()),
        text: text.into(),
    }
}

/// What it keeps from frame to frame.
struct Kept {
    code: Arc<Code>,
    paints: Option<Paints>,
    lines: Rc<ui::Code>,
}

impl RenderOnce for Source {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let read = || Kept {
            code: Arc::new(Code {
                label: SharedString::default(),
                language: self.language,
                text: self.text.clone(),
                controls: false,
                shell: None,
                colors: Colors::default(),
            }),
            paints: None,
            lines: Rc::new(ui::Code::new(self.text.clone())),
        };
        let kept = window.use_keyed_state((self.id.clone(), "source"), cx, |_, _| read());
        let shows = {
            let code = &kept.read(cx).code;
            code.text == self.text && code.language == self.language
        };
        if !shows {
            kept.update(cx, |kept, _| *kept = read());
        }
        let code = kept.read(cx).code.clone();
        let paints = colors(&code, window, cx);
        if kept.read(cx).paints.is_none() && paints.is_some() {
            kept.update(cx, |kept, _| {
                let found = paints.as_deref().cloned().unwrap_or_default();
                kept.lines = Rc::new(ui::Code::new(self.text.clone()).painted(found));
                kept.paints = paints;
            });
        }
        let size = look.code_size;
        let set = Set {
            font: look.code.font(FontWeight(400.)),
            size,
            leading: code_leading(size, 1.65, look.scale),
            color: look.code_text,
            faint: look.text_faint,
            selection: look.selection,
            along: px(0.),
            left: px(0.),
            right: px(0.),
            numbers: Vec::new(),
            stays: None,
            head: [px(0.); 2],
            tabs: 8,
        };
        code_lines(self.id, kept.read(cx).lines.clone(), set)
    }
}
