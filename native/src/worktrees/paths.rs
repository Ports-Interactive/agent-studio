//! A path as a page shows one that may break anywhere (`overflow-wrap: anywhere`): in code's letters,
//! broken after a space or a dash where its line has one, and else where the line ends. The window's
//! own text breaks at every sign, and leaves a drive's letter alone on its line.
use crate::look::HasLook;
use gpui_kit::{App, FontWeight, Pixels, SharedString, TextRun, Window};

/// Whether a line may end after `letter`, before `next`.
fn ends(letter: char, next: Option<&char>) -> bool {
    match letter {
        ' ' => true,
        '-' => next.is_some_and(|next| next.is_alphanumeric()),
        _ => false,
    }
}

/// `path` in lines of `columns` letters.
fn broken(path: &str, columns: usize) -> String {
    let letters: Vec<char> = path.chars().collect();
    let mut out = String::with_capacity(path.len() + 8);
    let (mut from, mut last) = (0, None);
    for at in 0..letters.len() {
        if at - from >= columns.max(1) {
            let cut = last.take().unwrap_or(at);
            out.extend(&letters[from..cut]);
            out.push('\n');
            from = cut;
        }
        if ends(letters[at], letters.get(at + 1)) {
            last = Some(at + 1);
        }
    }
    out.extend(&letters[from..]);
    out
}

/// `path` as it breaks in a box `width` wide, in code's font at `size`.
pub(crate) fn path_in(
    path: &SharedString,
    width: Pixels,
    size: Pixels,
    window: &mut Window,
    cx: &App,
) -> SharedString {
    let look = cx.look();
    // Every letter of a code font is as wide as another.
    let letter = TextRun {
        len: 1,
        font: look.code.font(FontWeight(400.)),
        color: look.text,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = window
        .text_system()
        .shape_line("0".into(), size, &[letter], None);
    if shaped.width <= Pixels::ZERO {
        return path.clone();
    }
    broken(path, (width / shaped.width) as usize).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each as Chromium breaks it, in lines of so many letters.
    #[test]
    fn a_path_breaks_where_a_page_breaks_it() {
        let paths = [
            // Nothing of it may break before the line ends.
            (
                r"C:\Users\someone\worktrees",
                12,
                r"C:\Users\som|eone\worktre|es",
            ),
            (
                "src/lib/components/File.svelte",
                12,
                "src/lib/comp|onents/File.|svelte",
            ),
            // A dash or a space before that may.
            (r"D:\fix-the-parser", 12, r"D:\fix-the-|parser"),
            (r"D:\My Projects\a", 10, r"D:\My |Projects\a"),
            ("src/a-1/b-2x/c", 6, "src/a-|1/b-|2x/c"),
            ("wip/été-long", 8, "wip/été-|long"),
            (
                "agent-studio/compare-0a1b2c3d-1",
                21,
                "agent-studio/compare-|0a1b2c3d-1",
            ),
            // Not before a dash.
            (r"D:\x\1a2b3c4d-1\studio", 13, r"D:\x\1a2b3c4d|-1\studio"),
            ("a--quiet and -x", 4, "a--|quie|t |and |-x"),
            ("short", 12, "short"),
            ("", 12, ""),
        ];
        for (path, columns, breaks) in paths {
            assert_eq!(broken(path, columns).replace('\n', "|"), breaks);
        }
    }
}
