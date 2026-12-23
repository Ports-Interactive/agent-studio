//! The lists of a time report: the replies of a chat, the steps of a plan or the stretches between
//! notes, the sub-agents, what was waited on, and the commands by what they did.
use super::{
    kinds::{Family, Share},
    parts::{bare_card, card, heading},
    report::{Report, Step},
    rows::{Line, Widths, aside, named, rows},
    timeline::dot,
    window::{Measured, TimeWindow},
    words,
};
use crate::{
    look::{HasLook, Tokens},
    ui::{TabStyle, TextStyles, icon, measured, spoken_heading, spoken_item, tabs},
    usage::words::{counted, reply_time},
    work::drawing,
};
use gpui_kit::{AnyElement, App, Context, IntoElement, ParentElement, Styled, Window, div, px};
use std::rc::Rc;

/// How many of a list show until all are asked for.
const FEW_NOTES: usize = 8;
const FEW_AGENTS: usize = 8;
const FEW_COMMANDS: usize = 6;

/// The longest of a list, which the bars of all are drawn beside.
fn longest(times: impl Iterator<Item = f64>) -> f64 {
    times.fold(1., f64::max)
}

fn share_of(ms: f64, report: &Report) -> String {
    words::share(if report.ms > 0. { ms / report.ms } else { 0. })
}

/// A bar of one family alone.
fn all_of(family: Family, ms: f64) -> Vec<Share> {
    vec![Share {
        family,
        ms,
        share: 1.,
    }]
}

impl TimeWindow {
    /// The widths of the numbers of the first `shown` lines of a list, whose time and share `texts`
    /// writes. Measured once for each report and look.
    fn widths(
        &mut self,
        list: &'static str,
        report: &Rc<Report>,
        shown: usize,
        texts: impl Fn(usize) -> [String; 2],
        window: &Window,
        cx: &App,
    ) -> Widths {
        let look: Rc<Tokens> = cx.look();
        if let Some(known) = self.widths.get(list)
            && Rc::ptr_eq(&known.report, report)
            && Rc::ptr_eq(&known.look, &look)
            && known.shown == shown
        {
            return known.widths;
        }
        let (times, shares): (Vec<_>, Vec<_>) = (0..shown).map(texts).map(<(_, _)>::from).unzip();
        let widths = Widths::of(
            times.iter().map(String::as_str),
            shares.iter().map(String::as_str),
            window,
            cx,
        );
        let measured = Measured {
            report: report.clone(),
            look,
            shown,
            widths,
        };
        self.widths.insert(list, measured);
        widths
    }

    /// The chat's replies, each of which can be gone to.
    pub(super) fn responses(
        &mut self,
        report: &Rc<Report>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let count = report.list.len();
        if !self.is_whole() || count < 2 {
            return None;
        }
        let own = report.clone();
        let texts = move |at: usize| {
            let ms = own.list[at].ms;
            [reply_time(ms), share_of(ms, &own)]
        };
        let widths = self.widths("replies", report, count, texts, window, cx);
        let most = longest(report.list.iter().map(|reply| reply.ms));
        let (own, report) = (cx.weak_entity(), report.clone());
        let line = move |at: usize, _: &mut Window, cx: &mut App| {
            let reply = &report.list[at];
            let (own, id) = (own.clone(), reply.id.clone());
            Line {
                says: format!("{} {}", at + 1, reply.label),
                name: vec![aside((at + 1).to_string(), cx), named(reply.label.clone())],
                hint: None,
                quiet: false,
                makeup: reply.makeup.clone(),
                scale: reply.ms / most,
                time: reply_time(reply.ms),
                share: share_of(reply.ms, &report),
                press: Some(Box::new(move |_, cx| {
                    let _ = own.update(cx, |this, cx| this.choose(Some(id.clone()), cx));
                })),
            }
        };
        let list = rows(
            self.of_scope("replies").into(),
            [count; 2],
            widths,
            line,
            window,
            cx,
        );
        let card = card("messages-square", "Responses", cx).child(list);
        Some(card.into_any_element())
    }

