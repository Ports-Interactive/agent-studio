//! What a running reply has under way on this computer, at the end of its live work, once the wait for
//! it ended (PcActiveCard.svelte): what runs and since when, the memory set aside for it, and who
//! waits for it. Quiet, where a wait's card is in the warning color.
use super::{
    active::{Active, Kind, Says, turn_note},
    drawn::{Named, chat_name, figures, going_on, label, line},
    hold_card::turn_says,
    signs::{self, Tool},
    words::{self, plain},
};
use crate::{
    format,
    look::{HasLook, Tokens},
    model::HasModel,
    motion::entering_by,
    ui::{Button, Hinted, TextStyles, faded, flow, icon, measured, part, spoken, spoken_item},
};
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement, RenderOnce, Role, SharedString, Styled,
    Window, div, prelude::*, px,
};
use std::rc::Rc;

#[derive(IntoElement)]
pub struct ActiveCard {
    pub id: ElementId,
    pub items: Rc<Vec<Active>>,
}

/// The mark of `kind`, standing.
fn mark(id: ElementId, kind: Kind, look: &Tokens) -> AnyElement {
    const SIDE: f32 = 16.;
    let color = match kind {
        Kind::Turn => look.text_muted,
        _ => look.accent_strong,
    };
    match Tool::of(kind) {
        Some(tool) => signs::work(id, tool, SIDE, color)
            .stands()
            .into_any_element(),
        None => {
            let name = if kind == Kind::Turn { "flag" } else { "gauge" };
            icon(name, SIDE).color(color).into_any_element()
        }
    }
}

/// A part of the card: `at` is its place in it.
fn part_of(
    id: ElementId,
    at: usize,
    item: &Active,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let is_turn = item.kind == Kind::Turn;
    let since = item.since.map(|at| {
        let since = going_on(at, cx);
        let color = if is_turn {
            look.text_muted
        } else {
            look.accent_text
        };
        figures(since.clone(), &look)
            .id(part(&id, "since"))
            .role(Role::Label)
            .aria_value(format!("For {since}"))
            .weight(500.)
            .text_color(color)
    });
    let opens = (at == 0).then(|| {
        let button = Button::icon(
            part(&id, "reservations"),
            icon("gauge", 14.),
            "Reservations",
        )
        .side(look.control_px(24.))
        .on_click(|_, _, cx| super::open(cx));
        div()
            .flex_none()
            .ml_auto()
            .my(px(-2.))
            .mr(px(-5.))
            .child(button)
    });
    let head = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .min_w(px(0.))
        .child(mark(part(&id, "mark"), item.kind, &look))
        .child(div().min_w(px(0.)).weight(600.).child(item.heading.clone()))
        .children(since)
        .children(opens);
    let quiet = |text: &str| {
        flow(look.text_sm, look.text_secondary, &look)
            .leading(look.leading_normal)
            .words(text)
    };
    let purpose = item.purpose.as_ref().filter(|purpose| !purpose.is_empty());
    let works = (!item.works.is_empty()).then(|| {
        // Alone, its memory is a fact below and its time the heading's.
        let each = item.works.len() > 1 || item.kind == Kind::Measuring;
        let rows: Vec<AnyElement> = item
            .works
            .iter()
            .enumerate()
            .map(|(at, work)| {
                let short = words::short_label(&work.label);
                let words = label(quiet("").one_line(), &short, look.text_muted);
                let meta = |text: String| figures(text, &look).text_color(look.text_muted);
                let size = work.bytes.filter(|_| each).map(format::bytes);
                let since = each.then(|| going_on(work.since, cx));
                let says = [Some(plain(&work.label)), size.clone(), since.clone()];
                let says = says.into_iter().flatten().collect::<Vec<_>>().join(" ");
                spoken_item(("work", at), says)
                    .flex()
                    .items_baseline()
                    .gap(px(10.))
                    .min_w(px(0.))
                    .child(
                        div()
                            .id(part(&id, format!("work/{at}")))
                            .flex_auto()
                            .min_w(px(0.))
                            .child(words)
                            .hint(plain(&work.label)),
                    )
                    .children(size.map(meta))
                    .children(since.map(meta))
                    .into_any_element()
            })
            .collect();
        div().flex().flex_col().gap(px(3.)).children(rows)
    });
    let note = item.turn.as_ref().and_then(|turn| {
        let note = turn_note(turn, cx.clock())?;
        Some(turn_says(&note, turn.is_stalled(), 13., &look))
    });
    let facts: Vec<AnyElement> = item
        .facts
        .iter()
        .enumerate()
        .map(|(at, (name, says))| {
            let id = part(&id, format!("fact/{at}"));
            fact(id, name, says, &look, window, cx)
        })
        .collect();
    let facts = (!facts.is_empty()).then(|| {
        div()
            .flex()
            .flex_wrap()
            .gap_x(px(16.))
            .gap_y(px(2.))
            .text_size(look.text_xs)
            .children(facts)
    });
    let drawn = div()
        .id(id.clone())
        .role(Role::Group)
        .aria_label(item.heading.clone())
        .flex()
        .flex_col()
        .gap(px(5.))
        .min_w(px(0.))
        .pt(px(9.))
        .px(px(13.))
        .pb(px(10.))
        .when(at > 0, |this| this.border_t_1().border_color(look.border))
        .child(head)
        .children(purpose.map(|purpose| spoken("purpose", purpose.clone()).child(quiet(purpose))))
        .children(works)
        .children(note)
        .children(facts);
    measured(crate::ui::name_of(&id), drawn).into_any_element()
}

/// A fact: its name, then its value.
fn fact(
    id: ElementId,
    name: &'static str,
    says: &Says,
    look: &Rc<Tokens>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let words = flow(look.text_xs, look.text_secondary, look)
        .leading(look.leading_normal)
        .figures();
    let value = match says {
        Says::Words(said) => label(words, said, look.text_secondary),
        Says::Chats(chats) => {
            let looks = Named {
                weight: 400.,
                color: look.text,
                underline: look.border_strong,
                plain: look.text_secondary,
            };
            let mut words = words;
            for (at, chat) in chats.iter().enumerate() {
                if at > 0 {
                    words = words.words(", ");
                }
                let id = part(&id, chat.clone());
                words = chat_name(words, id, chat, None, looks, window, cx);
            }
            words
        }
    };
    spoken(name, format!("{name}: {}", value.says()))
        .flex()
        .gap(px(5.))
        .min_w(px(0.))
        .child(
            div()
                .flex_none()
                .text_color(look.text_muted)
                .child(SharedString::from(name)),
        )
        .child(div().min_w(px(0.)).child(value))
        .into_any_element()
}

impl RenderOnce for ActiveCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let shown = entering_by(&self.id, look.duration, look.ease_out, window, cx);
        let items = self.items.iter().enumerate();
        let parts: Vec<AnyElement> = items
            .map(|(at, item)| {
                let id = part(&self.id, item.id.clone());
                part_of(id, at, item, window, cx)
            })
            .collect();
        let card = line(&look)
            .id(self.id.clone())
            .role(Role::Group)
            .aria_label("Under way on this computer")
            .flex()
            .flex_col()
            .min_w(px(0.))
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_lg)
            .bg(look.surface_1)
            .text_color(look.text)
            .children(parts);
        div()
            .mt(px(4.))
            .mb(px(6.))
            .child(faded(measured(crate::ui::name_of(&self.id), card), shown))
    }
}
