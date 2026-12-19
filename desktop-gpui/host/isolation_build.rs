//! Keep profile activation and session ownership coupled to the 1.x schema.
use super::replace_once;
use std::path::Path;

fn checked(text: &mut String, before: &str, after: &str) {
    let line = |s: &str| {
        if text.contains("\r\n") {
            s.replace('\n', "\r\n")
        } else {
            s.to_owned()
        }
    };
    replace_once(text, &line(before), &line(after));
}

pub(super) fn mirror(file: &Path, text: &mut String) {
    if file.ends_with("src/profiles.rs") {
        checked(
            text,
            "    Ok(Profile {\n        id: id.into(),",
            "    let chosen = Profile {\n        id: id.into(),",
        );
        checked(text,
            "        shared_error,\n        lender,\n    })",
            "        shared_error,\n        lender,\n    };\n    crate::isolation::activate(data,&chosen,connection,&local.id)?;\n    Ok(chosen)");
    } else if file.ends_with("src/linking.rs") {
        replace_once(
            text,
            "            if linked_of(kind, &root, &source) {",
            r#"
            let transitions = crate::isolation::transitions(&root);
            let mut active = transitions.lock().unwrap_or_else(|p|p.into_inner());
            if let Err(reason)=active.authorize_links(kind,&root,&source) {
                return State::Unlinked(reason);
            }
            if linked_of(kind, &root, &source) {"#,
        );
    } else if file.ends_with("src/providers/sessions.rs") {
        let value = r#"fingerprint(&serde_json::json!({
            "connection": profile.id, "profile": profile.root, "isolated": profile.isolated,
            "inheritedProfile": inherited_profile(provider),
        }))"#;
        checked(
            text,
            &format!("account: {value}?,"),
            "account: profile_account(&profile,provider)?,",
        );
        replace_once(
            text,
            "fn valid(record: &Record) -> bool {",
            &format!(
                r#"
pub(crate) fn profile_account(profile:&crate::profiles::Profile,provider:&str) -> Result<String,String> {{
    {value}
}}
pub(crate) fn bound_lineage(bytes:&[u8]) -> Option<(Option<String>,Vec<String>,bool)> {{
    let record:Record = serde_json::from_slice(bytes).ok()?;
    valid(&record).then(||((record.version==2).then(||record.account.clone()),record.lineage(),record.received))
}}
fn valid(record: &Record) -> bool {{"#
            ),
        );
    }
}
