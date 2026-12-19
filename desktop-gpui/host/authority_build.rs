//! Add account lifetime checks to the existing registry and CLI pool. Reuse
//! the original provider shutdown path, including Claude renewal handling.
use super::replace_once;
use std::path::Path;

fn checked(text: &mut String, before: &str, after: &str) {
    if text.contains("\r\n") {
        replace_once(
            text,
            &before.replace('\n', "\r\n"),
            &after.replace('\n', "\r\n"),
        );
    } else {
        replace_once(text, before, after);
    }
}

pub(super) fn mirror(file: &Path, text: &mut String) {
    if file.ends_with("src/saved.rs") {
        checked(
            text,
            r#"        let fleet = fleet.cloned().unwrap_or_default();
        lock(&FLEETS).insert(root.into(), (stamp, fleet));
    }
}"#,
            r#"
        {
            let mut cache=lock(&FLEETS);
            let fresh=fleet.unwrap_or(&Value::Null);
            if let Some((saved,previous))=cache.get_mut(root) {
                if previous==fresh {
                    *saved=stamp;
                    return;
                }
                crate::authority::publish(root,previous,fresh);
            }
            cache.insert(root.into(),(stamp,fresh.clone()));
        }
        crate::terminal::reconcile(root,fleet);
    }
}

/// The comparison and registration happen under the same cache lock used
/// to retire stale processes. No permission or filesystem operation may run
/// while it is held.
pub(crate) fn authorize(root:&Path,snapshot:&Value,id:&str)->Result<crate::authority::Permit,String>{
    if !crate::authority::tracking(root){return Ok(Default::default());}
    let cache=lock(&FLEETS);
    let (_,current)=cache.get(root).ok_or("The saved connection is unavailable.")?;
    crate::authority::permit(root,snapshot,current,id)
}"#,
        );
    } else if file.ends_with("src/profiles.rs") {
        replace_once(
            text,
            "pub struct Profile {",
            "pub struct Profile { pub(crate) permit:crate::authority::Permit,",
        );
        replace_once(text,"let terminal=crate::terminal::scoped_login(","let permit=crate::saved::authorize(data,fleet,id)?; let terminal=crate::terminal::scoped_login(");
        replace_once(
            text,
            "            distribution_owner,",
            "            permit, distribution_owner,",
        );
    } else if file.ends_with("src/providers.rs") {
        replace_once(
            text,
            "    pub fn command(&self) -> Command {",
            r#"    pub fn command(&self) -> Command {
        if crate::authority::check().is_err(){return Command::new("");}"#,
        );
    } else if file.ends_with("src/pool.rs") {
        pool(text);
    }
}

fn pool(text: &mut String) {
    replace_once(
        text,
        "pub struct Process {",
        "pub struct Process { authority: crate::authority::Scope,",
    );
    checked(text,"        let renewal = exe.renewal_lock();\n        Ok(Self {","        let renewal = exe.renewal_lock();\n        Ok(Self { authority: crate::authority::Scope::capture(),");
    replace_once(
        text,
        "            && self.fingerprint == fingerprint",
        "            && self.authority.current() && self.fingerprint == fingerprint",
    );
    replace_once(
        text,
        "        if parked.get(conversation)?.serial != serial {",
        r#"
        let process=parked.get(conversation)?;
        if process.serial!=serial || !process.authority.current() {"#,
    );
    checked(
        text,
        r#"            Ok(mut parked) => parked.insert(conversation.into(), process),
            Err(_) => Some(process),"#,
        r#"            Ok(mut parked) if process.authority.current()=>parked.insert(conversation.into(),process),
            _=>Some(process),"#,
    );
    replace_once(
        text,
        "    /// Drop processes that exited on their own,",
        r#"
    /// Remove exactly the parked children of invalidated profiles. A process
    /// in use by a running reply is checked when it returns to the pool.
    pub(crate) fn take_revoked(&self)->Vec<Process>{
        let mut parked=self.0.lock().unwrap_or_else(|p|p.into_inner());
        parked.extract_if(|_, process|!process.authority.current()).map(|(_,process)|process).collect()
    }
    /// Drop processes that exited on their own,"#,
    );
}
