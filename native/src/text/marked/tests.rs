//! What marked makes of texts and what this port does: those recorded in cases.json on every run, and
//! on demand many put together at random, both by `src/lib/native-text.test.ts`:
//!   NATIVE_TEXT_CASES_OUT=<file.jsonl> npx vitest run src/lib/native-text.test.ts
//!   NATIVE_TEXT_CASES=<file.jsonl> cargo test text::marked -- --ignored
use super::{html, lex};
use serde::Deserialize;
use std::io::BufRead;

#[derive(Deserialize)]
struct Case {
    text: String,
    html: String,
}

struct Plain;

impl html::Writer for Plain {}

/// HTML without its images, which a reply never shows and this port drops.
fn imageless(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(at) = rest.find("<img") {
        out.push_str(&rest[..at]);
        rest = rest[at..].split_once('>').map_or("", |(_, rest)| rest);
    }
    out + rest
}

/// What the port makes of a case, where that is something else.
fn difference(case: &Case) -> Option<String> {
    let made = imageless(&html::html(&lex(&case.text), &mut Plain));
    (made != imageless(&case.html)).then_some(made)
}

#[test]
fn markdown_is_read_as_marked_reads_it() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("cases.json")).unwrap();
    assert!(cases.len() > 150);
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let made = difference(case)?;
            let Case { text, html } = case;
            Some(format!("{text:?}\nmarked: {html:?}\nhere:   {made:?}"))
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{} of {} differ:\n\n{}",
        wrong.len(),
        cases.len(),
        wrong.join("\n\n")
    );
}

#[test]
#[ignore = "reads the cases NATIVE_TEXT_CASES names"]
fn random_texts_are_read_as_marked_reads_them() {
    let file = std::env::var("NATIVE_TEXT_CASES").expect("a file of cases");
    let file = std::io::BufReader::new(std::fs::File::open(file).unwrap());
    let (mut count, mut wrong) = (0, Vec::new());
    for line in file.lines() {
        let case: Case = serde_json::from_str(&line.unwrap()).unwrap();
        // marked cuts a character beyond the first plane in two after a backslash.
        let pairs = case.text.chars().zip(case.text.chars().skip(1));
        if pairs
            .into_iter()
            .any(|pair| pair.0 == '\\' && pair.1 > '\u{ffff}')
        {
            continue;
        }
        count += 1;
        let made = std::panic::catch_unwind(|| difference(&case));
        // A quotation mark shows the same however it is written.
        let shown = |html: &str| html.replace("&#39;", "'").replace("&quot;", "\"");
        match made.unwrap_or_else(|_| Some("a panic".into())) {
            Some(made) if shown(&made) != shown(&case.html) => wrong.push((case, made)),
            _ => continue,
        }
    }
    // The shortest say most.
    wrong.sort_by_key(|(case, _)| case.text.len());
    for (Case { text, html }, made) in wrong.iter().take(25) {
        println!("{text:?}\nmarked: {html:?}\nhere:   {made:?}\n");
    }
    assert!(wrong.is_empty(), "{} of {count} differ", wrong.len());
}

#[test]
fn what_stands_too_deep_is_text() {
    for (piece, last) in [(">", "a"), ("- ", "a"), ("*a", ""), ("[a](b", "")] {
        let text = piece.repeat(20_000) + last;
        assert!(!lex(&text).is_empty());
    }
    let nested = format!("{}x{}", "*(".repeat(500), ")*".repeat(500));
    assert!(html::html(&lex(&nested), &mut Plain).contains('x'));
}
