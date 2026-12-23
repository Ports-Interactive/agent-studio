//! A block of code with its two controls, Copy and Run (code-blocks.ts, `.code-block` in styles.css):
//! quiet until the block is hovered or holds focus. Long lines scroll sideways within it.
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
    look::HasLook,
    motion::{EASE, fading, moving},
    ui::{
        Held, Hinted, TextStyles, Touchable, faded, icon, part, ringed, scroll_box, spinner, touch,
    },
};
use gpui_kit::{
    AnyElement, App, Bounds, BoxShadow, Canvas, ClipboardItem, CursorStyle, ElementId, Entity,
    Hitbox, HitboxBehavior, IntoElement, ParentElement, Pixels, Point, RenderOnce, SharedString,
    Styled, Task, Window, base, canvas, div, point, prelude::*, px, size,
};
use std::{ops::Range, rc::Rc, sync::Arc, time::Duration};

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

/// What a click on a control led to, shown on it for a moment.
#[derive(Clone, Debug, Default, PartialEq)]
enum Came {
    #[default]
    Nothing,
    Busy,
    Done(SharedString),
}

/// What a control of a block keeps.
#[derive(Default)]
struct Pressed {
    came: Came,
    /// Takes it back to rest.
    _settling: Option<Task<()>>,
}

/// What the controls of a block keep.
#[derive(Default)]
struct Controls {
    copy: Pressed,
    run: Pressed,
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
        let look = cx.look();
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
        let block = div()
            .size_full()
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_lg)
            .bg(look.code_bg);
        let block = match self.scrolls {
            true => block.child(
                scroll_box(part(&self.id, "scroll"))
                    .sideways()
                    .overflowing(true)
                    .size_full()
                    .child(div().flex_none().child(text)),
            ),
            false => block.child(text),
        };
        if self.manner.inert || !self.code.controls {
            return div().size_full().child(block).into_any_element();
        }
        let touched = touch(&self.id, window, cx);
        let kept = part(&self.id, "controls");
        let state = window.use_keyed_state(kept, cx, |_, _| Controls::default());
        let controls = self.controls(&state, touched.read(cx).hovered, window, cx);
        div()
            .id(self.id)
            .size_full()
            .relative()
            .touches(&touched)
            .child(block)
            .child(controls)
            .into_any_element()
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
    /// The controls in the block's corner, which a long first line ends cleanly under.
    fn controls(
        &self,
        state: &Entity<Controls>,
        hovered: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let look = cx.look();
        let copy = Held::new(part(&self.id, "copy"), None, true, window, cx);
        let shell = self
            .code
            .shell
            .filter(|shell| console::shells(cx).contains(shell));
        let run = shell.map(|shell| {
            let held = Held::new(part(&self.id, "run"), None, true, window, cx);
            (shell, held)
        });
        let has_focus = |held: &Held, window: &Window| held.focus.is_focused(window);
        let shown = hovered
            || has_focus(&copy, window)
            || run
                .as_ref()
                .is_some_and(|(_, held)| has_focus(held, window));
        let opacity = moving(
            &self.id,
            "controls",
            f32::from(shown),
            look.duration_fast,
            EASE,
            window,
            cx,
        );
        let (copied, ran) = {
            let state = state.read(cx);
            (state.copy.came.clone(), state.run.came.clone())
        };
        let code = self.code.text.clone();
        let own = state.clone();
        let copy = Control {
            held: copy,
            name: "Copy",
            hint: "Copy this code",
            icon: "copy",
            came: copied,
        };
        let copy = copy.shown(window, cx, move |window, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(code.to_string()));
            let done = Came::Done("Copied".into());
            settle(&own, |state| &mut state.copy, done, 1500, window, cx);
        });
        let run = run.map(|(shell, held)| {
            let control = Control {
                held,
                name: "Run",
                hint: run_hint(shell),
                icon: "terminal",
                came: ran,
            };
            let (own, code) = (state.clone(), self.code.clone());
            let notes = self.manner.notes.clone();
            control.shown(window, cx, move |window, cx| {
                // One console per click: a second click while one opens does nothing.
                if own.read(cx).run.came == Came::Busy {
                    return;
                }
                let of = Arc::as_ptr(&code);
                notes.tell(of, None, cx);
                settle(&own, |state| &mut state.run, Came::Busy, 0, window, cx);
                let opened = console::run(shell, &code.text, cx);
                let (own, notes, code) = (own.clone(), notes.clone(), code.clone());
                window
                    .spawn(cx, async move |cx| {
                        let opened = opened.await;
                        let _ = cx.update(|window, cx| {
                            let came = match &opened {
                                Ok(name) => Came::Done(format!("Opened in {name}").into()),
                                Err(_) => Came::Nothing,
                            };
                            settle(&own, |state| &mut state.run, came, 2500, window, cx);
                            notes.tell(Arc::as_ptr(&code), opened.err(), cx);
                        });
                    })
                    .detach();
            })
        });
        let controls = div()
            .flex()
            .gap(px(2.))
            .pt(px(6.))
            .pr(px(6.))
            .pb(px(6.))
            .pl(px(4.))
            .rounded_tr(look.radius_lg - px(1.))
            .rounded_bl(look.radius_md)
            .bg(look.code_bg)
            .shadow(vec![BoxShadow {
                color: look.code_bg,
                offset: point(px(-10.), px(0.)),
                blur_radius: px(8.),
                spread_radius: px(-4.),
                inset: false,
            }])
            .children(run)
            .child(copy);
        div()
            .absolute()
            .top(px(1.))
            .right(px(1.))
            .child(faded(controls, opacity).reaching(px(16.)))
            .into_any_element()
    }
}

