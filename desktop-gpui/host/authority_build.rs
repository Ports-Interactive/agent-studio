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
        text.push_str(
            r#"
#[cfg(all(test, windows))]
mod binding_tests {
    use super::*;
    include!(concat!(env!("CARGO_MANIFEST_DIR"),"/src/authority/binding_test.rs"));
}
"#,
        );
    } else if file.ends_with("src/providers.rs") {
        replace_once(
            text,
            "    pub fn command(&self) -> Command {",
            r#"    pub fn command(&self) -> Command {
        if crate::authority::check().is_err(){return Command::new("");}"#,
        );
    } else if file.ends_with("src/sign_in.rs") {
        pending_sign_ins(text);
    } else if file.ends_with("src/mcp.rs") {
        pending_mcp(text);
    } else if file.ends_with("src/lending.rs") {
        lending(text);
    } else if file.ends_with("src/live_usage.rs") {
        live_usage(text);
        resets(text);
    } else if file.ends_with("src/cli_queries.rs") {
        delivery(text);
    } else if file.ends_with("src/usage.rs") {
        usage(text);
    } else if file.ends_with("src/pool.rs") {
        pool(text);
    }
}

fn pool(text: &mut String) {
    replace_once(
        text,
        "    pub fn alive(&mut self) -> bool {",
        r#"
    pub(crate) fn account_active(&self)->bool{self.authority.current()}
    pub fn alive(&mut self) -> bool {"#,
    );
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

fn pending_sign_ins(text: &mut String) {
    replace_once(
        text,
        "Ended::Connected => (Phase::Connected, String::new()),",
        r#"Ended::Connected => {
            if entry.view.provider=="codex" && !entry.cancel.is_cancelled() {
                entry.authority.signed_in(&entry.account);
            }
            (Phase::Connected, String::new())
        },"#,
    );
    let fixture = "    fn codex_cli(outcome: &str) -> (Executable, tempfile::TempDir) {";
    replace_once(text, fixture, &format!("    include!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/src/authority/lender_sign_in_test.rs\"));\n{fixture}"));
    replace_once(
        text,
        "struct Entry {",
        "struct Entry { authority: crate::authority::Scope,",
    );
    replace_once(
        text,
        "        let mut replaced = vec![];",
        r#"
        let authority=crate::authority::Scope::capture();
        if !authority.current(){cancel.cancel();return vec![];}
        let mut replaced = vec![];"#,
    );
    checked(
        text,
        "            Entry {\n                view: View {",
        "            Entry {\n                authority,\n                view: View {",
    );
    replace_once(
        text,
        "        self.gone(&replaced).await;",
        r#"        self.gone(&replaced).await;
        if cancel.is_cancelled() || crate::authority::check().is_err(){
            self.entries.lock().unwrap().remove(&id);
            return Err(CANCELLED.into());
        }"#,
    );
    checked(text,"        if cancel.is_cancelled() {\n            flow.kill(&start.exe).await;",
        "        if cancel.is_cancelled() || crate::authority::check().is_err(){\n            flow.kill(&start.exe).await;");
    let available = ".filter(|entry| entry.view.url.is_some())";
    assert_eq!(
        text.matches(available).count(),
        2,
        "Review sign-in retention"
    );
    *text = text.replace(
        available,
        ".filter(|entry| entry.authority.current() && entry.view.url.is_some())",
    );
    replace_once(
        text,
        "            let mut input = input.lock().await;",
        r#"
            let mut input = input.lock().await;
            if !self.entries.lock().unwrap().get(id).is_some_and(|entry|entry.authority.current()){
                return Err(ENDED.into());
            }"#,
    );
    replace_once(
        text,
        "    /// The sign-ins this app owns,",
        r#"
    /// End just the ticket associated with a removed connection or permission.
    pub(crate) fn cancel_revoked(&self){
        for entry in self.entries.lock().unwrap().values(){
            if !entry.authority.current(){entry.cancel.cancel();}
        }
    }
    /// The sign-ins this app owns,"#,
    );
}

fn pending_mcp(text: &mut String) {
    replace_once(
        text,
        "struct Operation {",
        "struct Operation { authority: crate::authority::Scope,",
    );
    replace_once(
        text,
        "        let mut registry = state.0.lock().await;",
        r#"
        let mut registry = state.0.lock().await;
        crate::authority::check()?;"#,
    );
    checked(text,"            Operation {\n                scope,",
        "            Operation {\n                authority: crate::authority::Scope::capture(),\n                scope,");
    replace_once(
        text,
        "            if operation.scope != scope {",
        "            if !operation.authority.current() || operation.scope != scope {",
    );
    replace_once(
        text,
        "            if pending.process.is_none() {",
        r#"
            if !operation.authority.current(){return Err("This MCP sign-in ended. Start again.".into())}
            if pending.process.is_none() {"#,
    );
    replace_once(
        text,
        "            let mut pending = if all {",
        r#"
            let revoked=!operation.authority.current();
            let mut pending = if all || revoked {"#,
    );
    replace_once(
        text,
        "            if all || pending.process.is_none() {",
        "            if all || revoked || pending.process.is_none() {",
    );
    replace_once(text,"            if bound.as_deref() != Some(process.session_id.as_str())",
        "            if !process.account_active() || bound.as_deref() != Some(process.session_id.as_str())");
}

// Bind usage snapshots, parked-process notifications and cached polls to the
// process-local lifetime of their account. The serialized protocol is unchanged.
fn live_usage(text: &mut String) {
    checked(
        text,
        "    borrowed: Mutex<HashMap<String, Option<String>>>,",
        "    borrowed: crate::authority::BorrowedLogins,",
    );
    checked(
        text,
        r#"        self.borrowed.lock().is_ok_and(|mut borrowed| {
            let last = borrowed.insert(profile.id.clone(), account.clone());
            account.is_some() && last.is_none_or(|last| last == account)
        })"#,
        "        self.borrowed.own_sign_in(profile, account)",
    );
    checked(
        text,
        r#"pub struct Update {"#,
        r#"pub struct Update {
    #[serde(skip)]
    login: crate::authority::UsageLogin,"#,
    );
    checked(
        text,
        r#".and_then(|m| m.get(connection).map(|u| u.revision))"#,
        r#".and_then(|m| m.get(connection).filter(|u| u.login.current()).map(|u| u.revision))"#,
    );
    checked(
        text,
        r#".filter(|u| crate::usage::now().saturating_sub(u.snapshot.checked_at) < 180)"#,
        r#".filter(|u| u.login.current() && crate::usage::now().saturating_sub(u.snapshot.checked_at) < 180)"#,
    );
    checked(
        text,
        r#"    fn observe(&self, profile: &Profile, provider: &str, value: &Value, at: u64) -> Option<Update> {"#,
        r#"    pub(crate) fn observe(&self, profile: &Profile, provider: &str, value: &Value, at: u64) -> Option<Update> {
        if !crate::authority::Scope::may_report(profile) {return None;}"#,
    );
    checked(
        text,
        r#"        self.update(&profile.id, provider, value, at)"#,
        r#"        self.for_profile(profile, provider, value, at)"#,
    );
    checked(
        text,
        r#"    fn update(&self, connection: &str, provider: &str, value: &Value, at: u64) -> Option<Update> {"#,
        r#"    #[cfg(test)]
    fn update(&self, connection: &str, provider: &str, value: &Value, at: u64) -> Option<Update> {
        self.for_profile(&Profile { id:connection.into(), ..Default::default() }, provider, value, at)
    }
    fn for_profile(&self, profile:&Profile, provider: &str, value: &Value, at: u64) -> Option<Update> {
        let connection=profile.id.as_str();
        let login=profile.permit.login();"#,
    );
    checked(
        text,
        r#"        let mut updates = self.updates.lock().ok()?;"#,
        r#"        let mut updates = self.updates.lock().ok()?;
        if !crate::authority::Scope::may_report(profile) {return None;}
        if updates.get(connection).is_some_and(|old| !old.login.current()) {
            updates.remove(connection);
        }"#,
    );
    checked(
        text,
        r#"            epoch: self.epoch.clone(),"#,
        r#"            login:login.clone(),
            epoch: login.epoch(&self.epoch).to_owned(),"#,
    );
    checked(
        text,
        r#"            app.state::<crate::usage::UsageState>()
                .invalidate(&profile.id);
            let _ = app.emit("studio-account-update", update);"#,
        r#"            if update.login.current() && crate::authority::Scope::may_report(&profile) {
                app.state::<crate::usage::UsageState>().invalidate(&profile.id);
                let _ = app.emit("studio-account-update", update);
            }"#,
    );
}

fn resets(text: &mut String) {
    checked(text, "    attempts: tokio::sync::Mutex<HashMap<(String, String), Option<String>>>,",
        "    attempts: tokio::sync::Mutex<HashMap<(String, String), crate::authority::ResetAttempt>>,");
    checked(text, "            update.account_changed = update.revision + 1;",
        "            update.account_changed = update.revision + 1;\n            login.account_changed();");
    checked(text, "    let connection = crate::profiles::current().id;",
        "    let owner = crate::authority::ResetOwner::capture();\n    let connection = crate::profiles::current().id;");
    checked(
        text,
        "    match action {\n        Action::WorkspaceMessages",
        "    owner.check()?;\n    match action {\n        Action::WorkspaceMessages",
    );
    checked(
        text,
        r#"            if let Some(Some(outcome)) = attempts.get(&key) {
                return Ok(json!({"outcome":outcome}));
            }"#,
        r#"            owner.check()?;
            if let Some(prior) = attempts.get(&key) {
                if let Some(outcome) = prior.replay(&owner)? {
                    return Ok(json!({"outcome":outcome}));
                }
            }"#,
    );
    checked(
        text,
        "attempts.insert(key.clone(), None);",
        "attempts.insert(key.clone(), crate::authority::ResetAttempt::new(owner.clone(), None));",
    );
    checked(
        text,
        "crate::cli_queries::codex_reset(&idempotency_key, retry, &sent).await",
        "crate::cli_queries::codex_reset(&idempotency_key, retry, &sent, &owner).await",
    );
    checked(text,"attempts.insert(key, Some(outcome.into()));",
        "attempts.insert(key, crate::authority::ResetAttempt::new(owner.clone(), Some(outcome.into())));\n            owner.check()?;");
}

