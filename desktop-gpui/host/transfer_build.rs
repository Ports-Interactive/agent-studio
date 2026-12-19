//! Keep the upstream binding, native fork, provider launch and validated
//! JSONL reader. The owning app supplies the optional local transfer choice.
use super::replace_once;
use std::path::Path;

pub(super) fn mirror(file: &Path, text: &mut String) {
    if file.ends_with("src/runner.rs") {
        *text = text.replace("\r\n", "\n");
        refusal_probe(text);
        replace_once(
            text,
            "session.prepare_transfer(&app, &request).await?;",
            r#"
        let prepared=session.prepare_transfer(&app,&request,&cancel,channel.as_ref()).await;
        if cancel.is_cancelled(){return Ok(("cancelled".into(), String::new()));}
        prepared?;"#,
        );
        replace_once(
            text,
            "} else if session.transcript_missing {",
            r#"
                    } else if session.saved_only {
                        let _ = channel.send(RunEvent::Progress {
                            id:"studio-session-bootstrap".into(),revision:1,
                            text:"Continuing from saved messages. Earlier tool results and compacted context are not carried over.".into(),
                        });
                    } else if session.transcript_missing {"#,
        );
    } else if file.ends_with("src/providers/gemini_acp.rs") {
        antigravity(text);
    } else if file.ends_with("src/context.rs") {
        *text = text.replace("\r\n", "\n");
        let signature = "pub(crate) async fn wsl_paths(\n    distribution: &str,\n    profile: &crate::profiles::Profile,\n    provider: &str,\n) -> Result<ContextPaths, String> {";
        replace_once(
            text,
            signature,
            &format!(
                r#"{signature}
    wsl_transfer_paths(distribution,profile,provider,false).await
}}
pub(crate) async fn wsl_transfer_paths(
    distribution:&str,profile:&crate::profiles::Profile,provider:&str,terminal:bool
)-> Result<ContextPaths,String> {{
    if terminal && (profile.terminal.is_none() || crate::profile::cli_directory().is_some() || crate::installed::active() || cfg!(test)) {{
        return Err("Terminal history is unavailable.".into());
    }}
"#
            ),
        );
        replace_once(
            text,
            "let config = if profile.isolated && !profile.linked() {",
            r#"
        let config=if terminal{
            // Only the approved transfer sees the same directory the
            // terminal's CLI uses. Context requests keep the private home.
            PathBuf::from(paths[if provider=="codex"{1}else{2}])
        }else if profile.isolated && !profile.linked() {"#,
        );
    }
}

pub(super) fn sessions(text: &mut String) {
    // Only 2.0 terminal bindings use this opaque account namespace. The
    // strict Record schema and every managed 1.x fingerprint remain intact.
    replace_once(
        text,
        "    Ok(Identity {\n        scope: scope(provider, location)?,",
        "    let terminal=profile.terminal.is_some(); let mut identity=Identity {\n        scope: scope(provider, location)?,",
    );
    replace_once(
        text,
        "        location: location_scope(provider, location)?,\n    })",
        r#"        location: location_scope(provider, location)?,
    };
    if terminal{identity.account.insert_str(0,"local-terminal:");}
    Ok(identity)"#,
    );

    replace_once(
        text,
        "    pub transcript_missing: bool,",
        "    pub transcript_missing:bool, pub saved_only:bool, pub(crate) recovery:Option<crate::terminal::transfer::recovery::Ledger>,",
    );
    replace_once(
        text,
        "            transcript_missing: false,",
        "            transcript_missing:false, saved_only:false,recovery:None,",
    );
    replace_once(
        text,
        "fn inherited_profile(provider: &str) -> Option<String> {",
        r#"fn inherited_profile(provider: &str) -> Option<String> {
        if let Some(login)=crate::terminal::transfer::login_key(){return Some(login);}"#,
    );
    replace_once(
        text,
        "let Ok(config) = crate::context::resolved_profile_root(exe).await else {",
        r#"
        // The CLI, not the disjoint private profile, resolves its own login's
        // transcript. Delegating login never grants a personal history scan.
        if crate::profiles::current().terminal.is_some() || crate::installed::active(){return false;}
        let Ok(config) = crate::context::resolved_profile_root(exe).await else {"#,
    );
    replace_once(
        text,
        "    pub async fn prepare_transfer(\n        &mut self,\n        app: &tauri::AppHandle,\n        request: &RunRequest,",
        r#"    pub async fn prepare_transfer(
        &mut self,app:&tauri::AppHandle,request:&RunRequest,cancel:&tokio_util::sync::CancellationToken,channel:Option<&crate::runner::EventSink>,"#,
    );
    replace_once(
        text,
        "        if let Some(cut) = self.cut.take() {",
        "        self.prepare_recovery(app,request,cancel,channel).await?;\n        if let Some(cut) = self.cut.take() {",
    );
    // Antigravity keeps conversations inside its own profile. Switching
    // never transfers a private transcript, but the history boundary is visible.
    replace_once(
        text,
        r#"if request.agent.provider == "gemini" {
            self.transfer_from = None;
            self.switched_account = false;
            return Ok(());"#,
        r#"if request.agent.provider == "gemini" {
            self.transfer_from = None;
            self.switched_account = false;
            self.saved_only = true;
            return Ok(());"#,
    );
    // Resolve identity first. Do not probe the private shadow directory as
    // a stand-in for the terminal account's projects or sessions.
    replace_once(
        text,
        "async fn source_profile(\n    app: &tauri::AppHandle,\n    request: &RunRequest,\n    scope: &str,\n) -> Result<Option<PathBuf>, String> {",
        r#"async fn source_selection(
    app:&tauri::AppHandle,request:&RunRequest,scope:&str,
)->Result<Option<crate::profiles::Profile>,String>{"#,
    );
    replace_once(
        text,
        r#"                return crate::profiles::scope(variant, async {
                    crate::context::native_profile_root(provider).await
                })
                .await
                .map(Some);"#,
        "                return Ok(Some(variant));",
    );
    replace_once(
        text,
        "        let source = source_profile(app, request, &previous.scope)\n            .await?",
        r#"        let original = source_selection(app, request, &previous.scope).await?;
        if original.is_none() && request.account_switch && previous.account.starts_with("local-terminal:"){
            // Revoking access to the source never gives access to the
            // destination. Even saved-message replay needs a local choice.
            use crate::terminal::transfer::{choose,Choice};
            match choose(app,crate::terminal::transfer::Origin::Session(None),request,cancel,channel).await?{
                Choice::Replay=>{self.replay_instead();return Ok(());}
                Choice::Copy(_)=>return Err("This source is no longer available.".into()),
            }
        }
        let original=original"#,
    );
    replace_once(
        text,
        r#"        let target = crate::context::native_profile_root(provider).await?;
        // Accounts linked"#,
        r#"
        let snapshot=if original.terminal.is_some() && selected.terminal.is_some(){
            // Two aliases of the same resolved CLI on this computer.
            self.resume_here(&previous);
            return Ok(());
        }else if original.terminal.is_some() || selected.terminal.is_some(){
            use crate::terminal::transfer::{choose,Choice};
            let authorized=match choose(app,crate::terminal::transfer::Origin::Session(Some(original)),request,cancel,channel).await?{
                Choice::Replay=>{self.replay_instead();return Ok(());}
                Choice::Copy(permission)=>permission,
            };
            let locations=authorized.resolve().await?;
            let id=previous.id.clone();
            crate::panics::spawn_blocking_tokio(move ||copy_once(&locations,&id)).await
                .map_err(|_|"Cannot copy the native transcript.")??
        }else{
        let source=crate::profiles::scope(original,async{crate::context::native_profile_root(provider).await}).await?;
        let target = crate::context::native_profile_root(provider).await?;
        // Accounts linked"#,
    );
    replace_once(
        text,
        "        let snapshot = snapshot_off_thread(source, target, provider, &previous.id, None).await?;",
        "        snapshot_off_thread(source,target,provider,&previous.id,None).await? };",
    );
    replace_once(
        text,
        r#"            self.record.id = previous.id.clone();
            self.resumed = true;
            self.instructions_changed = true;
            self.pages_rule_changed = previous.before_pages_rule();
            self.reservations_rule_changed = previous.before_reservations_rule();
            self.withdraw_sub_agents(previous.before_sub_agents_rule());
            self.unconfirmed_message = (!previous.received).then_some(previous.history.len() - 1);"#,
        "            self.resume_here(&previous);",
    );
    // Unlike Claude, Codex forks by thread ID, never by path. A private
    // shadow cannot supply a rollout to a delegated terminal login.
    replace_once(
        text,
        "return self.prepare_import(app, request, import).await;",
        r#"if request.agent.provider == "codex" && crate::profiles::current().terminal.is_some(){
                return self.terminal_import(app,request,import,cancel,channel).await;
            }
            return self.prepare_import(app, request, import).await;"#,
    );
    // A Claude cut may come from a different account. A CLI login by
    // itself must never authorize an automatic read of a personal transcript.
    replace_once(
        text,
        "        let Ok(target) = crate::context::native_profile_root(provider).await else {",
        r#"
        if provider=="claude" && crate::profiles::current().terminal.is_some(){return;}
        let Ok(target) = crate::context::native_profile_root(provider).await else {"#,
    );
    replace_once(
        text,
        r#"                source_profile(app, request, &record.scope)
                    .await
                    .ok()
                    .flatten()"#,
        r#"
                match source_selection(app, request, &record.scope).await {
                    Ok(Some(source)) if source.terminal.is_none()=>crate::profiles::scope(source,async{crate::context::native_profile_root(provider).await}).await.ok(),
                    _=>None,
                }"#,
    );
    replace_once(
        text,
        "    let size = file.metadata().map_err(|_| unreadable)?.len();",
        r#"    same_file(file,record)
}
fn same_file(file:File,record:&Transcript)->Result<bool,String>{
    use std::io::{BufReader, Read};
    let unreadable="Cannot inspect the existing native transcript";
    let size = file.metadata().map_err(|_| unreadable)?.len();"#,
    );
    replace_once(
        text,
        "fn same_history(existing: &Path, record: &Transcript) -> Result<bool, String> {\n    use std::io::{BufReader, Read};",
        "fn same_history(existing: &Path, record: &Transcript) -> Result<bool, String> {",
    );
    replace_once(
        text,
        "BufReader::new(File::open(record.copy.path()).map_err(|_| unreadable)?)",
        "BufReader::new(record.copy.reopen().map_err(|_| unreadable)?)",
    );
    text.push_str(
        "\ninclude!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/src/terminal/transfer/copy.rs\"));\n",
    );
}

