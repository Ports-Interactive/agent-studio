# Managed profile sharing

The desktop can ask Windows for permission to finish sharing Claude and Codex files from the **Connections** warning on an individual account. The action is available to the owning desktop. The PWA, relay, server and installed-provider verification path cannot authorize a request. An isolated QA host uses the same validation with a dry run that declines.

Each managed profile uses this installation's private home. Default linking and conflict preservation reuse the original linking module. Windows can create directory junctions without elevation. File links can require permission. A normal profile can link those files directly whenever the operating system allows it. Declining leaves the files separate and the retry available.

## Permission boundary

The user picks the connection. The native client sends the expected connection, owner and agent to the private worker. The worker checks the current local installation, account, platform, sharing mode and profile. An already successful or changed connection cannot trigger another prompt. The existing Windows permission launcher runs outside the storage queue.

Only the standard Windows 2.0 desktop profile may request elevation. The elevated entry point accepts a provider and a canonical request ID. It locates the unredirected Windows Known Folder itself, requires an existing private mode marker and an empty request directory, and holds verified local directories against rename and redirection. Its only writes create new symbolic links with fixed names in that directory. It never moves account files, reads instructions, opens credentials or parses the workspace.

The ordinary worker checks the exact target and the current connection again after the prompt. It verifies each link and all affected paths. It preserves differing originals in the connection's `before-sharing` folder and moves each link without overwriting an intervening edit. A retry can keep existing matching links. Account settings ingestion, CLI behavior and elevated consent on an installed machine require independent verification.

## Verification

From `desktop-gpui` run `node host/verify.mjs`. Isolated tests cover malformed requests, changed identities, linked and multiply linked paths, directory redirection, mode mismatch, preserving both settings, a file racing publication and partially populated staging directories. Successful publication uses unprivileged text stand-ins with a test validator. The real validator refuses them.

Build the debug desktop and run `node qa/workspace-native.mjs --debug --context-links --native-only`, then repeat with `--narrow`. This uses synthetic CLI homes only. It checks actual directory links, preserved settings, and the visible error and retry after a dry-run refusal where ordinary file symlinks are unavailable. On computers already allowed to create symlinks it verifies the actual link targets instead. No UAC prompt or privileged test is run.
