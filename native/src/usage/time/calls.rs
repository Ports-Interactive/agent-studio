//! The calls of a time report that ran longest, and those the model took longest to write.
use super::{
    parts::{bare_card, heading},
    report::{Call, Report},
    window::TimeWindow,
    words,
};
use crate::{
    look::HasLook,
    ui::{Hinted, TextStyles, fit_grid, flow, long_column, part, spoken_item},
    usage::{
        figures::{Figures, widest},
        words::reply_time,
    },
    work::drawing,
};
use gpui_kit::{
    AnyElement, App, Context, ElementId, IntoElement, ParentElement, Pixels, Styled, Window, div,
    prelude::*, px,
};
use std::rc::Rc;

/// How many show until all are asked for, and how many lines each may take.
const FEW: usize = 6;
const LINES: usize = 3;
/// How large a call's icon is.
const SIGN: f32 = 13.;

type Picks = fn(&Report) -> &Vec<Call>;

/// All a call says of itself (`callTitle`).
fn told(call: &Call) -> String {
    match &call.hint {
        Some(hint) => hint.to_string(),
        None => said(call),
    }
}

fn said(call: &Call) -> String {
    let parts = [Some(call.title.as_ref()), call.detail.as_deref()];
    let parts: Vec<&str> = parts
        .into_iter()
        .flatten()
        .filter(|text| !text.is_empty())
        .collect();
    parts.join(" ")
}

impl TimeWindow {
    /// Both lists, side by side where `room` holds them.
    pub(super) fn calls(
        &mut self,
        report: &Rc<Report>,
        room: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let lists: [(_, _, _, Picks); 2] = [
            ("ran", "timer", "Longest calls", |report| &report.ran),
            ("written", "pen-line", "Longest to write", |report| {
                &report.written
            }),
        ];
        let mut cards = Vec::new();
        for (name, sign, title, picks) in lists {
            let count = picks(report).len();
            if count == 0 {
                continue;
            }
            let (shown, more) = self.listed(name, [count, FEW], cx);
            let id = ElementId::from(self.of_scope(name));
            let list = list(id, report, picks, shown, window, cx);
            let card = bare_card(cx)
                // Both are as high as the higher one.
                .flex_grow(1.)
                .child(heading(sign, title, cx).mb(px(10.)))
                .child(list)
                .children(more);
            cards.push(card.into_any_element());
        }
        let grid = fit_grid("calls", cx.look().text_px(340.), [px(14.), px(14.)], room);
        (!cards.is_empty()).then(|| grid.children(cards).into_any_element())
    }
}

/// The first `shown` of the calls `picks` answers, each beside how long it took.
fn list(
    id: ElementId,
    report: &Rc<Report>,
    picks: Picks,
    shown: usize,
    window: &Window,
    cx: &App,
) -> impl IntoElement + use<> {
    let look = cx.look();
    let calls = &picks(report)[..shown];
    let times: Vec<String> = calls.iter().map(|call| reply_time(call.ms)).collect();
    let counts: Vec<String> = calls.iter().map(words::times).collect();
    let texts =
        |texts: &[String], size| widest(texts.iter().map(String::as_str), size, 400., window, cx);
    let (time, count) = (texts(&times, look.text_sm), texts(&counts, look.text_xs));
    let (own, report) = (id.clone(), report.clone());
    long_column(id, shown, px(6.), move |at, _, cx| {
        let look = cx.look();
        let call = &picks(&report)[at];
        let (took, times) = (reply_time(call.ms), words::times(call));
        let text = flow(look.text_sm, look.text_secondary, &look).at_most(LINES);
        let text = match (call.code, &call.detail) {
            (true, _) => text.code(&call.title, look.text_secondary),
            (false, None) => text.words(&call.title),
            (false, Some(detail)) => text
                .words(format!("{} ", call.title))
                .code(detail, look.text_secondary),
        };
        let mut says = format!("{took} {}", said(call));
        if !times.is_empty() {
            says += &format!(" {times}");
        }
        let id = part(&own, at.to_string());
        let color = if call.failed > 0 {
            look.danger
        } else {
            look.text_muted
        };
        // They share the line letters stand on, and the icon stands on it too.
        let stands = [look.text_sm, look.text_xs].map(|size| look.baseline(size));
        let sign = look.control_px(SIGN);
        let line = stands[0].max(sign);
        let took = div()
            .flex()
            .flex_none()
            .justify_end()
            .mt(line - stands[0])
            .w(time)
            .figures(&look)
            .text_color(look.text)
            .child(took);
        let count = div()
            .sized(look.text_xs, &look)
            .mt(line - stands[1])
            .flex_none()
            .w(count)
            .figures(&look)
            .whitespace_nowrap()
            .text_color(color)
            .child(times);
        let name = div()
            .id(part(&id, "call"))
            .hint(told(call))
            .mt(line - stands[0])
            .flex_1()
            .min_w(px(0.))
            .child(text);
        spoken_item(id, says)
            .flex()
            .items_start()
            .gap(px(8.))
            .child(took)
            .child(div().flex_none().mt(line - sign).child(drawing(
                call.mark,
                SIGN,
                look.text_muted,
                cx,
            )))
            .child(name)
            .child(count)
            .into_any_element()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::visual::Mark;

    #[test]
    fn a_call_says_what_it_was_about() {
        let call = Call {
            mark: Mark::Read,
            title: "Read".into(),
            code: false,
            detail: Some("src/parser.rs".into()),
            hint: None,
            ms: 1.,
            count: 1,
            failed: 0,
        };
        assert_eq!(told(&call), "Read src/parser.rs");
        let hinted = Call {
            hint: Some("C:/work/src/parser.rs".into()),
            ..call
        };
        assert_eq!(told(&hinted), "C:/work/src/parser.rs");
        assert_eq!(said(&hinted), "Read src/parser.rs");
    }
}
