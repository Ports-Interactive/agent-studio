//! Files never leave the test home. These dynamic calls travel through Codex's
//! app-server protocol and the real host, like any other tool call.
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use std::fs;
mod workbook;
pub use workbook::batch;

pub const PAGE: &str = r#"<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Atlas</title><style>html{color-scheme:dark light}body{font:16px system-ui;margin:2rem}button{font:inherit}</style></head><body><h1>Atlas</h1><p id="sample">Portugal</p><button onclick="document.querySelector('p').textContent='Brasil'">Next place</button></body></html>"#;
pub const VISUAL: &str = r#"<p style="color:var(--primary)">Indigo</p><button onclick="document.querySelector('p').textContent='Lime'">Next color</button>"#;
pub const DOC: &str = "# Places\n\nOne **city**\n\n* Recife\n* Lisboa\n";
pub const CSV: &str = "City,Country\nRecife,Brasil\nLisboa,Portugal\n";
pub const PNG: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII=";
pub const OBJ: &str = "o Sail\nv 0.0 0.0 0.0\nv 1.0 0.0 0.0\nv 0.0 1.0 0.0\nv 0.0 0.0 1.0\nf 1 2 3\nf 1 2 4\nf 2 3 4\nf 3 1 4\n";

pub fn screen() -> Value {
    let (shell, script) = if cfg!(windows) {
        ("powershell", r#"Write-Output '{"count":3}'"#)
    } else {
        ("bash", r#"echo '{"count":3}'"#)
    };
    json!({
        "title":"Locations","description":"Visited cities","group":["Maps","Cities"],
        "html":r#"<button id="probe">Read count</button><button id="keep">Keep job</button><output></output><script>
        const result = document.querySelector('output');
        document.querySelector('#keep').onclick = async event => {
          const button = event.target;
          await studio.start('count');
          button.textContent='Kept';
        };
        document.querySelector('#probe').onclick = async () => {
          const answer = await studio.json('count');
          result.textContent = String(answer.count);
          await studio.save('total', answer.count);
        };
        </script>"#,
        "actions":[{"name":"count","shell":shell,"script":script}]
    })
}

pub fn files(compare: bool) -> Value {
    let dir = super::home().join(crate::id());
    fs::create_dir(&dir).unwrap();
    let first = dir.join("One.png");
    let second = dir.join("Two.png");
    fs::write(&first, STANDARD.decode(PNG).unwrap()).unwrap();
    if compare {
        let pair = super::home().join("comparison");
        if pair.exists() {
            return json!({"id":"pair","files":[pair.join("View 00.png"),pair.join("View 01.png")],"labels":["Before","After"]});
        }
        fs::write(&second, STANDARD.decode(PNG).unwrap()).unwrap();
        return json!({"id":"pair","files":[first,second],"labels":["Before","After"]});
    }
    let readme = dir.join("Summary.md");
    let table = dir.join("Cities.csv");
    let model = dir.join("Sail.obj");
    fs::write(&readme, DOC).unwrap();
    fs::write(&table, CSV).unwrap();
    fs::write(&model, OBJ).unwrap();
    json!({"id":"sample","files":[first,readme,table,model],"caption":"Locations"})
}

pub fn gallery() -> Value {
    let mut files: Vec<_> = fs::read_dir(super::home().join("landscapes"))
        .unwrap()
        .map(|p| p.unwrap().path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "png"))
        .collect();
    files.sort();
    json!({"id":"landscapes","files":files,"caption":"Views along the trail"})
}

pub fn tile(id: &str, index: usize) -> Value {
    let path = super::home()
        .join("landscapes")
        .join(format!("View {index:02}.png"));
    json!({"id":id,"files":[path],"caption":id})
}

pub fn models() -> Value {
    let dir = super::home().join(crate::id());
    fs::create_dir(&dir).unwrap();
    let first = dir.join("Small.obj");
    let second = dir.join("Large.obj");
    fs::write(&first, OBJ).unwrap();
    fs::write(&second, OBJ.replace("1.0 0.0 0.0", "1.3 0.0 0.0")).unwrap();
    json!({"id":"models","files":[first,second],"labels":["Small","Large"]})
}
