//! Text as the chat shows it (docs/MIGRATION-2.0.md, ticket 7): Markdown with its code blocks, tables
//! and links, code in color, and choosing any of it across the chat.
//!
//! A text is read (`marked`, then `tree`, or `sanitize` where it holds HTML), laid out (`layout`,
//! `lines`, `table`) and drawn (`element`, `paint`) as Chromium does with 1.x's page, to the pixel.
//! What was read and laid out is kept (`document`), so a text that grows costs only its end, and a
//! frame only what is in sight. `answer` hands a chat's column the pieces of one, and `chosen` and
//! `choosing` let the user choose and copy any of it.
mod answer;
pub mod artifacts;
mod breaks;
mod choosing;
mod chosen;
mod code;
mod code_block;
mod console;
mod document;
mod element;
mod found;
pub mod highlight;
mod layout;
mod letters;
mod lines;
mod link;
pub mod links;
pub mod marked;
mod page;
mod paint;
mod plain;
mod runs;
mod said;
mod sanitize;
mod shaper;
mod sought;
mod source;
mod style;
mod table;
#[cfg(test)]
mod tests;
mod tree;
mod unit;

pub use answer::{Segment, TextBlock, segments};
pub use breaks::line_breaks;
pub use choosing::{Piece, Region, copy, piece, region};
pub use document::{Marker, MarkerKind, Passing, let_go, markers_in};
pub use found::{Ends, Found, Hit, InRegion, ends, lies};
pub use plain::{Selectable, selectable};
pub use said::{Blocks, Passage, Said};
pub use sought::Sought;
pub use source::{Source, source};
pub use tree::{Artifacts, Card};

/// How elements of their own tell the text they draw, so that it is chosen and copied with all other.
pub mod choice {
    pub use super::{
        choosing::listen,
        chosen::{Joint, Place, Runs, Stretch, Told, chosen, tell},
        found::{Marked, Marks},
    };
}

use crate::look::{HasLook, Tokens, fonts};
use document::{Document, Part};
use element::{Fails, Flow, Manner, Shows, Told, length};
use gpui_kit::{
    App, AppContext as _, ElementId, Entity, Hsla, IntoElement, ParentElement, Pixels, RenderOnce,
    SharedString, Styled, Task, Window, div,
};
use std::rc::Rc;
use style::Sheet;
use unit::Unit;

/// Has windows opened from now on choose text, and what draws it ready: labels take the letters their
/// font lacks from where an answer takes them, whose signs stay text where Windows would draw emoji.
pub fn init(cx: &mut App) {
    choosing::init(cx);
    shaper::prepare(cx);
    cx.text_system()
        .set_letter_fonts(|text, font, system, run| {
            letters::runs(text, font, fonts::is_code(font), system, run);
        });
}

/// How a text stands out from an answer's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Tone {
    #[default]
    Answer,
    Comment,
    Reasoning,
    Card,
    Panel,
}

/// `source`, Markdown, as a reply's answer shows it (`.prose`). It takes the width it is given.
#[derive(IntoElement)]
pub struct Markdown {
    id: ElementId,
    source: SharedString,
    /// One block of a text it draws instead.
    block: Option<TextBlock>,
    /// Whether nothing falls together with that above and below its text (`apart`).
    apart: [bool; 2],
    tone: Tone,
    artifacts: Artifacts,
    inert: bool,
    fails: Option<Fails>,
}

pub fn markdown(id: impl Into<ElementId>, source: impl Into<SharedString>) -> Markdown {
    Markdown {
        id: id.into(),
        source: source.into(),
        block: None,
        apart: [false; 2],
        tone: Tone::default(),
        artifacts: Artifacts::default(),
        inert: false,
        fails: None,
    }
}

impl Markdown {
    /// As a comment on a reply's work, quieter than its answer (`.progress-message`).
    pub fn comment(mut self) -> Self {
        self.tone = Tone::Comment;
        self
    }

    /// As a reply's reasoning, smaller and quieter yet (`.reasoning-text`).
    pub fn reasoning(mut self) -> Self {
        self.tone = Tone::Reasoning;
        self
    }

    /// As the words of a card, in the interface's letters, whose headings are as large as they are.
    pub fn card(mut self) -> Self {
        self.tone = Tone::Card;
        self
    }

    /// As a card's words, as plain as the rest of what they stand in.
    pub fn plain(mut self) -> Self {
        self.tone = Tone::Panel;
        self
    }

    /// Shows the artifacts it holds as cards, or, by default, as code.
    pub fn artifacts(mut self, artifacts: Artifacts) -> Self {
        self.artifacts = artifacts;
        self
    }

    /// Keeps the margin that the block a text begins with has within, as of a list's item, `above` it,
    /// and that of the one it ends with `below`: there is no larger one there to fall together with.
    pub fn apart(mut self, above: bool, below: bool) -> Self {
        self.apart = [above, below];
        self
    }

