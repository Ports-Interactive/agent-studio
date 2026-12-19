//! Keep the upstream account resolution, not a second command parser.
//! These narrow seams fail at build time if an upstream signature moves.
use super::replace_once;
use std::path::Path;

pub(super) fn mirror(file: &Path, text: &mut String) {
    if file.ends_with("src/providers.rs") {
        let separate = r#"profile.provider != "gemini" || profile.root.is_none()"#;
        assert_eq!(
            text.matches(separate).count(),
            2,
            "Review Antigravity account selection"
        );
        *text = text.replace(
            separate,
            &format!("profile.terminal.is_some() || {separate}"),
        );
        let console = "let script = login_script(&exe, directory);";
        replace_once(
            text,
            console,
            "let script=crate::terminal::console(login_script(&exe,directory))?;",
        );
    } else if file.ends_with("src/profiles.rs") {
        replace_once(
            text,
            "pub struct Profile {",
            "pub struct Profile { pub(crate) terminal: Option<crate::terminal::Login>,",
        );
        let root = r#"let root = match connection["profile"].as_str() {"#;
        replace_once(
            text,
            root,
            &format!(
                "let terminal=crate::terminal::scoped_login(&local.id,connection,provider,id,distribution.as_deref())?; {root}"
            ),
        );
        let isolated = r#"isolated: connection["profile"] == "isolated","#;
        replace_once(text, isolated, &format!("terminal, {isolated}"));
        let source = "resolve_in(namespace, local, data, fleet, provider, &source_id)";
        replace_once(
            text,
            source,
            &format!("{source}.and_then(crate::terminal::context_source)"),
        );

        let upstream = r#"// A lender that no longer resolves leaves the profile to its own login, as before.
    let lender = lender_id(fleet, local, connection, distribution.is_some(), provider)
        .and_then(|lender| resolve_in(namespace, local, data, fleet, provider, &lender).ok())
        .map(Box::new);"#;
        let managed = r#"let lender = if distribution.is_some() && provider=="codex" && connection["profile"]=="isolated" && terminal.is_none(){
        crate::authority::managed_lender(fleet,id,&permit,lender_id(fleet,local,connection,true,provider).as_deref(),
            |source| resolve_in(namespace,local,data,fleet,provider,source))?
    } else {None};"#;
        if text.contains("\r\n") {
            replace_once(
                text,
                &upstream.replace('\n', "\r\n"),
                &managed.replace('\n', "\r\n"),
            );
        } else {
            replace_once(text, upstream, managed);
        }
    } else if file.ends_with("src/plugins.rs") || file.ends_with("src/mcp.rs") {
        let check = if file.ends_with("src/mcp.rs") {
            "mcp_action"
        } else {
            "plugin_action"
        };
        let resolve =
            "let mut profile = crate::profiles::resolve(&app, &provider, Some(&connection_id))?;";
        replace_once(
            text,
            resolve,
            &format!("{resolve} crate::terminal::{check}(&profile,&action)?;"),
        );
    }
}

pub(super) fn entry(text: &mut String) {
    let login="let remote = remote.unwrap_or(false);\n    let profile = profiles::resolve(&app, &provider, connection_id.as_deref())?;";
    let login = if text.contains("\r\n") {
        login.replace('\n', "\r\n")
    } else {
        login.to_owned()
    };
    replace_once(
        text,
        &login,
        &format!("{login} crate::terminal::account_change(&profile)?;"),
    );
    let account = "profiles::scope(profile, live_usage::manage(&app, input)).await";
    replace_once(text,account,&format!("if !matches!(&input,live_usage::Action::WorkspaceMessages) {{ crate::terminal::account_change(&profile)?; }} {account}"));
}
