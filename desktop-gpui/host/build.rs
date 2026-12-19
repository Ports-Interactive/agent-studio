//! Compile the production Rust services without compiling a desktop WebView.
//!
//! Keep the 1.x checkout byte-for-byte unchanged. The build tree mirrors its Rust modules,
//! embedded scripts and assets. Only the entry point, command attributes and desktop-specific
//! dependencies change. Dispatch is generated from the registered command signatures, so
//! type changes are checked by the compiler and a missing adapter stops the build.
use heck::ToLowerCamelCase;
use proc_macro2::TokenStream;
use quote::quote;
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    ops::Range,
    path::{Path, PathBuf},
};
use syn::{
    parse::Parser, punctuated::Punctuated, spanned::Spanned, visit::Visit, FnArg, Item, ItemFn,
    Pat, Token, Type,
};

const DESKTOP: &[&str] = &[
    "appearance",
    "badges",
    "claude_pages",
    "page_guard",
    "reload_key",
    "tray",
    "updates",
    "watchdog",
    "window_health",
    "window_recovery",
];

const EXTRA: &[&str] = &[
    "src-tauri/agent-studio-chat.md",
    "src-tauri/sounds/agent-chime.wav",
    "src/lib/artifact-preview.html",
    "src/lib/folder-icons.json",
];

#[derive(Default)]
struct Registry {
    paths: BTreeMap<String, syn::Path>,
}

impl Visit<'_> for Registry {
    fn visit_macro(&mut self, node: &syn::Macro) {
        if node
            .path
            .segments
            .last()
            .is_some_and(|p| p.ident == "generate_handler")
        {
            let list = Punctuated::<syn::Path, Token![,]>::parse_terminated
                .parse2(node.tokens.clone())
                .expect("1.x command registry");
            for path in list {
                let module = path.segments.first().unwrap().ident.to_string();
                let name = path.segments.last().unwrap().ident.to_string();
                if DESKTOP.contains(&module.as_str()) && name != "installed_fonts" {
                    continue;
                }
                assert!(self.paths.insert(name, path).is_none(), "duplicate command");
            }
        }
    }
}

fn is_command(attr: &syn::Attribute) -> bool {
    attr.path().segments.len() == 2
        && attr.path().segments[0].ident == "tauri"
        && attr.path().segments[1].ident == "command"
}

#[derive(Default)]
struct ResponseType(bool);

impl Visit<'_> for ResponseType {
    fn visit_type_path(&mut self, ty: &syn::TypePath) {
        let mut segments = ty.path.segments.iter().rev();
        self.0 |= segments.next().is_some_and(|s| s.ident == "Response")
            && segments.next().is_some_and(|s| s.ident == "ipc");
        syn::visit::visit_type_path(self, ty);
    }
}

