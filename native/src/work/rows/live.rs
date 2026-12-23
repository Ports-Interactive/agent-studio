//! The row of a call while its reply runs.
use super::{Lit, MEASURED, Opens, arrow, call_name, inset, is_new_file, toggles_call};
use crate::{
    format,
    look::{HasLook, Tokens},
    model::{ActivityStatus, Category, HasModel, Message, Tool},
    ui::{Hinted, TextStyles, icon},
    work::{
        action::{self, Action, Beside},
        body,
        lane::Lane,
        marks::{code_drop, drawing, figures, live_status, words},
        moves,
        outcome::{self, Outcome},
        pieces::version,
        timeline::tool_at,
    },
};
use gpui_kit::{
    AnyElement, App, Div, FontWeight, Hsla, IntoElement, ParentElement, Pixels, SharedString,
    Stateful, Styled, Window, div, prelude::*, px,
};
use std::rc::Rc;

/// What the names begin with under which the rows of a running reply's calls are open: a call its
/// group lists, once it folded, is open under another.
pub const OPENS: &str = "row:";

/// The name the row of a running reply's call is open under.
pub fn live_name(tool: &Tool) -> SharedString {
    format!("{OPENS}{}", tool.id).into()
}

/// What a call of a running reply does now, or has just done, before it folds into its group. One
/// that Claude Code holds back until the calls before it end has not begun: it shows no time, and
/// no light crosses its verb.
pub fn live(lane: &Rc<Lane>, at: usize, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let folder = lane.folder(cx);
    let clock = lane
        .message(cx)
        .and_then(|message| lane.call(message, at))
        .is_some_and(|tool| tool.is_rest() && tool.status == ActivityStatus::Running);
    // Only the row of a rest reads the clock, whose day alone can change its words.
    let now = if clock { cx.clock() } else { 0 };
    let Some(row) = LiveRow::of(lane, at, folder.as_deref(), now, cx) else {
        return div().into_any_element();
    };
    let (name, opened) = (call_name(&row.tool), live_name(&row.tool));
    let open = lane.is_open(&opened, cx);
    let (outcome, runs) = (row.outcome, row.outcome == Outcome::Running && !row.waits);
    let elapsed = row.tool.own_elapsed().filter(|own| *own >= 1000);
    let elapsed = elapsed.filter(|_| !row.waits && !outcome.aside());
    let elapsed = elapsed.map(|elapsed| format::elapsed(elapsed as i64));
    let progress = outcome::progress(&row.tool).filter(|_| outcome == Outcome::Running);
    let stands: SharedString = if row.waits {
        "Waiting"
    } else {
        outcome.label()
    }
    .into();
    let mut says = row.action.verb.to_string();
    let more = [
        row.action.target.clone(),
        progress.map(Into::into),
        elapsed.clone().map(Into::into),
        Some(stands),
    ];
    for more in more.into_iter().flatten() {
        says.push_str(&format!(" {more}"));
    }
    let opens = Opens {
        id: lane.key(format_args!("{name}/row")).into(),
        says: says.trim().to_owned().into(),
        hint: None,
        open,
        colors: [look.text_muted; 2],
        wide: true,
        focus: None,
    };
    let (sizes, action, child) = (look.clone(), row.action, row.child);
    let shines = runs && !row.tool.is_rest();
    let line = opens.row(
        |line, Lit { turned, under, .. }, window, cx| {
            let look = sizes;
            let [quiet, bright] = match runs {
                true => [look.text_secondary, look.text],
                false => [look.text_muted, look.text_secondary],
            };
            // One that runs says so by the light across its verb.
            let stands = (outcome as u64, outcome != Outcome::Running);
            let mark = live_status(outcome, cx);
            let meta = words(look.text_xs, look.text_muted, &look)
                .gap(px(8.))
                .ml_auto()
                .whitespace_nowrap()
                .children(progress)
                .children(elapsed.map(|elapsed| {
                    div()
                        .id("elapsed")
                        .font_features(figures(&look))
                        .hint(MEASURED)
                        .child(elapsed)
                }))
                .child(moves::popped(lane, &name, stands, mark, window, cx))
                .child(arrow(13., turned, look.text_faint));
            let mark = if runs {
                look.text_secondary
            } else {
                look.text_muted
            };
            let verb = shines.then(|| {
                let ground = lane.ground(&look).blend(under);
                moves::sheen(lane, &name, action.verb.clone(), ground, cx)
            });
            let latest = child.as_ref().map(|(call, _)| *call);
            let child = child.map(|(_, child)| {
                let colors = [look.text_muted, look.text_secondary];
                let line = does(&child, None, colors, (look.text_xs, false), &look);
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .w_full()
                    .pl(inset(&look))
                    .pt(px(1.))
                    .child(icon("corner-down-right", 12.).color(look.text_faint))
                    .child(line.flex_1())
            });
            let child = moves::followed(lane, &name, latest, child, window, cx);
            line.flex()
                .flex_wrap()
                .items_center()
                .gap_x(px(8.))
                .min_h(px(28.))
                .pl(px(6.))
                .pr(px(8.))
                .py(px(4.))
                .sized(look.text_base, &look)
                .child(drawing(action.mark, 16., mark, cx))
                .child(
                    does(
                        &action,
                        verb,
                        [quiet, bright],
                        (look.text_base, true),
                        &look,
                    )
                    .flex_grow(1.)
                    .flex_shrink(1.)
                    .flex_basis(look.text_px(64.)),
                )
                .child(meta)
                .children(child)
        },
        toggles_call(lane, opened.clone(), &row.tool),
        window,
        cx,
    );
    div()
        .w_full()
        .min_w(px(0.))
        // It runs to the end of the work, as a group's row does not once that is open.
        .child(div().ml(px(-6.)).child(line))
        .when(open, |this| {
            let body = body::body(lane, &row.tool, inset(&look), window, cx);
            this.child(moves::revealed(
                lane.opened_at(&opened, cx),
                body,
                window,
                cx,
            ))
        })
        .into_any_element()
}

