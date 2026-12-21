//! Agent Studio as a server, with no window (docs/RUST-MIGRATION.md, ticket 8): the app's core
//! alone, built without Tauri, so a server runs it with neither a webview nor a display. It is the
//! desktop app's server mode (`AGENT_STUDIO_SERVER=1`, src-tauri/core/src/server.rs) without the
//! window around it: the same settings from its service, the same data folder, and the same answers
//! to the programs that run it.
use agent_studio_core::{app, providers, reservations, server, session, startup};

/// The app this server is, whose data folder it keeps its chats in: the desktop app's
/// (src-tauri/tauri.conf.json), so either can run on the other's data. A QA build names its own as
/// it is built (`AGENT_STUDIO_SERVER_IDENTIFIER`, scripts/server-native-smoke.mjs), so it never
/// runs on the data of the app installed beside it.
const IDENTIFIER: &str = match option_env!("AGENT_STUDIO_SERVER_IDENTIFIER") {
    Some(identifier) => identifier,
    None => "com.vinicius.agentstudio",
};
const PRODUCT_NAME: &str = "Agent Studio";

// An allocation Windows refuses waits for memory rather than ending the server (memory.rs).
#[cfg(windows)]
#[global_allocator]
static ALLOCATOR: agent_studio_core::memory::Patient = agent_studio_core::memory::Patient;

fn main() {
    let first = std::env::args_os().nth(1);
    // Codex runs this program as its gate before a chat's shell commands, and a WSL distribution's
    // Antigravity as its MCP relay, as they run the desktop app (src-tauri/src/lib.rs).
    if first
        .as_ref()
        .is_some_and(|arg| arg == reservations::codex_gate::GATE_ARG)
    {
        std::process::exit(reservations::codex_gate::gate_main());
    }
    if first
        .as_ref()
        .is_some_and(|arg| arg == providers::gemini_mcp::RELAY_ARG)
    {
        std::process::exit(providers::gemini_mcp::relay_main());
    }
    // The service's settings leave the environment before any thread or process starts.
    server::init_always();
    // The VPS updater asks a release whether it runs as a server before deploying it.
    if std::env::args_os().skip(1).any(|arg| arg == server::CHECK) {
        println!("{}", server::CHECKED);
        return;
    }
    if let Err(message) = startup::verify(IDENTIFIER) {
        eprintln!("{message}");
        std::process::exit(1);
    }
    session::started();
    std::process::exit(server::serve(app::Config {
        identifier: IDENTIFIER.into(),
        product_name: Some(PRODUCT_NAME.into()),
    }));
}

#[cfg(test)]
mod tests {
    #[test]
    fn keeps_its_chats_where_the_desktop_app_does() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../tauri.conf.json");
        let config: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(config["identifier"], super::IDENTIFIER);
        assert_eq!(config["productName"], super::PRODUCT_NAME);
        assert_eq!(config["version"], env!("CARGO_PKG_VERSION"));
    }
}
