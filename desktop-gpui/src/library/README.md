# Screens in GPUI

Mount one `Entity<Library>` per workspace, created with `Library::new(w, cx)`.
The same entity renders the management page or the sidebar. Its controller is
[studio-screens](../../screens/README.md). All disk, relay and process activity
belongs to the controller's caller. Native and WebAssembly use the same view.

## Mounting

- Subscribe to `LibraryEvent` before calling `show(w, cx)`. Populate
  `set_computers(Vec<Computer>, cx)` from the active fleet. Each computer
  owns its primary environment plus its `places`, including WSL. Supply
  connection changes through that same method. Equal lists start no reads.
- Use `set_compact(true, cx)` for the sidebar, or `false` for a standalone
  page with title and direct Jobs and More controls. Both include search.
  `focus(w, cx)` focuses the search field. `set_query` also accepts a string.
- `set_current(Some((computer_id, screen_id)), cx)` selects the page shown
  by the document viewer. Use `None` after closing it. `refresh_one` and
  `refresh` reread lists on demand. `set_folded` accepts the saved local keys.
- While the view stays mounted, `suspend(true, cx)` stops timers and reads in
  the background. Use `hide(cx)` when leaving. This drops any Jobs listener
  and pending open but never stops an actual process. Drop the entity on
  workspace changes. `show_jobs` and `delete` are also available to an
  external page header. Keep the entity visible while displaying a dialog.
- Pass key events for input, menus, tree navigation and dialogs through
  before handling workspace-level Escape, Home, End or arrows. Menus support
  secondary click, Shift+F10, the context-menu key and held touch. F2 renames
  a focused group. Touch scrolls the tree. Mouse and pen can drag a row to
  a group or the same computer's top level.

## Events

| Event | Workspace action |
| --- | --- |
| `Request { ticket, environment, request }` | Call `manage_screen` with `{request}` locally or the owning computer's `screens` relay job with `{environmentId,request}`. Send the decoded value or an error to `complete(ticket, answer, cx)` on this same entity. False means an obsolete response. |
| `Open { computer, environment, id, detail, values }` | Open the actual saved page on the owning computer using its complete body and saved values. |
| `OpenChat(id)` | Open the screen's source conversation. |
| `Deleted { computer, screen }` | Close the matching document only. |
| `Overlay(visible)` | Hide any native web content beneath the menu or dialog until dismissed. |
| `Folded(keys)` | Persist these device-local screen keys separately from other sidebar groups. |
| `Close` and `Flash(message)` | Return to the workspace or show a short status message. |

## Verification

`cargo test --locked --bin studio-gpui library::` covers incremental UTF-8
and interleaved stdout/stderr redraws, invalid timestamps and keyboard
navigation around separators, the current destination and other places.
The optional `inspect` hook receives content-free geometry names for the
caller's QA probe. `report` returns only counts, row types, indices and flags,
or null when inspection is absent. Use the visible index of a row for
`screen-row-N`, `screen-add-N`, `screen-jobs-N` and `screen-more-N`. In a
menu, `report().menu` maps `screen-action-N` to the action kind. Dialogs
expose `screen-close-dialog`, `screen-job-N`, `screen-stop`, `screen-forget`,
`screen-log`, `screen-copy`, `screen-cancel` and `screen-delete`.

The isolated UI lab exercised the real GPUI window on a hidden Windows desktop
at 1080 × 730 and 390 × 700, and the optimized WebAssembly build on Chromium
and WebKit with phone emulation. Its synthetic records cover a rejected
save and retry, nested groups, a 5,000-line log, stderr, stop and removal,
keyboard and pointer actions, search, and confirmed deletion. Chromium also
exercised the compact sidebar, drag, a held touch and touch scrolling of a
short landscape menu. The separate controller checks in `screens/verify.mjs`
and `screens/browser-check.mjs` use real host commands and isolated relay
traffic. Neither check establishes physical iPhone behavior.
