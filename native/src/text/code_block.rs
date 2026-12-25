//! A block of code with its two controls, Copy and Run, which come with the pointer or the keyboard.
//! Long lines scroll sideways within it.
use super::{
    choosing,
    code::{Console, Frame, Lines, Paints},
    console,
    element::{Manner, Within, length},
    found::Marks,
    paint::{Painter, code_lines, sight},
    tree::Code,
    unit::Unit,
};
use crate::{
    kit::{El, copy, el, ib_of, tell},
    look::HasLook,
    ui::{part, scroll_box},
};
use gpui_kit::{
    App, Bounds, Canvas, CursorStyle, ElementId, Hitbox, HitboxBehavior, IntoElement,
    ParentElement, Pixels, Point, RenderOnce, Styled, Window, canvas, div, point, prelude::*, px,
    size,
};
use std::{ops::Range, rc::Rc, sync::Arc};

#[derive(IntoElement)]
pub struct CodeBlock {
    pub id: ElementId,
    pub code: Arc<Code>,
    pub lines: Rc<Lines>,
    pub width: Unit,
    pub scrolls: bool,
    pub manner: Rc<Manner>,
    /// Whose text it is, where that can be chosen, and what of it is.
    pub within: Option<Within>,
    pub chosen: Option<Range<usize>>,
}

/// Code longer than this is colored off the window's thread, a frame or more after it shows.
const AT_ONCE: usize = 400;

/// The colors of `code`, looked for if nobody has yet.
pub fn colors(code: &Arc<Code>, window: &Window, cx: &mut App) -> Option<Paints> {
    if !code.colors.are_found() {
        if code.language.is_none() || code.text.len() <= AT_ONCE {
            code.colors.find(code.language, &code.text);
        } else if code.colors.ask(window.current_view()) {
            let code = code.clone();
            cx.spawn(async move |cx| {
                let finds = code.clone();
                cx.background_spawn(async move {
                    finds.colors.find(finds.language, &finds.text);
                })
                .await;
                // Whoever drew it, and nothing else of the window.
                cx.update(|cx| {
                    for view in code.colors.waited() {
                        cx.notify(view);
                    }
                });
            })
            .detach();
        }
    }
    code.colors.now()
}

impl RenderOnce for CodeBlock {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let sheet = self.manner.sheet.clone();
        let scale = sheet.scale;
        let frame = Frame::new(&sheet);
        let wide = match self.scrolls {
            // What ends a line has no room after it, as a browser scrolls it.
            true => frame.beside + self.lines.width,
            false => self.width - frame.border * 2,
        };
        let high = frame.above * 2 + frame.line * self.lines.count() as i32;
        let paints = colors(&self.code, window, cx);
        let text = Lined {
            lines: self.lines.clone(),
            paints,
            frame,
            size: sheet.code_size,
            scale,
            inset: point(frame.beside, frame.above),
            within: self.within.clone(),
            chosen: self.chosen.clone(),
        };
        let text = text.shown().w(length(wide, scale)).h(length(high, scale));
        let block = match self.scrolls {
            true => scroll_box(part(&self.id, "scroll"))
                .sideways()
                .overflowing(true)
                .size_full()
                .child(div().flex_none().child(text))
                .into_any_element(),
            false => text.into_any_element(),
        };
        let whole = el("div.codeblock").key(self.id.clone()).put(block);
        let whole = match self.manner.inert || !self.code.controls {
            true => whole,
            false => whole.child(self.controls(window, cx)),
        };
        div().size_full().child(whole)
    }
}

/// Lines of code as an element draws them, which it is as large as.
struct Lined {
    lines: Rc<Lines>,
    paints: Option<Paints>,
    frame: Frame,
    size: f32,
    scale: f32,
    /// Where in the element the first line begins.
    inset: Point<Unit>,
    within: Option<Within>,
    chosen: Option<Range<usize>>,
}

/// Where lines of code are on the display.
struct Placed {
    first: Point<f32>,
    /// All of it, and each line in sight, where they can be chosen.
    whole: Option<Hitbox>,
    lines: Vec<Hitbox>,
}

impl Lined {
    fn shown(self) -> Canvas<Placed> {
        let own = Rc::new(self);
        let drawn = own.clone();
        canvas(
            move |bounds, window, _| own.place(bounds, window),
            move |_, placed, window, cx| drawn.draw(&placed, window, cx),
        )
    }

