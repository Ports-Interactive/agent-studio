//! What a call holds, under its row once a reader opens it: what it was asked, the files it changed,
//! its transcript, its sources and its sub-agents.
use super::{
    changes::{ChangeKind, relative_path},
    diff::{self, Diff},
    lane::Lane,
    links,
    marks::{corners, status, told},
    outcome::{self, Outcome},
    result,
    rows::{call_name, live_name},
    subagents,
    visual::{does, is_command, visual},
};
use crate::{
    format,
    look::{HasLook, Tokens},
    model::{ActivityStatus, Agent, Category, Message, Status, Tool},
    motion::fading,
    panels::{self, Beside},
    text::Said,
    ui::{Held, Hinted, TextStyles, Touchable, icon, measured, ringed, selectable, words},
};
use gpui_kit::{
    AnyElement, App, Div, FontWeight, IntoElement, MouseButton, ParentElement, Pixels, Role,
    SharedString, Stateful, Styled, StyledText, TextRun, Window, base, div, prelude::*, px,
};
use std::rc::Rc;

/// The files a call changed: each with how, and the lines of it, where they were recorded.
pub type Edited = Vec<(SharedString, ChangeKind, Option<Rc<Diff>>)>;

/// What of a call shows under its row, as its message tells it.
struct Holds {
    /// What it last gave a sign of, and when.
    progress: Option<String>,
    /// The sub-agent whose call it is.
    by: Option<SharedString>,
    detail: Option<SharedString>,
    aside: Option<&'static str>,
    waits: bool,
    facts: Vec<(SharedString, SharedString)>,
    edit: Option<Edited>,
    /// What stands for a call that recorded none of all this.
    nothing: Option<&'static str>,
}

impl Holds {
    fn of(lane: &Lane, tool: &Tool, folder: Option<&str>, cx: &App) -> Option<Self> {
        let message = lane.message(cx)?;
        let reply = lane.standing(message, cx);
        let row = visual(tool, folder, super::rows::is_new_file(lane, message, tool));
        // What the row says already is not said again.
        let detail = tool.detail.clone().filter(|detail| {
            !detail.is_empty() && row.title != *detail && row.detail.as_ref() != Some(detail)
        });
        let edit = lane.work.borrow_mut().diffs(message, &tool.id);
        let mut facts: Vec<(SharedString, SharedString)> = tool
            .facts
            .iter()
            // It travels with the output now.
            .filter(|fact| fact.label != "Exit code" || tool.output.is_none())
            .map(|fact| (fact.label.clone(), fact.value.clone()))
            .collect();
        if let Some(waited) = tool.wait_ms.filter(|waited| *waited >= 1000) {
            let waited = format::elapsed(waited as i64);
            facts.push(("Waited for earlier calls".into(), waited.into()));
        }
        let parent = tool.parent_id.as_ref().filter(|parent| !parent.is_empty());
        let parent = parent.filter(|parent| Some(*parent) != lane.agent.as_ref());
        let by = parent.map(|parent| {
            let found = subagents::find(message, parent);
            found.map_or("sub-agent".into(), |found| found.agent.name.clone())
        });
        let aside = tool.background == Some(true);
        let empty = tool.query.is_none()
            && tool.path.is_none()
            && detail.is_none()
            && tool.command.is_none()
            && tool.input.is_none()
            && tool.output.is_none()
            && edit.is_none()
            && !aside
            && facts.is_empty()
            && tool.sources.is_empty()
            && tool.agents.is_empty();
        let runs = tool.status == ActivityStatus::Running;
        Some(Self {
            progress: tool.progress.as_ref().and_then(|progress| {
                let at = format::elapsed(progress.at_elapsed_ms as i64);
                Some(format!("{} at {at}", outcome::progress(tool)?))
            }),
            by,
            detail,
            aside: aside.then(|| aside_note(runs, lane, message, cx)),
            waits: outcome::waits(tool, reply),
            facts,
            edit,
            nothing: empty.then(|| match runs && reply == Status::Running {
                true => "Waiting for tool details…",
                false if tool.command_run == Some(true) || is_command(tool) => {
                    "Command not recorded."
                }
                false => "No details recorded.",
            }),
        })
    }
}

