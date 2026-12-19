# Web content in GPUI

`studio-surfaces` hosts the parts of a conversation that require a browser. The chat, panels, cards, settings, host connection and window actions belong to GPUI. This package never opens a workspace or chooses an account.

## Embedding

1. Construct one `Surfaces::windows(hwnd, profile)` per desktop window using its HWND as an `isize` and the initialized studio-host profile path. The OS handle must belong to this process. On X11 use `Surfaces::x11(xid, window.scale_factor(), profile)` with the client window ID. On the PWA call `Surfaces::browser()`. Subscribe to `events().recv().await` on a task. Clones share a single queue. The constructor starts the controller and creates no browser views.
2. After reading the local installation identity, call `set_local_environment(Some(id))` on desktop. Only this exact environment can get the private media protocol, document console actions and offscreen model renders. A WSL or relay location still uses its own host requests.
3. Give each panel or inline view a stable `Key::new(chat, id)`. Pass its content once to `open(key, content)`. Set the initial frame look and any saved scrolling places. Supply `place(&key, Bounds::new(x, y, width, height).clipped_to(viewport))` as its layout changes. Use logical client coordinates on Windows and CSS pixels in the browser. Clipping keeps the document at its full layout size. No renderer is allocated until the first visible placement.
4. Hide a surface under an overlay with `hide(&key)`. Re-place to show it. On navigation call `retain_chat(new_chat)` to discard inactive viewers while preserving their reading positions. Opened screens stay mounted, hidden, so running jobs and unsaved page state survive. Their chat action requires a visible slot. Remove individual slots with `close`, conversations with `remove_chat`, and all content on sign-out or workspace change with `clear`.
5. `reload(&key)` recreates a failed or stale view. Replies from its previous generation are discarded. Drop to request cleanup, or call `shutdown(self)` on a worker to await final desktop window disposal.

### Content and events

- `Content::artifact(source)` preserves the original artifact's look. `Content::visual(source)` uses the chat look. `set_look` accepts the frame-look theme, color declarations, typography rules and optional scale. `Event::Height` reports the resulting scaled visual height. `Event::Scroll` supplies page-scroll places to save alongside the card. `set_scroll` sets the positions for the next load.
- `Content::screen(environment, detail, values, shell)` takes the result of the 1.x screen read operation, the **values object** from the load result, and `powershell` or `bash`. Existing pages use the original screen bridge. A changed theme updates the page in place. Reopening the same page preserves the mounted program and its latest successful saves.
- `Content::files(environment, group, selected)` accepts one 1.x sent-files record. The selected index is a position in its files array. The storage index for each file type stays on its entry. `Content::compare(environment, group)` accepts two or more images or models. `Event::Selected` reflects file navigation.
- `Content::published(account, url)` accepts a UUID and a validated Claude artifact URL. On Windows an account has its own persistent WebView profile with no native message channel. QA refuses these pages. A visible published page can request external links only after user activation. Google sign-in alone may keep the opener. Subframes and sandboxed content never get an OS protocol handler. Published links open externally on X11 and the PWA.
- `Event::Ready` signals display, `Event::Focus` routes keyboard focus, and `Event::Close` asks the owner to dismiss the panel. `Event::Failure` with a key concerns one surface. Without a key the controller failed.

### Replies and commands

For `Event::Request(request)`, dispatch `request.command()` with `request.into_args()` on the specified `request.environment` only. Save `request.id` before moving it. Return the entire resulting JSON value or error via `complete(id, result)`. Resolve browser and remote file reads with the matching relay operation. Browser code never chooses a host, raw path or RPC name.

| Operation | Host request |
| --- | --- |
| Screen | `manage_screen` with a validated request for the opened screen |
| Image, Table, Document, File | `read_tool_output_image`, `read_tool_output_table`, `read_tool_output_document`, `read_tool_output_file` |
| Model, ModelViews | `read_tool_output_model`, `read_tool_output_model_views` |
| Media | Local `native_resource` for images and ranged audio or video |
| ModelFile, KeepModelViews | Local `read_tool_output_model_file`, `store_tool_output_model_views` |

`Event::Action { key, id, action }` always needs a completion. Copy writes plain text. Open opens a validated HTTP(S) link. Chat drafts or sends in that screen's saved location. For Run use the owning chat's `provider`, `connectionId`, `location`, `conversationId` and the supplied `shell` and `text` as `code` with `run_in_console`. Return its `{shell}` result. No page may invent a chat location. QA refuses actual console launches.

On a remote fallback cache miss the desktop bridge can call `model_views(key, local_environment, args)` with a unique key and the original `{runId, toolId, index, format}`. Handle its requests as usual and pass the final `Event::Views { key, result }` to the caller. The result contains eight views or an error. The offscreen queue uses one WebGL context at a time, produces the original eight full-size views, and still replies when saving the cache failed. Closing or clearing a pending job replies with cancellation.

## Rendering and isolation