/// What a call does and what to, in a line of `size`: the verb whole, as `verb` has it where that is
/// drawn already, and what it acts on as far as there is room, with the letters of both on one line
/// where `level`, and their middles otherwise.
fn does(
    action: &Action,
    verb: Option<AnyElement>,
    [quiet, bright]: [Hsla; 2],
    (size, level): (Pixels, bool),
    look: &Tokens,
) -> Stateful<Div> {
    div()
        .id("does")
        .when_some(action.hint.clone(), |this, hint| this.hint(hint))
        .flex()
        .map(|this| match level {
            true => this.items_start(),
            false => this.items_center(),
        })
        .gap(px(6.))
        .min_w(px(0.))
        .sized(size, look)
        .whitespace_nowrap()
        .when(!action.verb.is_empty(), |this| {
            let verb = verb.unwrap_or_else(|| action.verb.clone().into_any_element());
            this.child(div().flex_none().text_color(quiet).child(verb))
        })
        .children(action.target.clone().map(|target| {
            div()
                .text_color(bright)
                .when(action.code, |this| {
                    this.font(look.code.font(FontWeight(400.)))
                        .text_size(look.text_xs)
                        .line_height(look.code.line(look.text_xs, look.scale))
                        .when(level, |this| this.mt(code_drop(size, look.text_xs, look)))
                })
                .one_line()
                .child(target)
        }))
}

/// What the row of a call of a running reply says.
struct LiveRow {
    tool: Tool,
    action: Action,
    outcome: Outcome,
    waits: bool,
    /// What its sub-agent does now, or what follows a rest, below it, with a number that tells one
    /// call from another.
    child: Option<(u64, Action)>,
}

impl LiveRow {
    fn of(lane: &Lane, at: usize, folder: Option<&str>, now: i64, cx: &App) -> Option<Self> {
        let message = lane.message(cx)?;
        let reply = lane.standing(message, cx);
        let tool = lane.call(message, at)?.into_owned();
        let outcome = outcome::of_tool(&tool, reply);
        let beside = Beside {
            folder,
            new_file: is_new_file(lane, message, &tool),
            writing: is_written(lane, message, &tool, cx),
            now,
        };
        let action = action::action(&tool, outcome, &beside);
        let latest = match tool.category {
            Category::Agent if outcome == Outcome::Running => {
                lane.work.borrow().latest_of(tool.agents.iter())
            }
            _ => None,
        };
        let child = latest.and_then(|at| tool_at(message, at)).map(|child| {
            let beside = Beside {
                folder,
                ..Beside::default()
            };
            let does = action::action(child, outcome::of_tool(child, reply), &beside);
            (version(&child.id), does)
        });
        let next = action.next.clone().map(|next| {
            let follows = Action {
                verb: SharedString::default(),
                target: Some(next.clone()),
                code: false,
                hint: Some(next),
                next: None,
                mark: action.mark,
            };
            (1, follows)
        });
        Some(Self {
            waits: outcome::waits(&tool, reply),
            tool,
            action,
            outcome,
            child: child.or(next),
        })
    }
}

/// Whether Claude is still writing the question that this call asks.
fn is_written(lane: &Lane, message: &Message, tool: &Tool, cx: &App) -> bool {
    let Some(run) = &message.run_id else {
        return false;
    };
    let chat = lane.of.chat.read(cx);
    let drafts = chat.question_drafts.get(run).into_iter().flatten();
    let mut writing = drafts.filter(|draft| draft.closed != Some(true));
    writing.any(|draft| tool.id.strip_prefix("claude:") == Some(&draft.id))
}
