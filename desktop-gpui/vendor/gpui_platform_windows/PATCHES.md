# Windows GPUI backend

Based on [gpui_platform_windows 0.3.0](https://crates.io/crates/gpui_platform_windows/0.3.0) from [531fd5df](https://github.com/zed-industries/gpui/tree/531fd5df2f7fb9c6f8406f885c5254dfa5755ba9/crates/gpui_platform_windows), Apache 2.0. The upstream Cargo archive has SHA-256 `95287a8a84146797f782a341fabb59650cb433cb24c5b02711406c3a5b30b700`.

## Let an idle window keep its last frame

Upstream calls `RedrawWindow` for every window at each display refresh. This wakes the UI thread and updates Direct Manipulation, power state, input and IME even when a transcript hasn't changed. Use GPUI's own frame waker. Accept native paint and forced-device recovery as before, keep visibility checks in the compositor thread and request a fresh paint when the window returns.

The compositor observes demand. The window consumes it on entering a non-reentrant draw with an installed callback. This leaves a request made during painting pending even when Windows merges it into a region about to be validated. Direct Manipulation uses manual updates. Wake on a pointer hit, and keep servicing [interaction begin and end](https://learn.microsoft.com/en-us/windows/win32/api/directmanipulation/ne-directmanipulation-directmanipulation_interaction_type) and viewport motion independently so inertia can outlive the contact. The [viewport event handler](https://learn.microsoft.com/en-us/windows/win32/api/directmanipulation/nf-directmanipulation-idirectmanipulationviewport-addeventhandler) stays on the owning window thread.

Run `cargo test --release --locked --test windows_frames`, the Windows window checks and the [paired baseline](../../qa/baselines/README.md) after changing this backend. The state tests cover coalescing and gesture phases. They cannot verify physical touchpad behavior.
