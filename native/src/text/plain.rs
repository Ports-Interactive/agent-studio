//! Text that is no Markdown, shown as it is written in the style of what holds it, which can be chosen
//! as an answer's can. Its lines break where a browser's do.
use super::{
    document::Part,
    element::{Flow, Manner, Shows, Told},
    layout::Notes,
    style::{Ink, Sheet},
    tree::{Block, Inline, LineKind, Span, Style},
};
use crate::look::{HasLook, fonts::Face};
use gpui_kit::{
    App, AppContext as _, ElementId, FontStyle, IntoElement, RenderOnce, SharedString, TextStyle,
    Window, px,
};
use std::{ops::Range, rc::Rc, sync::Arc};

#[derive(IntoElement)]
pub struct Selectable {
    id: ElementId,
    text: SharedString,
    inked: Inked,
}

/// Parts of a text by their bytes, each in a color of its own.
type Inked = Vec<(Range<usize>, Ink)>;

/// `text`, its spaces and lines kept, in the font, size, line height and color around it. It takes no
/// more than its longest line needs where nothing stretches it, and as many lines as its width takes.
pub fn selectable(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Selectable {
    Selectable {
        id: id.into(),
        text: text.into(),
        inked: Vec::new(),
    }
}

impl Selectable {
    /// Its parts at `ranges`, by their bytes and in order, in the color of a warning, as what a
    /// command prints of its errors is.
    pub fn warned(self, ranges: impl IntoIterator<Item = Range<usize>>) -> Self {
        self.inked(ranges.into_iter().map(|part| (part, Ink::Warning)))
    }

    /// Its parts at these ranges, by their bytes and in order, each in a color of its own.
    pub fn inked(mut self, parts: impl IntoIterator<Item = (Range<usize>, Ink)>) -> Self {
        self.inked = parts.into_iter().collect();
        self
    }
}

/// What it keeps from frame to frame.
struct Kept {
    text: SharedString,
    italic: bool,
    inked: Inked,
    parts: Rc<[Rc<Part>]>,
    notes: Told,
}

fn part(text: &SharedString, italic: bool, inked: &Inked) -> Rc<[Rc<Part>]> {
    let mut lines = Inline::plain(text.clone());
    let style = Style {
        emphasis: italic,
        ..Style::default()
    };
    lines.spans.clear();
    let mut from = 0;
    let mut add = |end: usize, ink: Ink| {
        if end > from {
            lines.spans.push(Span {
                end,
                style: Style { ink, ..style },
                object: None,
            });
            from = end;
        }
    };
    for (part, ink) in inked {
        add(part.start.min(text.len()), Ink::Plain);
        add(part.end.min(text.len()), *ink);
    }
    add(text.len(), Ink::Plain);
    Rc::new([Part::new(Block::Lines(LineKind::Bare, Arc::new(lines)))])
}

/// The sheet of text set as `style`.
fn sheet(style: &TextStyle, scale: f32, window: &Window) -> Rc<Sheet> {
    let (font, rem) = (style.font(), window.rem_size());
    let size = style.font_size.to_pixels(rem);
    let system = window.text_system();
    let (own, em) = (system.resolve_font(&font), px(1000.));
    let face = Face {
        family: font.family,
        fallbacks: font.fallbacks.unwrap_or_default(),
        features: font.features,
        ascent: system.ascent(own, em) / em,
        descent: system.descent(own, em).abs() / em,
    };
    Rc::new(Sheet {
        scale,
        size: size.as_f32(),
        weight: font.weight.0,
        chat_scale: 1.,
        code_size: size.as_f32(),
        note: (size.as_f32(), 1.),
        leading: style.line_height_in_pixels(rem) / size,
        tight: 1.,
        tracking: 0.,
        leans: true,
        flat: false,
        chat: face.clone(),
        code: face,
    })
}

impl RenderOnce for Selectable {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = window.text_style();
        let italic = style.font_style != FontStyle::Normal;
        let kept = window.use_keyed_state((self.id.clone(), "plain"), cx, |_, cx| Kept {
            text: self.text.clone(),
            italic,
            inked: self.inked.clone(),
            parts: part(&self.text, italic, &self.inked),
            notes: Told(cx.new(|_| Notes::new())),
        });
        let before = kept.read(cx);
        if before.text != self.text || before.italic != italic || before.inked != self.inked {
            let parts = part(&self.text, italic, &self.inked);
            let text = self.text.clone();
            kept.update(cx, |kept, _| {
                (kept.text, kept.italic, kept.parts) = (text, italic, parts);
                kept.inked = self.inked;
            });
        }
        let kept = kept.read(cx);
        let manner = Manner {
            sheet: sheet(&style, cx.look().scale, window),
            plain: style.color,
            inert: false,
            fails: None,
            leads: None,
            notes: kept.notes.clone(),
        };
        Flow {
            id: self.id,
            shows: Shows::Blocks(kept.parts.clone()),
            manner: Rc::new(manner),
        }
    }
}
