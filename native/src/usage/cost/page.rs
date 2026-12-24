//! CostReport.svelte: what every account and model spent, and when. The tiles choose what the rest
//! shows, dollars or points of a limit, in all or as a rate; choosing an account or a model makes
//! everything else about it.
use super::{
    chart::columns,
    choices::Choices,
    colors::Tint,
    heat::heat_map,
    lists::{heading_icon, mark},
    period::{Range, Split},
    view::{Given, Tile, View},
};
use crate::{
    format::{self, Look},
    look::{HasLook, Tokens},
    model::{HasModel, Place, nav::Awaited},
    motion::{EASE, fading, moving},
    shell::page_width,
    ui::{
        Held, Hinted, TextStyles, container_height, container_width_of, draws, icon, made_of,
        measured, opaque, part, ringed, scroll_box, sliding_but_for, spoken, spoken_heading,
    },
    usage::{
        figures::{Figures, line, middling},
        pressed::pressed,
        state::{self, Usage},
        width::{columns as grid, fits},
    },
};
use gpui_kit::{
    AnyElement, App, AppContext as _, BoxShadow, Context, Div, ElementId, Entity, IntoElement,
    ParentElement, Pixels, Render, Role, ScrollHandle, SharedString, Stateful, Styled, Task,
    Window, div, prelude::*, px,
};
use std::rc::Rc;

/// Room beside a chart for its axis' amounts and the heat map's days, and at the end of the hours
/// for each day's amount.
const GUTTER: f32 = 46.;
const END: f32 = 58.;

pub struct CostPage {
    usage: Entity<Usage>,
    /// The report as it was last worked out, and what of.
    view: Option<(Given, Rc<View>)>,
    /// The one that is being worked out.
    making: Option<(Given, Task<()>)>,
    /// The lists that show all they have, the accounts' and the models'.
    whole: [bool; 2],
    scroll: ScrollHandle,
    /// How many columns over time had room last.
    room: i64,
    /// The window waits for the first one, with what it shows until then.
    awaited: Option<Awaited>,
    /// The page shows in a window that can be seen: the report is worked out again and again, which
    /// it is not for a page that is kept for when one comes back to it.
    looks: bool,
}

/// A card of the report.
pub fn card(cx: &App) -> Div {
    let look = cx.look();
    div()
        .min_w(px(0.))
        .px(px(16.))
        .pt(px(14.))
        .pb(px(16.))
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_lg)
        .bg(look.surface_1)
}

/// The heading of a card.
pub fn heading(icon: &'static str, title: impl Into<SharedString>, cx: &App) -> impl IntoElement {
    let look = cx.look();
    let title = title.into();
    spoken_heading(title.clone())
        .flex()
        .items_center()
        .gap(px(7.))
        .text_size(look.text_base)
        .leading(look.leading_tight)
        .weight(600.)
        .letter_spacing(look.tracking_tight, &look)
        .text_color(look.text)
        .whitespace_nowrap()
        .child(heading_icon(icon, cx))
        .child(title)
}

/// One of a few things to choose of which some are on.
struct Toggle {
    label: SharedString,
    on: bool,
    pick: Box<dyn Fn(&mut Choices)>,
}

fn toggle(
    label: impl Into<SharedString>,
    on: bool,
    pick: impl Fn(&mut Choices) + 'static,
) -> Toggle {
    Toggle {
        label: label.into(),
        on,
        pick: Box::new(pick),
    }
}

/// The room beside what the page shows.
fn beside(window: &Window) -> Pixels {
    match window.viewport_size().width {
        narrow if narrow <= px(1190.) => px(28.),
        _ => px(40.),
    }
}

/// How wide the cards of a page `wide` are.
fn cards_in(wide: Pixels, window: &Window, look: &Tokens) -> Pixels {
    wide.min(look.page_px(1120.)) - beside(window) * 2.
}

/// How many columns over time have room in cards `width` wide.
fn room_in(width: Pixels, look: &Tokens) -> i64 {
    let hair = px(look.scale.floor().max(1.) / look.scale);
    let plot = width - (px(16.) + hair) * 2. - look.text_px(GUTTER);
    (plot.as_f32().round() / 10.).floor() as i64
}

