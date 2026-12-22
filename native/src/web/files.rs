//! What the pages load, all of it from this computer: the page that holds them (native/web, in
//! the binary), the sandboxed frames of visuals, artifacts and screens, and the images, models,
//! sounds and videos replies show, from where the core keeps them, by the same addresses as in
//! 1.x's window.
use crate::client::Client;
use agent_studio_core::{App as Core, artifacts, chat_images, tool_output};
use http::Response;

/// Where the page that holds the others is.
pub const HOST: &str = "http://studio-app.localhost/";
/// The addresses answered here. Everything else is the network's, which only an artifact's page
/// may reach, and only the hosts its policy names.
pub const ADDRESSES: [&str; 4] = [
    HOST,
    "http://studio-artifact.localhost/",
    "http://studio-file.localhost/",
    "http://studio-image.localhost/",
];
/// The page that holds the others runs its own script alone, and shows only what the app serves.
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: http://studio-file.localhost http://studio-image.localhost; font-src 'self' data:; media-src blob: http://studio-file.localhost; connect-src 'self' data: blob:; frame-src http://studio-artifact.localhost; object-src 'none'; base-uri 'none'; form-action 'none'";

/// The files of native/web/dist, by their paths there (build.rs).
static PAGE: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/web.rs"));

/// Whether this build holds the page, which node scripts/native-web.mjs makes.
pub fn built() -> bool {
    !PAGE.is_empty()
}

fn page(path: &str) -> Response<Vec<u8>> {
    let path = match path.trim_start_matches('/') {
        "" => "index.html",
        path => path,
    };
    let Ok(at) = PAGE.binary_search_by(|(name, _)| (*name).cmp(path)) else {
        return refused(404, "There is no such file.");
    };
    let kind = match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    };
    answer(200, kind, PAGE[at].1.to_vec())
}

fn answer(status: u16, kind: &str, body: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header("Content-Type", kind)
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .header("Content-Security-Policy", POLICY)
        .body(body)
        .expect("constant headers")
}

fn refused(status: u16, reason: &str) -> Response<Vec<u8>> {
    answer(status, "text/plain; charset=utf-8", reason.into())
}

/// The bytes at `address`, or part of them for a player that asks for a `range`. None of it
/// without the app behind the window, as in a picture check, but the pages themselves.
pub async fn read(
    client: Option<Client>,
    address: &str,
    range: Option<String>,
) -> Response<Vec<u8>> {
    let Ok(address) = address.parse::<http::Uri>() else {
        return refused(400, "This is no address.");
    };
    let path = address.path();
    let core: Option<&Core> = client.as_ref().map(Client::core);
    match (address.host().unwrap_or_default(), core) {
        ("studio-artifact.localhost", _) => artifacts::response(path),
        ("studio-app.localhost", _) => match (path.strip_prefix("/model/"), &client) {
            (Some(model), Some(client)) => read_model(client, model).await,
            _ => page(path),
        },
        ("studio-file.localhost", Some(core)) => tool_output::serve_other(core, path, range).await,
        ("studio-image.localhost", Some(core)) => chat_images::serve(core, path).await,
        _ => refused(404, "There is no such file."),
    }
}

/// The address of a model a reply shows, for its page.
pub fn model_address(run: &str, index: usize, tool: &str) -> String {
    format!("{HOST}model/{run}/{index}/{tool}")
}

async fn read_model(client: &Client, path: &str) -> Response<Vec<u8>> {
    let mut parts = path.splitn(3, '/');
    let (Some(run), Some(Ok(index)), Some(tool)) = (
        parts.next(),
        parts.next().map(str::parse::<usize>),
        parts.next(),
    ) else {
        return refused(400, "This names no model.");
    };
    let arguments = serde_json::json!({ "runId": run, "toolId": tool, "index": index });
    match client.read("read_tool_output_model_file", arguments).await {
        Ok(bytes) => answer(200, "application/octet-stream", bytes),
        Err(error) => refused(404, &error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(address: &str) -> (u16, String, String) {
        let answer = futures::executor::block_on(read(None, address, None));
        let header = |name: &str| {
            let value = answer.headers().get(name);
            value
                .map(|value| value.to_str().unwrap().to_owned())
                .unwrap_or_default()
        };
        (
            answer.status().as_u16(),
            header("Content-Type"),
            header("Content-Security-Policy"),
        )
    }

    #[test]
    fn the_page_runs_its_own_script_and_frames_the_sandbox_alone() {
        assert!(built(), "run node scripts/native-web.mjs");
        let (code, kind, policy) = status(HOST);
        assert_eq!((code, kind.as_str()), (200, "text/html; charset=utf-8"));
        assert!(policy.contains("script-src 'self';") && !policy.contains("https:"));
        assert!(policy.contains("frame-src http://studio-artifact.localhost;"));
        let script = PAGE.iter().find(|(name, _)| name.ends_with(".js")).unwrap();
        let (code, kind, _) = status(&format!("{HOST}{}", script.0));
        assert_eq!(
            (code, kind.as_str()),
            (200, "text/javascript; charset=utf-8")
        );
        assert_eq!(status(&format!("{HOST}../Cargo.toml")).0, 404);
        assert_eq!(status(&model_address("run", 0, "tool")).0, 404);
    }

    #[test]
    fn frames_keep_the_policies_1_x_gives_them() {
        let frame = status("http://studio-artifact.localhost/");
        assert_eq!(frame.2, artifacts::FRAME_CSP);
        let page = status("http://studio-artifact.localhost/page");
        assert_eq!(page.2, artifacts::PAGE_CSP);
        // Nothing of a reply's is there without the app.
        assert_eq!(status("http://studio-file.localhost/run/0/tool").0, 404);
        assert_eq!(status("https://example.com/").0, 404);
    }
}