// Keep the owner with the existing idempotency key and sent flag. The
// original read-only preflight and consume still use a single subprocess.
fn delivery(text: &mut String) {
    checked(text, "pub async fn codex_reset(key: &str, retry: bool, sent: &AtomicBool)",
        "pub async fn codex_reset(key: &str, retry: bool, sent: &AtomicBool, owner: &crate::authority::ResetOwner)");
    checked(
        text,
        "Some((key, retry, sent)),",
        "Some((key, retry, sent, owner)),",
    );
    checked(
        text,
        "reset: Option<(&str, bool, &AtomicBool)>,\n)",
        "reset: Option<(&str, bool, &AtomicBool, &crate::authority::ResetOwner)>,\n)",
    );
    checked(
        text,
        "reset: Option<(&str, bool, &AtomicBool)>,\n    login:",
        "reset: Option<(&str, bool, &AtomicBool, &crate::authority::ResetOwner)>,\n    login:",
    );
    checked(
        text,
        "if let Some((key, retry, sent)) = reset {",
        "if let Some((key, retry, sent, owner)) = reset {",
    );
    checked(text,"                    sent.store(true, Ordering::Relaxed);",
        "                    owner.check()?;\n                    sent.store(true, Ordering::Relaxed);");
    checked(
        text,
        "Some((&key, retry, &sent)),",
        "Some((&key, retry, &sent, &crate::authority::ResetOwner::capture())),",
    );
}

