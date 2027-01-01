//! A table a reply shows, read a page of rows at a time from the computer that keeps it, as its views
//! come to them (`KeptTable` in src/lib/shown-files.svelte.ts).
use super::{
    shelf::{FileId, Kept},
    shown,
};
use crate::{format, model::HasModel};
use gpui_kit::{App, Context, Global, SharedString};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

/// How many rows a page holds, which one read brings.
const PAGE: usize = 200;

/// A sheet's name and size, and the row its first cell stands in as its file numbers them.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sheet {
    pub name: SharedString,
    pub rows: usize,
    pub columns: usize,
    pub first_row: usize,
}

/// Rows of one sheet, with every sheet's name and size (`tablePageSchema`).
#[derive(Deserialize)]
struct Page {
    sheets: Vec<Sheet>,
    /// The longest cell of each column. Computers before them send none.
    #[serde(default)]
    lengths: Vec<u32>,
    rows: Vec<Row>,
}

type Row = Vec<SharedString>;

/// How many of its first rows its card in the chat shows, its header with them.
pub const FIRST: usize = 5;

/// How much there is in a table: its sheets, and the rows and columns of the first of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub sheets: usize,
    pub rows: usize,
    pub columns: usize,
}

/// The sizes of the tables that were read, by which their cards are as high as they were from the first frame on as their
/// reader comes back to the chat. Nothing else of them is kept: a file may have thousands of columns.
#[derive(Default)]
struct Sizes(HashMap<FileId, Size>);

impl Global for Sizes {}

pub struct Table {
    pub kept: Kept,
    pub sheets: Vec<Sheet>,
    /// The sheet its views show.
    pub sheet: usize,
    lengths: HashMap<usize, Arc<Vec<u32>>>,
    /// By the sheet, and which of its pages it is.
    pages: HashMap<(usize, usize), Vec<Row>>,
    asked: HashSet<(usize, usize)>,
    /// How large it was as it was read before.
    was: Option<Size>,
    pub error: Option<SharedString>,
}

impl Table {
    pub fn new(kept: Kept, cx: &App) -> Self {
        let known = cx.try_global::<Sizes>();
        let was = known.and_then(|known| known.0.get(&kept.id).copied());
        Self {
            kept,
            sheets: Vec::new(),
            sheet: 0,
            lengths: HashMap::new(),
            pages: HashMap::new(),
            asked: HashSet::new(),
            was,
            error: None,
        }
    }

    pub fn name(&self) -> &SharedString {
        &self.kept.file.name
    }

    /// What of it changes what its card is.
    pub fn standing(&self) -> u64 {
        let rows = self.size().map_or(0, |size| size.rows + 1);
        rows as u64 * 4 + u64::from(self.is_read()) * 2 + u64::from(self.error.is_some())
    }

    /// How large it is, once it was read at all.
    pub fn size(&self) -> Option<Size> {
        let first = self.sheets.first();
        let is = first.map(|first| Size {
            sheets: self.sheets.len(),
            rows: first.rows,
            columns: first.columns,
        });
        is.or(self.was)
    }

    /// Whether its first rows are here.
    pub fn is_read(&self) -> bool {
        self.pages.contains_key(&(0, 0))
    }

    /// The sheet shown, once its size is known.
    pub fn shown(&self) -> Option<&Sheet> {
        self.sheets.get(self.sheet)
    }

    /// The longest cell of each of its columns, where the computer that keeps it tells.
    pub fn lengths(&self) -> &[u32] {
        self.lengths
            .get(&self.sheet)
            .map_or(&[], |lengths| lengths.as_slice())
    }

    /// A row of the sheet shown, counted from its first, once its page has come.
    pub fn row(&self, at: usize) -> Option<&Row> {
        self.pages.get(&(self.sheet, at / PAGE))?.get(at % PAGE)
    }

    /// Whether its first rows are still to come.
    pub fn is_awaited(&self) -> bool {
        !self.is_read() && self.error.is_none()
    }

