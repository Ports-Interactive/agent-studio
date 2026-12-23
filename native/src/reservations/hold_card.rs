//! What a running reply waits for on this computer, where its wait shows (PcHoldCard.svelte): why it
//! waits, on whose work, and what it runs once the wait ends, in the warning color.
use super::{
    active::turn_note,
    drawn::{self, Named, chat_name, figures, going_on, label, line, prose},
    hold::{Hold, Kind, Measure},
    title,
    words::{self, clock, plain, sentence},
};
use crate::{
    format,
    look::{HasLook, Tokens},
    model::{
        HasModel,
        reservations::{Phase, Scope},
    },
    ui::{
        Button, Hinted, Kind as ButtonKind, TextStyles, fit_grid, flow, icon, measured, part,
        spoken, spoken_item,
    },
};
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement, RenderOnce, Role, SharedString, Styled,
    Window, div, prelude::*, px,
};
use std::rc::Rc;

/// What a chat does that was asked to let go.
const HANDS_OVER: &str = "Asked to hand over what it holds";

/// The card of `hold` in the reply of the chat `own`.
#[derive(IntoElement)]
pub struct HoldCard {
    pub id: ElementId,
    pub hold: Rc<Hold>,
    pub own: SharedString,
}

/// Where the measurement it waits for stands, which time moves on.
fn measuring(hold: &Hold, measure: &Measure, cx: &mut App) -> Option<String> {
    let says = match (measure.phase, hold.kind) {
        (Phase::Open, _) => {
            let since = measure.opened_at.map(|at| going_on(at, cx));
            let about = measure.minutes.filter(|minutes| *minutes > 0.);
            let about = about.map(|minutes| format!(" of about {} min", minutes.round()));
            format!(
                "Measuring for {}{}",
                since.unwrap_or_default(),
                about.unwrap_or_default()
            )
        }
        (Phase::Lull, Kind::Window) => match measure.holds_at {
            Some(at) => format!("Other chats work on until then, or until {}", clock(at)),
            None => "Other chats work on until then".into(),
        },
        (_, Kind::Window) => match measure.scope {
            Scope::Gpu => {
                "Other chats' games, editors and browser tests wait until it has measured"
            }
            Scope::Computer => "Other chats' new work waits until it has measured",
        }
        .into(),
        (Phase::Lull, _) => match measure.holds_at {
            Some(at) => format!(
                "Not measuring yet: it waits for a lull, until {} at most",
                clock(at)
            ),
            None => "Not measuring yet: it waits for a lull".into(),
        },
        // The work its measurement waits for, listed below, says it.
        _ if !hold.work.is_empty() => return None,
        _ => "Not measuring yet".into(),
    };
    Some(says)
}

impl HoldCard {
    fn head(&self, look: &Tokens, cx: &mut App) -> AnyElement {
        let (mark, color, time) = match self.hold.ready {
            true => ("circle-check", look.accent_strong, look.accent_text),
            false => ("hourglass", look.warning, look.warning),
        };
        let since = self.hold.since.map(|at| going_on(at, cx));
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .min_w(px(0.))
            .weight(600.)
            .text_size(look.text_md)
            .child(icon(mark, 17.).color(color))
            .child(div().min_w(px(0.)).child(self.hold.heading.clone()))
            .children(since.map(|since| {
                let time = figures(since.clone(), look).ml_auto().text_color(time);
                time.id(part(&self.id, "since"))
                    .role(Role::Label)
                    .aria_value(format!("Waiting for {since}"))
            }))
            .into_any_element()
    }

    fn holder(&self, look: &Rc<Tokens>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        let holder = self.hold.holder.as_ref()?;
        let words = flow(look.text_sm, look.text_secondary, look).leading(look.leading_normal);
        let name = self.name_looks(look);
        let id = part(&self.id, "holder");
        let words = chat_name(words, id, &holder.chat, Some(&self.own), name, window, cx);
        let words = words.words(format!(" {}", holder.does));
        let words = match holder.purpose.is_empty() {
            true => words,
            false => words.words(": ").said(&holder.purpose, 400., look.text),
        };
        let says = words.says();
        Some(spoken("who holds it", says).child(words).into_any_element())
    }

    /// How the card calls `chat`: the one that shows it reads as this one.
    fn name_of(&self, chat: &SharedString, cx: &App) -> SharedString {
        match *chat == self.own {
            true => "This chat".into(),
            false => title(chat, cx),
        }
    }

    fn name_looks(&self, look: &Tokens) -> Named {
        Named {
            weight: 600.,
            color: look.text,
            underline: look.warning_border,
            plain: look.text,
        }
    }

