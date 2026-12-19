//! A table's first rows are ordinary GPUI elements. Keep the row numbers
//! stationary and materialize only the columns intersecting the horizontal
//! viewport. The expanded viewer owns paging, sheet choice and resizing.
use super::*;
use regex::Regex;
use std::sync::LazyLock;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sheet {
    rows: usize,
    columns: usize,
    first_row: usize,
    first_column: usize,
}

#[derive(serde::Deserialize)]
struct Page {
    sheets: Vec<Sheet>,
    sheet: usize,
    start: usize,
    rows: Vec<Vec<String>>,
    lengths: Option<Vec<usize>>,
}

fn numeric(text: &str) -> bool {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)^[-+]?(?:[0-9]{1,3}(?:[,.' ][0-9]{3})+|[0-9]+)(?:[.,][0-9]+)?%?$|^[-+]?[0-9]*\.[0-9]+(?:e[-+]?[0-9]+)?$|^[-+]?[0-9]+(?:\.[0-9]+)?e[-+]?[0-9]+$"
    ).unwrap()
    });
    NUMBER.is_match(text.trim())
}

struct Cell {
    text: SharedString,
    number: bool,
}

fn count(n: usize, label: &str) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i != 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(d);
    }
    format!("{out} {label}{}", if n == 1 { "" } else { "s" })
}

pub(super) struct Table {
    pub(super) detail: String,
    total: usize,
    first: usize,
    columns: usize,
    widths: Vec<f64>,
    rows: Vec<Vec<Cell>>,
    offsets: RefCell<(f32, Vec<f64>)>,
}

impl Table {
    pub(super) fn read(record: Value) -> Result<Self, String> {
        const INVALID: &str = "This table could not be read.";
        let page: Page = serde_json::from_value(record).map_err(|_| INVALID)?;
        let sheet = page.sheets.first().ok_or(INVALID)?;
        if page.sheet != 0
            || page.start != 0
            || sheet.first_row == 0
            || sheet.first_column == 0
            || sheet.first_row.checked_add(sheet.rows).is_none()
            || sheet.first_column.checked_add(sheet.columns).is_none()
            || page.rows.len() > sheet.rows
            || (sheet.rows > 0 && page.rows.is_empty())
            || page.rows.iter().any(|r| r.len() > sheet.columns)
        {
            return Err(INVALID.into());
        }
        let mut lengths = page.lengths.unwrap_or_else(|| {
            let mut lengths = Vec::<usize>::new();
            // The reference grid samples the first 64 rows for older hosts.
            for row in page.rows.iter().take(64) {
                if row.len() > lengths.len() {
                    lengths.resize(row.len(), 0);
                }
                for (length, cell) in lengths.iter_mut().zip(row) {
                    *length = (*length).max(cell.encode_utf16().count());
                }
            }
            lengths
        });
        lengths.truncate(sheet.columns);
        let widths = lengths
            .into_iter()
            .map(|len| (len.min(48) as f64 * 7.4 + 22.).clamp(56., 360.))
            .collect();
        let detail = if page.sheets.len() > 1 {
            count(page.sheets.len(), "sheet")
        } else {
            format!(
                "{} × {}",
                count(sheet.rows, "row"),
                count(sheet.columns, "column")
            )
        };
        // The header and eight sample rows match TableGrid in preview mode.
        let rows = page
            .rows
            .into_iter()
            .take(9)
            .map(|row| {
                row.into_iter()
                    .map(|text| Cell {
                        number: numeric(&text),
                        text: text.into(),
                    })
                    .collect()
            })
            .collect();
        Ok(Self {
            detail,
            total: sheet.rows,
            first: sheet.first_row,
            columns: sheet.columns,
            widths,
            rows,
            offsets: RefCell::default(),
        })
    }

    fn columns(&self, left: f32, viewport: f32, scale: f32) -> (f32, usize, Vec<f32>, f32) {
        let mut cache = self.offsets.borrow_mut();
        if cache.0 != scale {
            cache.0 = scale;
            let mut x = 0.;
            cache.1.clear();
            for width in &self.widths {
                x += (width * scale as f64).round();
                cache.1.push(x);
            }
        }
        let ends = &cache.1;
        let measured = ends.last().copied().unwrap_or_default();
        let blank = (56. * scale as f64).round().max(1.);
        let max = measured + blank * self.columns.saturating_sub(ends.len()) as f64;
        let left = f64::from(left.max(0.)).min(max);
        let start = if left >= measured {
            ends.len()
                .saturating_add(((left - measured) / blank).floor() as usize)
                .min(self.columns)
        } else {
            ends.partition_point(|x| *x <= left)
        };
        let mut x = if start == 0 {
            0.
        } else {
            ends.get(start - 1)
                .copied()
                .unwrap_or_else(|| measured + blank * start.saturating_sub(ends.len()) as f64)
        };
        let padding = x;
        let mut widths = Vec::new();
        for i in start..self.columns {
            if x >= left + viewport as f64 {
                break;
            }
            let to = ends.get(i).copied().unwrap_or(x + blank);
            widths.push((to - x) as f32);
            x = to;
        }
        (padding as f32, start, widths, max as f32)
    }