/// A command takes its state, stream and raw body from this request. Other arguments have
/// the same camelCase spelling and Rust deserializer as in the first desktop.
fn dispatch(path: &syn::Path, function: &ItemFn) -> TokenStream {
    let name = function.sig.ident.to_string();
    assert!(
        function.sig.asyncness.is_some(),
        "synchronous command: {name}"
    );
    let mut inputs = vec![];
    let mut response = quote! { and_then(crate::ipc::json).map(crate::wire::Payload::Json) };
    for argument in &function.sig.inputs {
        let FnArg::Typed(input) = argument else {
            panic!("unsupported self in {name}")
        };
        let Pat::Ident(field) = &*input.pat else {
            panic!("unbound input in {name}")
        };
        let Type::Path(ty) = &*input.ty else {
            panic!("unsupported command argument in {name}")
        };
        let key = field.ident.to_string().to_lower_camel_case();
        let kind = ty.path.segments.last().unwrap().ident.to_string();
        inputs.push(match kind.as_str() {
            "AppHandle" => quote!(app.clone()),
            "State" => quote!(app.state()),
            "Call" => quote!(cx.call()),
            "Channel" => quote!(cx.channel()),
            "Request" if ty.path.segments.iter().any(|s| s.ident == "ipc") => quote!(cx.request()?),
            _ => quote!(cx.argument(#key)?),
        });
    }
    let mut binary = ResponseType::default();
    binary.visit_return_type(&function.sig.output);
    if binary.0 {
        response = match name.as_str() {
            "read_workspace_chats"
            | "read_saved_chats"
            | "read_sync_state_chats"
            | "read_checkpoint_chats" => quote! { and_then(crate::ipc::Response::raw) },
            "read_chat_image" | "read_tool_output_model_file" => {
                quote! { map(crate::ipc::Response::base64) }
            }
            _ => panic!("A binary response needs an explicit transport: {name}"),
        };
    }
    quote! {
        #name => {
            Box::pin(#path(#(#inputs),*)).await.#response
        }
    }
}

fn write(path: &Path, bytes: impl AsRef<[u8]>) {
    if fs::read(path).is_ok_and(|previous| previous == bytes.as_ref()) {
        return;
    }
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

// Preserve line numbers in imported modules. Diagnostics and panics then point at the
// same lines in the source tree. Only actual macro attributes are removed, never code
// examples, strings or tests which happen to name them.
fn omit(source: &str, ranges: Vec<Range<usize>>) -> String {
    let mut result = String::new();
    let mut at = 0;
    for range in ranges {
        result.push_str(&source[at..range.start]);
        result.extend(source[range.clone()].matches('\n').map(|_| '\n'));
        at = range.end;
    }
    result.push_str(&source[at..]);
    result
}

fn without_commands(source: &str, file: &syn::File) -> String {
    let mut omit_ranges = vec![];
    for item in &file.items {
        if let Item::Fn(f) = item {
            for attr in f.attrs.iter().filter(|a| is_command(a)) {
                assert!(
                    matches!(attr.meta, syn::Meta::Path(_)),
                    "review new command options"
                );
                omit_ranges.push(attr.span().byte_range());
            }
        }
    }
    let mut result = source.to_owned();
    for range in omit_ranges.into_iter().rev() {
        result.replace_range(range, "/* Registered by studio-host. */");
    }
    result
}

fn guard(text: &mut String, name: &str, check: &str) {
    let parsed = syn::parse_file(text).unwrap();
    let mut matches = parsed.items.iter().filter_map(|item| match item {
        Item::Fn(f) if f.sig.ident == name => Some(f),
        _ => None,
    });
    let function = matches
        .next()
        .unwrap_or_else(|| panic!("Missing boundary {name}"));
    assert!(matches.next().is_none(), "Duplicate boundary {name}");
    let at = function.block.brace_token.span.open().byte_range().end;
    text.insert_str(at, check);
}

// A QA inventory can only invoke an explicit, absolute test executable. Check
// the start site inside each function and stop the build on upstream changes.
fn inventory_boundary(text: &mut String, name: &str) {
    let parsed = syn::parse_file(text).unwrap();
    let scopes = parsed
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Fn(f) if f.sig.ident == name => Some(f.block.span().byte_range()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(scopes.len(), 1, "Review WSL boundary {name}");
    let span = scopes[0].clone();
    let mut body = text[span.clone()].to_owned();
    replace_once(
        &mut body,
        r#"tokio::process::Command::new("wsl.exe")"#,
        "tokio::process::Command::new(crate::runtime::inventory_program()?)",
    );
    text.replace_range(span, &body);
}

/// Protect the installed-account verification boundary in the projection. Fail closed
/// if an upstream provider changes the command or permission decisions being guarded.
fn replace_once(text: &mut String, from: &str, to: &str) {
    assert_eq!(
        text.matches(from).count(),
        1,
        "Review provider boundary {from:?}"
    );
    *text = text.replace(from, to);
}

#[path = "authority_build.rs"]
mod authority;
#[path = "isolation_build.rs"]
mod isolation;
#[path = "linux_build.rs"]
mod linux;
#[path = "plugins_build.rs"]
mod plugins;
#[path = "sharing_build.rs"]
mod sharing;
#[path = "terminal_build.rs"]
mod terminal;
#[path = "transfer_build.rs"]
mod transfer;

fn installed_commands(text: &mut String) {
    guard(text,"search_dirs"," if let Some(dir) = crate::profile::cli_directory() { return vec![dir.to_owned()]; } else if crate::installed::active() { return crate::installed::search_dirs(); }");
    guard(text,"resolve"," crate::authority::check()?; crate::terminal::check(provider)?; if crate::installed::active() && !crate::installed::account(provider) { return Err(\"Choose a local terminal account.\".into()); }");
    replace_once(text, "pub(crate) fn renewal_lock(&self) -> Option<PathBuf> {",
        "pub(crate) fn renewal_lock(&self) -> Option<PathBuf> { if crate::installed::active() && self.provider == \"claude\" && self.wsl.is_none() { return crate::installed::renewal_lock(); }");
    for signature in [
        "fn capabilities(&self, studio_tools: bool) -> String {",
        "pub fn gemini_system_prompt(&self, studio_tools: bool) -> String {",
    ] {
        replace_once(text,signature,&format!("{signature} if crate::installed::active() {{ return crate::installed::GUIDANCE.into(); }}"));
    }
    // Keep the existing compiler-checked session IDs, stdin transport, cwd and
    // decoder. Replace only the parts opting in to tools and external actions.
    replace_once(text, "if request.tools_enabled() {\n                // The CLI's own feature defaults",
        "if crate::installed::active() { crate::installed::chat_command(&mut c, request, runtime)?; } else if request.tools_enabled() {\n                // The CLI's own feature defaults");
    replace_once(text, "if request.tools_enabled() {\n                c.args([\n                    \"--replay-user-messages\",",
        "if request.tools_enabled() && !crate::installed::active() {\n                c.args([\n                    \"--replay-user-messages\",");
    replace_once(text, "if request.tools_enabled() {\n                if request.agent.plan_mode {",
        "if crate::installed::active() { crate::installed::chat_command(&mut c, request, runtime)?; } else if request.tools_enabled() {\n                if request.agent.plan_mode {");
    replace_once(text, "if request.uses_gemini_acp() {\n                // A chat's session",
        "if crate::installed::active() { crate::installed::chat_command(&mut c, request, runtime)?; } else if request.uses_gemini_acp() {\n                // A chat's session");
}

/// Preserve the 1.x save and collision semantics. The adapter changes only the
/// names passed by tempfile to Windows' direct move and attribute APIs.
fn persist_paths(text: &mut String) {
    if !text.contains(".persist(") && !text.contains(".persist_noclobber(") {
        return;
    }
    #[derive(Default)]
    struct Calls(Vec<(Range<usize>, String)>);
    impl Visit<'_> for Calls {
        fn visit_expr_method_call(&mut self, node: &syn::ExprMethodCall) {
            if node.method == "persist" || node.method == "persist_noclobber" {
                assert_eq!(node.args.len(), 1, "Review file publication arguments");
                assert!(
                    matches!(*node.receiver, syn::Expr::Path(_)),
                    "Review file publication receiver"
                );
                let receiver = &node.receiver;
                let method = &node.method;
                let start = receiver.span().byte_range().start;
                let end = node.paren_token.span.open().byte_range().end;
                self.0.push((
                    start..end,
                    format!("crate::durable::{method}({},", quote!(#receiver)),
                ));
            }
            syn::visit::visit_expr_method_call(self, node);
        }
    }
    let mut found = Calls::default();
    found.visit_file(&syn::parse_file(text).expect("Read publication calls"));
    for (span, replacement) in found.0.into_iter().rev() {
        text.replace_range(span, &replacement);
    }
}

// Keep the inherited relay and its OS-protected storage intact. A temporary
// revision failure must not turn into a full workspace read or a rejected key.
fn relay_pairing(text: &mut String) {
    *text = text.replace("\r\n", "\n");
    let status = "let status = response.status();\n    let bytes = read_body(&mut response).await?;\n    Ok((status,";
    replace_once(
        text,
        status,
        r#"let status = response.status();
    if matches!(status.as_u16(), 401 | 403 | 404) {
        return Ok((status, None));
    }
    if matches!(status.as_u16(), 408 | 425 | 429 | 500..=599) {
        return Err("Cannot reach the relay. Try again shortly.".into());
    }
    let bytes = read_body(&mut response).await?;
    Ok((status,"#,
    );

    // resume() can answer from memory. The bridge verifies that connection
    // through relay_request before syncing. Reverse proxies often send HTML
    // or close a non-success response without a body. Only these identity
    // statuses are decided by the headers alone, including the v1 fallback.
    replace_once(
        text,
        "let status = response.status().as_u16();",
        r#"let status = response.status().as_u16();
    if method == "GET" && matches!(path, "v1/state/revision" | "v1/state")
        && matches!(status, 401 | 403 | 404 | 408 | 425 | 429 | 500..=599)
    {
        return Ok(json!({"status": status, "body": null}));
    }"#,
    );

    // Unit tests exercise exactly the connect/resume/disconnect functions on
    // a temporary profile with an in-memory test backend. The original
    // credential module and its own platform tests remain unchanged.
    replace_once(
        text,
        "mod credentials;",
        r#"mod credentials;
#[cfg(not(test))]
use self::credentials as pairing_store;
#[cfg(test)]
mod pairing_store {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/pairing_test.rs"));
}"#,
    );
    for action in ["save", "load", "remove"] {
        replace_once(
            text,
            &format!("credentials::{action}("),
            &format!("pairing_store::{action}("),
        );
    }
}

fn mirror(from: &Path, to: &Path) {
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let file = entry.path();
        let output = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            mirror(&file, &output);
        } else if file.extension().is_some_and(|s| s == "rs") {
            let mut text = fs::read_to_string(&file).unwrap();
            // The original tests inspect their own source, the original manifest and fixtures.
            text = text.replace(
                "env!(\"CARGO_MANIFEST_DIR\")",
                "env!(\"STUDIO_BACKEND_DIR\")",
            );
            if text.contains("tauri::command") {
                text = without_commands(&text, &syn::parse_file(&text).unwrap());
            }
            terminal::mirror(&file, &mut text);
            isolation::mirror(&file, &mut text);
            linux::mirror(&file, &mut text);
            transfer::mirror(&file, &mut text);
            authority::mirror(&file, &mut text);
            if file.ends_with("src/plugins.rs") {
                plugins::mirror(&mut text);
            }
            if file.ends_with("src/linking.rs") {
                sharing::mirror(&mut text);
            }
            // An explicitly selected CLI fixture directory is exhaustive. Refuse managed
            // distributions too, since a WSL launch would bypass the native search path.
            match file.file_name().and_then(|n| n.to_str()) {
                // The inherited Windows fixture records each input while Rust
                // may be reading its log. PowerShell Add-Content intermittently
                // abandons that stream (0x80070057), killing a healthy fake CLI.
                // Append exactly one UTF-8 line with shared reads, preserving
                // all of the upstream assertions and failure propagation.
                Some("runner_claude_tests.rs") => replace_once(
                    &mut text,
                    "Add-Content -LiteralPath $settingsLog -Value $line",
                    "[System.IO.File]::AppendAllText($settingsLog, $line + [Environment]::NewLine)",
                ),
                Some("server.rs") if file.ends_with("src/server.rs") => {
                    // Recheck synthetic credential paths after a key rotation.
                    replace_once(&mut text,
                        "fn read_pairing(server: &Server) -> Result<(String, String), String> {",
                        r#"fn read_pairing(server: &Server) -> Result<(String, String), String> {
                            if let Some(dir) = crate::profile::cli_directory() {
                                validate(server, Some(dir))?;
                            }"#);
                    text.push_str("\ninclude!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/src/service.rs\"));\n");
                }
                Some("relay.rs") if file.ends_with("src/relay.rs") => {
                    relay_pairing(&mut text);
                    // A service restore reads the service file again, including
                    // after the owner has replaced a rejected pairing key.
                    replace_once(&mut text, "if let Some((_, url, _, _)) = state", r#"if crate::server::active() {
                        *state.connection.lock().map_err(|_| "Relay state failed")? = None;
                    }
                    if let Some((_, url, _, _)) = state"#);
                }
                Some("worktrees.rs") => repository(&mut text, false),
                Some("wsl.rs") if file.ends_with("src/wsl.rs") => {
                    inventory_boundary(&mut text,"list");
                    inventory_boundary(&mut text,"installations");
                }
                Some("cli_updates.rs") => {
                    inventory_boundary(&mut text,"install_in");
                    // The scheduled path has no request frame, so it must also
                    // acquire the lease before changing any provider binary.
                    guard(&mut text, "check", " if !crate::profile::live_cli_updates() || crate::server::active() { return fixture_updates::check(app, forced).await; } let Ok(_lease) = crate::client::updates::admit(\"check_cli_updates\") else { return snapshot(app); };");
                    text.push_str("\nmod fixture_updates { include!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/src/profile/update_fixture.rs\")); }\n");
                }
                Some("chats.rs") if from.ends_with("worktrees") => repository(&mut text, true),
                Some("imports.rs") => import_history(&mut text),
                Some("codex.rs") if from.ends_with("imports") => replace_once(
                    &mut text, "fn thread(value: &Value,", "pub(crate) fn thread(value: &Value,"),
                Some("claude.rs") if from.ends_with("imports") => {
                    history_build::claude(&mut text);
                    guard(&mut text, "sessions", " if !crate::profile::revisions::history(&root.join(\"projects\")) { return Vec::new(); }");
                    guard(&mut text, "desktop_roots", " if crate::profile::cli_directory().is_some() { return Vec::new(); }");
                    replace_once(&mut text, "let Ok(files) = std::fs::read_dir(folder.path()) else {",
                        "if !crate::profile::revisions::history(&folder.path()) { continue; } let Ok(files) = std::fs::read_dir(folder.path()) else {");
                    replace_once(&mut text, "let Ok(metadata) = file.metadata() else {",
                        "if !crate::profile::revisions::file(&file.path()) { continue; } let Ok(metadata) = file.metadata() else {");
                },
                Some("sessions.rs") if file.ends_with("providers/sessions.rs") => {
                    history_build::sessions(&mut text);
                    transfer::sessions(&mut text);
                    text.push_str("\n#[cfg(all(test, windows))] #[test] fn windows_staging() {
                        crate::durable::check_staging(|source,target,id|transcript_snapshot(source,target,\"codex\",id,None).map(drop));
                    }\n");
                    // A transitive GPUI dependency enables preserve_order.
                    // 1.x serializes Value object keys alphabetically, including
                    // the nested ChatLocation. Typed message fingerprints must
                    // keep declaration order, so restrict this to JSON objects.
                    let identity = "fingerprint(&serde_json::json!({";
                    assert_eq!(text.matches(identity).count(), 3, "Review session identity fields");
                    text = text.replace(identity, "identity_object(serde_json::json!({");
                    replace_once(&mut text, "fn fingerprint(value: &impl Serialize)", "fn identity_object(mut value:serde_json::Value) -> Result<String,String> {
                        value.sort_all_objects();
                        fingerprint(&value)
                    }\nfn fingerprint(value: &impl Serialize)");
                }
                Some("undo.rs") => {
                    replace_once(&mut text, "let root = folder", "crate::profile::revisions::folder(&folder)?; let root = folder");
                    replace_once(&mut text, "let bytes = read(&path)?.ok_or(", "if !crate::profile::revisions::file(&path) { return Err(\"No complete Undo checkpoint is available on this computer for that response.\".into()); } let bytes = read(&path)?.ok_or(");
                    replace_once(&mut text, "if record.files.is_empty() {", "crate::profile::revisions::folder(&record.root)?; if record.files.is_empty() {");
                },
                Some("panics.rs") => {
                    assert_eq!(text.matches("at.file()").count(), 1);
                    text = text.replace("at.file()", "crate::source_file(at.file())");
                }
                Some("notifications.rs") => {
                    // The page names interim messages independently of a run's terminal
                    // event. Keep this authorization narrower than the other receipt kinds.
                    replace_once(&mut text,"event == \"terminal\"",
                        "event == \"terminal\" || (self.kind == Kind::Complete && event.strip_prefix(\"message:\").is_some_and(crate::receipts::message_key))");
                    replace_once(&mut text, "fn validate(&self) -> Result<(), String> {",
                        "pub(super) fn validate(&self) -> Result<(), String> {");
                },
                Some("pool.rs") => {
                    // An installed test's one built-in command needs its own
                    // process. Never share it with a normal prompt or steer.
                    replace_once(
                        &mut text,
                        r#""autoCompactTokens": request.agent.auto_compact_tokens,"#,
                        r#""autoCompactTokens": request.agent.auto_compact_tokens,
        "installedCompact": crate::installed::active() && crate::installed::literal_compact(request),"#,
                    );
                },
                Some("providers.rs") => {
                    text=text.replace("\r\n","\n");
                    installed_commands(&mut text);
                },
                Some("codex_chat.rs") => {
                    replace_once(&mut text, "\"sandbox\":\"danger-full-access\",\"ephemeral\":true,\"dynamicTools\":dynamic_tools(request, direct_waits)});",
                        "\"sandbox\":\"danger-full-access\",\"ephemeral\":true,\"dynamicTools\":dynamic_tools(request, direct_waits)}); if crate::installed::active() { params[\"sandbox\"] = json!(\"read-only\"); params[\"approvalPolicy\"] = json!(\"never\"); params[\"dynamicTools\"] = json!([]); }");
                },
                Some("gemini_acp.rs") => {
                    guard(&mut text,"agent_request"," if crate::installed::active() && value[\"method\"] == \"session/request_permission\" { return json!({\"jsonrpc\":\"2.0\",\"id\":value[\"id\"],\"result\":{\"outcome\":{\"outcome\":\"cancelled\"}}}); }");
                    replace_once(&mut text,"let servers: Vec<Value> = server","let servers: Vec<Value> = server.as_ref().filter(|_| !crate::installed::active())");
                    replace_once(&mut text,"let mode = if request.agent.plan_mode","let mode = if crate::installed::active() || request.agent.plan_mode");
                },
                Some("profiles.rs") => {
                    guard(&mut text, "managed_distribution", " if crate::profile::cli_directory().is_some() || crate::installed::active() { return Err(\"No WSL in an isolated CLI test\".into()); }");
                    replace_once(&mut text,"let root = match connection[\"profile\"].as_str() {",
                    "if crate::installed::active() && (connection[\"profile\"] != \"existing\" || !connection[\"sharedContextConnectionId\"].is_null() || distribution.is_some()) { return Err(\"Choose a local terminal account.\".into()); } let root = match connection[\"profile\"].as_str() {");
                    guard(&mut text, "configure", " if crate::terminal::configure(command,provider) {return;} crate::profile::configure_login(command, provider);");
                    let create="std::fs::create_dir_all(&path).map_err(|_| \"Cannot prepare account profile\")";
                    assert_eq!(text.matches(create).count(), 2, "Review account storage changes");
                    text=text.replace(create,"crate::profile::create_account(&path).map_err(|_| \"Cannot prepare account profile\")");
                },
                Some("machine.rs") if file.ends_with("reservations/machine.rs") => {
                    // Account for the GPUI window and its children alongside the host,
                    // after a more specific chat or job association has had priority.
                    let check="if current.pid == app {";
                    assert_eq!(text.matches(check).count(),1,"Review process ownership changes");
                    text=text.replace(check,"if current.pid == app || crate::profile::owns_window(current.pid) {");
                },
                Some("folders.rs") => {
                    guard(&mut text, "environment_distribution", " if (crate::profile::cli_directory().is_some() || crate::installed::active()) && !crate::runtime::inventory_fixture() && environment_id != crate::profiles::installation(app)?.id { return Err(\"No WSL in an isolated CLI test\".into()); }");
                    guard(&mut text, "native_listing", " crate::profile::check_listing(&path)?;");
                    replace_once(&mut text,
                        r#"std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)"#,
                        "crate::profile::browser_home()");
                    replace_once(&mut text,"if !child.is_dir() {","if crate::profile::check_listing(&child).is_err() || !child.is_dir() {");
                    replace_once(&mut text,"(path.is_dir() && seen.insert(text.to_lowercase()))","(crate::profile::check_listing(&path).is_ok() && path.is_dir() && seen.insert(text.to_lowercase()))");
                }
                // The 1.x elevated process calculates *installed* LocalAppData. An isolated
                // profile can link with its own permissions or use reference sharing only.
                Some("linking.rs") => guard(&mut text, "request_permission", " if crate::profile::scoped() { return Err(\"Windows did not grant file links. Enable Developer Mode to share these files.\".into()); }"),
                _ => (),
            }
            persist_paths(&mut text);
            if file.ends_with("src/drafts.rs") {
                replace_once(
                    &mut text,
                    "crate::durable::persist(",
                    "crate::durable::persist_drafts(",
                );
            }
            write(&output, text);
        } else if file.ends_with("src/wsl-launch.sh") {
            linux::scripts(&file, &output);
        } else if file.extension().is_some_and(|s| s == "sh") {
            write(&output, fs::read(&file).unwrap());
        }
    }
}

mod history_build;
mod screen_values_build;

fn import_history(text: &mut String) {
    *text = text.replace("\r\n", "\n");
    guard(text, "transcript_in", " if !crate::profile::revisions::history(&root.join(\"projects\")) || !crate::profile::revisions::file(path) { return None; }");
    replace_once(text, "let environment = self.environment(source)?.clone();",
        "if !crate::profile::revisions::available(cwd) { return None; } let environment = self.environment(source)?.clone();");
    replace_once(text, "let file = std::fs::File::open(path).ok()?;",
        "if !crate::profile::revisions::image(&path) { return None; } let file = std::fs::File::open(path).ok()?;");
    history_build::imports(text);
    // A later source must never evict opaque keys that a person just selected
    // in a large listing. Refresh only this source, keeping its siblings intact.
    replace_once(
        text,
        "if catalog_entries.len() > 200_000 {\n            catalog_entries.clear();\n        }",
        "catalog_entries.retain(|_, entry| entry.source != source);",
    );
}

// Enforce the QA project's boundaries in the same implementation used by direct
// commands, remote jobs, startup cleanup and recreation before a new turn.
fn repository(text: &mut String, chat: bool) {
    *text = text.replace("\r\n", "\n");
    let check = if chat {
        replace_once(
            text,
            "crate::folders::validate_path(path, linux)",
            "crate::profile::repository::project(path)?; crate::folders::validate_path(path, linux)",
        );
        " crate::profile::repository::record(record.distribution.is_some(), &record.prefix, [&record.folder, &record.repository], [&record.root])?;"
    } else {
        guard(
            text,
            "create",
            " crate::profile::repository::project(&path)?;",
        );
        guard(text, "git", " crate::profile::repository::git(dir)?;");
        replace_once(
            text,
            "crate::folders::validate_path(folder, !cfg!(windows))?;",
            "crate::profile::repository::base(folder)?; crate::folders::validate_path(folder, !cfg!(windows))?;",
        );
        replace_once(
            text,
            ".folder\n        .filter(|folder| !folder.is_empty())",
            ".folder\n        .filter(|folder| !folder.is_empty() && crate::profile::repository::base(folder).is_ok())",
        );
        " crate::profile::repository::record(record.distribution.is_some(), &record.prefix, [&record.source, &record.top], record.worktrees.iter().map(|tree| &tree.root))?;"
    };
    guard(text, "save", check);
    replace_once(
        text,
        "    Ok(Some(record))",
        &format!("{check} Ok(Some(record))"),
    );
}

/// Keep only the independent part of a service that also owns the old window.
fn select(source: &Path, output: &Path, stem: &str, imports: &str, names: &[&str]) {
    let mut wanted = names.iter().copied().collect::<BTreeSet<_>>();
    let text = fs::read_to_string(source.join(format!("{stem}.rs"))).unwrap();
    let text = without_commands(&text, &syn::parse_file(&text).unwrap());
    let file = syn::parse_file(&text).unwrap();
    let mut result = imports.to_owned();
    for item in file.items {
        let ident = match &item {
            Item::Fn(f) => &f.sig.ident,
            Item::Const(c) => &c.ident,
            Item::Static(s) => &s.ident,
            Item::Struct(s) => &s.ident,
            _ => continue,
        };
        let id = ident.to_string();
        if !names.contains(&id.as_str()) {
            continue;
        }
        wanted.remove(id.as_str());
        result.push('\n');
        if stem == "watchdog" && matches!(id.as_str(), "SILENCE" | "DUMP_TIME") {
            // The feed's retention tests check these against desktop recovery timings.
            result.push_str("#[cfg(test)]\n");
        }
        result.push_str(&text[item.span().byte_range()]);
    }
    assert!(wanted.is_empty(), "Missing in {stem}: {wanted:?}");
    write(&output.join(format!("{stem}.rs")), result);
}

fn main() {
    let root = Path::new(&env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    let src = root.join("src-tauri/src");
    let build = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("legacy");
    let target = build.join("src-tauri/src");
    println!("cargo:rerun-if-changed={}", src.display());
    println!(
        "cargo:rustc-env=STUDIO_BACKEND_DIR={}",
        root.join("src-tauri").display()
    );
    for name in EXTRA {
        println!("cargo:rerun-if-changed={}", root.join(name).display());
        write(&build.join(name), fs::read(root.join(name)).unwrap());
    }
    mirror(&src, &target);
    for (file, boundary, expected) in [
        ("wsl.rs", "crate::runtime::inventory_program()?", 2),
        ("cli_updates.rs", "crate::runtime::inventory_program()?", 1),
        ("cli_updates.rs", "crate::profile::live_cli_updates()", 1),
        ("folders.rs", "crate::runtime::inventory_fixture()", 1),
    ] {
        let code = fs::read_to_string(target.join(file)).unwrap();
        assert_eq!(
            code.matches(boundary).count(),
            expected,
            "Review WSL boundary in {file}"
        );
    }
    // Exercise the original storage implementation at its existing test-only
    // failure points. The production step() and original crate stay untouched.
    let files = target.join("chat_files.rs");
    let source = fs::read_to_string(&files).unwrap();
    let step = "tests::STEPS.with(|steps| match steps.get() {";
    assert_eq!(
        source.matches(step).count(),
        1,
        "Review storage crash tests"
    );
    let mut source = source.replace(
        step,
        &format!("crate::interruption::boundary();\n    {step}"),
    );
    // A chat whose file returned between starts can be present in the
    // open read but still under "missing" in the on-disk manifest. Let
    // recovered::lookup check that exact old entry before the first save.
    let parsed = syn::parse_file(&source).expect("storage crash test adapter");
    let field = parsed
        .items
        .iter()
        .find_map(|item| match item {
            Item::Struct(item) if item.ident == "Listed" => item
                .fields
                .iter()
                .find_map(|field| field.ident.as_ref().filter(|name| *name == "missing")),
            _ => None,
        })
        .expect("Review recovered workspace entries");
    source.insert_str(field.span().byte_range().start, "pub(crate) ");
    write(&files, source);
    let file = target.join("workspace_file.rs");
    let source = fs::read_to_string(&file).unwrap();
    let lookup = "WORKSPACE.find(root, id).map_err(unreadable)";
    assert_eq!(source.matches(lookup).count(), 1, "Review workspace lookup");
    let source = source.replace(
        lookup,
        "crate::recovered::lookup(root, id, held.opened.as_ref()).map_err(unreadable)",
    );
    // Never unlink the old workspace until each required backup has
    // been completely published. Retain both 1.x names and their errors.
    let mut source = source.replace("\r\n", "\n");
    replace_once(
        &mut source,
        r#"if !backup.exists() {
                    std::fs::write(&backup, &bytes)
                        .map_err(|_| "Cannot keep the workspace before moving its images")?;
                }"#,
        r#"crate::legacy_backup::snapshot(&path, &backup)
                    .map_err(|_| "Cannot keep the workspace before moving its images")?;"#,
    );
    replace_once(
        &mut source,
        r#"if backup.exists() {
        return Ok(());
    }
    std::fs::hard_link(&path, &backup)
        .or_else(|_| std::fs::copy(&path, &backup).map(drop))
        // It is kept from now on, whenever it was written.
        .and_then(|()| std::fs::File::options().write(true).open(&backup))
        .and_then(|file| file.set_modified(SystemTime::now()))"#,
        "crate::legacy_backup::snapshot(&path, &backup)",
    );
    syn::parse_file(&source).expect("recovered workspace adapter");
    write(&file, source);
    screen_values_build::adapt(&target);
    // Shutdown permanently rejects later MCP calls. A failed installer must
    // leave the running desktop usable, so share only the retirement body.
    let calls = target.join("screens/mcp.rs");
    let source = fs::read_to_string(&calls).unwrap();
    let cancel = "self.closing.cancel();";
    assert_eq!(
        source.matches(cancel).count(),
        1,
        "Review screen session retirement"
    );
    let source = source.replace(cancel, &format!(
        "{cancel}\n        self.retire_for_update().await;\n    }}\n    pub(crate) async fn retire_for_update(&self) {{"
    ));
    syn::parse_file(&source).expect("screen session retirement");
    write(&calls, source);
    let text = fs::read_to_string(src.join("lib.rs")).unwrap();
    let lib = syn::parse_file(&text).unwrap();
    let mut registry = Registry::default();
    registry.visit_file(&lib);
    assert!(!registry.paths.is_empty(), "1.x registry is missing");
    let mut parsed = BTreeMap::new();
    let mut arms = String::new();
    for (name, path) in &registry.paths {
        let source = if path.segments.len() == 1 {
            &lib
        } else {
            let module = path.segments.first().unwrap().ident.to_string();
            parsed.entry(module.clone()).or_insert_with(|| {
                syn::parse_file(&fs::read_to_string(src.join(format!("{module}.rs"))).unwrap())
                    .unwrap()
            })
        };
        let function = source
            .items
            .iter()
            .find_map(|item| match item {
                Item::Fn(f) if f.sig.ident == name.as_str() && f.attrs.iter().any(is_command) => {
                    Some(f)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("No matching command definition for {name}"));
        arms.push_str(&dispatch(path, function).to_string());
        arms.push('\n');
    }
    // Keep the actual command bodies, validators, locks and cleanup routines.
    let remove = lib
        .items
        .iter()
        .filter(|item| match item {
            Item::Fn(f) => f.sig.ident == "run",
            Item::Mod(m) => DESKTOP.contains(&m.ident.to_string().as_str()),
            Item::Use(u) => matches!(&u.tree, syn::UseTree::Path(p) if p.ident == "tauri"),
            _ => false,
        })
        .map(|item| item.span().byte_range())
        .collect();
    let selected = omit(&text, remove);
    let mut entry = without_commands(&selected, &syn::parse_file(&selected).unwrap());
    terminal::entry(&mut entry);
    let sent = "let sent = sent::Sent::of(request.body());";
    assert_eq!(
        entry.matches(sent).count(),
        5,
        "Review the raw request handlers"
    );
    entry = entry.replace(sent, "let sent = request.into_sent();");
    // These modules also contain the 1.x installed-profile and service entry points.
    // Keep their own tests intact. The scoped host deliberately never calls them.
    for (module, lints) in [
        ("startup", "dead_code, unused_imports"),
        ("linking", "dead_code"),
        ("server", "dead_code"),
    ] {
        let declaration = format!("mod {module};");
        assert_eq!(entry.matches(&declaration).count(), 1);
        entry = entry.replace(&declaration, &format!("#[allow({lints})] {declaration}"));
    }
    let names = registry.paths.keys();
    entry.push_str(&quote!(pub const COMMANDS: &[&str] = &[#(#names),*];).to_string());
    entry.push_str("\nasync fn dispatch(mut cx: crate::ipc::Invocation) -> Result<crate::wire::Payload,String> {\nlet app = cx.app.clone();\nmatch cx.name.as_str() {\n");
    entry.push_str(&arms);
    entry.push_str("_ => Err(\"Unrecognized native command\".into()),\n}\n}\n");
    write(&target.join("entry.rs"), entry);

    select(
        &src,
        &target,
        "appearance",
        "use serde::{Serialize,Deserialize}; use std::collections::BTreeMap;",
        &[
            "Font",
            "UNREADABLE",
            "installed_fonts",
            "listed",
            "installed",
            "family",
            "fontconfig",
            "LIST_FONTS",
        ],
    );
    select(&src, &target, "watchdog", "use serde::Serialize; use std::{path::Path,sync::{Mutex,PoisonError},time::Duration}; use crate::window_health;", &[
        "OPEN_CHAT", "REOPEN", "set_open_chat", "page_started", "reopen_chat", "SILENCE", "DUMP_TIME",
        "KEEP_REPORTS", "prune", "is_report", "save", "millis", "now_ms", "rfc3339", "stamp",
    ]);
    select(
        &src,
        &target,
        "window_recovery",
        "use std::time::Duration;",
        &["ANSWER", "ENDING", "LONGEST"],
    );
    select(&src, &target, "window_health", "", &["RECORD"]);

    // Reuse the physical-destination guard with the explicit profile directory. The
    // 1.x public entry point computes an installed app's LocalAppData path instead.
    let startup_path = target.join("startup.rs");
    let mut startup = fs::read_to_string(&startup_path).unwrap();
    assert_eq!(startup.matches("fn verify_root(").count(), 1);
    startup = startup.replace("fn verify_root(", "pub(super) fn verify_root(");
    startup.push_str("\n#[cfg(windows)] pub(crate) fn verify_profile(root: &std::path::Path) -> Result<(), &'static str> { windows::verify_root(root) }\n");
    write(&startup_path, startup);
}
