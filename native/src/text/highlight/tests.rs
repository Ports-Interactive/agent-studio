//! What highlight.js makes of code and what this port does, as `src/lib/native-text.test.ts` records.
use super::{Paint, Syntax, engine, language, runs};
use serde::Deserialize;
use std::ops::Range;

#[derive(Deserialize)]
struct Case {
    language: String,
    code: String,
    html: String,
}

/// The HTML highlight.js writes.
struct Html<'a> {
    code: &'a str,
    out: String,
    told: usize,
}

impl engine::Emitter for Html<'_> {
    fn open(&mut self, scope: &str) {
        let mut names = scope.split('.');
        let first = names.next().unwrap_or_default();
        let rest = names
            .enumerate()
            .map(|(at, name)| format!(" {name}{}", "_".repeat(at + 1)));
        let class = format!("hljs-{first}{}", rest.collect::<String>());
        self.out += &format!("<span class=\"{class}\">");
    }

    fn open_language(&mut self, language: &str) {
        self.out += &format!("<span class=\"language-{language}\">");
    }

    fn close(&mut self) {
        self.out += "</span>";
    }

    fn text(&mut self, text: Range<usize>) {
        assert_eq!(text.start, self.told, "a piece of the code is missing");
        self.told = text.end;
        for c in self.code[text].chars() {
            match c {
                '&' => self.out += "&amp;",
                '<' => self.out += "&lt;",
                '>' => self.out += "&gt;",
                '"' => self.out += "&quot;",
                '\'' => self.out += "&#x27;",
                c => self.out.push(c),
            }
        }
    }
}

/// Where the port colors a case another way, and how.
fn difference(case: &Case) -> Option<String> {
    let Case {
        language: label,
        code,
        html,
    } = case;
    let mut made = Html {
        code,
        out: String::new(),
        told: 0,
    };
    let name = language(label).unwrap_or_else(|| panic!("no {label}"));
    if !engine::walk(name, code, &mut made) {
        return Some(format!("{label} was left plain"));
    }
    assert_eq!(made.told, code.len(), "{label} was not told to its end");
    if made.out == *html {
        return None;
    }
    let differs = made.out.bytes().zip(html.bytes());
    let at = differs.take_while(|(made, html)| made == html).count();
    let near = |text: &str| {
        let from = text.floor_char_boundary(at.saturating_sub(60));
        let to = text.ceil_char_boundary((at + 160).min(text.len()));
        text[from..to].to_owned()
    };
    let (theirs, ours) = (near(html), near(&made.out));
    Some(format!(
        "{label}, at {at}:\nhighlight.js: {theirs:?}\nhere:         {ours:?}"
    ))
}

#[test]
fn code_is_colored_as_highlight_js_colors_it() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("cases.json")).unwrap();
    assert!(cases.len() > 40);
    let wrong: Vec<_> = cases.iter().filter_map(difference).collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

/// A line for each case, as in cases.json, of files the caller chose.
#[test]
#[ignore = "reads the cases NATIVE_TEXT_CODE names"]
fn whole_files_are_colored_as_highlight_js_colors_them() {
    let file = std::env::var("NATIVE_TEXT_CODE").expect("a file of cases");
    let (mut count, mut bytes, mut wrong) = (0, 0, Vec::new());
    let mut took = std::time::Duration::ZERO;
    for line in std::fs::read_to_string(file).unwrap().lines() {
        let case: Case = serde_json::from_str(line).unwrap();
        count += 1;
        bytes += case.code.len();
        let began = std::time::Instant::now();
        runs(language(&case.language).unwrap(), &case.code);
        took += began.elapsed();
        wrong.extend(difference(&case));
    }
    println!("{count} files of {bytes} bytes in {took:?}");
    let shown = &wrong[..wrong.len().min(20)];
    assert!(
        wrong.is_empty(),
        "{} differ:\n\n{}",
        wrong.len(),
        shown.join("\n\n")
    );
}

#[test]
fn a_scope_without_a_color_keeps_that_of_what_holds_it() {
    let code = "`a ${b} c`; // x";
    let made = runs("typescript", code);
    let paint = |at: usize| made.iter().find(|run| at < run.end).unwrap().paint;
    assert_eq!(paint(1).color, Syntax::String);
    // What is put into a string is `hljs-subst`, which no rule colors.
    assert_eq!(paint(5).color, Syntax::String);
    assert_eq!(paint(10).color, Syntax::Plain);
    let comment = Paint {
        color: Syntax::Comment,
        italic: true,
        bold: false,
    };
    assert_eq!(paint(code.len() - 1), comment);
    assert_eq!(made.last().unwrap().end, code.len());
}