    /// The work that holds it up, a row each.
    fn work(&self, look: &Rc<Tokens>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        if self.hold.work.is_empty() {
            return None;
        }
        let rows: Vec<AnyElement> =
            self.hold
                .work
                .iter()
                .enumerate()
                .map(|(at, work)| {
                    let id = part(&self.id, format!("work/{at}"));
                    let named = |chat, window: &mut Window, cx: &mut App| {
                        let words = flow(look.text_sm, look.text, look)
                            .leading(look.leading_normal)
                            .weight(600.)
                            .one_line();
                        let id = part(&id, "chat");
                        let looks = self.name_looks(look);
                        let name = chat_name(words, id, chat, Some(&self.own), looks, window, cx);
                        div().flex_none().max_w(gpui_kit::relative(0.4)).child(name)
                    };
                    let chat = work.chat.as_ref().map(|chat| named(chat, window, cx));
                    let words = flow(look.text_sm, look.text_secondary, look)
                        .leading(look.leading_normal)
                        .one_line();
                    let what =
                        div().id(part(&id, "what")).flex_auto().min_w(px(0.)).map(
                            |what| match work.hand_over {
                                true => what.child(words.words(HANDS_OVER)),
                                false => {
                                    let short = words::short_label(&work.label);
                                    what.child(label(words, &short, look.text_secondary))
                                        .hint(plain(&work.label))
                                }
                            },
                        );
                    let meta = |text: String| figures(text, look).text_color(look.text_muted);
                    let size = work.bytes.map(format::bytes);
                    let since = work.since.map(|at| going_on(at, cx));
                    let does = match work.hand_over {
                        true => HANDS_OVER.to_owned(),
                        false => plain(&work.label),
                    };
                    let whose = work
                        .chat
                        .as_ref()
                        .map(|chat| self.name_of(chat, cx).to_string());
                    let says = [whose, Some(does), size.clone(), since.clone()];
                    spoken_item(
                        id.clone(),
                        says.into_iter().flatten().collect::<Vec<_>>().join(" "),
                    )
                    .flex()
                    .items_baseline()
                    .gap(px(8.))
                    .min_w(px(0.))
                    .px(px(9.))
                    .py(px(5.))
                    .rounded(look.radius_md)
                    .bg(look.surface_1)
                    .children(chat)
                    .child(what)
                    .children(size.map(meta))
                    .children(since.map(meta))
                    .into_any_element()
                })
                .collect();
        let heading = self.hold.work_heading;
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .min_w(px(0.))
                .children(heading.map(|heading| {
                    spoken("what it waits for", heading).child(caption(heading, look))
                }))
                .child(div().flex().flex_col().gap(px(3.)).children(rows))
                .into_any_element(),
        )
    }

    fn facts(&self, look: &Rc<Tokens>, cx: &App) -> Option<AnyElement> {
        if self.hold.facts.is_empty() {
            return None;
        }
        // About as wide as a chat's replies are.
        let guess = look.chat_width - px(80.);
        let gaps = [px(6.), px(16.)];
        let grid = fit_grid(part(&self.id, "facts"), look.text_px(170.), gaps, guess);
        let facts = self.hold.facts.iter().enumerate();
        Some(
            facts
                .fold(grid, |grid, (at, fact)| {
                    let words = prose("", look.text_sm, look.text, cx).leading(look.leading_normal);
                    let words = if fact.wide { words } else { words.one_line() };
                    let value = div()
                        .id(part(&self.id, format!("fact/{at}")))
                        .mt(px(1.))
                        .child(label(words, &fact.value, look.text))
                        .hint(plain(&fact.value));
                    let says = format!("{}: {}", fact.label, plain(&fact.value));
                    let drawn = spoken(fact.label, says)
                        .min_w(px(0.))
                        .child(caption(fact.label, look))
                        .child(value);
                    if fact.wide {
                        grid.wide(drawn)
                    } else {
                        grid.child(drawn)
                    }
                })
                .into_any_element(),
        )
    }
}

/// What a part of the card is called.
fn caption(text: &'static str, look: &Tokens) -> gpui_kit::Div {
    div()
        .text_size(look.text_xs)
        .text_color(look.text_muted)
        .child(text)
}

impl RenderOnce for HoldCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let hold = self.hold.clone();
        let (edge, border, ground) = match hold.ready {
            true => (look.accent_strong, look.accent_border, look.accent_soft),
            false => (look.warning, look.warning_border, look.warning_soft),
        };
        let quiet = |id: &'static str, text: String| {
            let says = spoken(id, text.clone());
            says.text_color(look.text_secondary).child(text)
        };
        let note = hold.turn.as_ref().and_then(|turn| {
            let note = turn_note(turn, cx.clock())?;
            Some(turn_says(&note, turn.is_stalled(), 13., &look))
        });
        let measure = hold.measure.as_ref();
        let measuring = measure.and_then(|measure| measuring(&hold, measure, cx));
        let reservations = Button::new(part(&self.id, "reservations"), "Reservations")
            .kind(ButtonKind::Text)
            .lines(look.leading_normal)
            .leading(icon("gauge", 13.))
            .on_click(|_, _, cx| super::open(cx));
        let head = self.head(&look, cx);
        let holder = self.holder(&look, window, cx);
        let work = self.work(&look, window, cx);
        let facts = self.facts(&look, cx);
        let radius = look.radius_lg;
        let edge = drawn::edge(4., edge, radius, &look);
        let card = line(&look)
            .id(self.id.clone())
            .role(Role::Group)
            .aria_label(hold.heading.clone())
            .relative()
            .flex()
            .flex_col()
            .gap(px(8.))
            .min_w(px(0.))
            .pt(px(12.))
            .pr(px(14.))
            .pb(px(12.))
            .pl(px(13.))
            .border_1()
            .border_l(px(4.))
            .border_color(border)
            .rounded(radius)
            .bg(ground)
            .text_color(look.text)
            .child(edge)
            .child(head)
            .children(holder)
            .children(note)
            .children(measuring.map(|says| quiet("measuring", says)))
            .children(
                hold.reason
                    .as_ref()
                    .map(|reason| quiet("why", reason.to_string())),
            )
            .children(work)
            .children(facts)
            .child(div().flex().child(reservations));
        div()
            .mt(px(2.))
            .mb(px(4.))
            .child(measured(crate::ui::name_of(&self.id), card))
    }
}

/// What a held turn's note reads, with a sign before one whose work may have stalled.
pub fn turn_says(
    note: &str,
    stalled: bool,
    sign: f32,
    look: &Tokens,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let color = match stalled {
        true => look.warning,
        false => look.text_secondary,
    };
    let note = sentence(note);
    spoken("note", note.clone())
        .flex()
        .items_center()
        .gap(px(5.))
        .text_color(color)
        .when(stalled, |note| {
            note.weight(600.)
                .child(icon("triangle-alert", sign).color(color))
        })
        .child(note)
}