impl CostPage {
    pub fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        let usage = state::state(cx);
        let look = cx.look();
        // As good as the room it is about to have, for what it shows first.
        let room = room_in(cards_in(page_width(window, cx), window, &look), &look);
        cx.new(|cx: &mut Context<Self>| {
            cx.observe(&usage, |page, _, cx| {
                page.view(page.room, cx);
                cx.notify();
            })
            .detach();
            cx.on_release(|page: &mut Self, cx| page.look(false, cx))
                .detach();
            let nav = cx.model().nav.clone();
            cx.observe_in(&nav, window, |page, _, window, cx| page.follow(window, cx))
                .detach();
            cx.observe_window_visibility(window, |page, _, window, cx| page.follow(window, cx))
                .detach();
            let mut page = Self {
                usage,
                view: None,
                making: None,
                whole: [false; 2],
                scroll: ScrollHandle::new(),
                room,
                awaited: Some(nav.update(cx, |nav, _| nav.awaits_first())),
                looks: false,
            };
            page.follow(window, cx);
            page
        })
    }

    fn follow(&mut self, window: &Window, cx: &mut Context<Self>) {
        let shows = *cx.model().nav.read(cx).place() == Place::Costs;
        self.look(shows && window.is_visible(), cx);
    }

    fn look(&mut self, looks: bool, cx: &mut App) {
        if std::mem::replace(&mut self.looks, looks) != looks {
            self.usage.update(cx, |usage, cx| match looks {
                true => usage.reports(cx),
                false => usage.closed(),
            });
        }
    }

    pub fn shows_all(&self, split: Split) -> bool {
        self.whole[split as usize]
    }

    pub fn show_all(&mut self, split: Split, whole: bool, cx: &mut Context<Self>) {
        self.whole[split as usize] = whole;
        cx.notify();
    }

    fn choose(&mut self, change: impl FnOnce(&mut Choices), cx: &mut Context<Self>) {
        self.usage.update(cx, |usage, cx| {
            change(&mut usage.choices);
            cx.notify();
        });
    }

    pub fn toggle(&mut self, split: Split, key: &SharedString, cx: &mut Context<Self>) {
        self.choose(|choices| choices.toggle(split, key), cx);
    }

    /// The report for the choices made, with room for `room` columns over time. Once something of it
    /// is another it is worked out again off the window's thread, and shows as it was until then.
    fn view(&mut self, room: i64, cx: &mut Context<Self>) -> Option<Rc<View>> {
        self.room = room;
        let usage = self.usage.read(cx);
        let Some(costs) = usage.costs() else {
            // Not worked out again yet since one came back to it.
            return self.view.as_ref().map(|(_, view)| view.clone());
        };
        let workspace = cx.model().workspace.read(cx);
        let (choices, settings) = (&usage.choices, workspace.settings());
        let is = |given: &Given| given.is(costs, choices, room, settings);
        let known = self.view.as_ref().map(|(given, _)| given);
        let making = self.making.as_ref().map(|(given, _)| given);
        if !known.is_some_and(is) && !making.is_some_and(is) {
            let given = Given::new(costs, choices, room, settings);
            let of = given.clone();
            let view = cx.background_spawn(async move { View::new(of) });
            let shows = cx.spawn(async move |page, cx| {
                let view = view.await;
                let _ = page.update(cx, |page: &mut Self, cx| {
                    let given = page.making.take().map(|(given, _)| given);
                    page.view = given.map(|given| (given, Rc::new(view)));
                    if let Some(awaited) = page.awaited.take() {
                        let nav = cx.model().nav.clone();
                        nav.update(cx, |nav, cx| nav.arrived(awaited, cx));
                    }
                    cx.notify();
                });
            });
            self.making = Some((given, shows));
        }
        self.view.as_ref().map(|(_, view)| view.clone())
    }

    fn toggles(
        &self,
        name: &'static str,
        small: bool,
        options: Vec<Toggle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let id = ElementId::from(name);
        let buttons = options.into_iter().map(|Toggle { label, on, pick }| {
            let id = part(&id, label.clone());
            let held = Held::new(id.clone(), None, true, window, cx);
            let color = if on || held.hovered() {
                look.text
            } else {
                look.text_muted
            };
            let color = fading(&id, "color", color, window, cx);
            let raised = if on { 1. } else { 0. };
            let raised = moving(&id, "raised", raised, look.duration_fast, EASE, window, cx);
            let thumb = if on {
                look.surface_3
            } else {
                look.surface_3.opacity(0.)
            };
            let thumb = fading(&id, "background", thumb, window, cx);
            let shadow = look.shadow_sm.iter().map(|shadow| BoxShadow {
                color: shadow.color.opacity(raised),
                ..shadow.clone()
            });
            let choose = cx.listener(move |page, _: &(), _, cx| page.choose(&pick, cx));
            let button = pressed(&held, label.clone(), move |window, cx| {
                choose(&(), window, cx)
            })
            .aria_toggled(on.into())
            .map(|this| match small {
                true => this.px(px(9.)).py(px(3.)).sized(look.text_xs, &look),
                false => this.px(px(12.)).py(px(5.)).sized(look.text_sm, &look),
            })
            .rounded(look.radius_sm)
            .weight(500.)
            .whitespace_nowrap()
            .text_color(color)
            .bg(thumb)
            .shadow(shadow.collect())
            .child(label);
            ringed(button, &held, look.radius_sm)
        });
        let buttons: Vec<_> = buttons.collect();
        let group = div()
            .id(id)
            .role(Role::Group)
            .aria_label(name)
            .flex()
            .flex_none()
            .flex_wrap()
            .gap(px(2.))
            .p(px(2.))
            .rounded(look.radius_md)
            .bg(look.hover)
            .children(buttons);
        measured(name.to_lowercase(), group).into_any_element()
    }

    /// The account or model everything is about, which a press lets go of.
    fn chip(
        &self,
        view: &View,
        split: Split,
        key: &SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let name = view.names.of(view.facts(), split, key);
        let id = ElementId::from(SharedString::from(format!("only {}", split.name())));
        let held = Held::new(id.clone(), None, true, window, cx);
        let border = if held.hovered() {
            look.border_hover
        } else {
            look.border_strong
        };
        let border = fading(&id, "border", border, window, cx);
        let says = format!("Show every {}, not only {name}", split.name());
        let own = key.clone();
        let choose = cx.listener(move |page, _: &(), _, cx| page.toggle(split, &own, cx));
        let button = pressed(&held, says, move |window, cx| choose(&(), window, cx))
            .flex()
            .items_center()
            .gap(px(7.))
            .min_w(px(0.))
            .max_w(look.text_px(240.))
            .h(look.control_px(30.))
            .pl(px(5.))
            .pr(px(9.))
            .border_1()
            .border_color(border)
            .rounded(look.radius_md)
            .bg(look.surface_2)
            .text_color(look.text)
            .sized(look.text_sm, &look)
            .weight(500.)
            .child(mark(view, split, key, cx))
            .child(div().one_line().child(name))
            .child(icon("x", 13.).color(look.text_muted));
        ringed(button, &held, look.radius_md).into_any_element()
    }

    /// What is chosen, which stays in reach while the report scrolls under it.
    fn filters(&self, view: &View, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let choices = &view.choices;
        let ranges = Range::ALL.map(|range| {
            toggle(range.name(), choices.range == range, move |choices| {
                choices.range = range
            })
        });
        let ranges = self.toggles("Period", false, ranges.into(), window, cx);
        let chosen = Split::BOTH.map(|split| {
            let key = choices.filter.get(split)?;
            Some(self.chip(view, split, key, window, cx))
        });
        let rate = choices.rate;
        let amounts = vec![
            toggle("Total", !rate, |choices| choices.rate = false),
            toggle(view.rate_name(), rate, |choices| choices.rate = true),
        ];
        let amounts = self.toggles("Amounts", false, amounts, window, cx);
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .pt(px(24.))
            .pb(px(2.))
            .bg(cx.look().bg)
            .child(ranges)
            .children(chosen.into_iter().flatten())
            .child(div().ml_auto().child(amounts))
            .into_any_element()
    }

    fn tile(&self, tile: &Tile, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let id = part(&"tile".into(), tile.name.clone());
        let held = Held::new(id.clone(), None, true, window, cx);
        let (border, background, color) = match (tile.chosen, held.hovered()) {
            (true, _) => (look.accent_border, look.surface_2, look.text_secondary),
            (_, true) => (look.border_hover, look.surface_1, look.text_muted),
            _ => (look.border, look.surface_1, look.text_muted),
        };
        let border = fading(&id, "border", border, window, cx);
        let background = fading(&id, "background", background, window, cx);
        // Everything beside the amount stands on its line.
        let above = middling(look.text_2xl, look.leading_tight, &look);
        let beside = |text: SharedString| {
            div()
                .mt(above - look.baseline(look.text_sm))
                .figures(&look)
                .text_color(look.text_muted)
                .child(text)
        };
        let unit = Some(tile.unit).filter(|unit| !unit.is_empty());
        let change = Some(&tile.change).filter(|change| !change.is_empty());
        let value = div()
            .flex()
            .flex_wrap()
            .gap_x(px(9.))
            .gap_y(px(2.))
            .child(
                div()
                    .text_size(look.text_2xl)
                    .weight(600.)
                    .leading(look.leading_tight)
                    .letter_spacing(look.tracking_tighter, &look)
                    .text_color(look.text)
                    .child(tile.value.clone()),
            )
            .children(unit.map(|unit| beside(unit.into())))
            .children(change.map(|change| beside(change.clone().into())));
        let limit = tile.limit.clone();
        let choose = cx.listener(move |page, _: &(), _, cx| {
            page.choose(|choices| choices.limit.clone_from(&limit), cx);
        });
        let said = [tile.name.as_str(), &tile.value, tile.unit, &tile.change];
        let said = said.into_iter().filter(|part| !part.is_empty());
        let said = said.collect::<Vec<_>>().join(" ");
        let button = pressed(&held, said, move |window, cx| choose(&(), window, cx))
            .aria_toggled(tile.chosen.into())
            .flex()
            .flex_col()
            .items_start()
            .justify_start()
            .gap(px(3.))
            .size_full()
            .min_w(px(0.))
            .px(px(16.))
            .pt(px(12.))
            .pb(px(13.))
            .sized(look.text_sm, &look)
            .border_1()
            .border_color(border)
            .rounded(look.radius_lg)
            .bg(background)
            .when_some(tile.title.clone(), |this, title| this.hint(title))
            .child(div().text_color(color).child(tile.name.clone()))
            .child(value);
        ringed(button, &held, look.radius_lg).into_any_element()
    }

    /// The columns over time, within a card `width` wide.
    fn over_time(
        &self,
        view: &Rc<View>,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let choices = &view.choices;
        let title = format!("By {}", view.unit.name());
        let any = choices.filter.account.is_none() && choices.filter.model.is_none();
        let parts = (any && !choices.rate).then(|| {
            let options = Split::BOTH.map(|split| {
                let label = match split {
                    Split::Account => "Accounts",
                    Split::Model => "Models",
                };
                toggle(label, choices.split == split, move |choices| {
                    choices.split = split
                })
            });
            self.toggles("Parts", true, options.into(), window, cx)
        });
        let heading = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_x(px(10.))
            .gap_y(px(2.))
            .min_h(look.control_px(26.))
            .mb(px(6.))
            .child(heading("chart-column-stacked", title, cx))
            .children(parts);
        let gutter = look.text_px(GUTTER);
        let key = format!("{choices:?}");
        let id = SharedString::from(format!("time {key}"));
        // Another choice draws other columns, which rise anew.
        let chart = columns(
            id,
            Rc::new(view.time.clone()),
            [gutter, px(0.)],
            width - gutter,
        );
        let legend = (view.time.series.len() > 1).then(|| {
            let entry = |(name, color): (SharedString, Tint)| {
                spoken(SharedString::from(format!("legend {name}")), name.clone())
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .child(
                        div()
                            .flex_none()
                            .size(px(10.))
                            .rounded(px(3.))
                            .bg(color.color(&look)),
                    )
                    .child(name)
            };
            let entries = view.time.series.iter();
            let entries = entries.map(|series| entry((series.name.clone(), series.color)));
            div()
                .flex()
                .flex_wrap()
                .gap_x(px(16.))
                .gap_y(px(5.))
                .mt(px(8.))
                .ml(gutter)
                .children(entries.collect::<Vec<_>>())
        });
        let since = view.since.filter(|_| legend.is_none()).map(|since| {
            let says = match since {
                format::Millis::MAX => "Hours worked not known".to_owned(),
                since => {
                    let day = format::time(since, Look::MonthDay);
                    format!("Hours worked known since {day}")
                }
            };
            note(says, &look).mt(px(8.)).ml(gutter)
        });
        let card = card(cx)
            .child(heading)
            .child(chart)
            .children(legend)
            .children(since);
        measured("by time", card).into_any_element()
    }

    /// The hours of the day and of the week, within a card `width` wide.
    fn by_hour(&self, view: &Rc<View>, width: Pixels, cx: &App) -> Option<AnyElement> {
        let look = cx.look();
        let (chart, heat) = view.hours.as_ref()?;
        let compared = heat.both.then(|| {
            note(
                "Compared with what each account and model normally takes",
                &look,
            )
        });
        let top = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_x(px(10.))
            .gap_y(px(2.))
            .min_h(look.control_px(26.))
            .mb(px(6.))
            .child(heading("clock", "By hour of the day", cx))
            .children(compared);
        let beside = [look.text_px(GUTTER), look.text_px(END)];
        let wide = width - beside[0] - beside[1];
        let Choices {
            range,
            limit,
            rate,
            filter,
            ..
        } = &view.choices;
        let id = format!("hours {range:?} {limit:?} {rate} {filter:?}");
        let (one, other) = (view.clone(), view.clone());
        let columns = columns(SharedString::from(id), Rc::new(chart.clone()), beside, wide)
            .lines(move |hour| one.lines_at(hour, None));
        let map = heat_map(
            "week",
            Rc::new(heat.clone()),
            beside,
            wide,
            move |day, hour| other.lines_at(hour, Some(day)),
        );
        let card = card(cx).child(top).child(columns).child(map);
        Some(measured("by hour", card).into_any_element())
    }

    /// A part of the report, `width` wide, moved as it was drawn while that scrolls. All it shows is of
    /// the report as it was worked out, and of the lists that show all they have.
    fn part(
        &self,
        name: &'static str,
        view: &Rc<View>,
        width: Pixels,
        draw: impl Fn(&mut Self, &Rc<View>, &mut Window, &mut Context<Self>) -> AnyElement + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (page, model, view) = (cx.entity(), cx.model().clone(), view.clone());
        let of = made_of((Rc::as_ptr(&view).addr(), self.whole));
        let but_for = [
            page.entity_id(),
            self.usage.entity_id(),
            model.workspace.entity_id(),
            model.accounts.entity_id(),
            model.next.entity_id(),
            model.device.entity_id(),
        ];
        let draw = move |window: &mut Window, cx: &mut App| {
            page.update(cx, |page, cx| draw(page, &view, window, cx))
        };
        sliding_but_for(name, name, width, (of, &but_for), draw, window, cx)
    }

    /// The report's cards in `width`, under its filters.
    fn cards(
        &self,
        view: &Rc<View>,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let look = cx.look();
        let tiles =
            move |page: &mut Self, view: &Rc<View>, window: &mut Window, cx: &mut Context<Self>| {
                let tiles = view.tiles.iter().map(|tile| page.tile(tile, window, cx));
                let tiles: Vec<AnyElement> = tiles.collect();
                let tiles = grid(width, cx.look().text_px(150.), [px(10.); 2], tiles);
                let tiles = tiles.id("tiles").role(Role::Group).aria_label("Measure");
                measured("tiles", tiles).into_any_element()
            };
        let tiles = self.part("costs/tiles", view, width, tiles, window, cx);
        let hair = px(look.scale.floor().max(1.) / look.scale);
        let inner = width - (px(16.) + hair) * 2.;
        let over_time =
            move |page: &mut Self, view: &Rc<View>, window: &mut Window, cx: &mut Context<Self>| {
                page.over_time(view, inner, window, cx)
            };
        let over_time = self.part("costs/time", view, width, over_time, window, cx);
        let gap = px(14.);
        let (pair, wide) = match fits(width, look.text_px(400.), gap, 2) {
            1 => (div().flex().flex_col().gap(gap), width),
            _ => {
                let pair = div().grid().grid_cols(2).items_start().gap(gap);
                (pair, (width - gap) / 2.)
            }
        };
        let lists = Split::BOTH.map(|split| {
            let name = match split {
                Split::Account => "costs/accounts",
                Split::Model => "costs/models",
            };
            let list = move |page: &mut Self,
                             view: &Rc<View>,
                             window: &mut Window,
                             cx: &mut Context<Self>| {
                page.list(view, split, window, cx).into_any_element()
            };
            let list = self.part(name, view, wide, list, window, cx);
            div().min_w(px(0.)).child(list).into_any_element()
        });
        let hours = view.hours.is_some().then(|| {
            let hours =
                move |page: &mut Self, view: &Rc<View>, _: &mut Window, cx: &mut Context<Self>| {
                    let hours = page.by_hour(view, inner, cx);
                    hours.unwrap_or_else(|| div().into_any_element())
                };
            self.part("costs/hours", view, width, hours, window, cx)
        });
        let missing = (!view.missing.is_empty())
            .then(|| measured("missing", note(view.missing.clone(), &look)).into_any_element());
        let cards = [
            Some(tiles),
            Some(over_time),
            Some(pair.children(lists).into_any_element()),
            hours,
            missing,
        ];
        cards.into_iter().flatten().collect()
    }
}