    /// Only shows it: nothing in it answers the pointer or the keyboard, as in a preview.
    pub fn inert(mut self) -> Self {
        self.inert = true;
        self
    }

    /// Who tells that a link could not be opened, in place of the window's notice.
    pub fn on_failure(
        mut self,
        fails: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.fails = Some(Rc::new(fails));
        self
    }
}

/// Reads texts off the window's thread, so that they show at once where they are drawn next.
pub fn prepare(sources: Vec<(SharedString, Artifacts)>, cx: &mut App) -> Task<()> {
    let read = sources.into_iter();
    let read = read.map(|(source, artifacts)| Document::soon(source, artifacts, cx));
    let read: Vec<_> = read.collect();
    cx.spawn(async move |_| {
        for read in read {
            read.await;
        }
    })
}

impl Tone {
    fn color(self, look: &Tokens) -> Hsla {
        match self {
            Self::Answer => look.text_prose,
            Self::Comment | Self::Card => look.text_secondary,
            Self::Reasoning => look.text_muted,
            Self::Panel => look.text,
        }
    }

    fn size(self, look: &Tokens) -> Pixels {
        match self {
            Self::Reasoning => look.chat_px(13.),
            Self::Card | Self::Panel => look.text_base,
            Self::Answer | Self::Comment => look.chat_size,
        }
    }
}

/// What a text's element keeps from frame to frame.
struct Reading {
    document: Option<Rc<Document>>,
    parts: Rc<[Rc<Part>]>,
    notes: Told,
    /// Reads a text too long for a frame, of which the last version shows until then.
    reads: Option<(SharedString, Artifacts, Task<()>)>,
}

impl Reading {
    /// Shows `source`, or has it read.
    fn show(kept: &Entity<Self>, source: &SharedString, artifacts: Artifacts, cx: &mut App) {
        let shows = kept.read(cx).document.as_ref();
        if shows.is_some_and(|document| document.is(source, artifacts)) {
            return;
        }
        if let Some(document) = Document::now(source, artifacts, cx) {
            kept.update(cx, |kept, _| kept.take(document));
            return;
        }
        let reads = kept.read(cx).reads.as_ref();
        if reads.is_some_and(|(read, of, _)| read == source && *of == artifacts) {
            return;
        }
        let read = Document::soon(source.clone(), artifacts, cx);
        let source = source.clone();
        kept.update(cx, |kept, cx| {
            let read = cx.spawn(async move |this, cx| {
                // Shown from here: among the texts that stay read others may have taken its place.
                let document = read.await;
                let _ = this.update(cx, |kept, cx| {
                    kept.take(document);
                    cx.notify();
                });
            });
            kept.reads = Some((source, artifacts, read));
        });
    }

    fn take(&mut self, document: Rc<Document>) {
        self.parts = document.parts.clone().into();
        (self.document, self.reads) = (Some(document), None);
    }
}

impl RenderOnce for Markdown {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let kept = window.use_keyed_state((self.id.clone(), "read"), cx, |_, cx| Reading {
            document: None,
            parts: Rc::new([]),
            notes: Told(cx.new(|_| layout::Notes::new())),
            reads: None,
        });
        let sheet = match self.tone {
            Tone::Card => Sheet::of_card(&look),
            Tone::Panel => Sheet::of_panel(&look),
            tone => Sheet::new(&look, tone.size(&look)),
        };
        let (above, below) = match &self.block {
            Some(block) => {
                let own = &block.parts[block.number];
                let is_same = |parts: &[Rc<Part>]| matches!(parts, [part] if Rc::ptr_eq(part, own));
                if !is_same(&kept.read(cx).parts) {
                    kept.update(cx, |kept, _| kept.parts = Rc::new([own.clone()]));
                }
                let (above, below) =
                    page::around(&block.parts, &(block.number..block.number + 1), &sheet);
                // The margin of what a text begins or ends with, as of a list's item, falls together
                // with the larger room a chat keeps around the text, but for one that stands apart.
                let is_last = block.number + 1 == block.parts.len();
                let [over, under] = self.apart;
                (
                    if block.is_first() && !over {
                        Unit::ZERO
                    } else {
                        above
                    },
                    if is_last && !under { Unit::ZERO } else { below },
                )
            }
            None => {
                Reading::show(&kept, &self.source, self.artifacts, cx);
                let parts = &kept.read(cx).parts;
                page::around(parts, &(0..parts.len()), &sheet)
            }
        };
        let kept = kept.read(cx);
        let scale = sheet.scale;
        let manner = Manner {
            sheet,
            plain: self.tone.color(&look),
            inert: self.inert,
            fails: self.fails,
            notes: kept.notes.clone(),
        };
        div()
            .mt(length(above, scale))
            .mb(length(below, scale))
            .child(Flow {
                id: self.id,
                shows: Shows::Blocks(kept.parts.clone()),
                manner: Rc::new(manner),
            })
    }
}
