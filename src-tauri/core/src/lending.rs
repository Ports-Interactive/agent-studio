//! A Windows account's Codex login, lent to the same account's separate Codex profiles in the
//! WSL distributions this computer manages through Codex's own host-managed login: a WSL
//! app-server signs in with the Windows login's access token (`account/login/start` with
//! `chatgptAuthTokens`) and asks for a fresh one when a request is refused
//! (`account/chatgptAuthTokens/refresh`). The Windows Codex supplies the token and renews it,
//! so it stays the only renewer, and nothing is written in WSL. Codex refuses a lent login from
//! a client whose `initialize` did not declare `experimentalApi`, so whatever borrows one
//! declares it.
//!
//! Claude profiles in WSL sign in through Claude Code's own login instead: no Claude
//! credential is read, copied or renewed by Agent Studio.
use crate::profiles::{self, Profile};
use base64::Engine;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};

/// A cached login is renewed when its access token has less than five minutes left.
const RENEW_WINDOW_MS: i64 = 5 * 60 * 1000;
const MAX_TOKEN: usize = 32 * 1024;

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

/// One read or renewal of a lender's login at a time.
fn lock_for(lender: &str) -> Arc<tokio::sync::Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = OnceLock::new();
    LOCKS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .entry(lender.into())
        .or_default()
        .clone()
}

/// The ChatGPT login a WSL Codex app-server borrows, as `account/login/start` parameters, and
/// when its access token expires. Only a ChatGPT login is lent; its account comes from the
/// token's own claims.
pub(crate) fn codex_params(status: &Value) -> Option<(Value, i64)> {
    if status["authMethod"] != "chatgpt" {
        return None;
    }
    let token = status["authToken"]
        .as_str()
        .filter(|t| !t.is_empty() && t.len() <= MAX_TOKEN && !t.chars().any(char::is_control))?;
    let payload = token.split('.').nth(1)?;
    let claims: Value = serde_json::from_slice(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(payload.trim_end_matches('='))
            .ok()?,
    )
    .ok()?;
    let auth = &claims["https://api.openai.com/auth"];
    let account = auth["chatgpt_account_id"]
        .as_str()
        .filter(|s| !s.is_empty())?;
    let plan = auth["chatgpt_plan_type"].as_str();
    let expires_at = claims["exp"].as_i64()?.checked_mul(1000)?;
    Some((
        json!({
            "type": "chatgptAuthTokens",
            "accessToken": token,
            "chatgptAccountId": account,
            "chatgptPlanType": plan,
        }),
        expires_at,
    ))
}

fn codex_cache() -> std::sync::MutexGuard<'static, HashMap<String, (Value, i64)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (Value, i64)>>> = OnceLock::new();
    CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The Windows account's ChatGPT login for a WSL Codex app-server to sign in with, read from
/// the Windows Codex. `renew` has it renew the login first, as after a refused request; a
/// login about to expire is renewed anyway.
pub async fn codex_login(lender: &Profile, renew: bool) -> Result<Value, String> {
    let fresh = |cache: &HashMap<String, (Value, i64)>| {
        cache
            .get(&lender.id)
            .filter(|(_, expires_at)| *expires_at > now() + RENEW_WINDOW_MS)
            .map(|(login, _)| login.clone())
    };
    if !renew {
        if let Some(login) = fresh(&codex_cache()) {
            return Ok(login);
        }
    }
    let lock = lock_for(&lender.id);
    let _reading = lock.lock().await;
    if !renew {
        if let Some(login) = fresh(&codex_cache()) {
            return Ok(login);
        }
    }
    let mut renew = renew;
    loop {
        let status = profiles::scope(
            lender.clone(),
            crate::cli_queries::codex(
                "getAuthStatus",
                json!({ "includeToken": true, "refreshToken": renew }),
                tokio_util::sync::CancellationToken::new(),
            ),
        )
        .await
        .map_err(|_| "This account's Windows Codex login could not be read. Sign in on Windows.")?;
        let (login, expires_at) = codex_params(&status).ok_or(
            "This account's Windows Codex login is not a ChatGPT login. Sign in on Windows.",
        )?;
        if !renew && expires_at <= now() + RENEW_WINDOW_MS {
            renew = true;
            continue;
        }
        codex_cache().insert(lender.id.clone(), (login.clone(), expires_at));
        return Ok(login);
    }
}