/// A quiet line of small print.
fn note(text: impl Into<SharedString>, look: &Tokens) -> Stateful<Div> {
    let text = text.into();
    spoken(text.clone(), text.clone())
        .text_size(look.text_xs)
        .line_height(line(look.text_xs, look.leading_normal))
        .text_color(look.text_muted)
        .child(text)
}

impl Render for CostPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        draws("costs");
        let look = cx.look();
        let id = ElementId::from("costs");
        let expected = page_width(window, cx);
        let (wide, watch) = container_width_of(&id, expected, window, cx);
        let beside = beside(window);
        let below = match window.viewport_size().width {
            narrow if narrow <= px(900.) => px(20.),
            narrow if narrow <= px(1150.) => px(24.),
            _ => px(32.),
        };
        let width = cards_in(wide, window, &look);
        let Some(view) = self.view(room_in(width, &look), cx) else {
            return div().relative().size_full().child(watch);
        };
        let column = || {
            div()
                .w_full()
                .max_w(look.page_px(1120.))
                .mx_auto()
                .px(beside)
                .sized(look.text_sm, &look)
                .text_color(look.text_secondary)
        };
        if view.facts().facts.is_empty() {
            let none = spoken("none", "No costs yet.")
                .pt(px(40.))
                .text_size(look.text_base)
                .leading(look.leading_normal)
                .text_color(look.text_muted)
                .child("No costs yet.");
            let empty = column().child(measured("none", none));
            return div().relative().size_full().child(watch).child(empty);
        }
        let filters = self.filters(&view, window, cx);
        let (high, measures) = container_height(&id, window, cx);
        // As high as they are in one row, until they were laid out.
        let over = high.unwrap_or(px(58.));
        let cards = self.cards(&view, width, window, cx);
        let content = div().relative().child(watch).child(
            column()
                .flex()
                .flex_col()
                .gap(px(14.))
                .pt(over + px(14.))
                .pb(below)
                .children(cards),
        );
        let scrolls = scroll_box("costs-scroll")
            .shows_through()
            .track(&self.scroll)
            .size_full()
            .child(content);
        // As wide as what scrolls under them, beside its scrollbar.
        let filters = div().relative().child(filters).child(measures);
        let filters = opaque(column().child(measured("filters", filters)));
        div()
            .relative()
            .size_full()
            .child(scrolls)
            .child(div().absolute().top_0().left_0().w(wide).child(filters))
    }
}
