use serde_json::{Value, json};
use studio_workflow::*;

/// Run the exact same differential rows inside both the desktop and Wasm.
pub fn verify(source: &str) {
    let data: Value = serde_json::from_str(source).unwrap();
    for (i, row) in data["conditions"].as_array().unwrap().iter().enumerate() {
        let op = row[0].as_str().unwrap();
        let input = row[1].as_str().unwrap();
        let pattern = row[2].as_str().unwrap();
        let case = row[3].as_bool().unwrap();
        assert_eq!(
            condition_holds(op, input, pattern, case),
            row[4],
            "condition {i}: {op} {:?}",
            pattern.chars().take(50).collect::<String>()
        );
    }
    let array = json!(["a", "b", "c"]);
    for row in data["paths"].as_array().unwrap() {
        let key = row[0].as_str().unwrap();
        assert_eq!(
            value_at(&array, &[key]).unwrap_or(&Value::Null),
            &row[1],
            "index {key:?}"
        );
    }
    for row in data["texts"].as_array().unwrap() {
        assert_eq!(value_text(&row[0]), row[1]);
    }
    for row in data["templates"].as_array().unwrap() {
        let text = row[0].as_str().unwrap();
        assert_eq!(json!(template_paths(text)), row[1]);
        assert_eq!(
            render_template(text, |k| if k == "item" {
                "ok".into()
            } else {
                "other".into()
            }),
            row[2]
        );
    }
    for row in data["loops"].as_array().unwrap() {
        assert_eq!(json!(loop_items(row[0].clone())), row[1]);
    }
}
