//! A table a reply shows (TableView.svelte): its first rows in the chat, and at full size every sheet
//! of it.
use super::{
    card::{Act, fails, waits},
    grid::{grid, high, wide},
    surface::Stands,
    table::{FIRST as ROWS, Size, Table},
};
use crate::{
    kit::{El, el, many, sideways, tabs},
    look::HasLook,
    ui::part,
};
use gpui_kit::{
    App, Entity, FontWeight, InteractiveElement as _, SharedString, TextRun, Window, px,
};

/// How wide a column is there at most, and all that are there: further than any chat goes.
const WIDEST: f32 = 320.;
const ALL: f32 = 4000.;
/// The room a cell keeps at either side of its text.
const PADDING: f32 = 11.;

/// What stands in a table's place until its first rows came.
fn waiting(table: &Entity<Table>, cx: &App) -> El {
    let state = table.read(cx);
    match state.error.clone() {
        Some(error) => {
            let again = table.clone();
            fails(error, state.kept.element("retry-table"), move |_, cx| {
                again.update(cx, |table, cx| table.retry(cx));
            })
        }
        None => waits("Loading"),
    }
}

/// Has its first rows read, as it is drawn, which is as it nears the screen.
pub fn near(table: &Entity<Table>, cx: &mut App) {
    table.update(cx, |table, cx| {
        if table.is_awaited() {
            table.need(0..1, cx);
        }
    });
}

/// How many rows its card has room for before they are there: as many as it had, or as most tables have.
fn rows_of(table: &Table) -> usize {
    table.size().map_or(ROWS, |size| size.rows.min(ROWS))
}

/// How high its card is at least.
pub fn at_least(table: &Table) -> f64 {
    const ROW: f64 = 28.;
    (rows_of(table) + 1) as f64 * ROW
}

/// The room of its first rows until they are there.
fn room(table: &Table) -> El {
    let row = |at: usize| {
        // A letter of no width gives it the height of one line.
        let cell = el("span").child("\u{200b}");
        el("div.tr").class_if(at == 0, "th").child(cell)
    };
    el("div.sheet-table").children((0..rows_of(table)).map(row).collect::<Vec<_>>())
}

