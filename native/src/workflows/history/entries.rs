//! The entries of a run's history (`.entry`): each step as it ran, with what it was given and made, and
//! what else the run recorded, which open under their line.
use super::{
    History, Told, holds,
    long::{heading, long},
    reads::{Reads, Text, activation},
};
use crate::{
    format::{self, Millis},
    look::HasLook,
    model::{Clock, HasModel},
    ui::{Button, Held, TextStyles, Touchable, icon, measured, on_line, ringed, spinner, spoken},
    workflows::{cards::CardStatus, going, timeline::Entry, words::run_time},
};
use agent_studio_core::workflows::model::{Activation, CommandKind, Run, Stage};
use gpui_kit::{
    AnyElement, App, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    Role, SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::*, px,
};

/// How high an entry is taken to be until it is laid out.
pub const HEIGHT: f64 = 38.;

/// How long something took, or has taken until `now`.
fn span(from: Option<&str>, to: Option<&str>, now: Millis) -> String {
    let began = from.and_then(format::parse);
    let ended = match to {
        Some(to) => format::parse(to),
        None => Some(now),
    };
    match (began, ended) {
        (Some(began), Some(ended)) if ended >= began => format::reply_time((ended - began) as f64),
        _ => String::new(),
    }
}

/// The sign of how an entry went.
fn sign(status: CardStatus, cx: &App) -> Option<AnyElement> {
    let look = cx.look();
    let (glyph, color) = match status {
        CardStatus::Running => return Some(spinner(13., look.accent_text, cx)),
        CardStatus::Attention => ("message-circle-question-mark", look.warning),
        CardStatus::Waiting | CardStatus::Queued => ("hourglass", look.text_muted),
        CardStatus::Done => ("circle-check", look.success),
        CardStatus::Skipped => ("circle-check", look.text_muted),
        CardStatus::Failed => ("circle-x", look.danger),
        CardStatus::Stopped => ("circle-stop", look.text_muted),
        CardStatus::Idle | CardStatus::Planned => return None,
    };
    Some(icon(glyph, 13.).color(color).into_any_element())
}

/// Everything the line of an entry says.
fn says(entry: &Entry, number: usize, detail: &str, time: &str) -> String {
    let item = entry.item.map(|item| format!("Item {item}"));
    let item = item.unwrap_or_default();
    let again = if entry.again > 0 { "Again" } else { "" };
    let mut words = vec![&*entry.title, &*item, again];
    words.extend([entry.status.text(), detail, time]);
    words.retain(|word| !word.is_empty());
    format!("{number} {}", words.join(", "))
}

/// A line among what an entry shows, called `id` there.
fn told(id: &'static str, words: impl Into<SharedString>, color: Hsla, cx: &App) -> AnyElement {
    let (look, words) = (cx.look(), words.into());
    spoken(id, words.clone())
        .lined(look.text_xs, look.leading_normal, &look)
        .text_color(color)
        .child(words)
        .into_any_element()
}

type Act = Box<dyn Fn(&mut App)>;

/// An entry as it is drawn.
pub struct Row<'a> {
    pub history: &'a Entity<History>,
    pub run: &'a Run,
    pub entry: &'a Entry,
    pub reads: &'a Reads,
    /// Its place among all, from 1.
    pub number: usize,
}

