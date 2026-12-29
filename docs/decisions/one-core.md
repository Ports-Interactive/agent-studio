# The core does the work, and a window only shows it

Holds since December 2026.

**What was decided.** Everything the app does (keeping chats, sync, recording replies, sending, answering other devices, workflows) is done by one
core in Rust that knows no window. An interface connects to its one API: calls in, a stream of what changed out, chats read one at a time. 1.x's page,
2.0's window and the server without any window stand on the same core, several at once if need be.

**Why.** 1.x's page had done all of that. The server on the VPS kept a hidden browser open for it, a window that stood still took sync, queue and
workflows down with it, and a second window would have had to do everything again.

**How it was done.** In eleven steps, each shipped in 1.x: Rust freed from Tauri, the chats, sync, replies, sending, other devices, workflows, a
server with no window, the VPS moved to it, the settings out of the browser's storage, the one API. Each rule was carried over as it was and compared
with the page's own on what its tests make, on cases made at random and on a copy of real chats.

**What follows.**

- **The page keeps its own TypeScript of the same rules,** because the phone has no core: the Viewer syncs, sends and reads workflows by itself. A
  chat on another computer's account goes the page's way as well, and so does a page whose app doesn't say that it does the work, as the stand-ins of
  the browser tests. **A rule that both have is changed in both.** The tests named `differential_tests.rs` compare them, but only when asked: the head
  of each says how to record its cases and run it with `--ignored`.
- **Two interfaces that change one chat are merged** by the rules of the sync. Neither writes over the other.
- **Settings that belong to a device are the app's,** not the browser's. What 1.x kept in WebView2 was copied over once. The old copy stays, for
  whoever goes back to an earlier version.
- **A 3D model's views are drawn by a window alone,** since that takes WebGL. A server shows those that were drawn before.
- **No screen owns what a chat does,** so another interface over the same chats stays possible.
