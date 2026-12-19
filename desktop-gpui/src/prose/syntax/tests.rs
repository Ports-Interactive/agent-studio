use super::{DICTIONARY, Tint, ranges};

fn words<'a>(code: &'a str, label: &str) -> Vec<(&'a str, Tint)> {
    let mut end = 0;
    ranges(code, label)
        .into_iter()
        .map(|(r, t)| {
            assert!(
                r.start >= end && !r.is_empty() && r.end <= code.len(),
                "invalid {r:?} in {label}"
            );
            end = r.end;
            (&code[r], t)
        })
        .collect()
}

#[test]
fn includes_every_reference_alias_and_leaves_plain_or_untrusted_labels_alone() {
    assert_eq!(DICTIONARY.languages.len(), 37);
    assert_eq!(DICTIONARY.aliases.len(), 111);
    for label in [
        "",
        "text",
        "txt",
        "plaintext",
        "unknown-language",
        "js\" onclick=\"bad",
        "<script>",
        "javascript;alert(1)",
    ] {
        assert!(words("const f = 'hi';", label).is_empty());
    }
    assert_eq!(
        words("const x = 3", "TS example.ts")[0],
        ("const", Tint::Keyword)
    );
}
#[test]
fn streams_incomplete_strings_and_preserves_the_next_source_token() {
    for (lang, token, kind, code) in [
        ("json", "true", Tint::Keyword, "{\"ready\":true}"),
        (
            "typescript",
            "\"Hello, world!\"",
            Tint::String,
            "// Hi\nconst greeting: string = \"Hello, world!\";",
        ),
        (
            "py",
            "def",
            Tint::Keyword,
            "def greet(name):\n    return f\"Hello, {name}!\"",
        ),
        ("py", "greet", Tint::Title, "def greet(name): pass"),
        (
            "ps1",
            "Write-Output",
            Tint::Type,
            "$greeting = \"Hello\"\nWrite-Output $greeting",
        ),
        ("rs", "42", Tint::Number, "fn main() { let count = 42; }"),
        ("js", "\"until", Tint::String, "const value = \"until"),
        ("bash", "$PATH", Tint::Number, "echo $PATH"),
        (
            "sql",
            "SELECT",
            Tint::Keyword,
            "SELECT id FROM feature WHERE enabled = TRUE",
        ),
        (
            "HTML",
            "script",
            Tint::Type,
            "<script>window.codeExecuted=true</script>",
        ),
        (
            "html",
            "true",
            Tint::Keyword,
            "<script>window.codeExecuted=true</script>",
        ),
        (
            "css",
            "background",
            Tint::Number,
            ".hero { background: #fff; }",
        ),
        (
            "svg",
            "<!-- inline -->",
            Tint::Comment,
            "<svg><!-- inline --></svg>",
        ),
        ("yaml", "city", Tint::Number, "city: São Paulo"),
        ("toml", "[workspace]", Tint::Title, "[workspace]\ncount = 2"),
        ("diff", "- old", Tint::Deletion, "@@ hunk\n- old\n+ new"),
        ("md", "# Title", Tint::Title, "# Title\n[home](./README.md)"),
    ] {
        let found = words(code, lang);
        assert!(found.contains(&(token, kind)), "{lang} {token}: {found:?}");
    }
}
#[test]
fn markup_meta_names_and_style_values_follow_the_reference_palette() {
    use Tint::{Keyword, Number, Type};
    // highlight.js XML (common), including the embedded CSS grammar.
    let source =
        "<!doctype html>\n<style>html { font: 16px Georgia, serif; } svg { width: 100%; }</style>";
    assert_eq!(
        words(source, "html"),
        [
            ("<!doctype", Type),
            ("html", Keyword),
            (">", Type),
            ("style", Type),
            ("html", Keyword),
            ("font", Number),
            ("16px", Number),
            ("svg", Keyword),
            ("width", Number),
            ("100%", Number),
            ("style", Type)
        ]
    );
    for (i, _) in source.char_indices() {
        words(&source[..i], "html");
    }
}
#[test]
fn rust_binding_colors_follow_the_reference_in_streamed_snippets() {
    use Tint::{Comment, Keyword, Number, Type};
    assert_eq!(
        words("let value = 72;", "rust"),
        [("let", Keyword), ("value", Number), ("72", Number)]
    );
    assert_eq!(
        words("let mut r#type: i32 = value; for _item in parts {}", "rs"),
        [
            ("let", Keyword),
            ("mut", Keyword),
            ("r#type", Number),
            ("i32", Type),
            ("for", Keyword),
            ("_item", Number),
            ("in", Keyword)
        ]
    );
    assert_eq!(
        words("let (a,b) = row; let /*note*/foo = v; for x inside", "rust"),
        [
            ("let", Keyword),
            ("let", Keyword),
            ("/*note*/", Comment),
            ("for", Keyword)
        ]
    );
    let source = "let mut r#name = 1;\nfor row in rows { let n = row; }";
    for end in 0..=source.len() {
        words(&source[..end], "rust");
    }
}

#[test]
fn script_attributes_and_type_annotations_follow_the_code_palette() {
    use Tint::{Keyword, Number, Title, Type};
    assert_eq!(
        words(
            "export function update(value: number) { return value + 16; }",
            "ts"
        ),
        [
            ("export", Keyword),
            ("function", Keyword),
            ("update", Title),
            ("value", Number),
            ("number", Type),
            ("return", Keyword),
            ("16", Number)
        ]
    );
    assert!(
        words("function read(value?: MyType) { return value; }", "ts")
            .windows(2)
            .any(|w| w == [("value", Number), ("MyType", Title)])
    );
    assert!(
        words("const x = ok ? result : fallback;", "ts")
            .iter()
            .all(|(text, _)| *text != "result")
    );
    let object = words("const record = { count: 3, done: true };", "js");
    assert!(object.contains(&("count", Number)));
    assert!(object.contains(&("done", Number)));
    assert!(object.contains(&("true", Keyword)));
}

#[test]
fn every_unicode_prefix_paints_only_complete_ordered_byte_spans() {
    let source = r###"// 東京 🌐
# Café « hello »
<x:example alt="£ ">literal</x:example>
const a=2-3; fn démo<'a>(value: &'a str) -> &'a str { /* 1 /* 2 */ 3 */ r##"🙂 / "# ?>"## }
[]'); `多言語` \'x\` \t ($v) # [link](🌍)"###;
    for name in DICTIONARY.aliases.keys() {
        for (i, _) in source.char_indices() {
            words(&source[..i], name);
        }
        words(source, name);
    }
}
#[test]
fn large_code_keeps_the_final_line_and_highlight() {
    let code = String::from("// long code block\n") + &"const value = 1;\n".repeat(4200);
    let painted = words(&code, "js");
    assert_eq!(painted.last(), Some(&("1", Tint::Number)));
    assert_eq!(painted.iter().filter(|w| w.0 == "const").count(), 4200);
}
