//! The caller supplies typed management actions, never a native path to an
//! arbitrary session, a shell line, headers, or an alternate request envelope.
//! Mirror the stricter of the transport schema and the owning CLI's checks.
use super::Status;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use studio_domain::Provider;

fn literal(v: &str) -> bool {
    !v.is_empty() && !v.chars().any(char::is_control)
}
fn plain(v: &str) -> bool {
    literal(v) && v.trim() == v
}
fn identifier(v: &str) -> bool {
    plain(v) && !v.starts_with('-')
}
fn name(v: &str) -> bool {
    identifier(v) && v != "agent_studio"
}
fn absolute(s: &str) -> bool {
    plain(s)
        && (s.starts_with('/')
            || s.starts_with(r"\\")
            || matches!(
                s.as_bytes(),
                [b'a'..=b'z' | b'A'..=b'Z', b':', b'/' | b'\\', ..]
            ))
}
fn web_url(value: &str) -> Option<Url> {
    let url = Url::parse(value).ok()?;
    (literal(value)
        && url.username().is_empty()
        && url.password().is_none()
        && url.host().is_some()
        && (url.scheme() == "https"
            || url.scheme() == "http"
                && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))))
    .then_some(url)
}
fn zip(value: &str) -> bool {
    plain(value)
        && web_url(value).is_some_and(|url| {
            url.scheme() == "https" && url.query().is_none() && url.fragment().is_none()
        })
}
pub(super) fn operation(id: &str) -> bool {
    id.len() == 36
        && [8, 13, 18, 23].iter().all(|&i| id.as_bytes()[i] == b'-')
        && studio_domain::uuid(id).is_ok()
}
pub(super) fn lines(s: &str) -> Vec<String> {
    s.lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Server {
    Http { url: String },
    Sse { url: String },
    Stdio { command: String, args: Vec<String> },
}
impl Server {
    fn valid(&self, provider: Provider) -> bool {
        match self {
            Self::Sse { .. } if provider != Provider::Claude => false,
            Self::Http { url } | Self::Sse { url } => {
                web_url(url).is_some_and(|u| u.fragment().is_none())
            }
            Self::Stdio { command, args } => literal(command) && args.iter().all(|v| literal(v)),
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Mcp {
    Status {},
    Login {
        name: String,
    },
    Authenticate {
        name: String,
    },
    Reconnect {
        name: String,
    },
    Toggle {
        name: String,
        enabled: bool,
    },
    Add {
        name: String,
        server: Server,
    },
    Logout {
        name: String,
    },
    Reload {},
    SetServers {
        servers: BTreeMap<String, Server>,
    },
    Poll {
        operation_id: String,
    },
    Cancel {
        operation_id: String,
    },
    Callback {
        operation_id: String,
        callback_url: String,
    },
}
impl Mcp {
    pub fn operation_id(&self) -> Option<&str> {
        match self {
            Self::Poll { operation_id }
            | Self::Cancel { operation_id }
            | Self::Callback { operation_id, .. } => Some(operation_id),
            _ => None,
        }
    }
    pub fn validate(&self, provider: Provider, chat: bool) -> Result<(), String> {
        use Mcp::*;
        if provider == Provider::Gemini {
            return Err("Unavailable for this agent.".into());
        }
        if provider != Provider::Claude
            && matches!(
                self,
                Login { .. }
                    | Toggle { .. }
                    | Reconnect { .. }
                    | SetServers { .. }
                    | Callback { .. }
            )
        {
            return Err("Only available for Claude.".into());
        }
        if provider != Provider::Codex && matches!(self, Reload {}) {
            return Err("Only available for Codex.".into());
        }
        if !chat && matches!(self, Toggle { .. } | Reconnect { .. } | SetServers { .. }) {
            return Err("Send a message first.".into());
        }
        if self.operation_id().is_some_and(|id| !operation(id)) {
            return Err("Invalid MCP operation.".into());
        }
        match self {
            Login { name: n }
            | Authenticate { name: n }
            | Toggle { name: n, .. }
            | Reconnect { name: n }
            | Add { name: n, .. }
            | Logout { name: n }
                if !name(n) =>
            {
                Err("Invalid or reserved MCP server name.".into())
            }
            Add { server, .. } if !server.valid(provider) => {
                Err("Use HTTPS or local HTTP, or a command with separate arguments.".into())
            }
            SetServers { servers }
                if servers.iter().any(|(n, s)| !name(n) || !s.valid(provider)) =>
            {
                Err(
                    "Use named HTTP, SSE, or stdio definitions. The agent_studio name is reserved."
                        .into(),
                )
            }
            Callback { callback_url, .. } if web_url(callback_url).is_none() => {
                Err("Invalid OAuth callback URL.".into())
            }
            _ => Ok(()),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Plugin {
    List {},
    Details {
        id: String,
    },
    Install {
        id: String,
    },
    Toggle {
        id: String,
        enabled: bool,
    },
    Uninstall {
        id: String,
    },
    Skill {
        path: String,
        enabled: bool,
    },
    Runtime {
        plugin_dirs: Vec<String>,
        plugin_urls: Vec<String>,
        skill_roots: Vec<String>,
    },
    Eval {
        id: String,
        operation_id: String,
        max_cost_usd: f64,
        trusted: bool,
    },
    Cancel {
        operation_id: String,
    },
}
impl Plugin {
    pub fn validate(&self, provider: Provider, chat: bool) -> Result<(), String> {
        use Plugin::*;
        if provider == Provider::Gemini {
            return Err("Unavailable for this agent.".into());
        }
        match self {
            Details{id}|Install{id}|Toggle{id,..}|Uninstall{id}|Eval{id,..} if !identifier(id)=>Err("Invalid plugin identifier.".into()),
            Skill{path,..} if provider!=Provider::Codex || !absolute(path)=>Err("Choose a Codex skill path.".into()),
            Runtime{..} if !chat=>Err("Send a message first.".into()),
            Runtime{plugin_dirs,plugin_urls,skill_roots} if
                !plugin_dirs.iter().chain(skill_roots).all(|s|absolute(s)) ||
                !plugin_urls.iter().all(|s|zip(s)) ||
                (provider==Provider::Codex&&(!plugin_dirs.is_empty()||!plugin_urls.is_empty())) ||
                (provider==Provider::Claude&&!skill_roots.is_empty())=> Err("Use absolute paths or public HTTPS zip URLs without credentials or query parameters.".into()),
            Eval{operation_id,max_cost_usd,trusted,..} if provider!=Provider::Claude || !operation(operation_id) ||
                !*trusted || !max_cost_usd.is_finite() || *max_cost_usd<=0.=>Err("Confirm trust and enter a positive USD budget.".into()),
            Cancel{operation_id} if !operation(operation_id)=>Err("Invalid evaluation operation.".into()),
            _=>Ok(()),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct PluginResult {
    pub plugins: Vec<PluginView>,
    pub message: String,
    pub details: Vec<String>,
    pub plugin_dirs: Vec<String>,
    pub plugin_urls: Vec<String>,
    pub skill_roots: Vec<String>,
}
#[derive(Deserialize)]
pub(super) struct PluginView {
    #[serde(default, rename = "builtIn")]
    pub built_in: bool,
    pub id: String,
    pub name: String,
    pub version: String,
    pub scope: String,
    pub enabled: Option<bool>,
}

#[derive(Deserialize)]
pub(super) struct Live {
    pub name: String,
    pub status: Status,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Stage {
    Complete,
    Pending,
    Failed,
    Cancelled,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct McpResult {
    pub status: Stage,
    pub message: String,
    pub operation_id: Option<String>,
    authorization_url: Option<String>,
    #[serde(default)]
    pub callback_allowed: bool,
    #[serde(default)]
    pub servers: Vec<Live>,
}
impl McpResult {
    pub fn pending(&self) -> Option<&str> {
        (self.status == Stage::Pending)
            .then(|| self.operation_id.as_deref().filter(|id| operation(id)))
            .flatten()
    }
    pub fn url(&self) -> Option<&str> {
        self.pending()?;
        self.authorization_url
            .as_deref()
            .filter(|u| web_url(u).is_some())
    }
    pub fn forget_operation(&mut self) {
        self.operation_id = None;
        self.authorization_url = None;
        self.callback_allowed = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Provider::{Claude, Codex, Gemini};
    use serde_json::{Value, json};
    fn valid_mcp(p: Provider, raw: Value) -> bool {
        serde_json::from_value::<Mcp>(raw).is_ok_and(|op| op.validate(p, true).is_ok())
    }
    fn valid_plugin(p: Provider, raw: Value) -> bool {
        serde_json::from_value::<Plugin>(raw).is_ok_and(|op| op.validate(p, true).is_ok())
    }
    #[test]
    fn rejects_unsafe_inputs_before_any_host_request() {
        for url in [
            "javascript:alert(1)",
            "file:///tmp/a",
            "http://remote.invalid/mcp",
            "https://user@host.invalid/a",
            "https://example.invalid/mcp#fragment",
        ] {
            assert!(!valid_mcp(
                Claude,
                json!({"kind":"add","name":"Docs","server":{"type":"http","url":url}})
            ));
        }
        assert!(!valid_mcp(
            Claude,
            json!({"kind":"add","name":"Docs","server":{"type":"http","url":"https://example.invalid","headers":{"extra":"field"}}})
        ));
        assert!(!valid_mcp(
            Codex,
            json!({"kind":"reload","threadId":"other"})
        ));
        for n in ["-all", "agent_studio", "a\nb", " docs", ""] {
            assert!(!valid_mcp(Claude, json!({"kind":"authenticate","name":n})));
            assert!(!valid_mcp(
                Claude,
                json!({"kind":"setServers","servers":{(n):{"type":"http","url":"https://example.invalid"}}})
            ));
        }
        for id in ["../file", "SKILL.md", "n:/a\nb"] {
            assert!(!valid_plugin(
                Codex,
                json!({"kind":"skill","path":id,"enabled":false})
            ));
        }
        assert!(!valid_plugin(
            Claude,
            json!({"kind":"install","id":"--all"})
        ));
        assert!(!valid_plugin(
            Claude,
            json!({"kind":"toggle","id":"x","enabled":true,"command":"arbitrary"})
        ));
        assert!(!valid_plugin(
            Claude,
            json!({"kind":"runtime","pluginUrls":["https://example.invalid/a.zip?query=private"],"pluginDirs":[],"skillRoots":[]})
        ));
        assert!(!valid_plugin(Gemini, json!({"kind":"list"})));
    }
    #[test]
    fn structured_parameters_keep_every_argument_and_path() {
        let raw = json!({"kind":"add","name":"Docs","server":{"type":"stdio","command":"node","args":["literal $(no-shell)","with spaces"]}});
        assert!(valid_mcp(Claude, raw.clone()));
        let parsed: Mcp = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(serde_json::to_value(parsed).unwrap(), raw);
        let mut servers = BTreeMap::new();
        for i in 0..45 {
            servers.insert(
                format!("server-{i}"),
                Server::Stdio {
                    command: format!("/tools/{}", "x".repeat(5000)),
                    args: vec!["a".repeat(100); 70],
                },
            );
        }
        assert!(Mcp::SetServers { servers }.validate(Claude, true).is_ok());
        let roots = vec![format!("/skills/{}", "x".repeat(5000)); 20];
        assert!(
            Plugin::Runtime {
                plugin_dirs: vec![],
                plugin_urls: vec![],
                skill_roots: roots
            }
            .validate(Codex, true)
            .is_ok()
        );
        assert!(lines("a\r\n\n b \n").eq(&["a", "b"]));
        for s in [
            r"C:\Project\skill",
            r"\\wsl.localhost\Ubuntu\skills",
            "/usr/local/skills",
        ] {
            assert!(absolute(s))
        }
    }
    #[test]
    fn evaluations_require_opt_in_and_positive_budget_of_any_size() {
        let id = studio_domain::new_id();
        for (trusted, amount, valid) in [
            (false, 1., false),
            (true, 0., false),
            (true, -1., false),
            (true, 0.00001, true),
            (true, 500., true),
        ] {
            let op = json!({"kind":"eval","id":"demo@local","operationId":id,"maxCostUsd":amount,"trusted":trusted});
            assert_eq!(valid_plugin(Claude, op.clone()), valid);
            assert!(!valid_plugin(Codex, op));
        }
    }
    #[test]
    fn redirects_are_transient_selected_operation_inputs() {
        let id = studio_domain::new_id();
        for url in [
            format!("http://localhost:8123/callback?code={}", "c".repeat(10_000)),
            "http://[::1]:4321/".into(),
            "https://example.invalid/callback".into(),
        ] {
            assert!(valid_mcp(
                Claude,
                json!({"kind":"callback","operationId":id,"callbackUrl":url})
            ));
            assert!(!valid_mcp(
                Codex,
                json!({"kind":"callback","operationId":id,"callbackUrl":url})
            ));
        }
        for url in [
            "javascript:1",
            "http://host.invalid/callback",
            "https://user@host.invalid",
            "http://localhost/ok\n",
        ] {
            assert!(!valid_mcp(
                Claude,
                json!({"kind":"callback","operationId":id,"callbackUrl":url})
            ));
            let response: McpResult = serde_json::from_value(
                json!({"status":"pending","message":"go","operationId":id,"authorizationUrl":url}),
            )
            .unwrap();
            assert!(response.pending().is_some() && response.url().is_none());
        }
        assert!(!valid_mcp(
            Claude,
            json!({"kind":"callback","operationId":"foreign","callbackUrl":"http://localhost"})
        ));
    }
}
