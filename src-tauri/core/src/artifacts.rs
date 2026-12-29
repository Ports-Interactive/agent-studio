//! What chat agents are told of delivering a page, saving one to Downloads, and the two sandboxes
//! pages, visuals and screens run in.
//!
//! In 1.x's window WebView2 puts Tauri's helper objects into subframes too, though only the main frame
//! is asked for. That gives a page nothing: `connect-src` blocks the call and its origin is opaque. So
//! a check of the sandbox has to try a call. Whether the objects are there says nothing.
use std::io::Write;

/// How a Codex chat delivers an artifact: a page it writes to a file and shows with
/// show_artifact, which previews it (`providers/artifact_tool.rs`). Its guidance says when; the
/// tool's description, which it reads as it looks the tool up, says how (`page_guidance`;
/// requested 2026-12-17: "Reduce Agent Studio's injected instructions, removing duplication and loading specialized guidance when relevant").
const TOOL: &str = "When a request calls for a page the user opens beside the chat, such as a document, report, explainer, diagram, dashboard, prototype or small tool, make it an artifact with show_artifact, whose description says how. Do not create an artifact unless it serves the user's request.";
/// How a Codex chat makes a page, in show_artifact's description.
const WRITING: &str = "Write the complete page to an .html file (an .svg file for a standalone drawing) in a temporary folder, outside the project unless the user wants it there. Introduce it in your answer in a sentence or two and never paste its source or a fenced copy, and use visualize instead for a visual that sits among your explanation.";
/// A page in a named html or svg fence, which the window shows as a card that opens it
/// (`src/lib/artifacts.ts`).
const FENCE: &str = "one fenced html block (svg for a standalone drawing) holding the complete page, its opening fence naming it after the language, as in ```html Release dashboard. Agent Studio shows that block as a card that opens the page in a sandboxed viewer, never as code, so introduce it in a sentence or two rather than repeating or summarizing its source.";
/// How a Claude chat delivers a page (requested 2026-11-03: "the agents are preferring to make
/// modifications locally instead of publishing the artifact right away and making modifications
/// on top of it, it should be the default behavior (that's what happens in claude code desktop)";
/// from 2026-10-21 they published only when asked): with Claude Code's own artifact tools
/// (`providers/published_artifacts.rs`), whose descriptions already say the same: the built-in
/// Artifact tool, or the claude-artifacts MCP server's tools, which take its place for a login the
/// CLI serves them (this computer's from Claude Code 2.1.337, 2026-12-05, when chats told only of
/// the Artifact tool and to fence a page without it published with the server or fenced).
const PUBLISH_PAGES: &str = "Pages go on claude.ai by default, unless the user asks otherwise. When a request calls for a page the user opens beside the chat, such as a document, report, explainer, diagram, dashboard, prototype or small tool, publish it right away with Claude Code's own artifact tools, as their descriptions say: the Artifact tool, or the claude-artifacts tools where this conversation has those in its place (mcp__claude-artifacts__publish_files and the others). Publish without waiting to be asked or offering first: it stays private to the user until they share it, so internal work material is no reason to hold back. What those descriptions keep off claude.ai stays a file. Then keep working on top of it: every change to the page goes to the same artifact in the reply that makes the change, by publishing its file again, or with its url or slug when that file is gone or another session published it, so its link always shows the latest version. Never leave a change only in a local file or a fenced copy; a page this conversation already delivered that way moves to an artifact the next time it changes. Agent Studio shows each artifact you publish or open as a card that opens it beside the chat, so name it in a sentence with its link rather than describing the page again. Do not create an artifact unless it serves the user's request.";