impl Row<'_> {
    /// Its number, what it was and when, and what came of it once it is opened.
    pub fn draw(&self, window: &mut Window, cx: &mut App) -> AnyElement {
        let look = cx.look();
        let (entry, reads) = (self.entry, self.reads);
        let clock = cx.model().clock.clone();
        let runs = entry.status == CardStatus::Running;
        let now = match runs {
            true => Clock::read(&clock, cx),
            false => clock.read(cx).now(),
        };
        let time = match runs {
            true => span(Some(&entry.at), None, now),
            false => run_time(Some(&entry.at), now),
        };
        let id = SharedString::from(format!("entry/{}", entry.id));
        let name = says(entry, self.number, &reads.line, &time);
        let held = Held::new(id.clone(), None, true, window, cx);
        let small = |words: String| {
            let words = div()
                .px(px(6.))
                .rounded_full()
                .bg(look.surface_2)
                .text_color(look.text_muted)
                .child(words);
            on_line(words, look.text_2xs, &look).flex_none()
        };
        let tabular = look.interface.with(&[("tnum", 1)]);
        // Icons stand with their middle on the title's.
        let above = look.text_px(8.5) - look.control_px(6.5);
        let title = div().one_line().child(entry.title.clone());
        let title = div()
            .flex()
            .items_baseline()
            .gap(px(6.))
            .min_w(px(0.))
            .child(on_line(title, look.text_sm, &look).min_w(px(0.)))
            .children(entry.item.map(|item| small(format!("Item {item}"))))
            .children((entry.again > 0).then(|| small("Again".into())));
        let failed = entry.status == CardStatus::Failed;
        let detail = (!reads.line.is_empty()).then(|| {
            div()
                .one_line()
                .sized(look.text_xs, &look)
                .text_color(if failed { look.danger } else { look.text_muted })
                .child(reads.line.clone())
        });
        let faint = if runs {
            look.accent_text
        } else {
            look.text_faint
        };
        let (toggles, own, card) = (self.history.clone(), entry.id.clone(), entry.card.clone());
        let head = div()
            .id(id.clone())
            .touches(&held.touch)
            .track_focus(&held.focus)
            .role(Role::Button)
            .aria_label(name)
            .aria_expanded(reads.opened)
            .flex()
            .items_start()
            .gap(px(8.))
            .w_full()
            .min_h(px(34.))
            .p(px(6.))
            .rounded(look.radius_md)
            .text_color(look.text_secondary)
            .sized(look.text_sm, &look)
            .font_weight(FontWeight(400.))
            .when(held.hovered(), |row| {
                row.bg(look.hover).text_color(look.text)
            })
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                toggles.update(cx, |history, cx| history.open(&own, card.clone(), cx));
            })
            .child(
                div()
                    .flex_none()
                    .w(look.text_px(22.))
                    .pt(look.text_px(1.))
                    .text_right()
                    .text_color(look.text_faint)
                    .sized(look.text_xs, &look)
                    .font_features(tabular.clone())
                    .child(self.number.to_string()),
            )
            .child(
                div()
                    .flex_none()
                    .pt(above)
                    .child(icon(entry.icon, 13.).color(look.text_muted)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .child(title)
                    .children(detail),
            )
            .child(
                div()
                    .flex_none()
                    .pt(look.text_px(1.))
                    .text_color(faint)
                    .sized(look.text_xs, &look)
                    .font_features(tabular)
                    .child(time),
            )
            .child(
                div()
                    .flex_none()
                    .w(look.control_px(13.))
                    .pt(above)
                    .children(sign(entry.status, cx)),
            );
        let body = reads.opened.then(|| {
            let body = match activation(self.run, entry) {
                Some(step) => self.of_step(step, now, window, cx),
                None => self.of_event(window, cx),
            };
            div()
                .id(SharedString::from(format!("{id}/opened")))
                .flex()
                .flex_col()
                .gap(px(6.))
                .pt(px(2.))
                .pr(px(8.))
                .pb(px(10.))
                .pl(px(64.))
                .children(body)
        });
        div()
            .rounded(look.radius_md)
            .child(measured(id, ringed(head, &held, look.radius_md)))
            .children(body)
            .into_any_element()
    }

    /// One of its texts, under its name.
    fn text(&self, text: &Text, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        let id = SharedString::from(format!("{}:{}", self.entry.id, text.id));
        let Some(shown) = long(self.history, id, &text.text, window, cx) else {
            return Vec::new();
        };
        let look = cx.look();
        let name = text
            .name
            .map(|name| heading(name, &look).into_any_element());
        name.into_iter().chain([shown]).collect()
    }

    fn of_step(
        &self,
        step: &Activation,
        now: Millis,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        let look = cx.look();
        let status = self.entry.status;
        let began = step.started_at.as_deref().unwrap_or(&step.created_at);
        let took = span(Some(began), step.ended_at.as_deref(), now);
        let stands = match status.text() {
            "" => step.status.word(),
            stands => stands,
        };
        let mut words = stands.to_owned();
        if !took.is_empty() {
            words.push_str(&format!(" · {took}"));
        }
        if step.attempts > 1 {
            words.push_str(&format!(" · try {}", step.attempts));
        }
        let mut parts = vec![told("stands", words, look.text_muted, cx)];
        let waits = step.status == Stage::Waiting || status == CardStatus::Waiting;
        if let Some(wait) = step.wait.clone().filter(|wait| waits && !wait.is_empty()) {
            parts.push(told("waits", wait, look.text_muted, cx));
        }
        if let Some(error) = step.error.as_ref().filter(|error| !error.is_empty()) {
            // Its line breaks are spaces, as any are in a page's text.
            let error = error.split_whitespace().collect::<Vec<_>>().join(" ");
            parts.push(told("failed", error, look.danger, cx));
        }
        for text in &self.reads.texts {
            parts.extend(self.text(text, window, cx));
        }
        let mut acts = self.opens(cx);
        let active = self.run.status.active();
        let commands = |kind: CommandKind| -> Act {
            let (history, activation) = (self.history.clone(), step.id.clone());
            Box::new(move |cx| {
                let told = Told::Command {
                    kind,
                    activation: Some(activation.clone()),
                    driver: None,
                };
                history.update(cx, |_, cx| cx.emit(told));
            })
        };
        if active && matches!(step.status, Stage::Failed | Stage::Stopped) {
            acts.push(("Retry", "rotate-ccw", commands(CommandKind::Retry)));
        }
        if active && matches!(step.status, Stage::Failed | Stage::Waiting) {
            acts.push(("Skip", "skip-forward", commands(CommandKind::Skip)));
        }
        parts.push(self.actions(acts));
        parts
    }

    fn of_event(&self, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        let mut parts = Vec::new();
        for text in &self.reads.texts {
            parts.extend(self.text(text, window, cx));
        }
        if let Some((stands, came_to)) = &self.reads.ran {
            parts.push(told("stands", *stands, cx.look().text_muted, cx));
            parts.extend(self.text(came_to, window, cx));
        }
        parts.push(self.actions(self.opens(cx)));
        parts
    }

    fn opens(&self, cx: &App) -> Vec<(&'static str, &'static str, Act)> {
        let mut acts: Vec<(&'static str, &'static str, Act)> = Vec::new();
        let chat = self.entry.chat.clone();
        if let Some(chat) = chat.filter(|chat| holds(chat, cx)) {
            let act = move |cx: &mut App| going::open_chat(&chat, cx);
            acts.push(("Open chat", "message-square", Box::new(act)));
        }
        if let Some(run) = self.entry.run.clone() {
            let act = move |cx: &mut App| going::open(&run, cx);
            acts.push(("Open run", "square-arrow-out-up-right", Box::new(act)));
        }
        acts
    }

    /// The small buttons at the end of what it shows, whose row keeps its distance from the rest
    /// though it holds none.
    fn actions(&self, acts: Vec<(&'static str, &'static str, Act)>) -> AnyElement {
        let buttons = acts.into_iter().map(|(name, glyph, act)| {
            Button::new(
                SharedString::from(format!("{}/{name}", self.entry.id)),
                name,
            )
            .leading(icon(glyph, 13.))
            .tiny()
            .on_click(move |_, _, cx| act(cx))
        });
        div()
            .flex()
            .flex_wrap()
            .gap(px(6.))
            .children(buttons)
            .into_any_element()
    }
}