    /// The plan's steps in its order, or the stretches between notes, the longest first.
    pub(super) fn steps(
        &mut self,
        report: &Rc<Report>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (plan, notes) = (!report.steps.is_empty(), !report.notes.is_empty());
        if !plan && !notes {
            return None;
        }
        let planned = plan && !self.by_notes;
        let (name, order) = match planned {
            true => ("plan", Rc::from_iter(0..report.steps.len())),
            false => ("notes", self.by_length(report)),
        };
        let order: Rc<[usize]> = order;
        let few = if planned { order.len() } else { FEW_NOTES };
        let (shown, more) = self.listed(name, [order.len(), few], cx);
        let items: fn(&Report) -> &Vec<Step> = match planned {
            true => |report| &report.steps,
            false => |report| &report.notes,
        };
        let (own, ordered) = (report.clone(), order.clone());
        let texts = move |at: usize| {
            let step = &items(&own)[ordered[at]];
            [reply_time(step.ms), words::share(step.share)]
        };
        let widths = self.widths(name, report, shown, texts, window, cx);
        let most = longest(items(report).iter().map(|step| step.ms));
        let several = self.is_whole() && self.replies() > 1;
        let report = report.clone();
        let line = move |at: usize, _: &mut Window, cx: &mut App| {
            let step = &items(&report)[order[at]];
            let mut asides = Vec::new();
            if several {
                asides.push(format!("· response {}", step.reply));
            }
            if step.stretches > 1 {
                asides.push(format!("· {} stretches", step.stretches));
            }
            let mut hint = format!("{} · {}", step.title, reply_time(step.ms));
            if step.stretches > 1 {
                hint += &format!(" in {} stretches", step.stretches);
            }
            if !step.rest {
                hint += &format!(" · from {}", words::mark(step.start));
            }
            Line {
                says: [&[step.title.to_string()], asides.as_slice()]
                    .concat()
                    .join(" "),
                name: [named(step.title.clone())]
                    .into_iter()
                    .chain(asides.into_iter().map(|words| aside(words, cx)))
                    .collect(),
                hint: Some(hint.into()),
                quiet: step.rest,
                makeup: step.makeup.clone(),
                scale: step.ms / most,
                time: reply_time(step.ms),
                share: words::share(step.share),
                press: None,
            }
        };
        let id = self.of_scope(name);
        let list = rows(id.into(), [shown, few], widths, line, window, cx);
        let own = cx.weak_entity();
        let kinds = (plan && notes).then(|| {
            let choices = vec![
                ("plan".into(), "Plan".into()),
                ("notes".into(), "Notes".into()),
            ];
            let kinds = tabs("steps-by", "Steps by", choices, name)
                .style(TabStyle::Small)
                .on_change(move |kind, _, cx| {
                    let notes = kind.as_ref() == "notes";
                    let _ = own.update(cx, |this, cx| {
                        this.by_notes = notes;
                        cx.notify();
                    });
                });
            measured("steps by", kinds)
        });
        let head = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .mb(px(10.))
            .child(heading("list-checks", "Steps", cx))
            .children(kinds);
        let card = bare_card(cx).child(head).child(list).children(more);
        Some(card.into_any_element())
    }

    pub(super) fn agents(
        &mut self,
        report: &Rc<Report>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let count = report.agents.len();
        if count == 0 {
            return None;
        }
        let (shown, more) = self.listed("agents", [count, FEW_AGENTS], cx);
        let of = |at: usize, report: &Report| match report.agents[at].ms {
            Some(ms) if report.ms > 0. => [reply_time(ms), share_of(ms, report)],
            Some(ms) => [reply_time(ms), String::new()],
            None => ["—".into(), String::new()],
        };
        let own = report.clone();
        let widths = self.widths("agents", report, shown, |at| of(at, &own), window, cx);
        let most = longest(report.agents.iter().filter_map(|agent| agent.ms));
        let report = report.clone();
        let line = move |at: usize, _: &mut Window, cx: &mut App| {
            let look = cx.look();
            let agent = &report.agents[at];
            let failed = match agent.failed {
                0 => String::new(),
                failed => format!(", {failed} failed"),
            };
            let calls = format!("· {}{failed}", counted(agent.calls, "call", "calls"));
            let tag = agent.outcome().map(|outcome| {
                let color = if agent.has_failed() {
                    look.danger
                } else {
                    look.text_muted
                };
                div()
                    .flex_none()
                    .px(px(6.))
                    .rounded_full()
                    .bg(look.hover)
                    .text_color(color)
                    .text_size(look.text_2xs)
                    .weight(600.)
                    .line_height(look.text_px(17.))
                    .child(outcome)
                    .into_any_element()
            });
            let said = [
                Some(agent.name.as_ref()),
                agent.outcome(),
                Some(calls.as_str()),
            ];
            let [time, share] = of(at, &report);
            Line {
                says: said.into_iter().flatten().collect::<Vec<_>>().join(" "),
                name: [named(agent.name.clone())]
                    .into_iter()
                    .chain(tag)
                    .chain([aside(calls.clone(), cx)])
                    .collect(),
                hint: agent.task.clone(),
                quiet: false,
                makeup: agent.makeup.clone(),
                scale: agent.ms.unwrap_or(0.) / most,
                time,
                share,
                press: None,
            }
        };
        let id = self.of_scope("agents").into();
        let list = rows(id, [shown, FEW_AGENTS], widths, line, window, cx);
        let card = card("bot", "Sub-agents", cx).child(list).children(more);
        Some(card.into_any_element())
    }

