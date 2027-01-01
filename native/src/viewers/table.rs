//! A table a reply shows, read a page of rows at a time from the computer that keeps it, as its views
//! come to them (`KeptTable` in src/lib/shown-files.svelte.ts).
use super::{
    shelf::{FileId, Kept},
    shown,
};
use crate::{client::Host, format, model::HasModel};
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

/// What the card of each table shows, as it was read last. Its file stays as it was sent, so the card is there whole from
/// the first frame on as its reader comes back to the chat, and as high as it was.
#[derive(Default)]
struct Begins(HashMap<FileId, (Vec<Sheet>, Vec<Row>)>);

impl Global for Begins {}

pub struct Table {
    pub kept: Kept,
    pub sheets: Vec<Sheet>,
    /// The sheet its views show.
    pub sheet: usize,
    lengths: HashMap<usize, Arc<Vec<u32>>>,
    /// By the sheet, and which of its pages it is.
    pages: HashMap<(usize, usize), Vec<Row>>,
    asked: HashSet<(usize, usize)>,
    /// The first rows of its first sheet, until its page comes.
    begins: Vec<Row>,
    pub error: Option<SharedString>,
}

impl Table {
    pub fn new(kept: Kept, cx: &App) -> Self {
        let known = cx.try_global::<Begins>();
        let known = known.and_then(|known| known.0.get(&kept.id));
        let (sheets, begins) = known.cloned().unwrap_or_default();
        Self {
            kept,
            sheets,
            sheet: 0,
            lengths: HashMap::new(),
            pages: HashMap::new(),
            asked: HashSet::new(),
            begins,
            error: None,
        }
    }

    pub fn name(&self) -> &SharedString {
        &self.kept.file.name
    }

    /// What of it changes how high its card is.
    pub fn standing(&self) -> u64 {
        let rows = self.shown().map_or(0, |sheet| sheet.rows + 1);
        rows as u64 * 2 + u64::from(self.error.is_some())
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
        match self.pages.get(&(self.sheet, at / PAGE)) {
            Some(page) => page.get(at % PAGE),
            None => self.begins.get(at).filter(|_| self.sheet == 0),
        }
    }

    /// Whether how high its card is is not known yet, and will be in a moment.
    pub fn is_awaited(&self, cx: &App) -> bool {
        self.shown().is_none() && self.error.is_none() && self.kept.host(cx) == Host::Here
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
                            if (sheet, page) == (0, 0) {
                                let begins =
                                    (0..FIRST).map_while(|at| table.pages[&(0, 0)].get(at));
                                let begins = (table.sheets.clone(), begins.cloned().collect());
                                let known = cx.default_global::<Begins>();
                                known.0.insert(table.kept.id.clone(), begins);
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
        let size = match (self.sheets.len(), self.shown()) {
            (0, _) | (_, None) => None,
            (1, Some(sheet)) => Some(shown::table_size(sheet.rows, sheet.columns)),
            (count, _) => Some(format!("{} sheets", format::english(count as f64, 0))),
        };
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