/// What became of a call that went on beside its reply.
fn aside_note(runs: bool, lane: &Lane, message: &Message, cx: &App) -> &'static str {
    if !runs {
        return "Ran in the background.";
    }
    match message.is_running() || lane.is_carried(cx) {
        true => "Running in the background.",
        false => "Left running; its outcome was not recorded.",
    }
}

/// A quiet line of a call's (`.tool-note`).
pub fn note(look: &Tokens) -> Div {
    div()
        .text_size(look.text_xs)
        .leading(look.leading_normal)
        .text_color(look.text_muted)
}

/// A paragraph among what a call holds.
fn paragraph(line: Div) -> Div {
    line.my(px(6.))
}

/// What the call `tool` holds, set in by `left`.
pub fn body(
    lane: &Rc<Lane>,
    tool: &Tool,
    left: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let folder = lane.folder(cx);
    let Some(holds) = Holds::of(lane, tool, folder.as_deref(), cx) else {
        return div().into_any_element();
    };
    let name = |part: &str| lane.key(format_args!("tool:{}/{part}", tool.id));
    let base = |line: Div| {
        line.text_size(look.text_sm)
            .leading(look.leading_normal)
            .text_color(look.text_secondary)
    };
    let quiet = |said: SharedString| told(paragraph(note(&look)), said.clone()).child(said);
    let mut parts: Vec<AnyElement> = Vec::new();
    let mut add = |part: Stateful<Div>| parts.push(part.into_any_element());
    if let Some(progress) = holds.progress {
        add(told(paragraph(base(div())), progress.clone()).child(progress));
    }
    if let Some(by) = holds.by {
        add(quiet(format!("By {by}").into()));
    }
    if let Some(detail) = holds.detail {
        let line = paragraph(base(div()));
        add(line.id("detail").child(selectable(name("detail"), detail)));
    }
    if let Some(aside) = holds.aside {
        add(quiet(aside.into()));
    }
    if holds.waits {
        add(quiet("Starts once earlier calls end.".into()));
    }
    parts.extend(facts(lane, tool, holds.facts, &look, window));
    if let Some(files) = holds.edit {
        let several = files.len() > 1 || tool.path.is_none();
        for (index, (path, kind, diff)) in files.into_iter().enumerate() {
            parts.push(edited(
                lane, tool, index, path, kind, diff, several, window, cx,
            ));
        }
    }
    parts.extend(result::panel(lane, tool, window, cx));
    let mut add = |part: Stateful<Div>| parts.push(part.into_any_element());
    if let Some(nothing) = holds.nothing {
        add(quiet(nothing.into()));
    }
    let done = tool.status == ActivityStatus::Complete;
    if tool.category == Category::Search && tool.sources.is_empty() && done {
        add(quiet("No source links.".into()));
    }
    let sources: Vec<(SharedString, String)> = tool
        .sources
        .iter()
        .filter_map(|source| {
            let title = match source.title.is_empty() {
                true => source.url.clone(),
                false => source.title.clone(),
            };
            Some((title, safe_url(&source.url)?))
        })
        .collect();
    if !tool.sources.is_empty() {
        let sources = sources.into_iter().enumerate();
        let pages = sources.map(|(at, (title, url))| {
            let id = name(&format!("source-{at}"));
            link(lane, id, title, url, window, cx)
        });
        let pages: Vec<AnyElement> = pages.collect();
        parts.push(
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(5.))
                .mt(px(8.))
                .children(pages)
                .into_any_element(),
        );
    }
    if !tool.agents.is_empty() {
        let rows = agents(lane, tool, window, cx);
        parts.push(div().my(px(4.)).child(rows).into_any_element());
    }
    div()
        .w_full()
        .min_w(px(0.))
        .pt(px(2.))
        .pr(px(8.))
        .pb(px(10.))
        .pl(left)
        .children(parts)
        .into_any_element()
}

