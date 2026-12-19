//! Give sandboxed visualizations and screens their selected families.
//! The small declarations are suitable for change detection. Embed files
//! only for a new page or a changed look, never for every placement.

use super::{FAMILIES, Family};
use crate::appearance::{MONO, SANS, chat_font, code_font, interface_font};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{cell::RefCell, collections::BTreeMap, fmt::Write as _};

thread_local! {
    // Only the finite set of bundled families can enter either map.
    static RULES: RefCell<BTreeMap<&'static str, String>> = const { RefCell::new(BTreeMap::new()) };
    #[cfg(target_family = "wasm")]
    static PENDING: RefCell<BTreeMap<&'static str, Vec<wasm_bindgen::JsValue>>> =
        const { RefCell::new(BTreeMap::new()) };
}

#[cfg(target_family = "wasm")]
pub(super) fn remember(family: &'static Family, files: Vec<wasm_bindgen::JsValue>) {
    // Reuse the typed arrays fetched for GPUI. They are dropped as soon as
    // the first surface requests the family's CSS. No second network load.
    if !RULES.with_borrow(|cache| cache.contains_key(family.key)) {
        PENDING.with_borrow_mut(|cache| cache.insert(family.key, files));
    }
}

fn bundled(name: &str) -> Option<&'static Family> {
    FAMILIES.iter().find(|family| family.internal == name)
}

fn quote(name: &str) -> String {
    // A local family can contain quotes, control characters or </style>.
    let mut quoted = String::from("\"");
    for c in name.chars() {
        if c.is_control() || matches!(c, '"' | '\\' | '<' | '>') {
            write!(&mut quoted, "\\{:x} ", c as u32).unwrap();
        } else {
            quoted.push(c);
        }
    }
    quoted.push('"');
    quoted
}

fn stack(name: &str, code: bool) -> String {
    #[cfg(any(target_family = "wasm", test))]
    if let Some(face) = super::browser::CssFace::parse(name) {
        return face.stack();
    }
    let fallback = if code {
        "\"Geist Mono Variable\",monospace"
    } else {
        "\"Geist Variable\",system-ui,sans-serif"
    };
    match name {
        SANS if !code => fallback.into(),
        MONO if code => fallback.into(),
        ".SystemUIFont" => "system-ui,sans-serif".into(),
        _ => {
            let label = bundled(name).map_or(name, |family| family.key);
            format!("{},{fallback}", quote(label))
        }
    }
}

fn declarations(text: &str, code: &str) -> String {
    format!(
        "body{{font-family:{}}}code,pre,kbd,samp{{font-family:{}}}",
        stack(text, false),
        stack(code, true),
    )
}

/// Visuals inherit the chat face, screens the interface face. The defaults
/// already exist in the trusted viewer and in its nested pages.
pub(crate) fn frame_font_rules(visual: bool) -> String {
    let text = if visual {
        chat_font()
    } else {
        interface_font()
    };
    declarations(&text, &code_font())
}

fn face_rule(css: &mut String, family: &'static Family, file: &str, bytes: &[u8]) {
    let weight = match family.key {
        "Atkinson Hyperlegible Next Variable" => "200 800",
        "Source Serif 4 Variable" => "200 900",
        "JetBrains Mono Variable" => "100 800",
        "Fira Code Variable" => "300 700",
        "OpenDyslexic" if file.contains("-bold") => "700",
        "OpenDyslexic" => "400",
        _ => "100 900",
    };
    let style = if file.contains("-italic") {
        "italic"
    } else {
        "normal"
    };
    let (mime, format) = if file.ends_with(".otf") {
        ("otf", "opentype")
    } else {
        ("ttf", "truetype")
    };
    write!(
        css,
        "@font-face{{font-family:{};font-weight:{weight};font-style:{style};font-display:swap;src:url(\"data:font/{mime};base64,",
        quote(family.key),
    ).unwrap();
    STANDARD.encode_string(bytes, css);
    write!(css, "\") format(\"{format}\")}}").unwrap();
}

fn append(css: &mut String, family: &'static Family) {
    RULES.with_borrow_mut(|cache| {
        let item = match cache.entry(family.key) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                #[cfg(target_family = "wasm")]
                let Some(files) = PENDING.with_borrow_mut(|known| known.remove(family.key)) else {
                    return;
                };
                let mut value = String::new();
                for (i, file) in family.names.iter().enumerate() {
                    #[cfg(target_family = "wasm")]
                    let owned = super::font_bytes(&files[i]);
                    #[cfg(target_family = "wasm")]
                    let bytes = owned.as_slice();
                    #[cfg(not(target_family = "wasm"))]
                    let bytes = family.files[i];
                    face_rule(&mut value, family, file, bytes);
                }
                entry.insert(value)
            }
        };
        css.push_str(item);
    });
}

fn embed(text: &str, code: &str, css: &mut String) {
    if let Some(family) = bundled(text) {
        append(css, family);
    }
    if code != text
        && let Some(family) = bundled(code)
    {
        append(css, family);
    }
}

/// Append to a transient copy of the rules before sending the changed look
/// to a frame. A device-installed font contributes its name alone.
pub(crate) fn append_frame_fonts(visual: bool, rules: &mut String) {
    let text = if visual {
        chat_font()
    } else {
        interface_font()
    };
    embed(&text, &code_font(), rules);
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    #[test]
    fn bundled_families_reuse_the_exact_selected_faces_and_aliases() {
        for family in &FAMILIES {
            let rules = declarations(family.internal, MONO);
            assert!(rules.contains(&quote(family.key)));
            let mut first = String::new();
            embed(family.internal, family.internal, &mut first);
            assert_eq!(first.matches("@font-face").count(), family.files.len());
            for (entry, bytes) in first.split("base64,").skip(1).zip(family.files) {
                let encoded = entry.split('"').next().unwrap();
                assert_eq!(STANDARD.decode(encoded).unwrap().as_slice(), *bytes);
            }
            let mut next = String::new();
            embed(family.internal, MONO, &mut next);
            assert_eq!(first, next);
        }
    }

    #[test]
    fn font_names_never_end_the_css_string() {
        let css = quote("A\"</style>\n\\B");
        assert_eq!(css.matches('"').count(), 2);
        assert!(!css.contains(['<', '\n']));
    }

    #[test]
    fn browser_aliases_supply_stacks_without_embedding_fonts() {
        let text = ".Canvas/serif/Geist/";
        let code = ".Canvas/mono/Geist Mono/Menlo";
        let mut css = declarations(text, code);
        embed(text, code, &mut css);
        assert!(css.contains("Georgia"));
        assert!(css.contains("ui-monospace"));
        assert!(css.contains("\"Menlo\""));
        assert!(!css.contains(".Canvas/"));
        assert!(!css.contains("base64"));
        assert!(!css.contains("@font-face"));
    }

    #[test]
    fn defaults_and_local_names_never_embed_a_device_file() {
        let default = declarations(SANS, MONO);
        assert!(default.contains("\"Geist Variable\""));
        assert!(default.contains("\"Geist Mono Variable\""));
        let unsafe_name = "</style>\0\\\";\nbody{color:red}";
        let css = declarations(unsafe_name, ".SystemUIFont");
        assert!(!css.contains(['<', '>', '\0', '\n']));
        assert!(css.contains("\\22 ;\\a "));
        let mut empty = String::new();
        for (text, code) in [
            (SANS, MONO),
            (".SystemUIFont", "Consolas"),
            (unsafe_name, "Courier"),
        ] {
            embed(text, code, &mut empty);
        }
        assert!(empty.is_empty());
    }
}