    fn draw(&self, placed: &Placed, window: &mut Window, cx: &mut App) {
        if let (Some(within), Some(whole)) = (&self.within, &placed.whole) {
            for line in &placed.lines {
                window.set_cursor_style(CursorStyle::IBeam, line);
            }
            choosing::listen(&within.text, whole, window);
        }
        let look = cx.look();
        let painter = Painter {
            look: &look,
            plain: look.code_text,
            sight: sight(window, look.scale),
        };
        let (paints, chosen) = (self.paints.as_ref(), self.chosen.as_ref());
        let marks = self.within.as_ref().and_then(|within| {
            let (block, number) = within.place;
            Some((Marks::of(&within.text)?, (block, number, 0)))
        });
        let marks = marks.as_ref().map(|(marks, place)| (marks, *place));
        let (lines, frame, first) = (&self.lines, &self.frame, placed.first);
        window.paint_layer(|window| {
            painter.code(
                lines, paints, frame, self.size, first, chosen, marks, window,
            );
        });
    }

    fn place(&self, bounds: Bounds<Pixels>, window: &mut Window) -> Placed {
        let scale = self.scale;
        let corner = bounds.origin.map(|place| place.as_f32() * scale);
        let first = corner + self.inset.map(Unit::pixels);
        let Some(within) = &self.within else {
            return Placed {
                first,
                whole: None,
                lines: Vec::new(),
            };
        };
        within.shifts.put(within.place, corner);
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let shaper = window.text_system().clone();
        let high = self.frame.line.pixels();
        let shown = code_lines(&sight(window, scale), &self.lines, &self.frame, first);
        let lines = shown.map(|number| {
            let wide = self
                .lines
                .line(number, self.paints.as_ref(), &*shaper)
                .width;
            let top = first.y + high * number as f32;
            let bounds = Bounds::new(
                point(px(first.x / scale), px(top / scale)),
                size(px(wide / scale), px(high / scale)),
            );
            window.insert_hitbox(bounds, HitboxBehavior::Normal)
        });
        Placed {
            first,
            lines: lines.collect(),
            whole: Some(hitbox),
        }
    }
}

impl CodeBlock {
    /// The controls in the block's corner.
    fn controls(&self, window: &mut Window, cx: &mut App) -> El {
        let text = self.code.text.clone();
        let copies = ib_of("copy", 14., "Copy")
            .key(part(&self.id, "copy"))
            .press(move |_, _, cx| copy(text.to_string(), cx));
        let shell = self
            .code
            .shell
            .filter(|shell| console::shells(cx).contains(shell));
        let runs = shell.map(|shell| self.runs(shell, window, cx));
        el("span.code-acts").children(runs).child(copies)
    }

    /// Runs it in a console, one for each press: another while one opens does nothing.
    fn runs(&self, shell: Console, window: &mut Window, cx: &mut App) -> El {
        let opens = window.use_keyed_state(part(&self.id, "opens"), cx, |_, _| false);
        let busy = *opens.read(cx);
        let (code, notes) = (self.code.clone(), self.manner.notes.clone());
        ib_of("terminal", 14., run_hint(shell))
            .key(part(&self.id, "run"))
            .disabled(busy)
            .press(move |_, _, cx| {
                notes.tell(Arc::as_ptr(&code), None, cx);
                opens.update(cx, |opens, cx| {
                    *opens = true;
                    cx.notify();
                });
                let opened = console::run(shell, &code.text, cx);
                let (opens, notes, code) = (opens.clone(), notes.clone(), code.clone());
                cx.spawn(async move |cx| {
                    let opened = opened.await;
                    cx.update(|cx| {
                        opens.update(cx, |opens, cx| {
                            *opens = false;
                            cx.notify();
                        });
                        if let Ok(name) = &opened {
                            tell(format!("Opened in {name}."), cx);
                        }
                        notes.tell(Arc::as_ptr(&code), opened.err(), cx);
                    });
                })
                .detach();
            })
    }
}

fn run_hint(shell: Console) -> &'static str {
    match shell {
        Console::Posix => "Run in a console, in this chat’s folder",
        Console::PowerShell => "Run in a PowerShell console, in this chat’s folder",
        Console::Cmd => "Run in a Command Prompt, in this chat’s folder",
    }
}
