//! The row of a group of calls: what they came to, or while the reply runs those of them that folded.
use super::{Lit, Opens, arrow, hanging, toggles};
use crate::{
    format,
    look::HasLook,
    model::ActivityStatus,
    ui::{Hinted, TextStyles, spinner},
    work::{
        kept::Counts,
        lane::Lane,
        marks::{colored, drawing, figures, room_for, status, words},
        moves,
        outcome::{self, Outcome},
        pieces::version,
        tally::Summary,
        timeline::{NESTED, tool_at},
    },
};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement, SharedString, Styled, Window, div, prelude::*, px,
};
use std::rc::Rc;

/// A group of calls, by what was made of it.
#[derive(Clone)]
pub struct Group {
    pub key: SharedString,
    pub stamp: u64,
    /// The calls it lists, which a running reply's group counts by itself as they fold.
    pub shown: Rc<[usize]>,
    /// Every one of its calls, those of its sub-agents too.
    pub all: Rc<[usize]>,
}

/// What a group's row says.
struct Told {
    summary: Rc<Summary>,
    /// The longest of its calls that run, and what one of them last gave a sign of.
    elapsed: Option<u64>,
    progress: Option<&'static str>,
}

impl Group {
    fn told(&self, lane: &Lane, cx: &App) -> Option<Told> {
        let message = lane.message(cx)?;
        let reply = lane.standing(message, cx);
        let nested = lane.call(message, NESTED);
        let nested = nested.as_deref();
        let tools = |at: usize| match at {
            NESTED => nested,
            at => tool_at(message, at),
        };
        let work = &mut *lane.work.borrow_mut();
        let counts = match lane.live {
            true => Counts::Folded(&lane.name, &self.key),
            false => Counts::Calls(&self.shown),
        };
        let name = lane.key(&self.key);
        let summary = work.summary(&name, self.stamp, message, reply, &tools, counts);
        let mut told = Told {
            summary,
            elapsed: None,
            progress: None,
        };
        if !told.summary.running {
            return Some(told);
        }
        let fold = work.folds(&lane.name).and_then(|folds| folds.of(&self.key));
        let calls = match (lane.live, fold) {
            (true, Some(fold)) => fold.runs_again(),
            _ => &self.all,
        };
        for tool in calls.iter().filter_map(|at| tools(*at)) {
            let aside = tool.background == Some(true) || tool.waiting == Some(true);
            if tool.status != ActivityStatus::Running || aside {
                continue;
            }
            told.elapsed = told.elapsed.max(tool.own_elapsed());
            told.progress = outcome::progress(tool).or(told.progress);
        }
        Some(told)
    }

    /// Its row: what its calls came to, or the one of a running reply that counts those that
    /// folded.
    pub fn row(&self, lane: &Rc<Lane>, window: &mut Window, cx: &mut App) -> AnyElement {
        let Some(told) = self.told(lane, cx) else {
            return div().into_any_element();
        };
        let look = cx.look();
        let open = lane.is_open(&self.key, cx);
        let summary = told.summary;
        let elapsed = told.elapsed.filter(|_| summary.running);
        let elapsed = elapsed.map(|elapsed| format::elapsed(elapsed as i64));
        // A failure shows in the label; a sub-agent's failed calls, which it went on past, in red
        // beside it.
        let children = summary.children_label().map(SharedString::from);
        let beside = match (summary.unfinished, summary.children) {
            (Some(unfinished), _) => Some((unfinished, None)),
            (None, Some((outcome, _))) => Some((outcome, children)),
            (None, None) => None,
        };
        // What failed is said after its own words, which show in red.
        let mut says = String::new();
        for part in &summary.parts {
            says.push_str(&part.text);
            says.push_str(match part.failed {
                None => "",
                Some(Outcome::Blocked) => " blocked",
                Some(_) => " failed",
            });
        }
        for more in [
            told.progress.map(SharedString::from),
            elapsed.clone().map(Into::into),
            beside
                .as_ref()
                .map(|(outcome, label)| label.clone().unwrap_or_else(|| outcome.label().into())),
        ]
        .into_iter()
        .flatten()
        {
            says.push_str(&format!(", {more}"));
        }
        let label = room_for(summary.label(), look.text_base, look.font(400.), window);
        let row = Opens {
            id: lane.key(format_args!("{}/row", self.key)).into(),
            says: says.into(),
            hint: Some("Expand for tool details".into()),
            open,
            colors: [look.text_secondary, look.text],
            wide: open,
            focus: None,
        };
        let row = row.row(
            |line, Lit { turned, .. }, window, cx| {
                let mark = match summary.running {
                    true => spinner(16., look.text_muted, cx),
                    false => drawing(summary.mark, 16., look.text_muted, cx),
                };
                let parts = summary.parts.iter().map(|part| {
                    let color = part.failed.map(|_| look.danger);
                    (part.text.clone().into(), color)
                });
                let label = label.child(colored(parts));
                let label = match lane.live {
                    true => {
                        let says = version(summary.label());
                        moves::counted(lane, &self.key, says, label, window, cx)
                    }
                    false => label.into_any_element(),
                };
                line.flex()
                    .items_center()
                    .gap(px(8.))
                    .pl(px(6.))
                    .pr(px(8.))
                    .py(px(4.))
                    .sized(look.text_base, &look)
                    .child(mark)
                    .child(label)
                    .children(elapsed.map(|elapsed| {
                        // It takes the room left beside the label, and wraps first.
                        let line = words(look.text_xs, look.text_muted, &look)
                            .flex_wrap()
                            .gap_x(px(8.))
                            .gap_y(px(4.))
                            .justify_end()
                            .children(told.progress)
                            .child(
                                div()
                                    .id("elapsed")
                                    .whitespace_nowrap()
                                    .font_features(figures(&look))
                                    .hint(
                                        "Longest currently running tool; parallel times are not added",
                                    )
                                    .child(elapsed),
                            );
                        match open {
                            true => line.flex_1().ml_auto(),
                            false => line.ml(px(4.)),
                        }
                    }))
                    .children(beside.map(|(outcome, label)| status(outcome, label, cx)))
                    .child(arrow(13., turned, look.text_faint))
            },
            toggles(lane, self.key.clone()),
            window,
            cx,
        );
        hanging(row)
    }
}