fn refusal_probe(text: &mut String) {
    let persistent =
        "let persistent = claude_visualizer && (request.native_session.is_some() || adopted);";
    replace_once(
        text,
        persistent,
        &format!(
            "{persistent}\n    let mut refusal=crate::terminal::transfer::recovery::Probe::new(request,!reused && persistent);"
        ),
    );
    replace_once(
        text,
        "Some(Line::Err(line)) => {",
        "Some(Line::Err(line)) => { refusal.stderr(&line);",
    );
    replace_once(
        text,
        "if claude_visualizer {\n                        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) {",
        r#"if claude_visualizer {
                        let parsed=serde_json::from_str::<serde_json::Value>(&line);
                        refusal.output(parsed.as_ref().ok());
                        if let Ok(value) = parsed {"#,
    );
    for point in [
        r#"let diagnostic = format!("{} {}", diagnostics, decoder.failure.unwrap_or_default()).to_lowercase();"#,
        r#"break Err(provider_error(&format!("{diagnostics} {failure}")).into());"#,
    ] {
        replace_once(
            text,
            point,
            &format!(
                "if let Some(error)=refusal.failure(&cancel){{break Err(error);}}\n                    {point}"
            ),
        );
    }
}

// Keep the upstream loop, quota messages, error text, notifications and
// genuine lost-session recovery. A new ACP error branch needs review.
fn antigravity(text: &mut String) {
    *text = text.replace("\r\n", "\n");
    replace_once(
        text,
        r#"if step == Step::Resume {
                            if let Some(native) = request.native_session.as_mut() {
                                native.resume_refused();"#,
        r#"if step == Step::Resume && value.get("result").is_none() && request.native_session.as_ref()
                            .is_some_and(|native| session_missing(error,native.id())) {
                            if let Some(native) = request.native_session.as_mut() {
                                native.resume_refused();"#,
    );
    replace_once(text,"if step == Step::Prompt {\n                            if let Some(text) = quota(error) {",
        "if matches!(step,Step::Prompt|Step::Resume) {\n                            if let Some(text) = quota(error) {");
    // Antigravity accepts a session/resume result without a sessionId.
    // Reject an absent result or an explicitly malformed ID before bind.
    replace_once(
        text,
        r#"let result = &value["result"];
                    pending = match step {"#,
        r#"let result = &value["result"];
                    if step==Step::Resume && (!result.is_object() || result.get("sessionId").is_some_and(|id| !id.is_string())) {
                        process.healthy=false;
                        return Err("Antigravity did not confirm the session. Try again.".into());
                    }
                    pending = match step {"#,
    );
    text.push_str("\ninclude!(concat!(env!(\"CARGO_MANIFEST_DIR\"),\"/src/terminal/transfer/antigravity.rs\"));\n");
}
