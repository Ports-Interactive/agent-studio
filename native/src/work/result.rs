//! What a call was given and what it returned, as one transcript (ToolResult.svelte): its command, its
//! input and its output, which is read from the computer that ran it once the call is open.
mod written;

use super::command::apart;
use written::{command_text, given, json_code, shell_name, written};
pub use written::{code_set, letter_width};

use super::{
    lane::Lane,
    marks::{alerts, figures, told},
    outputs::{self, Asked, Read, Reads, Shown},
    visual::{does, file_language},
};
use crate::{
    format,
    look::{HasLook, Tokens},
    model::{ActivityStatus, Status, Tool},
    motion::fading,
    text::Said,
    ui::{
        Code, CodeLines, Held, Hinted, Lines, Numbers, Set, TextStyles, Touchable, code_lines,
        icon, measured, ringed, scroll_box, spinner,
    },
    viewers,
};
use gpui_kit::{
    AnyElement, App, ClipboardItem, Div, ElementId, Hsla, IntoElement, ParentElement, Role,
    SharedString, Stateful, Styled, Window, base, div, prelude::*, px,
};
use std::{rc::Rc, time::Duration};

/// Said beside a command or an input that its call's record holds the beginning of.
const SHORTENED: &str = "Shortened";
/// How high a command stands before it scrolls, and a result, about 18 lines of it.
const COMMAND: f32 = 200.;
const RESULT: f32 = 342.;
/// A result of more lines than this can be unrolled.
const TALL: usize = 18;
/// How long a button says that it copied.
const COPIED: Duration = Duration::from_millis(1500);

/// A small action of a result's bar (`.result-action`).
fn action(
    id: impl Into<ElementId>,
    name: SharedString,
    draw: impl FnOnce(Div, Hsla) -> Div,
    disabled: bool,
    click: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let held = Held::new(id, None, !disabled, window, cx);
    let id = held.id.clone();
    let clear = gpui_kit::transparent_black();
    let (ground, color) = match held.hovered() {
        true => (look.hover, look.text),
        false => (clear, look.text_muted),
    };
    let ground = fading(&id, "background", ground, window, cx);
    let color = fading(&id, "color", color, window, cx);
    let line = div()
        .flex()
        .items_center()
        .gap(px(4.))
        .h(look.control_px(22.))
        .px(px(7.))
        .sized(look.text_xs, &look)
        .weight(500.)
        .whitespace_nowrap()
        .text_color(color);
    let button = base::Button::new(id)
        .track_focus(&held.focus)
        .touches(&held.touch)
        .disabled(disabled)
        .accessibility_label(name)
        .relative()
        .flex()
        .flex_none()
        .rounded(look.radius_sm)
        .bg(ground)
        .cursor_pointer()
        .on_click(move |_, window, cx| click(window, cx))
        .child(draw(line, color));
    ringed(button, &held, look.radius_sm).into_any_element()
}

/// Copies `text`, and says so for a moment.
fn copies(
    id: SharedString,
    what: &'static str,
    text: SharedString,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let copied = window.use_keyed_state((ElementId::from(id.clone()), "copied"), cx, |_, _| 0_u32);
    let done = *copied.read(cx) > 0;
    let name: SharedString = format!("Copy {what}").into();
    action(
        id,
        name,
        |line, color| match done {
            true => line.child(icon("check", 12.).color(color)).child("Copied"),
            false => line.child(icon("copy", 12.).color(color)).child("Copy"),
        },
        false,
        move |_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
            copied.update(cx, |copied, cx| {
                *copied += 1;
                cx.notify();
            });
            let over = copied.downgrade();
            cx.spawn(async move |cx| {
                cx.background_executor().timer(COPIED).await;
                let _ = over.update(cx, |copied, cx| {
                    *copied = copied.saturating_sub(1);
                    cx.notify();
                });
            })
            .detach();
        },
        window,
        cx,
    )
}

/// The bar over a section: its title, and what is known of it.
fn bar(title: &'static str, top: bool, look: &Tokens) -> Div {
    let inner = look.radius_md - px(1.);
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(10.))
        .gap_y(px(4.))
        .min_h(px(28.))
        .pl(px(12.))
        .pr(px(6.))
        .py(px(3.))
        .border_b_1()
        .border_color(look.border)
        .bg(look.surface_1)
        .when(top, |this| this.rounded_t(inner))
        .sized(look.text_xs, look)
        .text_color(look.text_muted)
        .child(
            div()
                .weight(600.)
                .text_color(look.text_secondary)
                .child(title),
        )
}

