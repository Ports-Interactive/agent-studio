//! What gives letters their shapes: the window's text system, asked for whole lines of text and for
//! which font has what.
use gpui_kit::{App, AppContext as _, Font, LineLayout, TextRun, WindowTextSystem, font, px};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    sync::{Arc, OnceLock},
};

/// What gives letters their shapes and places: the window's text system, or a test's.
pub trait Shaper {
    /// `text` in one line, each run of it so many bytes in a font.
    fn shape(&self, text: &str, size: f32, runs: &[(usize, Font)]) -> Arc<LineLayout>;

    /// Whether the font `family`, which is there, has `c`.
    fn has(&self, family: &str, c: char) -> bool;

    /// Whether the computer has the font `family`.
    fn is_there(&self, family: &str) -> bool;
}

thread_local! {
    /// What the fonts asked for so far have, by their names.
    static KNOWN: RefCell<HashMap<String, HashMap<char, bool>>> = RefCell::default();
}

/// The names of the computer's fonts.
static FAMILIES: OnceLock<HashSet<String>> = OnceLock::new();

/// Finds the names of the fonts while no text waits for them yet.
pub fn prepare(cx: &App) {
    let system = cx.text_system().clone();
    let find = async move {
        FAMILIES.get_or_init(|| system.all_font_names().into_iter().collect());
    };
    cx.background_spawn(find).detach();
}

impl Shaper for WindowTextSystem {
    fn shape(&self, text: &str, size: f32, runs: &[(usize, Font)]) -> Arc<LineLayout> {
        let runs = runs.iter().map(|(len, font)| TextRun {
            len: *len,
            font: font.clone(),
            ..TextRun::default()
        });
        self.layout_line(text, px(size), &runs.collect::<Vec<_>>(), None)
    }

    fn has(&self, family: &str, c: char) -> bool {
        let known = KNOWN.with_borrow(|known| known.get(family)?.get(&c).copied());
        known.unwrap_or_else(|| {
            // What it lacks comes from another font than its own letters.
            let text = format!("a{c}");
            let line = self.shape(&text, 16., &[(text.len(), font(family.to_owned()))]);
            let first = line.runs.first().map(|run| run.font_id);
            let has = line.runs.iter().all(|run| Some(run.font_id) == first);
            KNOWN.with_borrow_mut(|known| {
                known.entry(family.to_owned()).or_default().insert(c, has);
            });
            has
        })
    }

    fn is_there(&self, family: &str) -> bool {
        let families = FAMILIES.get_or_init(|| self.all_font_names().into_iter().collect());
        families.contains(family)
    }
}