/// How a chat agent delivers an artifact.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Delivery {
    /// A Codex chat's show_artifact tool.
    Tool,
    /// A named fence, for agents without Agent Studio's tools.
    Fence,
    /// Claude Code's own artifact tools, built in or MCP (`PUBLISH_PAGES`), or a named fence
    /// without them.
    ClaudeAi,
}
/// What a fenced page must keep to in the viewer, for a Claude chat whose artifact tools are not
/// there (`PAGE_RULES` in short: Claude publishes its pages to claude.ai).
const PAGE_LIMITS: &str = "scripts load only from https://cdnjs.cloudflare.com, https://cdn.jsdelivr.net/npm/ and https://unpkg.com, pinned to an exact version, and stylesheets and fonts also from Google Fonts; every other host, fetch, XHR and WebSocket is blocked without an error, so inline the data the page shows. Make it a finished page that reads well in light and dark themes and about 390px wide.";
/// What makes a page good in the sandboxed viewer that renders it (the constant
/// `artifact-preview.html` under `PAGE_CSP` below).
const PAGE_RULES: &str = "Make it a finished, polished page. Libraries and fonts: scripts load only from https://cdnjs.cloudflare.com, https://cdn.jsdelivr.net/npm/ and https://unpkg.com, pinned to an exact version (react@18.3.1, never a range or @latest) and placed before the inline script that uses them; stylesheets and fonts may come from those CDNs and from Google Fonts (fonts.googleapis.com and fonts.gstatic.com), with a system font stack as fallback. Everything else is blocked without an error: other hosts, images that are not inline SVG or data: URIs, and every fetch, XHR or WebSocket, a library's own included, so inline the data the page shows. Theme-aware: define the palette as CSS custom properties on :root, redefine them under @media (prefers-color-scheme: dark), give body an explicit background and text color, and keep contrast readable in both themes. Responsive: it opens in a wide dialog or in a side panel or phone about 390px wide, so let rows wrap or stack, never let the page scroll sideways, and give wide tables and code their own overflow-x: auto container. Designed: a clear title and hierarchy, a consistent spacing scale, a comfortable line length for prose, restrained color with one accent, and tabular figures; organize long material with a contents list, sections or tabs. Code: show it in pre blocks with line numbers where they help, highlighted with highlight.js or Prism from cdnjs, and keep long lines scrollable rather than cut off. Give the page a <title> matching its name.";

/// What show_artifact's description says of making a page.
pub fn page_guidance() -> String {
    format!("{WRITING} {PAGE_RULES}")
}

/// The artifact guidance of a chat agent.
pub fn guidance(delivery: Delivery) -> String {
    match delivery {
        Delivery::Tool => TOOL.into(),
        Delivery::Fence => format!("When a request calls for a page the user opens beside the chat, such as a document, report, explainer, diagram, dashboard, prototype or small tool, deliver it as an artifact: {FENCE} Do not create an artifact unless it serves the user's request. {PAGE_RULES}"),
        Delivery::ClaudeAi => format!("{PUBLISH_PAGES} Only when this conversation has neither the Artifact tool nor the claude-artifacts tools, or they refuse to publish here, deliver the page as an artifact of Agent Studio's instead: {FENCE} For a fenced page: {PAGE_LIMITS}"),
    }
}

/// What a Claude session that began under the earlier rule reads once, with its next reply's
/// context (`Session::pages_rule_changed`). Its transcript says to publish only when asked, it
/// never reads `guidance` again, and a system prompt cannot reach it: Claude Code 2.1.317 keeps
/// the one a session started with and ignores `--append-system-prompt` on resume.
pub fn pages_rule_changed() -> String {
    format!("Agent Studio's rule for pages has changed, replacing what this conversation said earlier about publishing to claude.ai only when asked and about fenced blocks: {PUBLISH_PAGES}")
}

pub async fn save_artifact(
    app: crate::App,
    source: String,
    filename: String,
    language: String,
) -> Result<String, String> {
    // File work stays off the UI thread, which also handles the window's input.
    crate::panics::spawn_blocking(move || write(&app, &source, &filename, &language))
        .await
        .map_err(|_| "Could not finish saving the artifact")?
}