/// A part of a transcript, which assistive technology finds by its name.
fn region(called: &'static str) -> Stateful<Div> {
    div().id(called).role(Role::Region).aria_label(called)
}

/// A quiet line about a result.
fn note(look: &Tokens, color: Hsla) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.))
        .px(px(12.))
        .py(px(8.))
        .text_size(look.text_xs)
        .leading(look.leading_normal)
        .text_color(color)
}

/// The transcript of a call, or nothing where neither its command, nor its input, nor its output
/// was recorded.
pub fn panel(
    lane: &Rc<Lane>,
    tool: &Tool,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    if tool.command.is_none() && tool.input.is_none() && tool.output.is_none() {
        return None;
    }
    let look = cx.look();
    let (run, reply) = {
        let message = lane.message(cx)?;
        (message.run_id.clone(), lane.standing(message, cx))
    };
    let result = Result::of(lane, tool, run, cx);
    let shown = result.latest();
    let output = shown.as_ref().map(|shown| &shown.output);
    let mut sections: Vec<AnyElement> = Vec::new();
    let whole = output.and_then(|output| output.command.clone());
    if let Some(command) = whole.clone().or(tool.command.clone()) {
        let shortened = tool.command_truncated == Some(true) && whole.is_none();
        let name = result.name("command");
        let shell = tool.shell.clone();
        let text = given(&name, &command, || written(&command, shell.as_deref()));
        let set = code_set(&look);
        let title = shell_name(tool.shell.as_deref());
        let bar = bar(title, sections.is_empty(), &look)
            .when(shortened, |this| {
                this.child(told(div(), SHORTENED).child(SHORTENED))
            })
            .child(div().flex_1())
            .child(copies(
                result.name("copy-command"),
                "command",
                command,
                window,
                cx,
            ));
        let code = |text: Div| {
            text.font(set.font.clone())
                .text_size(set.size)
                .line_height(set.leading)
                .px(px(12.))
        };
        let hooks = (!text.hooks.is_empty()).then(|| {
            told(code(div()), text.hooks.clone())
                .pt(px(8.))
                .text_color(look.text_faint)
                .hint("Added by a configured CLI hook")
                .child(text.hooks.clone())
        });
        sections.push(
            region("Command")
                .child(bar)
                .child(
                    scroll_box(name)
                        .stop(Role::Region, "Command text", None)
                        .max_h(px(COMMAND))
                        .children(hooks)
                        .child(
                            told(code(div()), text.code.text().clone())
                                .py(px(8.))
                                .text_color(look.text)
                                .child(command_text(&text, tool.shell.as_deref(), &look)),
                        ),
                )
                .into_any_element(),
        );
    }
    let whole = output.and_then(|output| output.input.clone());
    if let Some(input) = whole.clone().or(tool.input.clone()) {
        let shortened = tool.input_truncated == Some(true) && whole.is_none();
        let name = result.name("input");
        let text = given(&name, &input, || json_code(&input));
        let bar = bar("Input", sections.is_empty(), &look)
            .when(shortened, |this| {
                this.child(told(div(), SHORTENED).child(SHORTENED))
            })
            .child(div().flex_1())
            .child(copies(
                result.name("copy-input"),
                "input",
                input.clone(),
                window,
                cx,
            ));
        let lines = code_lines("lines", text.code.clone(), code_set(&look));
        let lines = scroll_box(name)
            .both_ways()
            .stop(Role::Region, "Input text", Some(input))
            .max_h(px(RESULT))
            .child(lines);
        sections.push(region("Input").child(bar).child(lines).into_any_element());
    }
    if tool.output.is_some() {
        let first = sections.is_empty();
        sections.push(result.section(tool, shown, first, window, cx));
    } else if tool.command.is_some() && tool.background != Some(true) {
        let runs = tool.status == ActivityStatus::Running;
        let said = match (runs, reply == Status::Running) {
            (true, true) => Some("The output appears when the command finishes."),
            (true, false) => None,
            (false, _) => Some("Output was not recorded for this call."),
        };
        sections.extend(said.map(|said| quiet(said, &look)));
    }
    let panel = div()
        .min_w(px(0.))
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_md)
        .bg(look.code_bg)
        .children(sections.into_iter().enumerate().map(|(at, section)| {
            div()
                .min_w(px(0.))
                .when(at > 0, |this| this.border_t_1().border_color(look.border))
                .child(section)
        }));
    let panel = measured(result.name("panel"), panel);
    Some(div().mt(px(8.)).mb(px(4.)).child(panel).into_any_element())
}