fn usage(text: &mut String) {
    checked(
        text,
        r#"    let connection = crate::profiles::current().id;"#,
        r#"    let profile = crate::profiles::current();
    let connection = profile.id;
    let login = profile.permit.login();"#,
    );
    checked(
        text,
        r#"    let key = format!(
        "{}:{location}:{provider}:{model}",
        crate::profiles::current().id
    );"#,
        r#"    let key = login.cache_key(&connection, &location, provider, model)?;"#,
    );
    checked(
        text,
        r#"            return Ok(cached);"#,
        r#"            login.check()?;
            return Ok(cached);"#,
    );
    checked(
        text,
        r#"    let mut cache = state.cache.lock().map_err(|_| "Usage cache failed")?;"#,
        r#"    let mut cache = state.cache.lock().map_err(|_| "Usage cache failed")?;
    login.check()?;"#,
    );
}

fn lending(text: &mut String) {
    replace_once(text, "let fresh = |cache: &HashMap<String, (Value, i64)>| {",
        "let loan=crate::authority::Loan::capture(lender); loan.check()?; let fresh = |cache: &HashMap<String, (Value, i64)>| {");
    checked(
        text,
        "cache\n            .get(&lender.id)",
        "loan.get(cache)",
    );
    replace_once(
        text,
        "let _reading = lock.lock().await;",
        "let _reading = lock.lock().await; loan.check()?;",
    );
    checked(
        text,
        "loop {\n        let status = profiles::scope(",
        "loop {\n        loan.check()?; let status = profiles::scope(",
    );
    replace_once(
        text,
        "codex_cache().insert(lender.id.clone(), (login.clone(), expires_at));",
        "loan.insert(&mut codex_cache(),(login.clone(),expires_at))?;",
    );
    replace_once(
        text,
        "let (login, _) = cache.get(&lender.id)?;",
        "let (login, _) = crate::authority::Loan::capture(lender).get(&cache)?;",
    );
    replace_once(text,"codex_cache().insert(lender.id.clone(), (login, i64::MAX));",
        "crate::authority::Loan::capture(lender).insert(&mut codex_cache(),(login,i64::MAX)).unwrap();");
    text.push_str(
        r#"
pub(crate) fn retire_lender(id:&str, login:&crate::authority::UsageLogin) {
    let mut cache=codex_cache();
    login.retire_loan();
    cache.remove(&login.lender_key(id));
}
#[cfg(test)]
pub(crate) fn cached_lender(id:&str, login:&crate::authority::UsageLogin)->bool {
    codex_cache().contains_key(&login.lender_key(id))
}
"#,
    );
}
