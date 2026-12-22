//! 1.x's looks and this module's, from the same themes and settings: those recorded beside this
//! file on every run, and on demand many made at random, both by `src/lib/native-look.test.ts`:
//!   NATIVE_LOOK_CASES_OUT=<file.jsonl> npx vitest run src/lib/native-look.test.ts
//!   NATIVE_LOOK_CASES=<file.jsonl> cargo test look::differential -- --ignored
use super::{
    appearance::Appearance,
    colors::Rgb,
    sheet::{Mode, Values},
    themes::{Theme, ThemeLook},
};
use serde_json::Value;
use std::{collections::BTreeSet, io::BufRead};

/// What differs between two sets of tokens, one a line.
fn differences(made: &Values, expected: &Value) -> Vec<String> {
    let expected = expected.as_object().expect("tokens by name");
    let names: BTreeSet<&String> = made.keys().chain(expected.keys()).collect();
    names
        .into_iter()
        .filter_map(|name| {
            let made = made.get(name).map(String::as_str);
            let expected = expected.get(name).and_then(Value::as_str);
            // A chat as wide as the window is written as wide as any, where CSS names the window.
            let whole = expected == Some("100vw") && made == Some("100000px");
            (made != expected && !whole).then(|| {
                format!(
                    "{name}: {} here, {} there",
                    made.unwrap_or("none"),
                    expected.unwrap_or("none")
                )
            })
        })
        .collect()
}

/// Settings as they are kept, where 1.x writes a theme's contrast of 0 back if it was written.
fn kept(text: &str) -> Value {
    let mut value: Value = serde_json::from_str(text).unwrap();
    for theme in value["own"].as_array_mut().into_iter().flatten() {
        if theme["contrast"] == 0 {
            theme.as_object_mut().unwrap().remove("contrast");
        }
    }
    if value["own"].is_null() {
        value.as_object_mut().unwrap().remove("own");
    }
    value
}

fn same_theme(case: &Value) -> Vec<String> {
    let theme = Theme::read(&case["theme"]).expect("a theme 1.x reads");
    let ThemeLook {
        base,
        tokens,
        shown,
    } = theme.look();
    let mut found = differences(&tokens, &case["tokens"]);
    if base.name() != case["base"] {
        found.push(format!("{} here, {} there", base.name(), case["base"]));
    }
    for (name, color) in shown {
        if color.hex() != case["shown"][name] {
            found.push(format!(
                "{name} shows as {} here, {} there",
                color.hex(),
                case["shown"][name]
            ));
        }
    }
    found
}

#[test]
fn the_built_in_themes_look_as_they_do_in_1_x() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("looks.json")).unwrap();
    assert!(cases.len() >= 30);
    for case in &cases {
        let found = same_theme(case);
        assert!(found.is_empty(), "{}: {found:#?}", case["theme"]["name"]);
    }
}

#[test]
#[ignore = "Opt-in: compares looks 1.x made at random (NATIVE_LOOK_CASES) with this module's"]
fn looks_made_at_random_are_alike() {
    let Ok(path) = std::env::var("NATIVE_LOOK_CASES") else {
        eprintln!("NATIVE_LOOK_CASES names no file of cases");
        return;
    };
    let cases = std::io::BufReader::new(std::fs::File::open(path).unwrap());
    let (mut alike, mut differ) = (0, 0);
    for (number, line) in cases.lines().enumerate() {
        let case: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let found = if case["rule"] == "theme" {
            same_theme(&case)
        } else {
            let settings = Appearance::read(case["saved"].as_str());
            let mut found = Vec::new();
            let text = settings.text().map(|text| kept(&text));
            let expected = case["text"].as_str().map(kept);
            if text != expected {
                found.push(format!("kept as {text:?} here, {expected:?} there"));
            }
            for mode in Mode::BOTH {
                let look = settings.look(mode);
                found.extend(differences(&look.tokens, &case[mode.name()]["tokens"]));
            }
            found
        };
        if found.is_empty() {
            alike += 1;
        } else {
            differ += 1;
            if differ <= 5 {
                eprintln!(
                    "case {number}: {found:#?}\n{}",
                    case["saved"].as_str().unwrap_or("")
                );
            }
        }
    }
    eprintln!("{alike} alike, {differ} not");
    assert!(alike > 0 && differ == 0);
}

#[test]
fn colors_are_written_as_1_x_writes_them() {
    let color = Rgb::parse("#c4e88c").unwrap();
    // JavaScript's shortest form of a rounded share.
    for (alpha, text) in [
        (0.08 * 1.6, "0.128"),
        (0.2, "0.2"),
        (2.0, "1"),
        (0.0625, "0.063"),
    ] {
        assert_eq!(
            color.with_alpha(alpha),
            format!("rgb(196 232 140 / {text})")
        );
    }
}