/// What the transcript of a call says, as `panel` draws it.
pub fn said(lane: &Rc<Lane>, tool: &Tool, cx: &mut App) -> Vec<Said> {
    let Some(run) = lane.message(cx).map(|message| message.run_id.clone()) else {
        return Vec::new();
    };
    if tool.command.is_none() && tool.input.is_none() && tool.output.is_none() {
        return Vec::new();
    }
    let result = Result::of(lane, tool, run, cx);
    let shown = result.latest();
    let output = shown.as_ref().map(|shown| &shown.output);
    let whole = |of: fn(&outputs::Output) -> &Option<SharedString>| {
        output.and_then(|output| of(output).clone())
    };
    let command = whole(|output| &output.command).or(tool.command.clone());
    let input = whole(|output| &output.input).or(tool.input.clone());
    let command = command.map(|command| Said::plain(apart(&command).1.to_owned()));
    let mut said: Vec<Said> = command.into_iter().collect();
    said.extend(input.map(|input| Code::new(input).said()));
    let returned = tool.output.is_some() && (result.empty || !result.lost);
    for shown in shown.iter().filter(|_| returned) {
        let streams = [&shown.stdout, &shown.stderr].into_iter();
        let streams = streams.filter(|stream| stream.count() > 0);
        said.extend(streams.map(|stream| stream.said()));
    }
    said
}

/// A call's result as far as it is known.
struct Result {
    lane: Rc<Lane>,
    tool: SharedString,
    asked: Option<Asked>,
    /// What was read, or none where there is nothing to read or no reply to read it of.
    read: Option<Read>,
    /// What was read of its ends, while all of it is.
    before: Option<Rc<Shown>>,
    /// The call returned nothing.
    empty: bool,
    /// It has no run, whose computer could answer.
    lost: bool,
}

impl Result {
    fn of(lane: &Rc<Lane>, tool: &Tool, run: Option<SharedString>, cx: &mut App) -> Self {
        let summary = tool.output.as_ref();
        let empty =
            summary.is_some_and(|output| output.bytes == 0 && output.images.unwrap_or(0) == 0);
        let cut = tool.command_truncated == Some(true) || tool.input_truncated == Some(true);
        let full = lane.is_open(&format!("full:{}", tool.id), cx);
        // A shortened command or input comes whole from the same result.
        let reads = summary.is_some() && (!empty || cut);
        let asked = run.as_ref().filter(|_| reads).map(|run| Asked {
            run: run.clone(),
            tool: tool.id.clone(),
            full,
        });
        let file = does(tool, "read");
        let how = Reads {
            connection: lane.connection(cx),
            language: tool
                .path
                .as_deref()
                .filter(|_| file)
                .and_then(file_language),
            file,
        };
        let read = asked
            .as_ref()
            .map(|asked| outputs::read(asked, how, &lane.of, cx));
        let ends = asked.as_ref().filter(|_| full).map(|asked| Asked {
            full: false,
            ..asked.clone()
        });
        Self {
            lane: lane.clone(),
            tool: tool.id.clone(),
            asked,
            read,
            before: ends.and_then(|ends| outputs::known(&ends, cx)),
            empty,
            lost: run.is_none(),
        }
    }

    fn name(&self, part: &str) -> SharedString {
        self.lane.key(format_args!("result:{}/{part}", self.tool))
    }

    /// What shows of it: a longer reading keeps what does until it arrives.
    fn latest(&self) -> Option<Rc<Shown>> {
        match &self.read {
            Some(Read::Ready(shown)) => Some(shown.clone()),
            _ => self.before.clone(),
        }
    }