/// The account whose login this lender last lent.
pub fn lent_account(lender: &Profile) -> Option<String> {
    let cache = codex_cache();
    let (login, _) = cache.get(&lender.id)?;
    Some(login["chatgptAccountId"].as_str()?.into())
}

/// The Windows login a WSL Codex app-server of the current profile borrows, if it borrows one.
pub fn codex_lender() -> Option<Profile> {
    let profile = profiles::current();
    (profile.provider == "codex")
        .then_some(profile.lender)
        .flatten()
        .map(|lender| *lender)
}

/// Answers a WSL Codex app-server's `account/chatgptAuthTokens/refresh` with the Windows
/// login, renewed first.
pub async fn codex_refresh(lender: &Profile, request: &Value) -> Value {
    match codex_login(lender, true).await {
        Ok(login) => json!({ "id": request["id"], "result": {
            "accessToken": login["accessToken"],
            "chatgptAccountId": login["chatgptAccountId"],
            "chatgptPlanType": login["chatgptPlanType"],
        }}),
        Err(error) => json!({ "id": request["id"], "error": { "code": -32000, "message": error } }),
    }
}

/// A scripted Codex app-server for the tests of what borrows a login.
#[cfg(test)]
pub(crate) mod fixture {
    use super::*;
    use crate::providers::Executable;

    /// Has `lender` lend the login of this account.
    pub(crate) fn lend(lender: &Profile, account: &str) {
        let login = json!({ "type": "chatgptAuthTokens", "accessToken": "lent", "chatgptAccountId": account });
        codex_cache().insert(lender.id.clone(), (login, i64::MAX));
    }

