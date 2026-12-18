//! Agent Studio patch. Recover the contiguous edit in the browser's IME mirror.
//! Derived from the input listener in gpui_platform_web 0.3.0 (Apache-2.0).

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Replacement<'a> {
    pub(crate) inserted_text: &'a str,
    pub(crate) removed_before_selection: usize,
    pub(crate) removed_after_selection: usize,
}

/// The handler always replaces the entire document selection. Common text
/// *inside* that selection must stay in the replacement. Trim only matching
/// context outside it. Count DOM offsets in UTF-16, but never split a scalar.
pub(crate) fn between<'a>(
    old: &str,
    new: &'a str,
    selection: (u32, u32),
    post_edit_caret: Option<u32>,
) -> Replacement<'a> {
    let old_len = old.encode_utf16().count();
    let start = (selection.0 as usize).min(old_len);
    let end = (selection.1 as usize).clamp(start, old_len);

    // Resolve repeated text by anchoring the unchanged suffix after the
    // post-edit caret. Fall back to the longest match if the anchor fails.
    let anchor =
        post_edit_caret.and_then(|pos| new.encode_utf16().count().checked_sub(pos as usize));
    let mut suffix_units = 0;
    let mut suffix_start = new.len();
    for (a, b) in old.chars().rev().zip(new.chars().rev()) {
        if Some(suffix_units) == anchor || a != b || suffix_units + a.len_utf16() > old_len - end {
            break;
        }
        suffix_units += a.len_utf16();
        suffix_start -= a.len_utf8();
    }

    let mut prefix_units = 0;
    let mut prefix_end = 0;
    for (a, b) in old.chars().zip(new[..suffix_start].chars()) {
        if a != b || prefix_units + a.len_utf16() > start {
            break;
        }
        prefix_units += a.len_utf16();
        prefix_end += a.len_utf8();
    }

    Replacement {
        inserted_text: &new[prefix_end..suffix_start],
        removed_before_selection: start - prefix_units,
        removed_after_selection: old_len - end - suffix_units,
    }
}