/// What stands in the place of the entries while there are none.
pub fn nothing(cx: &App) -> AnyElement {
    let (look, words) = (cx.look(), "Nothing yet.");
    spoken("nothing", words)
        .px(px(14.))
        .pt(px(8.))
        .pb(px(18.))
        .sized(look.text_xs, &look)
        .text_color(look.text_muted)
        .child(words)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_is_read_as_one_line() {
        let entry = Entry {
            title: "Write the change".into(),
            item: Some(2),
            again: 1,
            status: CardStatus::Failed,
            ..Entry::default()
        };
        assert_eq!(
            says(&entry, 3, "No such file", "2.0s"),
            "3 Write the change, Item 2, Again, Failed, No such file, 2.0s"
        );
        let entry = Entry {
            title: "Run started".into(),
            ..Entry::default()
        };
        assert_eq!(says(&entry, 1, "", ""), "1 Run started");
    }

    #[test]
    fn an_entry_that_goes_on_is_timed_until_now() {
        let at = "2026-12-22T10:00:00.000Z";
        let now = format::parse(at).unwrap() + 2500;
        assert_eq!(span(Some(at), None, now), "2.5s");
        assert_eq!(
            span(Some(at), Some("2026-12-22T10:02:00.000Z"), now),
            "2m 0s"
        );
        assert_eq!(span(None, None, now), "");
        assert_eq!(span(Some("2026-12-22T10:02:00.000Z"), None, now), "");
    }
}
