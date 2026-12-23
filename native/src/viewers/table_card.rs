//! A table a reply shows (TableView.svelte): its first rows in a card, and at full size every sheet
//! of it.
use super::{
    card::{file_card, note, retry},
    corners::corners,
    grid::grid,
    surface::{Stands, radius, surface},
    table::Table,
};
use crate::{
    look::HasLook,
    ui::{Held, TextStyles, Touchable, measured, name_of, part, ringed, scroll_area},
};
use gpui_kit::{
    AnyElement, App, ElementId, Entity, IntoElement, ParentElement, Role, ScrollHandle,
    SharedString, Styled, Window, div, prelude::*, px,
};

/// What stands in a table's place until its first rows came.
fn waiting(table: &Entity<Table>, cx: &App) -> AnyElement {
    let id = table.read(cx).kept.element("table-note");
    match table.read(cx).error.clone() {
        Some(error) => {
            let again = table.clone();
            let again = retry(table.read(cx).kept.element("retry-table"), move |_, cx| {
                again.update(cx, |table, cx| table.retry(cx));
            });
            note(id, error).failed(again).into_any_element()
        }
        None => note(id, "Loading table…").into_any_element(),
    }
}

/// The card of a table in the chat, whose first rows open all of it.
pub fn card(
    table: &Entity<Table>,
    open: impl Fn(&mut Window, &mut App) + Clone + 'static,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    // Asked for as the card is drawn, which is as it nears the screen.
    table.update(cx, |table, cx| {
        if table.shown().is_none() && table.error.is_none() {
            table.need(0..1, cx);
        }
    });
    let state = table.read(cx);
    let (name, detail) = (state.name().clone(), state.detail());
    let id = state.kept.element("table");
    let rows = match state.shown() {
        Some(_) => grid(part(&id, "rows"), table).preview().into_any_element(),
        None => waiting(table, cx),
    };
    let expand = open.clone();
    let preview = div()
        .id(part(&id, "preview"))
        .relative()
        .flex()
        .flex_col()
        .min_w(px(0.))
        .min_h(px(60.))
        .overflow_hidden()
        .cursor_pointer()
        .on_click(move |_, window, cx| open(window, cx))
        .child(rows)
        .child(corners(look.radius_xs, look.surface_1));
    let place = name_of(&part(&id, "preview"));
    file_card(id, "sheet", name, detail, move |window, cx| {
        expand(window, cx)
    })
    .child(measured(place, preview))
    .into_any_element()
}

/// A whole table, with a tab for each of its sheets.
pub fn large(
    table: &Entity<Table>,
    stands: Stands,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    table.update(cx, |table, cx| {
        if table.shown().is_none() && table.error.is_none() {
            table.need(0..1, cx);
        }
    });
    let state = table.read(cx);
    let id = state.kept.element("table-page");
    let rows = match state.shown() {
        Some(_) => grid(part(&id, "rows"), table).into_any_element(),
        None => waiting(table, cx),
    };
    let several = state.sheets.len() > 1;
    let tabs = several.then(|| sheets(table, part(&id, "sheets"), window, cx));
    let round = radius(stands, &look);
    surface(stands, look.surface_1, &look)
        .children(tabs)
        .child(rows)
        .when(round > px(0.), |this| {
            this.child(corners(round, look.viewer_scrim))
        })
        .into_any_element()
}

/// The tabs of a table's sheets.
fn sheets(table: &Entity<Table>, id: ElementId, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let state = table.read(cx);
    let (names, shown) = (
        state.sheets.iter().map(|sheet| sheet.name.clone()),
        state.sheet,
    );
    let names: Vec<_> = names.collect();
    let scroll = window.use_keyed_state(part(&id, "scroll"), cx, |_, _| ScrollHandle::new());
    let scroll = scroll.read(cx).clone();
    let tabs: Vec<AnyElement> = names
        .into_iter()
        .enumerate()
        .map(|(at, name)| {
            let table = table.clone();
            let id = part(&id, format!("sheet {at}"));
            let choose = move |cx: &mut App| table.update(cx, |table, cx| table.select(at, cx));
            tab(id, name, shown == at, choose, window, cx)
        })
        .collect();
    let row = div()
        .id(part(&id, "row"))
        .role(Role::TabList)
        .aria_label("Sheets")
        .flex()
        .gap(px(2.))
        .pt(px(6.))
        .px(px(8.))
        .children(tabs);
    div()
        .flex_none()
        .border_b_1()
        .border_color(look.border)
        .bg(look.surface_overlay)
        .child(scroll_area(part(&id, "area"), &scroll, row).sideways())
        .into_any_element()
}

fn tab(
    id: ElementId,
    name: SharedString,
    chosen: bool,
    choose: impl Fn(&mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let held = Held::new(id, None, true, window, cx);
    let color = match chosen || held.hovered() {
        true => look.text,
        false => look.text_muted,
    };
    let tab = div()
        .id(held.id.clone())
        .touches(&held.touch)
        .track_focus(&held.focus.clone().tab_stop(true))
        .role(Role::Tab)
        .aria_label(name.clone())
        .aria_selected(chosen)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .max_w(look.text_px(240.))
        .h(look.control_px(28.))
        .px(px(12.))
        .border_1()
        .border_b_0()
        .rounded_t(look.radius_sm)
        .text_color(color)
        .sized(look.text_xs, &look)
        .cursor_pointer()
        .map(|this| match chosen {
            true => this.border_color(look.border).bg(look.surface_1),
            false => this.border_color(look.border.opacity(0.)),
        })
        .on_click(move |_, _, cx| choose(cx))
        .child(div().one_line().child(name));
    ringed(tab, &held, look.radius_sm).into_any_element()
}
