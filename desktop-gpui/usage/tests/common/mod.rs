use serde_json::{Value, json};
use std::process::{Command, Stdio};

pub fn window(minutes: u64, pct: f64, reset: u64) -> Value {
    json!({"id":minutes.to_string(),"usedPercent":pct,"resetsAt":reset,"label":if minutes==300{"5-hour"}else{"Weekly"},"windowMinutes":minutes,"model":null,"bucket":"codex"})
}

pub fn compare(inputs: Vec<(Value, Value)>) {
    let mut child = Command::new("node")
        .args(["--experimental-strip-types", "tests/v1.mjs"])
        .env("TZ", "UTC")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let cases = inputs.iter().map(|(case, _)| case).collect::<Vec<_>>();
    serde_json::to_writer(&mut stdin, &cases).unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "1.x cannot run");
    let expected: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(expected.len(), inputs.len());
    for (index, ((test, actual), expected)) in inputs.into_iter().zip(expected).enumerate() {
        let description =
            json!({"kind":test["kind"],"index":index,"range":test["range"],"zone":test["zone"]});
        same(&actual, &expected, &description, "");
    }
}

fn same(actual: &Value, expected: &Value, case: &Value, path: &str) {
    match (actual, expected) {
        (Value::Number(a), Value::Number(b))
            if (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-8 => {}
        (Value::Object(a), Value::Object(b)) => {
            assert_eq!(
                a.len(),
                b.len(),
                "Different keys at {path} in {case}: {actual} vs {expected}"
            );
            for (key, value) in b {
                same(&a[key], value, case, &format!("{path}.{key}"));
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(
                a.len(),
                b.len(),
                "Different lengths at {path} in {case}: {actual} vs {expected}"
            );
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                same(x, y, case, &format!("{path}[{i}]"));
            }
        }
        _ => assert_eq!(actual, expected, "Mismatch at {path} in {case}"),
    }
}
