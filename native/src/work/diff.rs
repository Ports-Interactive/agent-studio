//! What changed in a file, line by line (DiffTable.svelte): its hunks with the numbers their lines
//! had and have, as computed or shown by a call that edited it.
use super::{changes::diff_lines, result::letter_width};
use crate::{
    look::{HasLook, Tokens},
    model::Hunk,
    text::Said,
    ui::{Line, Lines, Numbers, Set, code_leading, code_lines, longest, scroll_box},
};
use gpui_kit::{
    AnyElement, App, FontWeight, Hsla, IntoElement, ParentElement, Role, SharedString, Styled,
    Window, prelude::*, px,
};
use std::rc::Rc;

/// How high a diff stands before it scrolls.
const HIGHEST: f32 = 420.;

/// The lines of a file's changes.
#[derive(Debug, Default)]
pub struct Diff {
    /// Each after its sign, with its numbers. A hunk's heading has none.
    rows: Vec<(SharedString, [Option<u64>; 2])>,
    heads: Vec<usize>,
    longest: Vec<usize>,
    /// The highest number among them.
    highest: u64,
}

impl Diff {
    /// The text of its lines.
    pub fn said(&self) -> Said {
        Said::Runs(self.rows.iter().map(|(text, _)| text.clone()).collect())
    }

    /// The changes `hunks` tell of. A file that is new has one, which needs no heading.
    pub fn new(hunks: &[Hunk], added: bool) -> Self {
        let mut diff = Self::default();
        for hunk in hunks {
            if !added {
                let heading = format!(
                    "@@ −{},{} +{},{} @@",
                    hunk.old_start, hunk.old_lines, hunk.new_start, hunk.new_lines
                );
                diff.heads.push(diff.rows.len());
                diff.rows.push((heading.into(), [None, None]));
            }
            for line in diff_lines(hunk) {
                let highest = line.old.max(line.new).unwrap_or(0);
                diff.highest = diff.highest.max(highest);
                diff.rows.push((line.text, [line.old, line.new]));
            }
        }
        diff.longest = longest(diff.rows.iter().map(|(text, _)| text.len()));
        diff
    }
}

/// A diff in the colors of the look.
struct Colored {
    diff: Rc<Diff>,
    head: [Hsla; 2],
    added: [Hsla; 2],
    removed: [Hsla; 2],
}

impl Colored {
    fn new(diff: &Rc<Diff>, look: &Tokens) -> Self {
        Self {
            diff: diff.clone(),
            head: [look.diff_hunk_bg, look.diff_hunk_text],
            added: [look.diff_add_bg, look.diff_add_text],
            removed: [look.diff_remove_bg, look.diff_remove_text],
        }
    }
}

impl Lines for Colored {
    fn identity(&self) -> *const () {
        Rc::as_ptr(&self.diff).cast()
    }

    fn count(&self) -> usize {
        self.diff.rows.len()
    }

    fn line(&self, at: usize) -> Line<'_> {
        let (text, numbers) = &self.diff.rows[at];
        let heads = self.diff.heads.binary_search(&at).is_ok();
        let colors = match text.as_bytes().first() {
            _ if heads => Some(self.head),
            Some(b'+') => Some(self.added),
            Some(b'-') => Some(self.removed),
            _ => None,
        };
        Line {
            text,
            color: colors.map(|[_, color]| color),
            ground: colors.map(|[ground, _]| ground),
            numbers: *numbers,
            heads,
            ..Line::default()
        }
    }

    fn longest(&self) -> &[usize] {
        &self.diff.longest
    }

    fn heads(&self) -> &[usize] {
        &self.diff.heads
    }
}

/// The `diff` of the file at `path` in a box that scrolls, named `id`, with a line above it where it is
/// `under` something.
pub fn table(
    id: SharedString,
    path: &str,
    diff: &Rc<Diff>,
    under: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let size = look.code_px(11.5);
    let mut set = Set {
        font: look.code.font(FontWeight(400.)),
        size,
        leading: code_leading(size, 1.7, look.scale),
        color: look.code_text,
        faint: look.text_faint,
        selection: look.selection,
        along: px(0.),
        left: px(8.),
        right: px(8.),
        numbers: Vec::new(),
        stays: None,
        head: [px(3.), px(10.)],
        // A page's own, where nothing says otherwise.
        tabs: 8,
    };
    let figures = letter_width(&set, window) * diff.highest.to_string().len() as f32;
    let column = Numbers {
        width: look.code_px(36.).max(figures + px(16.)),
        after: px(8.),
    };
    set.numbers = vec![column; 2];
    let lines: Rc<dyn Lines> = Rc::new(Colored::new(diff, &look));
    // Its lines are put together only for whoever has them read.
    let says = match window.is_a11y_active() {
        true => {
            let lines: Vec<&str> = diff.rows.iter().map(|(line, _)| line.as_ref()).collect();
            Some(lines.join("\n").into())
        }
        false => None,
    };
    scroll_box(id)
        .both_ways()
        .stop(Role::Region, format!("Diff for {path}"), says)
        .max_h(px(HIGHEST))
        .when(under, |this| this.border_t_1().border_color(look.border))
        .bg(look.code_bg)
        .child(code_lines("lines", lines, set))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hunks_have_headings_unless_the_file_is_new() {
        let hunk = |old, new, lines: &[&str]| Hunk {
            old_start: old,
            old_lines: 2,
            new_start: new,
            new_lines: 2,
            lines: lines.iter().map(|line| (*line).to_owned().into()).collect(),
        };
        let hunks = [
            hunk(1, 1, &[" a", "-b", "+c"]),
            hunk(120, 121, &[" d", "+e"]),
        ];
        let diff = Diff::new(&hunks, false);
        assert_eq!(diff.heads, [0, 4]);
        assert_eq!(diff.rows[0].0, "@@ −1,2 +1,2 @@");
        let numbers: Vec<_> = diff.rows[1..4]
            .iter()
            .map(|(_, numbers)| *numbers)
            .collect();
        assert_eq!(
            numbers,
            [[Some(1), Some(1)], [Some(2), None], [None, Some(2)]]
        );
        assert_eq!(diff.highest, 122);
        let new = Diff::new(&[hunk(0, 1, &["+a", "+b"])], true);
        assert!(new.heads.is_empty());
        assert_eq!(new.rows.len(), 2);
    }
}