/// What a call says under its row while it is open, as `body` draws it.
pub fn said(lane: &Rc<Lane>, at: usize, cx: &mut App) -> Vec<Said> {
    let tool = lane.message(cx).and_then(|message| {
        let tool = lane.call(message, at)?;
        let names = [call_name(&tool), live_name(&tool)];
        let open = names.iter().any(|name| lane.is_open(name, cx));
        open.then(|| tool.into_owned())
    });
    let Some(tool) = tool else {
        return Vec::new();
    };
    let folder = lane.folder(cx);
    let Some(holds) = Holds::of(lane, &tool, folder.as_deref(), cx) else {
        return Vec::new();
    };
    let values = asked(&tool, holds.facts).into_iter();
    let words = holds.detail.into_iter().chain(values.map(|row| row.1));
    let mut said: Vec<Said> = words.map(Said::plain).collect();
    let diffs = holds.edit.into_iter().flatten();
    said.extend(diffs.filter_map(|(.., diff)| Some(diff?.said())));
    said.extend(result::said(lane, &tool, cx));
    said
}

/// What a call was asked, then `facts`: each label and its value, whether that is bright, and whether
/// it is code.
fn asked(
    tool: &Tool,
    facts: Vec<(SharedString, SharedString)>,
) -> Vec<(SharedString, SharedString, bool, bool)> {
    let looks = does(tool, "glob") || does(tool, "grep");
    let mut rows = Vec::new();
    if let Some(query) = &tool.query {
        let label = if looks { "Pattern" } else { "Query" };
        rows.push((label.into(), query.clone(), false, false));
    }
    if let Some(path) = &tool.path {
        let label = if looks { "Folder" } else { "Path" };
        rows.push((label.into(), path.clone(), true, true));
    }
    rows.extend(
        facts
            .into_iter()
            .map(|(label, value)| (label, value, false, false)),
    );
    rows
}

/// What a call was asked, and what it told of itself: a column of labels beside their values.
fn facts(
    lane: &Lane,
    tool: &Tool,
    facts: Vec<(SharedString, SharedString)>,
    look: &Tokens,
    window: &Window,
) -> Option<AnyElement> {
    let rows = asked(tool, facts);
    if rows.is_empty() {
        return None;
    }
    // The values begin one under another, past the longest label.
    let font = look.font(500.);
    let widths = rows.iter().map(|(label, ..)| {
        let run = TextRun {
            len: label.len(),
            font: font.clone(),
            color: look.text_muted,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let system = window.text_system();
        system
            .shape_line(label.clone(), look.text_xs, &[run], None)
            .width()
    });
    let widest = look.holding(widths.fold(px(0.), Pixels::max));
    let rows = rows
        .into_iter()
        .enumerate()
        .map(|(at, (label, value, bright, code))| {
            let id = lane.key(format_args!("tool:{}/fact-{at}", tool.id));
            let label = told(div(), label.clone())
                .flex_none()
                .w(widest)
                .text_size(look.text_xs)
                .leading(look.leading_normal)
                .weight(500.)
                .text_color(look.text_muted)
                .child(label);
            let value = div()
                .flex_1()
                .min_w(px(0.))
                .text_size(look.text_sm)
                .leading(look.leading_normal)
                .text_color(if bright {
                    look.text
                } else {
                    look.text_secondary
                })
                // A path is code in a line as high as the others.
                .when(code, |this| {
                    this.font(look.code.font(FontWeight(400.)))
                        .text_size(look.text_xs)
                        .line_height(look.text_sm * look.leading_normal)
                })
                .child(selectable(id, value));
            div().flex().w_full().gap(px(14.)).child(label).child(value)
        });
    let list = div().flex().flex_col().gap(px(4.)).children(rows);
    let list = measured(lane.key(format_args!("tool:{}/facts", tool.id)), list);
    Some(div().my(px(6.)).child(list).into_any_element())
}

/// A file a call changed, and how.
#[allow(clippy::too_many_arguments)]
fn edited(
    lane: &Rc<Lane>,
    tool: &Tool,
    index: usize,
    path: SharedString,
    kind: ChangeKind,
    diff: Option<Rc<Diff>>,
    named: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let folder = lane.folder(cx);
    let id = |part: &str| lane.key(format_args!("tool:{}/{part}-{index}", tool.id));
    let shown = relative_path(&path, folder.as_deref());
    let heading = named.then(|| {
        told(div(), format!("{shown}, {}", kind.label()))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(5.))
            .rounded_t(look.radius_md - px(1.))
            .bg(look.surface_1)
            .hint(path.clone())
            .child(
                div()
                    .flex_1()
                    .flex_basis(look.text_px(160.))
                    .min_w(px(0.))
                    .font(look.code.font(FontWeight(400.)))
                    .text_size(look.text_xs)
                    .line_height(look.code.line(look.text_xs, look.scale))
                    .text_color(look.text)
                    .child(shown.clone()),
            )
            .child(kind_mark(kind, &look))
    });
    let content = match diff {
        Some(diff) => measured(
            id("diff"),
            diff::table(id("diff"), &shown, &diff, named, window, cx),
        )
        .into_any_element(),
        None => {
            let why = match kind {
                ChangeKind::Renamed => "File renamed without recorded text changes.",
                ChangeKind::Deleted => "File deleted.",
                _ => "No text diff recorded.",
            };
            let line = told(note(&look), why).px(px(12.)).py(px(8.));
            line.child(why).into_any_element()
        }
    };
    let inner = look.radius_md - px(1. / window.scale_factor());
    let section = div()
        .relative()
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_md)
        .overflow_hidden()
        .children(heading)
        .child(content)
        .child(corners(inner, lane.ground(&look)));
    div()
        .my(px(8.))
        .child(measured(id("edited"), section))
        .into_any_element()
}

