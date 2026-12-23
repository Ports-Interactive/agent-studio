//! A tile for the CPU, the memory and the GPU: how much of it is used, its last ten minutes, and what
//! of it is Agent Studio's.
use super::super::{
    chart::{chart, runs},
    words::{memory, percent},
};
use crate::{
    look::{HasLook, Tokens},
    model::resources::{Point, Split, Usage},
    ui::{TextStyles, fit_grid, measured, on_line, spoken},
};
use gpui_kit::{
    App, Div, Hsla, IntoElement, ParentElement, Pixels, Role, SharedString, Stateful, Styled, div,
    prelude::*, px,
};
use std::rc::Rc;

/// What a tile shows of one kind of resource.
struct Tile {
    id: &'static str,
    name: &'static str,
    total: String,
    studio: String,
    others: String,
    /// The most of it that was used in the last ten minutes.
    most: Option<String>,
    of: fn(&Point) -> Option<Split>,
    /// What all of it is, which the chart is a share of.
    whole: f64,
}

fn most(
    history: &[Point],
    of: fn(&Point) -> Option<Split>,
    says: fn(f64) -> String,
) -> Option<String> {
    let totals = history.iter().filter_map(of).map(|split| split.total);
    totals.reduce(f64::max).map(says)
}

fn of_usage(usage: &Usage, history: &[Point]) -> Vec<Tile> {
    let shares = |id, name, split: Split, of: fn(&Point) -> Option<Split>| Tile {
        id,
        name,
        total: percent(split.total),
        studio: percent(split.studio),
        others: percent((split.total - split.studio).max(0.)),
        most: most(history, of, percent),
        of,
        whole: 100.,
    };
    let held = &usage.memory;
    let of_memory: fn(&Point) -> Option<Split> = |point| Some(point.memory);
    let ram = Tile {
        id: "memory",
        name: "Memory",
        total: format!("{} of {}", memory(held.used), memory(held.total)),
        studio: memory(held.studio),
        others: memory((held.used - held.studio).max(0.)),
        most: most(history, of_memory, memory),
        of: of_memory,
        whole: if held.total > 0. { held.total } else { 1. },
    };
    let cpu = shares("cpu", "CPU", usage.cpu, |point| Some(point.cpu));
    let gpu = usage
        .gpu
        .map(|gpu| shares("gpu", "GPU", gpu, |point| point.gpu));
    [Some(cpu), Some(ram), gpu].into_iter().flatten().collect()
}

/// What a tile is of, and how much of that is used (`.tile-head`, `.gpu-head`).
pub fn head(name: impl Into<SharedString>, value: String, look: &Tokens) -> Stateful<Div> {
    let name = name.into();
    let says = format!("{name} {value}");
    let name = div().weight(600.).text_color(look.text).child(name);
    let value = div()
        .weight(600.)
        .text_color(look.text)
        .font_features(look.interface.with(&[("tnum", 1)]))
        .child(value);
    spoken("head", says)
        .flex()
        .flex_wrap()
        .items_baseline()
        .justify_between()
        .gap_x(px(10.))
        .gap_y(px(2.))
        .child(on_line(name, look.text_sm, look))
        .child(on_line(value, look.text_lg, look))
}

/// The card of a tile.
pub fn card(look: &Tokens) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .gap(px(8.))
        .min_w(px(0.))
        .px(px(14.))
        .py(px(12.))
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_xl)
        .bg(look.surface_1)
}

/// What is said of something, its name before its value, and before that the color its part has in
/// the charts, if it has one.
pub fn said(
    name: impl Into<SharedString>,
    color: Option<Hsla>,
    value: String,
    look: &Tokens,
) -> Stateful<Div> {
    const SWATCH: f32 = 8.;
    let name = name.into();
    // A browser has the value's letters stand where the swatch ends, which is not quite where
    // those of the name do.
    let size = look.text_sm;
    let ends = look.line(size) / 2. + px(SWATCH / 2.);
    let lower = color.map_or(px(0.), |_| ends - look.baseline(size));
    let swatch = color.map(|color| {
        let swatch = div().flex_none().size(px(SWATCH));
        swatch.rounded(px(2.)).bg(color)
    });
    spoken(name.clone(), format!("{name} {value}"))
        .flex()
        .items_start()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .mt((-lower).max(px(0.)))
                .text_color(look.text_muted)
                .children(swatch)
                .child(name),
        )
        .child(
            div()
                .mt(lower.max(px(0.)))
                .text_color(look.text_secondary)
                .font_features(look.interface.with(&[("tnum", 1)]))
                .child(value),
        )
}

pub fn tiles(
    usage: &Usage,
    history: &[Point],
    inside: Pixels,
    cx: &App,
) -> impl IntoElement + use<> {
    let look: Rc<Tokens> = cx.look();
    let now = history.last().map_or(0, |last| last.at);
    let tiles = of_usage(usage, history).into_iter().map(|tile| {
        let whole = tile.whole;
        let runs = runs(history, now, |point| {
            (tile.of)(point).map(|split| Split {
                total: split.total / whole,
                studio: split.studio / whole,
            })
        });
        let most = tile.most.map(|most| format!(": at most {most}"));
        let chart_says = format!("{}, last 10 minutes{}", tile.name, most.unwrap_or_default());
        let parts = [
            ("Agent Studio", look.accent_strong, tile.studio),
            ("Everything else", look.chart_rest, tile.others),
        ];
        let card = card(&look)
            .child(head(tile.name, tile.total, &look))
            .child(
                div()
                    .id(tile.id)
                    .role(Role::Image)
                    .aria_label(chart_says)
                    .h(look.text_px(64.))
                    .rounded(look.radius_sm)
                    .bg(look.meter_track)
                    .child(chart(runs, &look)),
            )
            .child(
                div()
                    .mt(px(-6.))
                    .sized(look.text_2xs, &look)
                    .text_color(look.text_faint)
                    .child("10 min"),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_x(px(14.))
                    .gap_y(px(4.))
                    .children(
                        parts.map(|(name, color, value)| said(name, Some(color), value, &look)),
                    ),
            );
        // What is read of one does not pass for another's.
        measured(
            format!("tile/{}", tile.id),
            card.id(format!("tile/{}", tile.id)),
        )
    });
    let gaps = [px(10.), px(10.)];
    let grid = fit_grid("tiles", look.text_px(220.), gaps, inside);
    grid.children(tiles.collect::<Vec<_>>())
}