    /// Asks for the pages that hold `rows` of the sheet shown, each once.
    pub fn need(&mut self, rows: Range<usize>, cx: &mut Context<Self>) {
        let sheet = self.sheet;
        let last = rows.end.max(rows.start + 1) - 1;
        for page in rows.start / PAGE..=last / PAGE {
            if !self.asked.insert((sheet, page)) {
                continue;
            }
            let arguments = self.kept.arguments(json!({
                "sheet": sheet, "start": page * PAGE, "count": PAGE,
            }));
            let client = cx.model().client.clone();
            let host = self.kept.host(cx);
            let read = client.at::<Page>(&host, "read_tool_output_table", arguments);
            cx.spawn(async move |table, cx| {
                let read = read.await;
                let _ = table.update(cx, |table, cx| {
                    match read {
                        Ok(read) => {
                            table.take(sheet, page, read);
                            if let Some(size) = table.size() {
                                let known = cx.default_global::<Sizes>();
                                known.0.insert(table.kept.id.clone(), size);
                            }
                        }
                        Err(error) => {
                            // Asked again on Retry.
                            table.asked.remove(&(sheet, page));
                            table.error = Some(error.into());
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    fn take(&mut self, sheet: usize, page: usize, read: Page) {
        self.sheets = read.sheets;
        if !read.lengths.is_empty() {
            self.lengths
                .entry(sheet)
                .or_insert_with(|| Arc::new(read.lengths));
        }
        self.pages.insert((sheet, page), read.rows);
        self.error = None;
    }

    pub fn select(&mut self, sheet: usize, cx: &mut Context<Self>) {
        self.sheet = sheet;
        self.need(0..1, cx);
        cx.notify();
    }

    pub fn retry(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        self.need(0..1, cx);
        cx.notify();
    }

    /// What its card and the viewer say of it: its sheets, or its rows and columns.
    pub fn detail(&self) -> SharedString {
        let file = &self.kept.file;
        let size = self.size().map(|size| match size.sheets {
            1 => shown::table_size(size.rows, size.columns),
            count => format!("{} sheets", format::english(count as f64, 0)),
        });
        let format = shown::format_name(&file.media_type).to_owned();
        let parts = [Some(format), size, Some(format::bytes(file.bytes))];
        let parts: Vec<String> = parts.into_iter().flatten().collect();
        parts.join(", ").into()
    }

    /// Reads `rows` whole, however many are not here yet, as text a spreadsheet takes: a tab between
    /// the cells of `columns` and a line for each row.
    pub fn copy(
        &self,
        rows: Range<usize>,
        columns: Range<usize>,
        cx: &Context<Self>,
    ) -> impl Future<Output = Result<String, String>> + 'static + use<> {
        let sheet = self.sheet;
        let pages = rows.start / PAGE..rows.end.max(1).div_ceil(PAGE);
        let client = cx.model().client.clone();
        let host = self.kept.host(cx);
        let read: Vec<_> = pages
            .map(|page| match self.pages.get(&(sheet, page)) {
                Some(rows) => Ok((page, rows.clone())),
                None => Err((
                    page,
                    self.kept.arguments(json!({
                        "sheet": sheet, "start": page * PAGE, "count": PAGE,
                    })),
                )),
            })
            .collect();
        async move {
            let mut text = String::new();
            for page in read {
                let (page, held) = match page {
                    Ok(held) => held,
                    Err((page, arguments)) => {
                        let read = client.at::<Page>(&host, "read_tool_output_table", arguments);
                        (page, read.await?.rows)
                    }
                };
                for (at, row) in held.iter().enumerate() {
                    if !rows.contains(&(page * PAGE + at)) {
                        continue;
                    }
                    if !text.is_empty() {
                        text.push('\n');
                    }
                    write_row(row, columns.clone(), &mut text);
                }
            }
            Ok(text)
        }
    }
}

/// Writes the cells of a row with a tab between them, quoted where one holds what would part it.
fn write_row(row: &[SharedString], columns: Range<usize>, text: &mut String) {
    for column in columns.clone() {
        if column > columns.start {
            text.push('\t');
        }
        let cell = row.get(column).map_or("", |cell| cell.as_ref());
        if cell.contains(['\t', '\n', '\r', '"']) {
            text.push('"');
            text.push_str(&cell.replace('"', "\"\""));
            text.push('"');
        } else {
            text.push_str(cell);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_copied_as_a_spreadsheet_takes_it() {
        let row = ["North", "a \"b\"\tc", "3"].map(SharedString::from);
        let mut text = String::new();
        write_row(&row, 0..4, &mut text);
        assert_eq!(text, "North\t\"a \"\"b\"\"\tc\"\t3\t");
        text.clear();
        write_row(&row, 2..3, &mut text);
        assert_eq!(text, "3");
    }
}
