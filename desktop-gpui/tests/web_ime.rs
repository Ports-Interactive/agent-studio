//! Run the same pure edit decoder as the web input listener on the host.
#[path = "../vendor/gpui_platform_web/src/ime_edit.rs"]
mod ime_edit;

use ime_edit::{Replacement, between};

#[test]
fn selecting_all_then_pasting_another_theme_includes_the_shared_prefix() {
    let old = r#"{"not":"a theme"}"#;
    let new = r##"{"name":"Night Drive","colors":{"background":"#181e31"}}"##;
    let selection = (0, old.len() as u32);
    assert_eq!(
        between(old, new, selection, Some(new.len() as u32)),
        Replacement {
            inserted_text: new,
            removed_before_selection: 0,
            removed_after_selection: 0,
        }
    );
}

#[test]
fn repeated_text_is_anchored_at_the_caret_and_surrogates_are_never_split() {
    assert_eq!(
        between("pact", "pactor pact", (0, 0), Some(7)).inserted_text,
        "pactor "
    );
    assert_eq!(
        between("🙂🙂", "🙂😊", (4, 4), Some(4)),
        Replacement {
            inserted_text: "😊",
            removed_before_selection: 2,
            removed_after_selection: 0,
        }
    );
    assert_eq!(
        between("x🙂", "x\u{1fa42}", (1, 1), None),
        Replacement {
            inserted_text: "\u{1fa42}",
            removed_before_selection: 0,
            removed_after_selection: 2,
        }
    );
}

#[test]
fn replacement_round_trips_every_valid_selection_with_or_without_a_caret_anchor() {
    let corpus = [
        "",
        "aa",
        "ab",
        "aba",
        "á",
        "á",
        "🙂",
        "😊",
        "👨‍💻",
        "世界",
        "a\n💡a",
    ];
    for old in corpus {
        for start in 0..=old.chars().count() {
            for end in start..=old.chars().count() {
                let prefix = old.chars().take(start).collect::<String>();
                let suffix = old.chars().skip(end).collect::<String>();
                let begin = prefix.encode_utf16().count();
                let end = old.encode_utf16().count() - suffix.encode_utf16().count();
                let selection = (begin as u32, end as u32);
                for inserted in corpus {
                    let new = format!("{prefix}{inserted}{suffix}");
                    let post = begin + inserted.encode_utf16().count();
                    for caret in [Some(post as u32), None] {
                        let edit = between(old, &new, selection, caret);
                        let mut units = old.encode_utf16().collect::<Vec<_>>();
                        units.splice(
                            begin - edit.removed_before_selection
                                ..end + edit.removed_after_selection,
                            edit.inserted_text.encode_utf16(),
                        );
                        assert_eq!(String::from_utf16(&units).unwrap(), new);
                        assert_eq!(edit.inserted_text, inserted);
                    }
                }
            }
        }
    }
}
