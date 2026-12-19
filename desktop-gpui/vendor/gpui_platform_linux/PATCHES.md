# Linux platform patch

This directory vendors [gpui_platform_linux 0.3.0](https://crates.io/crates/gpui_platform_linux/0.3.0) from [GPUI at 531fd5d](https://github.com/zed-industries/gpui/tree/531fd5df2f7fb9c6f8406f885c5254dfa5755ba9), under Apache-2.0. The published crate's SHA-256 is `661f1ddbc3dd778f083f4bdffc931dfc13ad02c6d4c1b6b434c4b85dbcf12f51`. The original files are in local commit `9a911e60`.

The X11 client used to take the first supported offer, request it on each motion and read up to 4 KiB. A long list could lose files or end in the middle of an escape sequence. An INCR transfer could deliver no paths. The patch in `src/linux/x11/{client,window}.rs` prefers URI lists, associates conversion with a source, window and timestamp, listens for property changes and collects incremental data without waiting for the sender on the event loop. A release arriving during conversion waits for the list before dispatching one drop. Wayland uses its original backend.

When updating GPUI, compare the upstream implementation with these changes. Exercise all three [isolated X11 transfer cases](../../README.md#isolated-linux-x11-transfer-check) and the keyboard-to-drop regression in `qa/tooltip.mjs` before removing the override.