/// Whether a file was added, edited, deleted or renamed (`.file-kind`).
pub fn kind_mark(kind: ChangeKind, look: &Tokens) -> Div {
    div()
        .flex_none()
        .px(px(6.))
        .rounded(look.radius_full)
        .bg(look.hover)
        .text_size(look.text_2xs)
        .line_height(look.text_px(17.))
        .weight(600.)
        .text_color(look.text_muted)
        .child(kind.label())
}

/// A web address that may be opened (`safeSourceUrl`): what a provider links to is never trusted
/// with more.
fn safe_url(text: &str) -> Option<String> {
    let url = url::Url::parse(text).ok()?;
    let web = matches!(url.scheme(), "http" | "https");
    let bare = url.username().is_empty() && url.password().is_none();
    (web && bare).then(|| url.into())
}

/// A page a search or a call named, which opens in the browser.
fn link(
    lane: &Rc<Lane>,
    id: SharedString,
    title: SharedString,
    url: String,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let held = Held::new(id, None, true, window, cx);
    let (lane, page) = (lane.clone(), url.clone());
    let opens = Rc::new(move |cx: &mut App| links::open(&lane, &page, cx));
    let also = opens.clone();
    let button = base::Button::new(held.id.clone())
        .track_focus(&held.focus)
        .touches(&held.touch)
        .role(Role::Link)
        .accessibility_label(title.clone())
        .relative()
        .flex()
        .items_start()
        .gap(px(6.))
        .max_w_full()
        .sized(look.text_sm, &look)
        .text_color(look.accent_text)
        .cursor_pointer()
        .hint(url)
        .on_click(move |_, _, cx| opens(cx))
        // The middle button opens it as well, and scrolls nothing from here.
        .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
        .on_aux_click(move |event, _, cx| {
            if event.is_middle_click() {
                also(cx);
            }
        })
        .child(div().min_w(px(0.)).child(
            words("title", title.clone(), StyledText::new(title)).underlined(look.accent_border),
        ))
        .child(
            // It stands on the line its letters do.
            div()
                .flex_none()
                .mt(look.baseline(look.text_sm) - look.control_px(12.))
                .child(icon("external-link", 12.).color(look.accent_text)),
        );
    ringed(button, &held, look.radius_xs).into_any_element()
}