- Linux X11 uses WebKitGTK 4.1 (WebKit 2.40 or newer) and GTK 3 on one GLib thread. Each document gets a sandboxed, ephemeral context, a host channel in a top-frame-only script world and a clipped X11 child. The built-in viewer has an opaque origin. The app passes message data as arguments to WebKit. Dialogs, downloads, authentication, permissions and navigation outside the viewer are disabled. The renderer starts on first use. File reads use the same host requests as the PWA.
- Windows uses Wry and WebView2 on a dedicated STA with an event-driven message pump. A private origin serves a fixed set of build assets and live, nonce-bound native resources. An ordinary page runs in a private session. Profiles require the host marker and exactly one of the native or QA markers. External WebView environment overrides and profile-directory links are rejected. QA restricts requests to local assets and data.
- A document modal supplies its inner corner radius through `Bounds::rounded_bottom`. Only the lower corners of the clip holder change. Repositioning uses the same WebView and scroll state. The viewer clears the radius for a dock, a footer or a viewport that clips the lower edge. Windows assigns a DPI-scaled region to the child on its STA and gives the system ownership only after `SetWindowRgn` succeeds. The isolated test uses `GetWindowRgn` to verify the top edge, both lower corners, a resize and return to a rectangular clip.
- The PWA uses opaque script-only iframes. The host matches the sender's window, null origin, random session token and active slot. A separate generation token protects the inner artifact, visual or screen. Sources and values travel as messages, outside the viewer HTML, JS and URL.
- `assets.mjs` bundles the 1.x sandbox bootstrap, screen and visualization helpers, theme and fonts. It derives the frame policies from the Rust constants and rejects application transport imports. The viewer reuses the original Markdown sanitizer, code fence logic, zoom, synchronization, table measurements, playback, 3D loading and rendering helpers. Viewer modules load only as needed.
- Images support pan, zoom and linked comparisons. Models support full geometry, texture and animation data, camera control, lighting, playback and host-rendered views. Worksheets are paged and virtualized in both directions. Audio and video fetch remote bytes on Play. Document links use a generic external mark inside the sandbox.

## Verification

Use the project Node dependencies, Rust targets and matching wasm-bindgen binary from the GPUI web build. From this folder on Windows run

```powershell
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --target wasm32-unknown-unknown --all-targets -- -D warnings
cargo test --locked
cargo run --locked --example windows_smoke
npm exec --offline -- tsc -p tsconfig.json
node browser-check.mjs
```

On a Linux desktop with the X11, GTK 3 and WebKitGTK 4.1 development packages, run `cargo run --locked --example linux_smoke` from this directory on an isolated X display. It creates a temporary QA profile and a 660 × 500 parent. The X11 and Windows examples exercise an 11 MiB Unicode SVG, nested scrolling, scaling, screen RPCs and reloading with a stale answer in flight. The X11 run requests the image by its bound index. Windows requests the same image by its private stream route.

The Windows unit test for account isolation uses a separate, test-only WebView2 route serving two static responses under `studio-surface.localhost`. It checks a 503 failure followed by success, separate local storage for two synthetic accounts, persistence on reopening the first, disabled host objects and messages, and denial of automatic and hidden popups. WebView2 gives `ExecuteScript` user activation in this environment. The fixture checks `navigator.userActivation` and triggers an automatic popup from a page timer separately. The test receives the activated external-link request in memory. It never launches the browser or visits a real account.

The isolated package checks passed on Windows with Rust tests, strict TypeScript, both Clippy targets, a real hidden WebView2 child and the compiled wasm controller. The native journey checks artifact scrolling, forged messages, scaling, an opaque saved screen and RPC replies, local image bytes, and an OBJ rendered to eight distinct camera views at 1600 by 1600. All host responses in these examples are synthetic. No provider, credentials, clipboard, notification, console or external website is used.

The Playwright checks run at a nested path in desktop Chromium and mobile WebKit emulation, including opaque frames, clipping, scroll and reload, saved-screen state and errors, image comparison, the last cell in a million-row 500-column sheet, Markdown links and copying, 3D fallback and disposal. Chromium also exercises generated WAV and WebM playback. Chromium and Windows Playwright WebKit resize an animated glTF and check the presented pixels for motion and a stable paused pose. Windows WebKit sometimes exposes a transparent WebGL layer after a canvas resize, even while the drawing buffer has valid pixels. In that port only, the model renderer draws to a detached WebGL canvas and copies each completed frame to the visible canvas that owns input. Other ports and offscreen turntable generation retain the standard three.js renderer. Windows Playwright WebKit reports unsupported Blob media even in an ordinary top-level page. That environment verifies the error and retry path. Physical iPhone media, touch input, Claude sign-in, live relay responses and full GPUI layout integration require separate checks.

The browser journeys also install the GPUI shell worker at a nested path, go offline, and open a fresh visual and Markdown document. Chromium and WebKit both passed with no network request and no additions to the static shell cache. The test seeds a 1.x cache and an unrelated GPUI installation at the same origin and verifies both remain untouched.

An opaque iframe cannot load programs from the application's service worker directly. The GPUI window fetches only the build-time programs through the worker and passes each static template to its script-only iframe. WebKit can refuse even the window's fetch in airplane mode. In that case the window reads the exact GPUI scope's static cache. The model program loads only for groups containing models and the file viewer's policy verifies the hashes of all three modules. The program templates contain no user data. Offline availability of any particular document or attachment depends on the owning workspace's data layer.