    pub(super) fn draw(&self, id: &str, scroll: &ScrollHandle) -> Div {
        let p = palette();
        let scale = f32::from(ui_px(1.));
        let height = control_px(26.);
        let gutter = zoom_px(36.)
            .max(ui_px((self.first + self.total).to_string().len() as f32 * 7.5) + zoom_px(18.));
        let (left, start, widths, all) = self.columns(
            -f32::from(scroll.offset().x),
            match f32::from(scroll.bounds().size.width) {
                0. => chat_width(1200.),
                actual => actual,
            },
            scale,
        );
        let mut numbers = col().w(gutter).flex_none().bg(rgb(p.layer));
        let mut data = col().w(px(all)).min_w_full().flex_none();
        for (n, columns) in self.rows.iter().enumerate() {
            let header = n == 0;
            numbers = numbers.child(
                row()
                    .w_full()
                    .h(height)
                    .px(zoom_px(8.))
                    .justify_end()
                    .border_b_1()
                    .border_r_1()
                    .border_color(rgb(p.line))
                    .child(label((self.first + n).to_string(), 10., p.muted)),
            );
            let mut line = row()
                .w_full()
                .h(height)
                .flex_none()
                .pl(px(left))
                .when(header, |d| d.bg(rgb(p.layer)));
            for (col, &width) in widths.iter().enumerate() {
                let cell = columns.get(start + col);
                let text = cell.map(|v| v.text.clone()).unwrap_or_default();
                let value = if header {
                    title(text, 11., p.txt)
                } else {
                    label(text, 11., p.txt)
                };
                line = line.child(
                    row()
                        .w(px(width))
                        .h_full()
                        .px(zoom_px(8.))
                        .flex_none()
                        .border_r_1()
                        .border_b_1()
                        .border_color(rgb(p.line))
                        .when(!header && cell.is_some_and(|v| v.number), |d| {
                            d.justify_end()
                        })
                        .child(value.min_w_0().truncate()),
                );
            }
            data = data.child(line);
        }
        row()
            .w_full()
            .min_w_0()
            .min_h(zoom_px(60.))
            .items_start()
            .overflow_hidden()
            .child(numbers)
            .child(
                div()
                    .id(format!("grid-{id}"))
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .overflow_x_scroll()
                    .overflow_y_hidden()
                    .track_scroll(scroll)
                    .child(data)
                    .children(crate::controls::pan::horizontal(scroll)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Table, count, numeric};
    use serde_json::json;
    #[test]
    fn values_and_labels_follow_the_spreadsheet_rules() {
        for n in ["12,345.67%", "-0,123", "+1.2e6", " 4 123 ", ".7", "3'000"] {
            assert!(numeric(n), "{n}");
        }
        for n in ["12 13", "3,4,5", ".", "001A", "$$", "—"] {
            assert!(!numeric(n), "{n}");
        }
        assert_eq!(count(100001, "row"), "100,001 rows");
        assert_eq!(count(1, "sheet"), "1 sheet");
    }
    #[test]
    fn widths_use_host_lengths_and_older_hosts_fall_back_to_utf16_cells() {
        let mut data = json!({"sheet":0,"sheets":[{"firstRow":2,"firstColumn":3,"rows":1,"columns":3}],"rows":[["abcde","🚀🚀🚀","x"]],"start":0});
        let sheet = Table::read(data.clone()).unwrap();
        assert_eq!(
            sheet.columns(0., 200., 1.),
            (0., 0, vec![59., 66., 56.], 181.)
        );
        data["lengths"] = json!([0, 10, 240]);
        let sheet = Table::read(data.clone()).unwrap();
        assert_eq!(sheet.columns(56., 80., 1.), (56., 1, vec![96.], 512.));
        assert_eq!(sheet.columns(304., 60., 2.), (304., 2, vec![720.], 1024.));
        data["start"] = json!(2);
        assert!(Table::read(data).is_err());
    }
    #[test]
    fn a_wide_sheet_keeps_all_columns_without_allocating_for_absent_cells() {
        let sheet=Table::read(json!({"sheet":0,"sheets":[{"firstRow":1,"firstColumn":1,"rows":1000000,"columns":800000}],"rows":[["a"]],"start":0})).unwrap();
        assert_eq!(
            sheet.columns(560000., 100., 1.),
            (560000., 10000, vec![56., 56.], 44800000.)
        );
    }
}
