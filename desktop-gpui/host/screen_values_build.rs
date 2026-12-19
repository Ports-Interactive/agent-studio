//! Preserve the screen's 1.x data file and MCP output byte shapes. All
//! methods still use the original ID and key checks, lock and atomic replace.
//! Values stay opaque until their key is read. A value can have descendants
//! deeper than serde_json::Value can decode on the helper stack.
use super::{fs, replace_once, write, Path};

pub(super) fn adapt(root: &Path) {
    let file = root.join("screens.rs");
    let mut screen = fs::read_to_string(&file).unwrap().replace("\r\n", "\n");
    replace_once(
        &mut screen,
        "fn read_data(root: &Path, id: &str) -> Result<Map<String, Value>, String> {",
        r#"type SavedValues = std::collections::BTreeMap<String, Box<serde_json::value::RawValue>>;

fn read_data(root: &Path, id: &str) -> Result<SavedValues, String> {"#,
    );
    replace_once(
        &mut screen,
        "std::io::ErrorKind::NotFound => Ok(Map::new()),",
        "std::io::ErrorKind::NotFound => Ok(SavedValues::new()),",
    );
    replace_once(
        &mut screen,
        "Result<(Screen, Map<String, Value>, Vec<String>), String>",
        "Result<(Screen, SavedValues, Vec<String>), String>",
    );
    replace_once(
        &mut screen,
        "    Save {\n        id: String,\n        key: String,\n        value: Value,",
        "    Save {\n        id: String,\n        key: String,\n        value: Value,\n        #[serde(default)]\n        encoded: bool,",
    );
    replace_once(
        &mut screen,
        "Request::Save { id, key, value } => {",
        "Request::Save { id, key, value, encoded } => {",
    );
    replace_once(
        &mut screen,
        "let mut values = read_data(&root, &id)?;\n                    if value.is_null() {",
        r#"let mut values = read_data(&root, &id)?;
                    let value = if encoded {
                        let Value::String(text) = value else {
                            return Err("This screen value is unreadable.".into());
                        };
                        serde_json::value::RawValue::from_string(text)
                    } else {
                        serde_json::value::to_raw_value(&value)
                    }.map_err(|_| "This screen value is unreadable.")?;
                    if value.get() == "null" {"#,
    );
    // Keep the ordinary response unchanged. If one value needs the text
    // path, send the validated object as JSON text on the internal pipe.
    replace_once(
        &mut screen,
        r#"read_data(&root, &id)
                })
                .await?;
                Ok(json!({ "values": values }))"#,
        r#"let text = serde_json::to_string(&read_data(&root, &id)?)
                        .map_err(|_| "Cannot read this screen's data.")?;
                    // The IPC and job envelopes add their own nesting.
                    // A wide object can also use the raw path losslessly.
                    if text.bytes().filter(|b| matches!(b,b'[' | b'{')).nth(39).is_none() {
                        if let Ok(value) = serde_json::from_str::<Value>(&text) {
                            return Ok(value);
                        }
                    }
                    Ok(Value::String(text))
                })
                .await?;
                let mut reply = json!({});
                reply["values"] = values;
                Ok(reply)"#,
    );
    syn::parse_file(&screen).expect("screen storage adapter");
    write(&file, screen);

    let file = root.join("screens/tools.rs");
    let mut tools = fs::read_to_string(&file).unwrap().replace("\r\n", "\n");
    // read_screen returns a JSON string. A typed envelope lets the
    // serializer emit the original map without a recursive Value copy.
    replace_once(
        &mut tools,
        "serde_json::to_string_pretty(&json!({\n        \"id\": screen.id,\n        \"title\": screen.title,",
        r#"#[derive(serde::Serialize)]
    struct Read {
        #[serde(flatten)]
        fields: Value,
        #[serde(rename = "savedValues")]
        saved: super::SavedValues,
    }
    let fields = json!({
        "id": screen.id,
        "title": screen.title,"#,
    );
    replace_once(
        &mut tools,
        r#""savedValues": values,
        "jobs": jobs,
    }))"#,
        r#""jobs": jobs,
    });
    serde_json::to_string_pretty(&Read { fields, saved: values })"#,
    );
    syn::parse_file(&tools).expect("screen tool adapter");
    write(&file, tools);
}