    /// It takes a lent login as Codex 0.174.0 does, only from a client that declared
    /// `experimentalApi`, and answers nothing else until it is signed in.
    pub(crate) struct Codex(tempfile::TempDir);
    impl Codex {
        pub(crate) fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            std::fs::write(
                root.path().join("codex.cjs"),
                r#"
const fs=require('node:fs');
let experimental=false,signedIn=false;
require('node:readline').createInterface({input:process.stdin}).on('line',line=>{
 const q=JSON.parse(line); if(!q.id)return;
 fs.appendFileSync(process.argv[2],q.method+'\n');
 const answer=result=>console.log(JSON.stringify({id:q.id,result}));
 const refuse=message=>console.log(JSON.stringify({id:q.id,error:{code:-32600,message}}));
 if(q.method==='initialize') {experimental=q.params.capabilities?.experimentalApi===true;answer({});}
 else if(q.method==='account/login/start' && !experimental) refuse('account/login/start.chatgptAuthTokens requires experimentalApi capability');
 else if(q.method==='account/login/start') {
  signedIn=q.params.type==='chatgptAuthTokens' && q.params.accessToken==='lent';
  if(signedIn) answer({type:'chatgptAuthTokens'}); else refuse('invalid access token');
 }
 else if(!signedIn) refuse('codex account authentication required');
 else if(q.method==='account/rateLimits/read') answer({rateLimits:{primary:{usedPercent:11,windowDurationMins:10080}}});
 else if(q.method==='model/list') answer({data:[{model:'sol',displayName:'Sol',isDefault:true}],nextCursor:null});
 else refuse('unknown method');
});
"#,
            )
            .unwrap();
            Self(root)
        }
        fn path(&self, name: &str) -> String {
            self.0.path().join(name).to_string_lossy().into()
        }
        pub(crate) fn exe(&self) -> Executable {
            Executable {
                provider: "codex".into(),
                program: "node".into(),
                prefix: vec![self.path("codex.cjs"), self.path("requests")],
                wsl: None,
            }
        }
        /// The login it accepts.
        pub(crate) fn login(&self) -> Value {
            json!({ "type": "chatgptAuthTokens", "accessToken": "lent", "chatgptAccountId": "acct" })
        }
        /// The methods it was asked for, in order.
        pub(crate) fn requests(&self) -> Vec<String> {
            std::fs::read_to_string(self.path("requests"))
                .unwrap()
                .lines()
                .map(String::from)
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_codex_chatgpt_login_is_lent_with_the_account_its_token_names() {
        let claims = json!({
            "exp": 2_000_000_000_i64,
            "https://api.openai.com/auth": { "chatgpt_account_id": "acct", "chatgpt_plan_type": "pro" }
        });
        let token = format!(
            "header.{}.signature",
            base64::engine::general_purpose::URL_SAFE_NO_PAD
                .encode(serde_json::to_vec(&claims).unwrap())
        );
        let (login, expires_at) =
            codex_params(&json!({ "authMethod": "chatgpt", "authToken": token })).unwrap();
        assert_eq!(
            login,
            json!({ "type": "chatgptAuthTokens", "accessToken": token,
                    "chatgptAccountId": "acct", "chatgptPlanType": "pro" })
        );
        assert_eq!(expires_at, 2_000_000_000_000);
        // API keys, missing tokens and tokens without an account are never lent.
        assert!(codex_params(&json!({ "authMethod": "apikey", "authToken": token })).is_none());
        assert!(codex_params(&json!({ "authMethod": "chatgpt", "authToken": null })).is_none());
        assert!(
            codex_params(&json!({ "authMethod": "chatgpt", "authToken": "a.e30.b" })).is_none()
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "Opt-in: reads the limits and models of this computer's Codex login with the Codex of a WSL distribution (AGENT_STUDIO_TEST_DISTRO, else Ubuntu) in a throwaway profile; sends no message"]
    async fn codex_in_wsl_answers_queries_with_the_login_windows_lends_it() {
        let distro = std::env::var("AGENT_STUDIO_TEST_DISTRO").unwrap_or_else(|_| "Ubuntu".into());
        let namespace = format!("agent-studio-bridge-test-{}", uuid::Uuid::new_v4());
        let profile = Profile {
            id: uuid::Uuid::new_v4().to_string(),
            provider: "codex".into(),
            distribution: Some(distro.clone()),
            namespace: namespace.clone(),
            isolated: true,
            lender: Some(Box::new(Profile {
                id: uuid::Uuid::new_v4().to_string(),
                provider: "codex".into(),
                ..Default::default()
            })),
            ..Default::default()
        };
        let (limits, models) = profiles::scope(profile, async {
            let limits = crate::cli_queries::codex(
                "account/rateLimits/read",
                Value::Null,
                tokio_util::sync::CancellationToken::new(),
            )
            .await;
            (limits, crate::models::catalog("codex", None).await)
        })
        .await;
        // Codex ends in the background, and its profile goes once it has.
        while crate::providers::ending() {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        let mut cleanup = tokio::process::Command::new("wsl.exe");
        cleanup
            .args([
                "-d",
                &distro,
                "--exec",
                "bash",
                "-c",
                r#"case "$1" in agent-studio-bridge-test-*) rm -rf -- "$HOME/.local/share/$1";; *) exit 1;; esac"#,
                "cleanup",
                &namespace,
            ])
            .creation_flags(0x08000000);
        assert!(cleanup.status().await.unwrap().success());
        assert!(limits.unwrap()["rateLimits"].is_object());
        // A list Codex refused holds CLI default alone.
        assert!(models["codex"].len() > 1);
    }
}
