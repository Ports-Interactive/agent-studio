# Viewer startup, installation and updates

Run the built Viewer under its own directory. Serve the shared 1.x API at the same origin under `/v1/`. The generated shell, icons, manifest and service worker use relative URLs, so a nested Viewer has its own installation ID, cache names and notification registration. A sibling Viewer and the Svelte app keep their own caches.

## Startup and status

Only a public sign-in page is available while the relay verifies the workspace. Offline startup can fetch the named static assets from the service worker. It cannot open cached private conversations, drafts or dialogs until the current session passes verification. A transient startup outage retries automatically. While already signed in, an outage preserves the current chat and draft. Reconnect opens Connections and requests another sync.

The browser's online signal, the relay connection and the execution computer are independent. When a selected computer has no online environment, the composer names that computer. Account status and the Open Connections action return when an environment on that computer responds. A discovered WSL distribution follows the same presentation and execution rules as the computer picker.

## Installation

The app holds a one-shot browser prompt until the user requests installation. It waits for the choice, blocks duplicate presses and ignores any stale response after installation or a session change. Phones with no prompt get Home Screen guidance. Desktop browsers also check the public Windows installer manifest. The download path is fixed on the same origin. A stale response to an earlier dialog cannot change a later dialog. The app observes both the prompt and the choice immediately. WebKit reported an unhandled rejection when the GPUI task attached the error handler on its first poll, even though the dialog later showed the right error. Installed mode removes the installation action at sign-in and in the sidebar.

The first page requests the main module under a URL containing the digest of its exact build. An uncontrolled page can offer its integrity-checked response to the installer through a temporary cache scoped to this installation. That cache holds only the static module. The worker checks the response URL, status, redirect and cache policy and verifies the bytes again. If another tab won the race, the entry is stale or storage is unavailable, it fetches the exact build with integrity checking. It retires the temporary cache and stores the public module under its canonical path. A running worker serves only its own build query or the canonical path. Authorization, range and relay requests bypass it.

A real worker update installs an integrity-checked set of public assets. It remains waiting until all windows controlled by the old worker close. Activation retires only the old scope's shell cache and out-of-date optional fonts. A failed update leaves the previous working build available. No workspace or attachment responses enter the shell cache.

## Local verification

Run these from the repository root. Use the disposable lab only. The WebAssembly and browser prerequisites are in [the build guide](../README.md).

```powershell
node desktop-gpui/web/build.mjs
node --test desktop-gpui/qa/encoding.test.mjs
node desktop-gpui/qa/module-fallback.mjs
node desktop-gpui/qa/module-cache.mjs
node desktop-gpui/qa/install.mjs
node desktop-gpui/qa/availability.mjs
node desktop-gpui/qa/update-worker.mjs
node desktop-gpui/alerts/browser-check.mjs
node desktop-gpui/qa/notification-permissions.mjs
node desktop-gpui/qa/rejected-actions.mjs
```

- `encoding.test.mjs` checks negotiation, stale precompressed files and decoded bytes. `module-fallback.mjs` supplies stale, missing, private and current staging entries in separate scopes. `module-cache.mjs` counts actual delivery of the main program, inspects shell keys, checks bypasses and relaunches offline in both browsers.
- `install.mjs` exercises desktop sign-in, offline status, missing, delayed and failed responses, retry, the fixed installer path, prompt rejection, dismissal and installation. It downloads only a small synthetic file. It never executes it.
- `availability.mjs` uses a fresh 1.x relay and the 112-chat Svelte test workspace. It checks mobile fallback guidance, the signed-in installation action, an offline Claude chat, a login-required heartbeat and subsequent host expiry. It measures the warning and scrolls the toolbar with touch via the Chromium DevTools protocol and synthetic pointer events in WebKit. A second 320px tab keeps the installer open through server session expiry and a delayed rejection.
- `update-worker.mjs` serves the actual GPUI bundle and a second static revision in memory at a nested path. Two controlled windows, one signed in, must retain the previous worker until both close. A third observer outside its scope checks activation. The test restarts the real relay and fails requests for static assets, then first the entire API and then just the revision endpoint. The new cache must start the sign-in page while offline, automatically recover the original draft when the checks pass and honor explicit sign-out across reload. Chromium also reports installation eligibility through its DevTools protocol.
- `rejected-actions.mjs` taps Copy and Attach in the real paired UI. A synthetic clipboard rejects and accepts the next Unicode copy. The file input rejects, cancels and then accepts a bundled icon. Neither system control opens. A WebKit `Unhandled Promise Rejection` with correct on-screen failure feedback means the JavaScript promise was observed too late. Convert to `JsFuture` in the gesture handler and only then pass the future to the GPUI task. This also applies to installation and notification permission prompts.
- [Notification verification](../alerts/README.md#verification) separates real local relay and service worker checks from simulated permissions and delivery.

The Playwright phone tests emulate mobile Chromium and WebKit on Windows. Browser installation prompts, installed mode and network events are simulated. Physical Home Screen installation, iOS suspension and notification delivery need a real device. Keep the Svelte PWA available for comparison.