/// Shows what a click led to for so many milliseconds, or until something else comes.
fn settle(
    state: &Entity<Controls>,
    of: fn(&mut Controls) -> &mut Pressed,
    came: Came,
    milliseconds: u64,
    window: &Window,
    cx: &mut App,
) {
    state.update(cx, |state, cx| {
        let rests = came == Came::Nothing;
        let settling = (milliseconds > 0 && !rests).then(|| {
            cx.spawn_in(window, async move |this, cx| {
                let wait = Duration::from_millis(milliseconds);
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |state, cx| {
                    of(state).came = Came::Nothing;
                    cx.notify();
                });
            })
        });
        *of(state) = Pressed {
            came,
            _settling: settling,
        };
        cx.notify();
    });
}

fn run_hint(shell: Console) -> &'static str {
    match shell {
        Console::Posix => "Run in a console, in this chat’s folder",
        Console::PowerShell => "Run in a PowerShell console, in this chat’s folder",
        Console::Cmd => "Run in a Command Prompt, in this chat’s folder",
    }
}

/// One of the controls of a block.
struct Control {
    held: Held,
    name: &'static str,
    hint: &'static str,
    icon: &'static str,
    came: Came,
}

impl Control {
    fn shown(
        self,
        window: &mut Window,
        cx: &mut App,
        act: impl Fn(&mut Window, &mut App) + 'static,
    ) -> AnyElement {
        let look = cx.look();
        let id = self.held.id.clone();
        let hovered = self.held.hovered();
        let (label, color) = match &self.came {
            Came::Nothing if hovered => (self.name.into(), look.text),
            Came::Nothing => (self.name.into(), look.text_muted),
            Came::Busy => ("Opening…".into(), look.text),
            Came::Done(label) => (label.clone(), look.success),
        };
        let background = match hovered {
            true => look.hover,
            false => gpui_kit::transparent_black(),
        };
        let background = fading(&id, "background", background, window, cx);
        let color = fading(&id, "color", color, window, cx);
        let mark = match &self.came {
            Came::Busy => spinner(13., color, cx),
            Came::Done(_) => icon("check", 13.).color(color).into_any_element(),
            Came::Nothing => icon(self.icon, 13.).color(color).into_any_element(),
        };
        let button = base::Button::new(id)
            .track_focus(&self.held.focus)
            .touches(&self.held.touch)
            .accessibility_label(label.clone())
            .flex()
            .flex_none()
            .items_center()
            .min_h(look.control_px(24.))
            .px(px(8.))
            .gap(px(5.))
            .rounded(look.radius_sm)
            .bg(background)
            .text_color(color)
            .font(look.interface.font(gpui_kit::FontWeight(500.)))
            .text_size(look.text_xs)
            .leading(1.)
            .whitespace_nowrap()
            .cursor_pointer()
            .hint(self.hint)
            .on_click(move |_, window, cx| act(window, cx))
            .child(mark)
            .child(label);
        ringed(button, &self.held, look.radius_sm).into_any_element()
    }
}