fn write(app: &crate::App, source: &str, filename: &str, language: &str) -> Result<String, String> {
    if !matches!(language, "html" | "svg") {
        return Err("Artifacts are saved as HTML or SVG".into());
    }
    let name: String = filename
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .take(80)
        .collect();
    let name = name
        .trim_matches('.')
        .trim_end_matches(&format!(".{language}"));
    let name = if name.is_empty() { "artifact" } else { name };
    let directory = app
        .path()
        .download_dir()
        .map_err(|_| "Cannot locate Downloads")?;
    std::fs::create_dir_all(&directory).map_err(|_| "Cannot create Downloads")?;
    let path = directory.join(format!(
        "agent-studio-{name}-{}.{}",
        uuid::Uuid::new_v4(),
        language
    ));
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .map_err(|_| "Cannot save artifact in Downloads")?;
    file.write_all(source.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|_| "Could not finish saving the artifact")?;
    Ok(path.to_string_lossy().into_owned())
}

/// The constant bootstrap every sandboxed preview starts from, which writes the source it is
/// sent into its own document.
pub const BOOTSTRAP: &[u8] = include_bytes!("../../../src/lib/artifact-preview.html");
/// The sandbox visualizations and screens render in: nothing loads from the network.
pub const FRAME_CSP: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; connect-src 'none'; frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'; sandbox allow-scripts";
/// The sandbox artifact pages render in (requested 2026-10-14): scripts, stylesheets and fonts
/// also load from three CDNs, at the versions a page pins, and Google Fonts, as Claude Code's
/// artifact viewer allows; a page still makes no request of its own. relay/artifact-preview.ts
/// serves the same two policies to browsers.
pub const PAGE_CSP: &str = "default-src 'none'; script-src 'unsafe-inline' 'unsafe-eval' https://cdnjs.cloudflare.com https://cdn.jsdelivr.net/npm/ https://unpkg.com; style-src 'unsafe-inline' https://cdnjs.cloudflare.com https://cdn.jsdelivr.net/npm/ https://unpkg.com https://fonts.googleapis.com; img-src data: blob:; font-src data: https://cdnjs.cloudflare.com https://cdn.jsdelivr.net/npm/ https://unpkg.com https://fonts.gstatic.com; media-src data: blob:; connect-src 'none'; frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'; sandbox allow-scripts";

pub fn response(path: &str) -> http::Response<Vec<u8>> {
    let policy = match path {
        "/" => Some(FRAME_CSP),
        "/page" => Some(PAGE_CSP),
        _ => None,
    };
    http::Response::builder()
        .status(if policy.is_some() { 200 } else { 404 })
        .header("Content-Type", "text/html; charset=utf-8")
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .header("Referrer-Policy", "no-referrer")
        .header("Content-Security-Policy", policy.unwrap_or(FRAME_CSP))
        .body(if policy.is_some() {
            BOOTSTRAP.to_vec()
        } else {
            Vec::new()
        })
        .expect("constant artifact response")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_load_pinned_cdns_while_visuals_and_screens_stay_offline() {
        let header = |path: &str| {
            let response = response(path);
            (
                response.status().as_u16(),
                response.headers()["Content-Security-Policy"]
                    .to_str()
                    .unwrap()
                    .to_string(),
            )
        };
        let (status, frame) = header("/");
        assert_eq!(status, 200);
        assert!(!frame.contains("https:"));
        let (status, page) = header("/page");
        assert_eq!(status, 200);
        for host in [
            "https://cdnjs.cloudflare.com",
            "https://cdn.jsdelivr.net/npm/",
            "https://unpkg.com",
            "https://fonts.googleapis.com",
            "https://fonts.gstatic.com",
        ] {
            assert!(page.contains(host), "{host}");
        }
        // A page still makes no request of its own, and both keep their sandbox.
        for policy in [&frame, &page] {
            assert!(
                policy.contains("connect-src 'none'") && policy.ends_with("sandbox allow-scripts")
            );
        }
        assert_eq!(header("/other").0, 404);
        assert!(response("/other").body().is_empty());
    }
}