/// How wide each column is for what its first rows hold, as far as any chat shows them.
fn widths(rows: &[&Vec<SharedString>], window: &Window, cx: &App) -> Vec<f32> {
    let look = cx.look();
    let size = px(cx.own().text - 1.);
    let wide = |text: &SharedString, head: bool| {
        let line = SharedString::from(text.lines().next().unwrap_or_default().to_owned());
        let weight = FontWeight(if head { 500. } else { 400. });
        let run = TextRun {
            len: line.len(),
            font: gpui_kit::Font {
                features: look.interface.with(&[("tnum", 1)]),
                ..look.interface.font(weight)
            },
            color: look.text,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let texts = window.text_system();
        texts.shape_line(line, size, &[run], None).width().as_f32()
    };
    let columns = rows.iter().map(|row| row.len()).max().unwrap_or(0);
    let mut widths = Vec::new();
    let mut whole = 0.;
    for column in 0..columns {
        let cells = rows.iter().enumerate();
        let cells = cells.filter_map(|(at, row)| Some(wide(row.get(column)?, at == 0)));
        let own = (cells.fold(0., f32::max).ceil() + 2. * PADDING).min(WIDEST);
        whole += own;
        if whole > ALL {
            break;
        }
        widths.push(own);
    }
    widths
}

/// The first rows of the sheet it shows, whose columns share the width there is by what they hold.
fn first_rows(table: &Table, window: &Window, cx: &App) -> El {
    let rows: Vec<_> = (0..ROWS).map_while(|at| table.row(at)).collect();
    let widths = widths(&rows, window, cx);
    let tracks: Vec<String> = widths
        .iter()
        .map(|wide| format!("minmax({wide}px, {wide}fr)"))
        .collect();
    let whole: f32 = widths.iter().sum();
    let shape = format!(
        "grid-template-columns:{};min-width:{whole}px",
        tracks.join(" ")
    );
    let rows = rows.into_iter().enumerate().map(|(at, row)| {
        let cells = (0..widths.len()).map(|column| {
            let text = row.get(column).and_then(|cell| cell.lines().next());
            el("span").child(text.unwrap_or_default().to_owned())
        });
        el("div.tr")
            .class_if(at == 0, "th")
            .style(&shape)
            .children(cells.collect::<Vec<_>>())
    });
    el("div.sheet-table").children(rows.collect::<Vec<_>>())
}

/// How many rows it has below its header, or how many sheets.
fn counted(size: Size) -> String {
    match size.sheets {
        1 => many(size.rows.saturating_sub(1), "row", "rows"),
        count => many(count, "sheet", "sheets"),
    }
}

/// The card of a table in the chat, whose first rows open all of it.
pub fn card(table: &Entity<Table>, open: Act, window: &mut Window, cx: &mut App) -> El {
    near(table, cx);
    let state = table.read(cx);
    let (name, detail) = (state.name().clone(), state.detail());
    let id = state.kept.element("table");
    let says = match state.size() {
        Some(size) => format!("{name}, {}", counted(size)),
        None => name.to_string(),
    };
    // One that was read before is as it was but for its rows, which come in a moment.
    if !state.is_read() && (state.size().is_none() || state.error.is_some()) {
        let place = el("div.sheet-room").child(room(state));
        let place = place.child(waiting(table, cx));
        let small = el("small").child(says);
        return el("div.card-table").key(id).child(place).child(small);
    }
    // Read aloud as it shows: what it is, then its rows.
    let read = (0..ROWS).map_while(|at| Some(state.row(at)?.join(", ")));
    let read: Vec<String> = [format!("Open {says}")].into_iter().chain(read).collect();
    let rows = match state.is_read() {
        true => first_rows(state, window, cx),
        false => room(state),
    };
    let rows = sideways(part(&id, "rows"), rows, window, cx);
    el("button.card-table")
        .key(id)
        .title(detail)
        .says(read.join(". "))
        .child(rows)
        .child(el("small").child(says))
        .press(move |_, window, cx| open(window, cx))
}

/// A whole table, with a tab for each of its sheets: no larger than what is in it over the window, and
/// over all of its room in the panel.
pub fn large(table: &Entity<Table>, stands: Stands, cx: &mut App) -> El {
    near(table, cx);
    let state = table.read(cx);
    let id = state.kept.element("table-page");
    let shown = state.shown().is_some();
    let names = state.sheets.iter().enumerate();
    let names: Vec<_> = names
        .map(|(at, sheet)| (at, sheet.name.clone(), None))
        .collect();
    let sheets = (names.len() > 1).then(|| {
        let table = table.clone();
        let choose = move |at, _: &mut Window, cx: &mut App| {
            table.update(cx, |table, cx| table.select(at, cx));
        };
        tabs("Sheets", &state.sheet, names, choose).class("small")
    });
    let whole = el("div.sheet-all").key(id.clone()).occlude();
    let whole = match stands {
        // As in the design, but where the sheet has more to show than fits that.
        Stands::Over if shown => {
            let look = cx.look();
            let tabs = if sheets.is_some() { 36. } else { 0. };
            let (wide, high) = (wide(state, &look), high(state, &look) + tabs);
            whole.style(format!(
                "width:min(100%, max(980px, {wide}px));height:{high}px"
            ))
        }
        Stands::Over => whole.style("width:min(100%, 980px)"),
        Stands::Beside => whole.style("width:100%;height:100%;border-radius:0"),
    };
    match shown {
        true => whole.children(sheets).put(grid(part(&id, "rows"), table)),
        false => whole.child(waiting(table, cx).style("min-height:154px")),
    }
}