/// The sub-agents of a call, each opening its own conversation beside the chat.
pub fn agents(lane: &Rc<Lane>, tool: &Tool, window: &mut Window, cx: &mut App) -> AnyElement {
    let rows: Vec<AnyElement> = tool
        .agents
        .iter()
        .map(|agent| {
            let parent = agent.parent_id.as_ref();
            let parent = parent.and_then(|id| tool.agents.iter().find(|other| other.id == *id));
            let detail = match parent {
                Some(parent) => Some(format!("Delegated by {}", parent.name).into()),
                None => agent.task.clone().filter(|task| !task.is_empty()),
            };
            agent_row(lane, agent, detail, parent.is_some(), window, cx)
        })
        .collect();
    div()
        .id("sub-agents")
        .role(Role::List)
        .aria_label("Sub-agents")
        .flex()
        .flex_col()
        .w_full()
        .min_w(px(0.))
        .gap(px(2.))
        .children(rows)
        .into_any_element()
}

fn agent_row(
    lane: &Rc<Lane>,
    agent: &Agent,
    detail: Option<SharedString>,
    delegated: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let outcome = lane.message(cx).map_or(Outcome::Unknown, |message| {
        lane.agent_outcome(message, agent, cx)
    });
    let beside = Beside::Subagent {
        message: lane.of.message.clone(),
        agent: agent.id.clone(),
    };
    let shown = panels::is_open(&lane.of.chat_id, &beside, cx);
    let id = lane.key(format_args!("agent:{}", agent.id));
    let held = Held::new(id, None, true, window, cx);
    let ground = match (shown, held.hovered()) {
        (true, _) => look.selected,
        (false, true) => look.hover,
        _ => gpui_kit::transparent_black(),
    };
    let ground = fading(&held.id, "background", ground, window, cx);
    let bright = if held.hovered() || shown {
        look.text_muted
    } else {
        look.text_faint
    };
    let mut says = agent.name.to_string();
    for more in [detail.clone(), Some(outcome.label().into())]
        .into_iter()
        .flatten()
    {
        says.push_str(&format!(", {more}"));
    }
    let chat = lane.of.chat_id.clone();
    let button = base::Button::new(held.id.clone())
        .track_focus(&held.focus)
        .touches(&held.touch)
        .accessibility_label(says)
        .aria_selected(shown)
        .relative()
        .block()
        .w_full()
        .rounded(look.radius_md)
        .bg(ground)
        .text_color(look.text_secondary)
        .cursor_pointer()
        .hint("Open this sub-agent’s conversation beside the chat")
        .on_click(move |_, _, cx| panels::open(&chat, beside.clone(), cx))
        .child(
            div()
                .flex()
                .items_center()
                .w_full()
                .gap(px(9.))
                .pl(px(if delegated { 24. } else { 8. }))
                .pr(px(8.))
                .py(px(5.))
                .sized(look.text_sm, &look)
                .child(icon("bot", 14.).color(look.text_muted))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .child(
                            div()
                                .weight(500.)
                                .text_color(look.text)
                                .child(agent.name.clone()),
                        )
                        .children(detail.map(|detail| {
                            div()
                                .mt(px(1.))
                                .sized(look.text_xs, &look)
                                .text_color(look.text_muted)
                                .one_line()
                                .child(detail)
                        })),
                )
                .child(status(outcome, None, cx))
                .child(icon("panel-right-open", 14.).color(bright)),
        );
    ringed(button, &held, look.radius_md).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_addresses_without_a_login_open() {
        assert_eq!(safe_url("https://a.dev/x").unwrap(), "https://a.dev/x");
        assert!(safe_url("javascript:alert(1)").is_none());
        assert!(safe_url("https://user:pass@a.dev").is_none());
        assert!(safe_url("no address").is_none());
    }
}
