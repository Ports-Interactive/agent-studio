use super::*;
use serde_json::Value;

/// What the page's reader is held to as well (src/lib/command-reads.test.ts).
const CASES: &str = include_str!("cases.json");

/// A look as the cases write it.
fn told(look: &Look) -> String {
    let act = match look.act {
        Act::Read => "read",
        Act::Search => "search",
        Act::List => "list",
        Act::Git => "git",
    };
    let nowhere = if look.act == Act::Git { "-" } else { "?" };
    let path = look.path.as_deref().unwrap_or(nowhere);
    let lines: Vec<String> = look.lines.iter().map(|(a, b)| format!("{a}-{b}")).collect();
    let gap = if lines.is_empty() && look.path.is_some() {
        ""
    } else {
        " "
    };
    let text = look.text.as_deref();
    let text = text.map(|text| format!(" \"{text}\"")).unwrap_or_default();
    format!("{act} {path}{gap}{}{text}", lines.join(",")).replacen("- ", "-", 1)
}

fn looks(command: &str, shell: Option<&str>) -> Option<Vec<String>> {
    reads(command, shell).map(|reads| reads.looks.iter().map(told).collect())
}

#[test]
fn every_case_is_told_as_the_page_tells_it() {
    let cases: Vec<Value> = serde_json::from_str(CASES).unwrap();
    let mut wrong = Vec::new();
    for case in &cases {
        let Some(command) = case["command"].as_str() else {
            continue;
        };
        let told = reads(command, case["shell"].as_str());
        let looked: Value = told
            .as_ref()
            .map(|reads| reads.looks.iter().map(self::told).collect::<Vec<_>>())
            .into();
        if looked != case["looks"] {
            wrong.push(format!(
                "{command}\n  told {looked}\n  not  {}",
                case["looks"]
            ));
            continue;
        }
        let Some(told) = told else { continue };
        let plain = case["plain"].as_bool().unwrap_or(false);
        if told.plain != plain {
            wrong.push(format!("{command}\n  plain is {}", told.plain));
        }
        if let Some(line) = case.get("line") {
            let summary = summary(&told, case["folder"].as_str());
            let said: Value = summary.map(|summary| summary.text()).into();
            if said != *line {
                wrong.push(format!("{command}\n  says {said}\n  not  {line}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(cases.len() > 100, "the cases were read: {}", cases.len());
}

#[test]
fn no_command_is_too_deep_too_wide_or_too_long_to_tell() {
    // Each would take the stack or the time of the app along if it were gone through to its end.
    assert_eq!(looks(&"(".repeat(50_000), None), None);
    assert_eq!(looks(&"$(".repeat(50_000), None), None);
    assert_eq!(looks(&"`".repeat(9_999), None), None);
    assert_eq!(looks(&"@(".repeat(50_000), Some("powershell")), None);
    let wide = reads(&format!("cat {}", "{a,b}".repeat(60)), None).unwrap();
    assert_eq!(wide.looks.len(), 1);
    assert_eq!(wide.looks[0].path, None);
    let loops = "for a in 1 2 3 4 5 6 7 8 9; do ".repeat(12);
    let looped = format!("{loops}cat f$a.txt{}", "; done".repeat(12));
    assert!(reads(&looped, None).unwrap().looks.len() < 41);
    let long = format!("cat a.txt; {}", "echo \"x\"; ".repeat(20_000));
    assert_eq!(looks(&long, None).unwrap(), ["read a.txt"]);
}

#[test]
fn a_path_shows_its_end_and_whole_where_that_says_less() {
    let folder = Some("E:\\work\\one");
    let short = |path| short_path(path, folder);
    assert_eq!(
        short("E:\\work\\one\\native\\src\\chat\\items.rs"),
        "…/chat/items.rs"
    );
    assert_eq!(short("e:/WORK/one/src/lib/a.ts"), "src/lib/a.ts");
    assert_eq!(short("CLAUDE.md"), "CLAUDE.md");
    assert_eq!(short("E:\\work\\one"), "one");
    assert_eq!(
        short_path("/home/me/work/a.ts", Some("/home/me/other")),
        "…/work/a.ts"
    );
    // On Linux a folder can be called by one letter.
    assert_eq!(short_path("/e/a.ts", Some("/home/me")), "/e/a.ts");
    // Letters longer than one byte are cut where they end.
    assert_eq!(
        short_path("/home/josé/ações/ícone.png", Some("/home/josé/a")),
        "…/ações/ícone.png"
    );
}

#[test]
fn a_file_counts_once_however_its_path_was_written() {
    let folder = Some("E:\\work\\one");
    let command = "cat src/a.ts /e/work/one/src/A.ts ./src/a.ts; ls src E:/work/one";
    let told = reads(command, None).unwrap();
    assert_eq!(look_keys(&told, Act::Read, folder), ["src/a.ts"]);
    assert_eq!(look_keys(&told, Act::List, folder), ["src", "."]);
    assert_eq!(path_key("./src/a.ts", folder), "src/a.ts");
    assert_eq!(path_key("E:\\Work\\One\\src\\a.ts", folder), "src/a.ts");
}
