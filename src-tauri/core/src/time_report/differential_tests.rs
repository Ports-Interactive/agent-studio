//! The page's time report and this module's, on the same chats. src/lib/time-report-cases.test.ts
//! records them: `cases.jsonl` holds every kind of call and a few chats made at random, and its
//! opt-in test writes thousands more, which
//! `TIME_REPORT_CASES=<file.jsonl> cargo test -p agent-studio-core time_report::differential --
//! --ignored` reads.
use super::{
    markdown::{markdown, Lines},
    reading::Reader,
};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct Case {
    title: String,
    scope: String,
    rows: usize,
    folder: Option<String>,
    messages: Vec<Value>,
    markdown: String,
}

/// Compares each case of a file, and answers how many there were.
fn alike(cases: &str) -> usize {
    let cases = cases.lines().filter(|line| !line.is_empty());
    let mut count = 0;
    for (at, line) in cases.enumerate() {
        let case: Case = serde_json::from_str(line).unwrap();
        // The page leaves a reply that still runs out.
        let mut reader = Reader::new(case.folder.as_deref(), false);
        for message in &case.messages {
            reader.read(message);
        }
        let (report, whole) = (reader.done(), Lines(usize::MAX));
        let ours = markdown(&report, &case.title, &case.scope, case.rows, whole);
        let differs = ours.lines().zip(case.markdown.lines());
        let differs = differs.enumerate().find(|(_, (ours, page))| ours != page);
        assert_eq!(differs, None, "case {} differs", at + 1);
        assert_eq!(ours, case.markdown, "case {}", at + 1);
        count += 1;
    }
    count
}

#[test]
fn the_page_and_the_app_report_the_same() {
    assert!(alike(include_str!("cases.jsonl")) > 20);
}

#[test]
#[ignore = "Opt-in: compares the page's recorded cases (TIME_REPORT_CASES) with this module"]
fn the_page_and_the_app_report_the_same_of_many_chats() {
    let Ok(path) = std::env::var("TIME_REPORT_CASES") else {
        eprintln!("TIME_REPORT_CASES names no file of cases");
        return;
    };
    let count = alike(&std::fs::read_to_string(path).unwrap());
    eprintln!("{count} chats reported alike");
    assert!(count > 0);
}
