//! How a table a reply shows is laid out in its grid (src/lib/tables.ts): which rows and columns are
//! in view, and how wide each column is. Only those in view are drawn, so a sheet of any size scrolls
//! at once.
use std::ops::Range;

/// Whether a cell reads as a number, which a table aligns to the right: thousands grouped by a comma,
/// a point, a space or an apostrophe and a decimal point or comma, as spreadsheets write numbers in
/// either convention, or a number in scientific form.
pub fn numeric(cell: &str) -> bool {
    let cell = cell.trim();
    let body = cell.strip_prefix(['-', '+']).unwrap_or(cell);
    grouped(body) || scientific(body)
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// `1,234,567.89` or `1234`, with a percent sign or without.
fn grouped(body: &str) -> bool {
    let body = body.strip_suffix('%').unwrap_or(body);
    let whole = |text: &str| {
        let mut groups = text.split([',', '.', '\'', ' ']);
        let first = groups.next().unwrap_or_default();
        let mut rest = groups.peekable();
        if rest.peek().is_none() {
            return digits(first);
        }
        digits(first) && first.len() <= 3 && rest.all(|group| digits(group) && group.len() == 3)
    };
    whole(body)
        || body
            .rsplit_once([',', '.'])
            .is_some_and(|(left, right)| digits(right) && whole(left))
}

/// `6.02e23`, `.5` or `1e5`.
fn scientific(body: &str) -> bool {
    let (number, exponent) = match body.split_once(['e', 'E']) {
        Some((number, exponent)) => (number, Some(exponent)),
        None => (body, None),
    };
    let raised = exponent
        .is_none_or(|exponent| digits(exponent.strip_prefix(['-', '+']).unwrap_or(exponent)));
    let has_point = number
        .split_once('.')
        .is_some_and(|(left, right)| (left.is_empty() || digits(left)) && digits(right));
    raised && (has_point || (exponent.is_some() && digits(number)))
}

/// How wide each column is, from its longest cell, in characters: `lengths` as the computer keeping
/// the table reports them, so a long value further down is never cut, or else what its first rows
/// hold. `scale` is how much larger than usual its text is.
pub fn column_widths(
    rows: &[Vec<String>],
    columns: usize,
    lengths: &[u32],
    scale: f32,
) -> Vec<f32> {
    let mut longest = vec![0u32; columns];
    if lengths.is_empty() {
        for row in rows {
            for (cell, longest) in row.iter().zip(&mut longest) {
                *longest = (*longest).max(cell.encode_utf16().count() as u32);
            }
        }
    } else {
        for (length, longest) in lengths.iter().zip(&mut longest) {
            *longest = *length;
        }
    }
    longest
        .into_iter()
        .map(|length| {
            let wide = length.min(48) as f32 * 7.4 * scale + 22.;
            wide.max(56. * scale).min(360. * scale).round()
        })
        .collect()
}

/// The rows of a sheet's body in view, below its header row: `first` and `last` count from the first
/// row below the header, and `top` is how far that one lies below the header, less than none once
/// part of it has scrolled past.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rows {
    pub first: usize,
    pub last: usize,
    pub top: f64,
}

/// The rows a view `viewport` high shows once `past` of them scrolled past it, each `row` high.
/// 1.x maps the scroll of a very tall sheet onto its rows, since a browser's element can only get so
/// tall; here every row has its own place.
pub fn rows_in_view(past: f64, viewport: f64, row: f64, rows: usize) -> Rows {
    if rows == 0 {
        return Rows::default();
    }
    let first = ((past / row).floor().max(0.) as usize).min(rows - 1);
    let last = ((past + viewport.max(0.)) / row).ceil() as usize;
    Rows {
        first,
        last: last.clamp(first + 1, rows),
        top: first as f64 * row - past,
    }
}

/// The columns in view, whose span meets the view: `offsets` is where each starts after the row
/// numbers, and after the last one where they end.
pub fn columns_in_view(past: f64, viewport: f64, gutter: f64, offsets: &[f64]) -> Range<usize> {
    let Some((_, ends)) = offsets.split_first() else {
        return 0..0;
    };
    // Found by halving: a sheet may have many thousands.
    let first = ends.partition_point(|end| gutter + end < past);
    let edge = past + viewport.max(1.);
    let last = offsets[..ends.len()].partition_point(|start| gutter + start <= edge);
    first..last.max(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_that_read_as_numbers_are_aligned_as_ones() {
        for cell in [
            "42",
            "-3.5",
            "1,234,567.89",
            "1.234.567,89",
            "137,50",
            "1 234,5",
            "12%",
            ".5",
            "6.02e23",
            " 7 ",
            "+1e5",
            "1234.5678",
        ] {
            assert!(numeric(cell), "{cell}");
        }
        for cell in [
            "",
            "North",
            "2026-10-21",
            "1.2.3",
            "12 kg",
            "e5",
            "1,23,4",
            "%",
            "-",
            "1e",
            ".",
        ] {
            assert!(!numeric(cell), "{cell}");
        }
    }

    #[test]
    fn columns_are_as_wide_as_what_their_first_rows_hold_within_bounds() {
        let row = |cells: [&str; 3]| cells.map(str::to_owned).to_vec();
        let rows = [
            row(["Region", "Sales", ""]),
            row([
                "North",
                "1234.5",
                "A long note about the quarter that keeps going past any column",
            ]),
        ];
        let widths = column_widths(&rows, 4, &[], 1.);
        assert!(widths[0] > 56. && widths[1] > 56.);
        // A long text stops at the widest column, and an empty column keeps the narrowest.
        assert_eq!(widths[2..], [360., 56.]);
        // The longest cells the table's computer reports count for rows still to come.
        let widths = column_widths(&[row(["a", "b", ""])], 2, &[3, 30], 1.);
        assert_eq!(widths, [56., (30f32 * 7.4 + 22.).round()]);
    }

    #[test]
    fn only_the_rows_in_view_are_drawn_however_many_there_are() {
        let row = 28.;
        let top = rows_in_view(0., 280., row, 1000);
        assert_eq!((top.first..top.last, top.top), (0..10, 0.));
        let scrolled = rows_in_view(2_810., 280., row, 1000);
        assert_eq!(
            (scrolled.first..scrolled.last, scrolled.top),
            (100..111, -10.)
        );
        // The last rows stop at the sheet's end.
        let last = rows_in_view(27_720., 280., row, 1000);
        assert_eq!(last.first..last.last, 990..1000);
        assert_eq!(rows_in_view(0., 280., row, 0), Rows::default());
        // Ten million rows have a place each.
        let rows = 10_000_000;
        let end = rows_in_view(rows as f64 * row - 280., 280., row, rows);
        assert_eq!((end.first..end.last, end.top), (rows - 10..rows, 0.));
    }

    #[test]
    fn the_columns_in_view_are_found_among_many_thousands() {
        let offsets: Vec<f64> = (0..=10_000).map(|at| f64::from(at) * 100.).collect();
        assert_eq!(columns_in_view(0., 250., 40., &offsets), 0..3);
        assert_eq!(columns_in_view(500_000., 250., 40., &offsets), 4999..5003);
        assert_eq!(columns_in_view(999_900., 250., 40., &offsets).end, 10_000);
        assert_eq!(columns_in_view(0., 250., 40., &[0.]), 0..0);
        assert_eq!(columns_in_view(0., 250., 40., &[]), 0..0);
    }
}
