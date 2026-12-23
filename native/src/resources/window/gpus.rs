//! Each GPU, by the name its driver gives it: how busy it is, its memory, Agent Studio's part of both,
//! and each kind of engine at work.
use super::{
    super::words::{engine_name, memory, percent},
    tiles::{card, head, said},
};
use crate::{
    look::HasLook,
    model::resources::Adapter,
    motion::moving,
    ui::{Bar, FULL, TextStyles, fit_grid, measured, spoken_heading},
};
use gpui_kit::{
    App, ElementId, IntoElement, ParentElement, Pixels, SharedString, Styled, Window, canvas, div,
    prelude::*, px,
};

fn facts(adapter: &Adapter) -> Vec<(SharedString, String)> {
    let mut facts = vec![("Agent Studio".into(), percent(adapter.studio))];
    if let Some(used) = adapter.memory_used {
        let all = adapter.memory_total.filter(|all| *all > 0.);
        let all = all.map(|all| format!(" of {}", memory(all)));
        let used = format!("{}{}", memory(used), all.unwrap_or_default());
        facts.push(("Memory".into(), used));
        let own = memory(adapter.studio_memory);
        facts.push(("Agent Studio's memory".into(), own));
    }
    let engines = adapter
        .engines
        .iter()
        .filter(|engine| engine.utilization > 0.);
    facts.extend(engines.map(|engine| {
        (
            engine_name(&engine.kind).into(),
            percent(engine.utilization),
        )
    }));
    facts
}

pub fn gpus(
    adapters: &[Adapter],
    inside: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> Option<impl IntoElement + use<>> {
    if adapters.is_empty() {
        return None;
    }
    let look = cx.look();
    let cards: Vec<_> = adapters
        .iter()
        .enumerate()
        .map(|(at, adapter)| {
            let id = ElementId::from(("gpu", at));
            let shares = [
                ("all", adapter.utilization, look.chart_rest),
                (
                    "studio",
                    adapter.studio.min(adapter.utilization),
                    look.accent_strong,
                ),
            ];
            let slow = look.duration_slow;
            let filled = shares.map(|(name, share, color)| {
                let share = (share / 100.).clamp(0., 1.) as f32;
                let share = moving(&id, name, share, slow, look.ease_out, window, cx);
                (share, color)
            });
            let track = look.meter_track;
            let bar = canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let bar = Bar::draw(bounds, FULL, track, window);
                    for (share, color) in filled {
                        bar.fill(bar.from_start(share), color, window);
                    }
                },
            );
            let bar = bar.w_full().h(px(6.));
            let facts = facts(adapter).into_iter();
            let facts = facts.map(|(name, value)| said(name, None, value, &look));
            let card = card(&look)
                .id(id)
                .child(head(
                    adapter.name.clone(),
                    percent(adapter.utilization),
                    &look,
                ))
                .child(bar)
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_x(px(14.))
                        .gap_y(px(4.))
                        .children(facts),
                );
            measured(format!("gpu/{at}"), card)
        })
        .collect();
    let grid = fit_grid("gpus", look.text_px(300.), [px(10.), px(10.)], inside);
    let heading = spoken_heading("GPUs")
        .sized(look.text_md, &look)
        .weight(600.)
        .letter_spacing(look.tracking_tight, &look)
        .text_color(look.text)
        .child("GPUs");
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(heading)
            .child(grid.children(cards)),
    )
}