    /// What it returned.
    fn section(
        &self,
        tool: &Tool,
        shown: Option<Rc<Shown>>,
        first: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let look = cx.look();
        let Some(summary) = &tool.output else {
            return div().into_any_element();
        };
        let file = does(tool, "read");
        let meta = match self.empty {
            true => "No output".to_owned(),
            false => {
                let counted = |count: u64, one: &str, several: &str| {
                    let noun = if count == 1 { one } else { several };
                    format!("{} {noun}", format::count(count as i64))
                };
                let images = summary.images.unwrap_or(0);
                let lines = (summary.lines > 0 || images == 0)
                    .then(|| counted(summary.lines, "line", "lines"));
                let images = (images > 0)
                    .then(|| format!("{images} {}", if images == 1 { "image" } else { "images" }));
                let both: Vec<String> = lines.into_iter().chain(images).collect();
                both.join(" · ")
            }
        };
        let title = if file { "File content" } else { "Output" };
        let figures = figures(&look);
        let expanded: SharedString = format!("expanded:{}", tool.id).into();
        let unrolled = self.lane.is_open(&expanded, cx);
        let lines = shown
            .as_ref()
            .map_or(0, |shown| shown.stdout.count() + shown.stderr.count());
        let mut head = bar(title, first, &look)
            .child(
                told(div(), meta.clone())
                    .font_features(figures.clone())
                    .child(meta),
            )
            .children(summary.exit_code.map(|code| {
                let (ground, color) = match code {
                    0 => (look.success_soft, look.success),
                    _ => (look.danger_soft, look.danger),
                };
                let says = SharedString::from(format!("Exit code {code}"));
                told(div(), says.clone())
                    .px(px(6.))
                    .rounded(look.radius_full)
                    .bg(ground)
                    .text_color(color)
                    .text_size(look.text_2xs)
                    .line_height(look.text_px(17.))
                    .weight(600.)
                    .font_features(figures)
                    .hint("Exit code reported by the provider")
                    .child(says)
            }))
            .child(div().flex_1());
        if let Some(shown) = shown.as_ref().filter(|_| lines > 0) {
            if lines > TALL {
                let (lane, name) = (self.lane.clone(), expanded);
                let label = if unrolled { "Show less" } else { "Show all" };
                head = head.child(action(
                    self.name("expand"),
                    label.into(),
                    |line, _| line.child(label),
                    false,
                    move |_, cx| lane.set_open(&name, !unrolled, cx),
                    window,
                    cx,
                ));
            }
            let (stdout, stderr) = (&shown.output.stdout.text, &shown.output.stderr.text);
            let both: SharedString = match (stdout.is_empty(), stderr.is_empty()) {
                (_, true) => stdout.clone(),
                (true, _) => stderr.clone(),
                _ => {
                    let between = if stdout.ends_with('\n') { "" } else { "\n" };
                    format!("{stdout}{between}{stderr}").into()
                }
            };
            head = head.child(copies(self.name("copy-output"), "output", both, window, cx));
        }
        let failed =
            tool.status == ActivityStatus::Error || summary.exit_code.is_some_and(|code| code != 0);
        let body = match (&self.read, shown) {
            _ if self.lost && !self.empty => {
                vec![quiet("Output unavailable for this reply.", &look)]
            }
            (_, Some(shown)) => self.shown(tool, &shown, unrolled, failed, window, cx),
            (Some(Read::Reading), None) => vec![
                note(&look, look.text_muted)
                    .id("reading")
                    .role(Role::Status)
                    .aria_label("Loading output…")
                    .child(spinner(13., look.text_muted, cx))
                    .child("Loading output…")
                    .into_any_element(),
            ],
            (Some(Read::Failed(error)), None) => vec![self.failure(error, window, cx)],
            _ => Vec::new(),
        };
        region(title).child(head).children(body).into_any_element()
    }

    /// Why it could not be read, and asking again.
    fn failure(&self, error: &SharedString, window: &mut Window, cx: &mut App) -> AnyElement {
        let look = cx.look();
        let (asked, of) = (self.asked.clone(), self.lane.of.clone());
        let retry = action(
            self.name("retry"),
            "Retry".into(),
            |line, color| {
                line.child(icon("rotate-ccw", 12.).color(color))
                    .child("Retry")
            },
            false,
            move |_, cx| {
                if let Some(asked) = &asked {
                    outputs::retry(asked, &of, cx);
                }
            },
            window,
            cx,
        );
        alerts(note(&look, look.danger), error.clone())
            .child(error.clone())
            .child(retry)
            .into_any_element()
    }