    /// What was waited on, with the measurements made while the computer was reserved.
    pub(super) fn kinds(
        &mut self,
        report: &Rc<Report>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let count = report.parts.len();
        if count == 0 {
            return None;
        }
        let own = report.clone();
        let texts = move |at: usize| {
            let part = own.parts[at];
            [reply_time(part.ms), words::share(part.share)]
        };
        let widths = self.widths("kinds", report, count, texts, window, cx);
        let most = longest(report.parts.iter().map(|part| part.ms));
        let own = report.clone();
        let line = move |at: usize, _: &mut Window, cx: &mut App| {
            let look = cx.look();
            let part = own.parts[at];
            let (name, family) = (part.kind.name(), part.kind.family());
            Line {
                says: format!("{name} · {}", family.name()),
                name: vec![
                    dot(family, &look).into_any_element(),
                    named(name),
                    aside(format!("· {}", family.name()), cx),
                ],
                hint: part.kind.hint().map(Into::into),
                quiet: false,
                makeup: all_of(family, part.ms),
                scale: part.ms / most,
                time: reply_time(part.ms),
                share: words::share(part.share),
                press: None,
            }
        };
        let id = self.of_scope("kinds").into();
        let list = rows(id, [count; 2], widths, line, window, cx);
        let card = card("layers", "What it waited on", cx)
            .child(list)
            .children(measurements(report, cx));
        Some(card.into_any_element())
    }

    pub(super) fn commands(
        &mut self,
        report: &Rc<Report>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let count = report.commands.len();
        if count == 0 {
            return None;
        }
        let (shown, more) = self.listed("commands", [count, FEW_COMMANDS], cx);
        let own = report.clone();
        let texts = move |at: usize| [reply_time(own.commands[at].ms), String::new()];
        let widths = self.widths("commands", report, shown, texts, window, cx);
        let most = longest(report.commands.iter().map(|group| group.ms));
        let report = report.clone();
        let line = move |at: usize, _: &mut Window, cx: &mut App| {
            let look = cx.look();
            let group = report.commands[at];
            let calls = format!("· {}", counted(group.count, "call", "calls"));
            Line {
                says: format!("{} {calls}", group.name()),
                name: vec![
                    drawing(group.mark, 13., look.text_muted, cx),
                    named(group.name()),
                    aside(calls, cx),
                ],
                hint: None,
                quiet: false,
                makeup: all_of(Family::Work, group.ms),
                scale: group.ms / most,
                time: reply_time(group.ms),
                share: String::new(),
                press: None,
            }
        };
        let id = self.of_scope("commands").into();
        let list = rows(id, [shown, FEW_COMMANDS], widths, line, window, cx);
        let card = card("square-terminal", "Commands", cx)
            .child(list)
            .children(more);
        Some(card.into_any_element())
    }

    /// The notes' places from the longest stretch to the shortest.
    fn by_length(&mut self, report: &Rc<Report>) -> Rc<[usize]> {
        if let Some((of, order)) = &self.notes
            && Rc::ptr_eq(of, report)
        {
            return order.clone();
        }
        let mut order: Vec<usize> = (0..report.notes.len()).collect();
        order.sort_by(|one, other| report.notes[*other].ms.total_cmp(&report.notes[*one].ms));
        let order: Rc<[usize]> = order.into();
        self.notes = Some((report.clone(), order.clone()));
        order
    }
}

/// The measurements a report's replies made with the computer reserved, below the time on hold.
fn measurements(report: &Report, cx: &App) -> Vec<AnyElement> {
    if report.measurements.is_empty() {
        return Vec::new();
    }
    let look = cx.look();
    let title = words::measurements(&report.measurements);
    let head = spoken_heading(title.clone())
        .flex()
        .items_center()
        .gap(px(6.))
        .mt(px(14.))
        .mb(px(6.))
        .sized(look.text_xs, &look)
        .weight(600.)
        .letter_spacing(look.tracking_tight, &look)
        .text_color(look.text_muted)
        .child(icon("gauge", 12.).color(look.text_muted))
        .child(title);
    let made = report.measurements.iter().enumerate().map(|(at, made)| {
        let (verdict, color) = match made.clean {
            true => ("Clean", look.success),
            false => ("Beside other heavy work", look.warning),
        };
        let of = (report.replies > 1).then(|| format!(" · response {}", made.reply));
        let beside = made
            .beside
            .as_ref()
            .map(|beside| beside.replace('\n', "; "));
        let said = [Some(verdict), of.as_deref(), beside.as_deref()];
        let says: Vec<&str> = said.into_iter().flatten().collect();
        let quiet = |words: String| div().min_w(px(0.)).text_color(look.text_muted).child(words);
        spoken_item(("measurement", at), says.join(" "))
            .flex()
            .flex_wrap()
            .gap_x(px(10.))
            .gap_y(px(2.))
            .pl(px(10.))
            .border_l_2()
            .border_color(color)
            .child(
                div()
                    .flex()
                    .text_color(look.text)
                    .child(verdict)
                    .children(of.map(quiet)),
            )
            .children(beside.map(quiet))
    });
    let list = div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .children(made.collect::<Vec<_>>());
    vec![head.into_any_element(), list.into_any_element()]
}
