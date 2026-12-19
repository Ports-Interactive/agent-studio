//! Small hooks into the generated 1.x import code. Both the private and
//! device source share placement, account routing, decoding and recording.
//! Every replacement is unique so an upstream change requires a review.
use super::replace_once;

pub fn imports(text: &mut String) {
    // A delegated terminal row is isolated in Workspace, but invokes
    // its actual CLI. Never thread/list a login via the shared catalog.
    // Keep the connection available as a destination of the user's choice.
    replace_once(
        text,
        r#"if connection["profile"] == "isolated" && !linked(connection) {"#,
        r#"if connection["profile"] == "isolated" && connection["terminalLogin"] != true && !linked(connection) {"#,
    );
    // Also recheck after resolving a source. The profile may have been
    // changed between a listing and a read, or an old record reopened.
    replace_once(
        text,
        "let profile = crate::profiles::resolve(app, &source.provider, Some(connection))?;",
        r#"let profile = crate::profiles::resolve(app, &source.provider, Some(connection))?;
            if profile.terminal.is_some() {
                return Err("Open Import chats on this computer to read terminal history.".into());
            }"#,
    );
    replace_once(text, "fn wsl_share(", "pub(crate) fn wsl_share(");
    replace_once(
        text,
        "struct Places<'a> {",
        "struct Places<'a> { device: bool,",
    );
    replace_once(
        text,
        "folder: &|path| path.is_dir(),",
        "device: false, folder: &|path| path.is_dir(),",
    );
    replace_once(
        text,
        "fn exists(&mut self, path: PathBuf) -> bool {",
        r#"fn exists(&mut self, path: PathBuf) -> bool {
        if self.device {
            let (fleet, local) = (self.fleet, self.local);
            return *self.checked.entry(path).or_insert_with_key(|path| crate::history::project_folder(fleet, local, path));
        }"#,
    );
    replace_once(text,"if !crate::profile::revisions::available(cwd)", "if (self.device && !crate::history::place_allowed(self.fleet, self.local, cwd)) || !crate::profile::revisions::available(cwd)");
    replace_once(
        text,
        "    let placed = {",
        "    let device_paths = device.is_some();\n    let placed = {",
    );
    replace_once(text,"            let mut places = Places::new(&fleet, &local);\n            chats", "            let mut places = Places::new(&fleet, &local);\n            places.device = device_paths;\n            chats");
    replace_once(
        text,
        "    let placement = {",
        "    let device_paths = device.is_some();\n    let placement = {",
    );
    replace_once(text, "Places::new(&fleet, &local).place(&environment, &cwd, recorded.as_deref())", "let mut places=Places::new(&fleet,&local); places.device=device_paths; places.place(&environment, &cwd, recorded.as_deref())");

    for name in [
        "mod claude;",
        "mod codex;",
        "fn id(&self) -> String {",
        "fn app_root(",
        "fn fleet(app:",
    ] {
        replace_once(text, name, &format!("pub(crate) {name}"));
    }
    let current = "if !current_sources(&fleet, &local.id, &app_root(app)?)";
    assert_eq!(
        text.matches(current).count(),
        2,
        "Review import scope checks"
    );
    *text = text.replace(current, &format!(
        "if let Some(reader) = device {{ reader.allow(&source, &local.id, &fleet)?; }} else {current}"
    ));
    replace_once(
        text,
        ") -> Result<SourceChats, String> {",
        r#") -> Result<SourceChats, String> {
    scan(app, catalog, source_id, None).await
}
pub(crate) async fn scan(
    app: &tauri::AppHandle, catalog: &Catalog, source_id: &str,
    device: Option<&std::sync::Arc<crate::history::Browser>>,
) -> Result<SourceChats, String> {"#,
    );
    replace_once(text,
        "let root = source_root(app, &source).await?;\n    let data = app_root(app)?;",
        "let root = if let Some(reader) = device { reader.root(&source.provider)? } else { source_root(app, &source).await? };\n    let data = app_root(app)?;");
    replace_once(text,
        "let summaries = crate::panics::spawn_blocking(move || {\n            claude::sessions(&scan_root)",
        r#"let files = if let Some(reader) = device.cloned() {
            crate::panics::spawn_blocking(move || reader.claude_files()).await
                .map_err(|_| "Cannot read Claude’s chats.")??
        } else {
            crate::panics::spawn_blocking(move || claude::sessions(&scan_root)).await
                .map_err(|_| "Cannot read Claude’s chats.")?
        };
        let device_scope = device.is_some();
        let summaries = crate::panics::spawn_blocking(move || {
            files"#);
    replace_once(text, "_ => claude::summarize(&path, bytes)?,",
        "_ if device_scope => claude::summarize_in(&path, bytes, true)?, _ => claude::summarize(&path, bytes)?,");
    replace_once(
        text,
        "let desktop = if desktop_store {",
        r#"let desktop = if let Some(reader) = device.cloned() {
            crate::panics::spawn_blocking(move || reader.desktop_index()).await
                .map_err(|_| "Cannot read Claude’s desktop history.")?
        } else if desktop_store {"#,
    );
    replace_once(
        text,
        "let empty = crate::panics::spawn_blocking(move || {",
        "let empty = device.is_some() || crate::panics::spawn_blocking(move || {",
    );
    replace_once(
        text,
        "let threads = if empty {",
        r#"let threads = if let Some(reader) = device.cloned() {
            crate::panics::spawn_blocking(move || reader.codex_threads()).await
                .map_err(|_| "Cannot read Codex history.")??
        } else if empty {"#,
    );
    replace_once(
        text,
        "let unavailable = match &placement {",
        r#"let connection_id = if let Some(reader) = device {
            reader.bind(catalog.key(&source, &listed.session), &listed.session, &source.provider,
                &listed.accounts, connection_id)?
        } else { connection_id };
        let unavailable = match &placement {"#,
    );

    replace_once(
        text,
        ") -> Result<Imported, String> {",
        r#") -> Result<Imported, String> {
    convert_selected(app, catalog, key, conversation_id, connection_id, None).await
}
pub(crate) async fn convert_selected(
    app: &tauri::AppHandle, catalog: &Catalog, key: &str, conversation_id: &str,
    connection_id: Option<String>, device: Option<&std::sync::Arc<crate::history::Browser>>,
) -> Result<Imported, String> {"#,
    );
    replace_once(text, "let profile = source_profile(app, &source)?;\n    let mut distribution = profile.distribution.clone();\n    let root = source_root(app, &source).await?;",
        r#"let mut profile = source_profile(app, &source)?;
    let mut distribution = profile.distribution.clone();
    let snapshot = if let Some(reader) = device {
        Some(reader.stage(&data, &conversation, &source.provider, &session).await?)
    } else { None };
    let (root, path) = if let Some(copy) = &snapshot {
        copy.profile(&mut profile);
        (copy.root(), Some(copy.selected()))
    } else { (source_root(app, &source).await?, path) };"#);
    replace_once(text, "(None, Some(placement)) => choose_connection(",
        "(None, Some(_)) if device.is_some() => None,\n        (None, Some(placement)) => choose_connection(");
    replace_once(
        text,
        "let stored = image_bytes(image, distribution.as_deref())",
        r#"// A pasted reference in a desktop history is not consent to read that file.
                if device.is_some() && matches!(image, ImageInput::File(_)) {
                    skipped_images += 1;
                    continue;
                }
                let stored = image_bytes(image, distribution.as_deref())"#,
    );
    replace_once(
        text,
        "    write_record(\n        &data,",
        r#"    let selected_title=if let Some(reader) = device {
        reader.allow(&source, &crate::profiles::installation(app)?.id, &self::fleet(app)?)?;
        reader.title(&source.provider,&session,conversion.title)?
    } else {conversion.title};
    if let Some(copy) = &snapshot { transcript = Some(copy.marker()); }
    write_record(
        &data,"#,
    );
    replace_once(
        text,
        "    let title: String = conversion\n        .title\n",
        "    let title: String = selected_title\n",
    );
    replace_once(
        text,
        "    let first_prompt = messages",
        "    if let Some(copy) = snapshot { copy.commit(); }\n    let first_prompt = messages",
    );
}

pub fn claude(text: &mut String) {
    for name in ["fn windows_roots(", "fn desktop_index_in("] {
        replace_once(text, name, &format!("pub(crate) {name}"));
    }
    // Claude's index sits beside sign-in data. Restrict reads to its
    // expected account/organization/local_*.json structure.
    replace_once(text, ".and_then(|local| std::fs::read_dir(local.join(folder)).ok())",
        ".filter(|local| crate::history::directory(&local.join(folder))).and_then(|local| std::fs::read_dir(local.join(folder)).ok())");
    for (binding, dir) in [
        ("accounts", "root.join(\"claude-code-sessions\")"),
        ("organizations", "account.path()"),
        ("files", "organization.path()"),
    ] {
        let step = format!("let Ok({binding}) = std::fs::read_dir({dir}) else {{");
        replace_once(
            text,
            &step,
            &format!("if !crate::history::directory(&{dir}) {{ continue; }} {step}"),
        );
    }
    replace_once(
        text,
        "let Ok(bytes) = std::fs::read(file.path()) else {",
        "let Ok(bytes) = crate::history::read_index(&file.path()) else {",
    );
    replace_once(
        text,
        "pub fn summarize(path: &Path, bytes: u64) -> Option<Summary> {",
        r#"pub fn summarize(path: &Path, bytes: u64) -> Option<Summary> {
            summarize_in(path,bytes,false)
        }
        pub(crate) fn summarize_in(path: &Path, bytes: u64, device: bool) -> Option<Summary> {"#,
    );
    replace_once(text, "let mut file = std::fs::File::open(path).ok()?;",
        "let mut file = if device { crate::history::open(path).ok()? } else { std::fs::File::open(path).ok()? };");
    replace_once(text, "if !folder.file_type().is_ok_and(|t| t.is_dir()) {",
        "if !folder.file_type().is_ok_and(|t| t.is_dir()) || !crate::profile::plain(&folder.path(), true) {");
}

pub fn sessions(text: &mut String) {
    *text = text.replace("\r\n", "\n");
    // Retain the upstream validator and its streaming copy. The opted-in
    // path supplies a checked file descriptor instead of reopening a path.
    replace_once(
        text,
        "    use std::io::{BufRead, BufReader, BufWriter, Read};\n    let path = match path {",
        "    let path = match path {",
    );
    let open = "    let file = File::open(&path).map_err(|_| \"Cannot read the bound native transcript\")?;";
    replace_once(text, open, "");
    let boundary = "    if prefix == Some(0) {";
    replace_once(
        text,
        boundary,
        &format!(
            r#"{open}
    read_opened_transcript(target, provider, id, path, prefix, file)
}}
fn read_opened_transcript(
    target: &Path, provider: &str, id: &str, path: PathBuf, prefix: Option<u64>, file: File,
) -> Result<Transcript, String> {{
    use std::io::{{BufRead, BufReader, BufWriter, Read}};
{boundary}"#
        ),
    );
    replace_once(
        text,
        "let source = match crate::imports::source_root(app, &import.source).await {",
        r#"let mut import = import;
        let lookup = if import.path.as_deref().is_some_and(|p| p.starts_with("device/")) {
            crate::history::reopen(app, request.conversation_id.as_deref(), &mut import)
        } else {
            crate::imports::source_root(app, &import.source).await
        };
        let source = match lookup {"#,
    );
    text.push_str(
        "\ninclude!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/src/history/transfer.rs\"));\n",
    );
}