    fn shown(
        &self,
        tool: &Tool,
        shown: &Rc<Shown>,
        unrolled: bool,
        failed: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        let look = cx.look();
        let output = &shown.output;
        let mut parts = Vec::new();
        let scrolls = |called: &'static str, name: &str, text: &SharedString, lines: CodeLines| {
            scroll_box(self.name(name))
                .both_ways()
                .stop(Role::Region, called, Some(text.clone()))
                .when(!unrolled, |this| this.max_h(px(RESULT)))
                .child(lines)
                .into_any_element()
        };
        if shown.stdout.count() > 0 {
            let mut set = code_set(&look);
            if let Some(first) = shown.stdout.first {
                let digits = (first + shown.stdout.count() as u64).to_string().len();
                let letter = letter_width(&set, window);
                set.numbers = vec![Numbers {
                    width: px(12.) + letter * digits as f32 + px(10.),
                    after: px(10.),
                }];
                set.stays = Some(look.code_bg);
                set.left = px(4.);
            }
            let lines = code_lines("lines", shown.stdout.clone(), set);
            let called = match does(tool, "read") {
                true => "File content text",
                false => "Output text",
            };
            parts.push(scrolls(called, "stdout", &output.stdout.text, lines));
        }
        if shown.stderr.count() > 0 {
            // Tools also write warnings and notes there: only a failure is red.
            let (ground, color, text) = match failed {
                true => (look.danger_soft, look.danger, look.diff_remove_text),
                false => (look.surface_1, look.text_muted, look.text_secondary),
            };
            parts.push(
                told(div(), "Standard error")
                    .px(px(12.))
                    .py(px(4.))
                    .border_t_1()
                    .border_b_1()
                    .border_color(look.border)
                    .bg(ground)
                    .sized(look.text_2xs, &look)
                    .weight(600.)
                    .text_color(color)
                    .child("Standard error")
                    .into_any_element(),
            );
            let set = Set {
                color: text,
                ..code_set(&look)
            };
            let lines = code_lines("lines", shown.stderr.clone(), set);
            parts.push(scrolls(
                "Error output text",
                "stderr",
                &output.stderr.text,
                lines,
            ));
        }
        // Notes one under another keep the room of one between them.
        let mut last = false;
        let mut say = |parts: &mut Vec<AnyElement>, line: Stateful<Div>, says: bool| {
            let line = if last && says { line.pt(px(0.)) } else { line };
            last = says;
            parts.push(line.into_any_element());
        };
        if !output.stdout.complete || !output.stderr.complete {
            let kept = format::bytes(output.stdout.bytes + output.stderr.bytes);
            let full = self.asked.as_ref().is_some_and(|asked| asked.full);
            let line =
                |says: SharedString| told(note(&look, look.text_muted), says.clone()).child(says);
            let reading = matches!(self.read, Some(Read::Reading));
            let line = match full && !reading {
                true => line("Showing the first and last 8 MB of each stream.".into()),
                false => {
                    let (lane, name) = (self.lane.clone(), format!("full:{}", tool.id).into());
                    let mark = reading.then(|| spinner(12., look.text_muted, cx));
                    line(format!("Showing the first and last part of {kept}.").into()).child(
                        action(
                            self.name("full"),
                            "Show full output".into(),
                            |line, _| line.children(mark).child("Show full output"),
                            reading,
                            move |_, cx| lane.set_open(&name, true, cx),
                            window,
                            cx,
                        ),
                    )
                }
            };
            say(&mut parts, line, true);
        }
        if let Some(Read::Failed(error)) = &self.read {
            let line = div().id("failure").child(self.failure(error, window, cx));
            say(&mut parts, line, true);
        }
        if !output.images.is_empty() {
            let connection = self.lane.connection(cx);
            let asked = self.asked.as_ref();
            let images = output.images.iter().map(|image| viewers::ResultImage {
                run: asked.map(|asked| asked.run.clone()).unwrap_or_default(),
                tool: tool.id.clone(),
                connection: connection.clone(),
                name: tool.name.clone(),
                index: image.index,
                bytes: image.bytes,
                size: image.width.zip(image.height),
            });
            let row = div()
                .id("images")
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .p(px(8.))
                .children(images.map(|image| {
                    let id = self.name(&format!("image-{}", image.index));
                    viewers::result_image(id, image)
                }));
            say(&mut parts, row, false);
        }
        if output.images_omitted > 0 {
            let count = output.images_omitted;
            let were = if count == 1 {
                "image was"
            } else {
                "images were"
            };
            let says =
                format!("{count} {were} not kept: unreadable or not a supported image type.");
            let line = told(note(&look, look.text_muted), says.clone())
                .child(icon("image-off", 13.).color(look.text_muted))
                .child(says);
            say(&mut parts, line, true);
        }
        if output.truncated {
            let says = "The provider shortened this result before returning it.";
            let line = told(note(&look, look.text_muted), says).child(says);
            say(&mut parts, line, true);
        }
        let nothing = shown.stdout.count() + shown.stderr.count() + output.images.len() == 0;
        if nothing && !self.empty {
            let line = told(note(&look, look.text_muted), "No output.").child("No output.");
            say(&mut parts, line, true);
        }
        parts
    }
}

fn quiet(said: &'static str, look: &Tokens) -> AnyElement {
    let line = told(note(look, look.text_muted), said);
    line.child(said).into_any_element()
}
