//! What the pages load, all of it from this computer: the page that holds them (native/web, in
//! the binary), the sandboxed frames of visuals, artifacts and screens, and the images, models,
//! sounds and videos replies show, from where the core keeps them, by the same addresses as in
//! 1.x's window.
use crate::client::Client;
use agent_studio_core::{App as Core, artifacts, chat_images, tool_output};
use http::Response;
use std::{
    collections::HashMap,
    sync::{
        Arc, LazyLock, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

/// Where the page that holds the others is. On a Mac each of these addresses is a scheme of its own,
/// `studio-app://localhost/` (webkit/serves.rs).
pub const HOST: &str = "http://studio-app.localhost/";
/// The addresses answered here. Everything else is the network's, which only an artifact's page
/// may reach, and only the hosts its policy names.
#[cfg(any(windows, test))]
pub const ADDRESSES: [&str; 4] = [
    HOST,
    "http://studio-artifact.localhost/",
    "http://studio-file.localhost/",
    "http://studio-image.localhost/",
];
/// The page that holds the others runs its own script alone, and shows only what the app serves.
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: studio-file: http://studio-file.localhost studio-image: http://studio-image.localhost; font-src 'self' data:; media-src 'self' blob: studio-file: http://studio-file.localhost; connect-src 'self' data: blob:; frame-src studio-artifact: http://studio-artifact.localhost; object-src 'none'; base-uri 'none'; form-action 'none'";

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

/// A file the window holds, such as another computer's.
#[derive(Clone)]
struct Held {
    bytes: Arc<[u8]>,
    kind: String,
}

static HELD: LazyLock<Mutex<HashMap<u64, Held>>> = LazyLock::new(Mutex::default);

/// A file the window holds itself, which its pages load for as long as this lives.
pub struct Lent(u64);

impl Lent {
    pub fn new(bytes: Vec<u8>, kind: impl Into<String>) -> Self {
        static MADE: AtomicU64 = AtomicU64::new(0);
        let id = MADE.fetch_add(1, Ordering::Relaxed);
        let held = Held {
            bytes: bytes.into(),
            kind: kind.into(),
        };
        let mut all = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        all.insert(id, held);
        Self(id)
    }

    pub fn address(&self) -> String {
        format!("{HOST}lent/{}", self.0)
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        let mut all = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        all.remove(&self.0);
    }
}

/// A lent file, or the part of it a player asks for.
fn read_lent(id: &str, range: Option<&str>) -> Response<Vec<u8>> {
    let held = id.parse().ok().and_then(|id: u64| {
        let all = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        all.get(&id).cloned()
    });
    let Some(Held { bytes, kind }) = held else {
        return refused(404, "There is no such file.");
    };
    // Whoever fetches a file whole names no range.
    if range.is_none() {
        return answer(200, &kind, bytes.to_vec());
    }
    let size = bytes.len();
    let Some((start, end)) = tool_output::files::requested_range(range, size as u64) else {
        return refused(416, "The file is shorter.");
    };
    let mut part = answer(206, &kind, bytes[start as usize..=end as usize].to_vec());
    let headers = part.headers_mut();
    headers.insert("Accept-Ranges", "bytes".parse().expect("a constant"));
    let place = format!("bytes {start}-{end}/{size}");
    headers.insert("Content-Range", place.parse().expect("numbers"));
    part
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
    let core: Option<&Core> = client.as_ref().and_then(Client::core);
    match (address.host().unwrap_or_default(), core) {
        ("studio-artifact.localhost", _) => artifacts::response(path),
        ("studio-app.localhost", _) => {
            if let Some(lent) = path.strip_prefix("/lent/") {
                return read_lent(lent, range.as_deref());
            }
            match (path.strip_prefix("/model/"), &client) {
                (Some(model), Some(client)) => read_model(client, model).await,
                _ => page(path),
            }
        }
        ("studio-file.localhost", Some(core)) => tool_output::serve_other(core, path, range).await,
        ("studio-image.localhost", Some(core)) => chat_images::serve(core, path).await,
        _ => refused(404, "There is no such file."),
    }
}

/// `text` as a part of an address, which a call's id may hold anything of.
fn escaped(text: &str) -> String {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte);
    text.bytes()
        .map(|byte| match plain(byte) {
            true => char::from(byte).to_string(),
            false => format!("%{byte:02X}"),
        })
        .collect()
}

fn unescaped(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        rest = after;
        if byte == b'%' {
            let (code, after) = rest.split_at_checked(2)?;
            bytes.push(u8::from_str_radix(std::str::from_utf8(code).ok()?, 16).ok()?);
            rest = after;
        } else {
            bytes.push(byte);
        }
    }
    String::from_utf8(bytes).ok()
}

/// The address of a model a reply shows, for its page.
pub fn model_address(run: &str, index: usize, tool: &str) -> String {
    format!("{HOST}model/{run}/{index}/{}", escaped(tool))
}

/// The address of a video or a sound a call on this computer kept, for its page.
pub fn file_address(run: &str, index: usize, tool: &str) -> String {
    format!(
        "http://studio-file.localhost/{run}/{index}/{}",
        escaped(tool)
    )
}

async fn read_model(client: &Client, path: &str) -> Response<Vec<u8>> {
    let mut parts = path.splitn(3, '/');
    let (Some(run), Some(Ok(index)), Some(tool)) = (
        parts.next(),
        parts.next().map(str::parse::<usize>),
        parts.next().and_then(unescaped),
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
        let frames = "frame-src studio-artifact: http://studio-artifact.localhost;";
        assert!(policy.contains(frames));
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
    fn any_call_has_an_address_of_its_own() {
        for tool in ["toolu_01Ab-9.x", "call 7/ä%2F"] {
            let address = model_address("run", 2, tool);
            let path = address.parse::<http::Uri>().unwrap().path().to_owned();
            let last = path.strip_prefix("/model/run/2/").unwrap();
            assert_eq!(unescaped(last).as_deref(), Some(tool));
        }
        assert_eq!(unescaped("%4"), None);
    }

    #[test]
    fn a_file_the_window_holds_is_read_whole_or_in_part_while_it_is_lent() {
        let lent = Lent::new((0..10).collect(), "audio/wav");
        let address = lent.address();
        let read = |range: Option<&str>| {
            futures::executor::block_on(read(None, &address, range.map(str::to_owned)))
        };
        assert_eq!(read(None).body().len(), 10);
        let part = read(Some("bytes=4-6"));
        assert_eq!(
            (part.status().as_u16(), part.body().as_slice()),
            (206, &[4, 5, 6][..])
        );
        assert_eq!(part.headers()["Content-Range"], "bytes 4-6/10");
        assert_eq!(part.headers()["Content-Type"], "audio/wav");
        assert_eq!(read(Some("bytes=12-")).status(), 416);
        drop(lent);
        assert_eq!(status(&address).0, 404);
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
