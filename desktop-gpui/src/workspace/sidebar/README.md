# Conversation sidebar

Desktop and paired Viewer share these GPUI controls. The sidebar mounts once the application has a verified workspace. The offline preview uses its own fixture.

## Scope and references

| Area                        | 1.x reference                                                                                             | GPUI path                                                                                                                                                                             |
| --------------------------- | --------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| C01, C02                    | `+page.svelte`, `SidebarEmpty.svelte`, `app-sessions.ts`, `locations.ts`                                  | `../sidebar.rs`, `groups.rs`, `search.rs` and `input.rs`. Agent and Workflow modes, Active and History tabs, search, Screens, workspaces, drafts, session and folder disclosure.      |
| C03–C05                     | `ConversationContextMenu.svelte`, `snoozes.ts`, `pins.ts`, `sidebar-order.ts` and `reorder.ts`            | `movement.rs`, `menu.rs`, `drag.rs`, `rows.rs`. Adjacent conversation selection, archive guards, due reminders, keyboard focus, per-scope ranks, touch and pointer controls.          |
| C06                         | `ChatUses.svelte`, `chat-uses.ts`, `finished-chats.ts`, `row-icon.ts`                                     | `activity.rs` and `../../appearance/marks.rs`. Running account, selected next account, reported model, fallback glyph, unread dot, plan count and conversation status.                |
| C07, sidebar portion of H04 | `sidebar-motion.ts`, `CompactingMark.svelte`, `MonitorMark.svelte`, `MessageFlights.svelte`, `styles.css` | `motion.rs`, `../../capacity/flight.rs`, `../../capacity/meters.rs`. Live marks, animation scheduling, mail and user preferences.                                                     |
| Live headings               | `MessageView.svelte`, `ToolActivity.svelte`, `compaction.ts`                                              | `../messages.rs`, `../../history/activity.rs`, `../../capacity/cards.rs`. Blocking questions, reservations, train waits, rest, background waits, compaction history and token counts. |

## Behavior

- `navigation_rows` caches a projection by navigation revision, scratch membership and placement, and tab. An active query also checks changes to draft text. The visible row reads its current label and draft indicator without regrouping the list on every keystroke. `geometry.rs` shares cumulative, pixel-snapped offsets between the virtual list, focus, long press, menus, scrollbars and delivery wires. Search uses the title, computer, account, provider, model, folder and Markdown blocks. A new search or workspace invalidates pending results. Visible queries refresh when a conversation or its metadata changes. Unchanged transcripts reuse matches through weak references. A browser search gives the event loop turns while walking a large list.
- Arrow, Home and End keys focus rows. Alt plus an arrow moves a peer, and Shift+F10 opens the menu for a focused row. The root key handler routes menu keys through `nav_menu_key` before the composer. The touch layout keeps archive actions on the row and supports ordering by context menu. Running replies retain their place.
- A due usage reset on a due snooze yields one Limit reset card. Open leaves it in place. Continue resumes the held conversation. Dismiss disables the held continuation and clears the due snooze. An ordinary reminder still offers Snooze again.
- The row reads message indices cached by navigation revision. An in-place stream update reads the current reply through that index. A pending question takes precedence over other activity marks. A plan count stays beside the clock. The heading distinguishes blocking questions from asynchronous requests the provider continues past.
- A paint checks the visible window and list clipping before requesting the next mark frame. The question and monitor traces sleep during the still part of their cycles. Removing the animation preference or selecting reduced motion preserves a stationary status. A delivery wire joins the model mark or active bar, clamps at the list boundary and preserves each sender and recipient when several chats share a comparison row.
- A manual compaction has its own small status rows. Automatic compactions remain in Work history. An interrupted compaction whose last marker is still running is explicitly unconfirmed.

## New conversations from a group

The computer plus opens Standalone on the computer's first environment. The project plus works both in Active and History. The app session can have a different recorder from the project owner. `groups.rs` groups sessions by start time, shows the recording machine and adds a separate machine label to folders where needed. `composition/header/places.rs` resolves the project independently of that label. An existing Windows chat in a WSL folder keeps its host. A new scratch normalizes its target to the distribution, including recognized Windows share paths. The folder and execution host must belong to the selected computer. An unavailable group stays visible with its action disabled.

The grouped test uses two computers with a North folder each, a session recorded by the second, then a new scratch in the first. It checks the computer, environment, path and optional account in the saved draft through the disposable relay. It clears the draft and repeats on Standalone before checking that the session still has the same chats. The Windows and Linux identities in this test are simulated. The WSL mapping tests use synthetic fleet records.

## Finding and opening rows

Opening a filtered hit reveals its previously folded computer and
folder. The same rule works for History and pinned sections. Opening a
reminder leaves the reminder list in Active, even when its conversation
lives in History. An explicit plus clears a filter and reveals the target
project. An automatic fallback after moving the last chat to History
keeps the filter. Navigation skips workflow-owned conversations.

The panel remains reachable while the active section is empty. Its
status distinguishes no results, no active conversations and no history.
Arrow keys move between tabs, Down enters the panel, and Shift+Tab
returns to the selected tab. A focused conversation is followed by its
Archive or Discard action and then, on desktop, the additional actions.
`follow.rs` uses one shared focus handle for the replacement row. After
an archive it prefers the new open chat when appropriate, then the chat
now at the same ordinal, the previous one or the selected tab. After
handling a reminder it focuses the next Open action of the same kind.
Dismissed context menus return to their initiating chat. Keyboard
selection of the whole panel remains independent from direct row focus.

`--sidebar-keys` creates three independent chats and three due reminders
through the disposable relay. It checks Shift+F10 and Escape, Tab and
Shift+Tab, archiving using Enter and pointer, reminder dismissal,
rescheduling, an empty Active panel, History and restoration of the
unsent draft. Windows checks use the hidden desktop's real UI Automation
focus. Browser checks inspect the focused element in the GPUI semantic
tree and `aria-current` on the open conversation. The Windows journey
also cancels a snooze through the focused History chat's menu.

### Search refresh and empty results

In an accessibility journey, “No matches” could disappear between a
successful wait and a count of the status. An unchanged search query
keeps the current results while a new navigation revision is scanned.
Only the first scan announces “Searching…”. A new query replaces the search
generation and drops the old selection. Publishing a refresh checks
metadata identity and, if navigation changed, each chat snapshot.
A late response cannot bring back a deleted conversation or attach an
old result to a new conversation with the same ID.

## Reordering

`drag.rs` lifts a row after 5 px of vertical travel. Folder and computer headers move with their descendants. `lift.rs` follows the original grab point, crosses a peer at its center and opens space for it over 180 ms. `layer.rs` uses the list's clip and paints only rows intersecting the displaced viewport. While a pointer is near an edge there is at most one queued continuation. Escape, a lost pointer or a changed layout cancels the gesture. A drop applies the order immediately, then lets the rows settle over 120 ms. The Svelte handler waits for a CSS transition before saving. Saving at release keeps a window close or tab change from losing the intended edit. Reduced motion skips both transitions. Long press on touch and Shift+F10 on the keyboard expose the same peer order.

The first layout grouped every row into identical slots, which made the desktop computer headings too tall and omitted gaps between groups. The replacement keeps 28 px desktop computer headings, 30 px chats and 14 px group margins. Phone controls preserve 44 px hit regions. The desktop scroll thumb stays visible. The list and scrollbar share an explicitly inset parent. An earlier absolute child with an automatic origin put the thumb below the list, over the footer. The grouped driver now compares the thumb at both ends and clicks inside its track. Opening the workspace requests a local Screens summary. Remote computers remain lazy until the shelf opens or another feature requests their summaries.

With reduced motion the adjacent pin can arrive in its new slot while the
grabbed pin still reflects the previous pointer sample. The browser
journey waits for both measured bounds before checking the grab offset
with the same tolerance as on the animated path.

## Deletion and concurrent sync

The paired reset journey exposed a race. A phone changed a previous conversation while the desktop created a new one. A poll announced the new chat to the bridge before the previous edit reached it. Inferring deletions from the old order briefly removed the new chat from the desktop, losing its selection.

`studio_domain::Store` retains explicit local deletion intents by revision, then discards them on an appropriate save acknowledgement or recreation. The bridge consumes only those IDs. The v1 disk patch still uses the complete order and does not serialize those intents. Desktop `workspace/relay/publication.rs` closes the interval between disk acknowledgement and ordered receipt from the relay actor. Earlier polls cannot restore a removed row. A recreation gets its own receipt, and later remote changes apply normally. A poll that contained only stale rows still receives its checkpoint acknowledgement.

## Isolated checks

Run in `desktop-gpui` after the documented native and browser builds. Workspace journeys start their own disposable profiles, local transport, hidden Windows GPUI app and scripted CLI. Paired cases use Chromium and WebKit phone emulation. Both platforms need the fresh release binary and compiled WASM.

```powershell
cargo test --release --locked -p studio-gpui --bin studio-gpui
cargo test --release --locked -p studio-domain
cargo test --locked --manifest-path bridge/Cargo.toml --lib
node qa/workspace-native.mjs --sidebar
node qa/workspace-native.mjs --sidebar-groups
node qa/workspace-native.mjs --first-send
node qa/workspace-native.mjs --sidebar-keys
node qa/workspace-native.mjs --navigation
node qa/workspace-native.mjs --limits
node qa/workspace-native.mjs --paired-limits
node qa/workspace-native.mjs --alerts
```

The sidebar journey uses real control bounds. Its browser check compares decoded device pixels of the compacting mark. It requires a painted icon and a moving frame, then identical pixels with reduced motion. A timer changing width can move a stationary icon, so the test uses matching bounds. The keyboard driver clicks the search field directly because the workspace shortcut is Ctrl+K and the hidden desktop helper's `search` sends Ctrl+F. Stop intentionally waits half a second after replacing another action.

The grouped journey checks measured hit regions, grab offsets, pin cancellation with Escape and pointer loss, real hidden-desktop drags, reduced motion and the movement of a whole expanded project. It seeds 112 conversations in an isolated loopback workspace. It includes the 1.x heavy workspace with all its replies and changes, Windows and Linux-shaped locations, pins, overlapping project names and a long group. It verifies keyboard and pointer ordering, holding a folder on Chromium, dragging past the visible rows, grouping two computers by an app session, and the exact two 17-turn message matches on desktop and both emulated phones. A second synthetic client renames the matches under the active filter. The first attempt pressed a second header using its pre-collapse position and opened a conversation. The driver now verifies the folded geometry before pressing the relocated header and targets the scrolling pane inside its bottom edge.

A single paired rerun failed at `Pair desktop` after replacing the editor. The former driver assumed focus and clicked 30 pixels above the pair action. The new driver waits for the form, checks the hidden application's keyboard focus, leaves the default URL selected for replacement and locates the key editor through its own measured bounds. The original rejection was not enough to establish whether any one input was missed.

The reset journey starts with two archived, held resets with due snoozes. It checks distinct 44-pixel touch regions and dismissal of both kinds of reminder, cancellation of a different chat after the phone dismissed one, history, a phone-confirmed deletion, desktop cancel and confirmation, and preservation of the other chat on disk and on both replicas. The original stale-upsert failure appeared in the disposable product-W9pGT7 run. Targeted regressions include deleting during a save, re-creating the same ID, acknowledging an older revision, replaying an earlier poll and permitting a later update.

## Touch drawer and responsive widths

The Viewer draws the conversation sidebar as a drawer through 650 CSS pixels. At 651–760 it is pinned beside an unframed conversation. At 761 and above the conversation uses the same 12px gutters as a 1.x card. The 4px resize grip sits inside that leading gutter. Toolbar actions in a card fold at the reference 40em, earlier for large text. With the sidebar pinned and the viewport short (touch input, landscape, at most 500px high), the composer and action menu keep their phone behavior. Tapping Write a message expands the editor. Tapping outside returns to the resting composer and retains the draft. This is an intentional improvement to the 1.x 844×390 layout, where a three-line editor left little besides the reply footer in view. A conventional desktop keeps its editor and Enter behavior.

`swipe.rs` implements the single-finger edge, axis lock, release speed and distance rules in the 1.x drawer. `pointer.rs` observes the raw movement before GPUI axis locking and prediction. A second finger, pointer cancellation and capture loss roll back to the prior state. The raw observer must release its own claim before the platform cancels the gesture. A regression sends a lost capture and a new tap with the same pointer ID on both engines. The original failure kept the 390 px drawer closed on the next open request. A claimed pan consumes pointerup to prevent the GPUI recognizer treating the next tap as a request to stop a fling. The rationale and removal check are in `vendor/gpui_platform_web/PATCHES.md`. `gesture.rs` keeps navigation and focus in GPUI. The panel follows the finger and glides the remaining distance on release unless reduced motion is on. Buttons move it immediately. A revealed sidebar traps keyboard traversal, Escape closes it and restores focus, and the 44px buttons remain available without gestures. `controls/pan.rs` lets modal surfaces, popovers and horizontal content keep their gestures. An edge swipe is available once the inner view returns to its leading edge.

### Reproduction

From the repository root with the production Svelte build in `build`, run `node desktop-gpui/src/workspace/sidebar/reference.mjs`. It starts a private relay on loopback for each width and uses only synthetic accounts and the existing large-workspace fixture. The original Viewer sees the reference machine offline. The GPUI journey below pairs a real temporary GPUI host with a synthetic Codex process and the same reference transcript. Test conversation and location IDs belong only to that isolated workspace.

After building both GPUI targets, run these from `desktop-gpui`.

```powershell
node qa/workspace-native.mjs --drawer
node qa/workspace-native.mjs --reading --web-only
node qa/workspace-native.mjs --recovery
node qa/workspace-native.mjs --content --native-only
```

`--drawer` uses actual taps, Chromium CDP touch input and synthetic PointerEvents for WebKit pans. It exercises 320, 390, 650, 651, 760 and 761px widths, rotation to 844×390, button geometry, gesture ownership, short and cancelled drags, secondary touch, release, immediate tap, Tab traversal, Escape, reduced motion, toolbar menus, project headings and a horizontally scrollable comparison. `--reading` also checks presentation and visible prose through rotation on a 997-turn transcript. The native journeys use an isolated Windows desktop. Browser emulation cannot establish behavior of Safari on real hardware, system back navigation, the iOS keyboard or safe areas. Use the device checklist in `desktop-gpui/README.md` before replacing the Svelte Viewer.

The comparison test exercises both horizontal edges. In the first failure, predicted motion exceeded the available space by about 27px. The finger stopped, the grid clipped the translation and the normal correction on release pulled it back again. The web platform now predicts vertical movement only. The regression repeats a simulated 27px lead in both directions and checks actual post-layout column positions. A render-time scroll handle can still contain an unclamped request.

After rotation, the driver selects both draft lines and deletes them before the browser's textarea catches up. It composes Japanese text through CDP on Chromium and synthetic composition events on WebKit. It checks that both missing glyphs reach canvas fallback, then copies and pastes a Unicode string with an emoji, skin tone and line break through an isolated in-memory clipboard. A second selection and Delete occur in one task against a nonempty, stale textarea. GPUI handles the deletion only while synchronization is pending, composition is inactive, the textarea has no new selection or edits, the caret sits at the requested boundary and the editor has a selection. Playwright's WebKit keyboard insertion can translate a line break to Enter at tablet widths, so both pastes dispatch a clipboard event.

## Evidence in the isolated QA lab

| Journey                    | Result                                                                                                                                                                     |
| -------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--sidebar`                | product-HAJZDb passed on Windows, Chromium and WebKit, including decoded moving and stationary mark pixels.                                                                |
| `--sidebar-groups`         | product-stbrHg passed on all three.                                                                                                                                        |
| `--navigation`             | product-GR1Sum passed on all three.                                                                                                                                        |
| `--limits`                 | product-IvyRWK passed with two app restarts.                                                                                                                               |
| `--paired-limits`          | product-7VR81p and product-HT2ySH passed on all three.                                                                                                                     |
| `--alerts`                 | product-vt701V passed with a question, deep link and per-device unread changes.                                                                                            |
| `--composition --web-only` | product-w56l0n passed in both browser engines after separating the Model and Reasoning touch regions.                                                                      |
| `--drawer`                 | product-VvrJWT passed all six widths in both browser engines. Chromium used OffscreenCanvas and WebKit used a detached canvas. Both rendered distinct Japanese characters. |
| `--reading --web-only`     | product-ltyEOO passed in both engines with visible prose in landscape and retained reading position through rotation.                                                      |
| `--recovery`               | product-UoAbfo passed at 690×530 on the hidden Windows desktop, including the Search placeholder and folded toolbar.                                                       |
| `--content --native-only`  | product-e94V5W passed with the keyboard divider, docked previews and native WebView2.                                                                                      |

The 1.x comparison used a synthetic local desktop transport at desktop and phone dimensions. An earlier private Windows QA build also exercised the mail overlay with a synthetic broker snapshot and a stale revision. The visible envelope progressed from moving to stationary, cleared on read, and stayed clear after the stale snapshot. The temporary injection was removed. These journeys establish neither live broker or provider behavior nor physical iPhone acceptance. No installed workspaces, provider sessions or credentials were used.

## Search, counts and activity

Use `node qa/sidebar-parity.mjs` from `desktop-gpui` after building both browser apps. The paired fixture signs into equal disposable workspaces with 24 conversations and 12 connections, then uses the production Svelte and GPUI PWAs in touch emulation. It captures history, unread messages, completed replies, waiting questions, active work and reduced motion in Chromium and Windows WebKit at 390×844 and 320×844. The comparison checks actual pixels, accessible names and hit regions. A separate polite status reports pending chats without renaming the Agent tab or announcing a running timer. A row with a context menu advertises the popup, while the current conversation retains page semantics.

The Pinned heading is an operable disclosure in GPUI. It remains 44 px tall on phones, unlike the static 28 px reference heading. This moves the following rows down 16 px. The test checks both dimensions and adjusts only those row origins before comparing geometry. In `sidebar-pair-BXaxeR`, the resulting pending badge, archive action, waiting question and unread markers aligned within 1 CSS pixel on both phones in both engines.

Use `node qa/sidebar-native.mjs ../artifacts/gpui/native-pair-XXXXXX` with an isolated pair from `qa/baselines/native.mjs`. For separately captured reference and candidate directories, pass the Tauri directory first and GPUI second. No process is launched by this pixel check. It compares actual 1200×760 History frames, including the rendered logo, wordmark, mode tabs, search, folder names, account glyph and conversation text. At 150% display scale, independently positioned halves had opened a visible gap in the name. One shaped line with both font weights brought the measured ink width from 127 to 124 physical pixels against 120 in Tauri. The seam and row checks passed on History and warm History.

`node qa/workspace-native.mjs --sidebar-keys` now checks Ctrl+K, focus glow, Tab, Enter, clearing and pointer activation in Conversations, Screens and Workflows. The shared Conversations and Screens editor keeps the query across navigation. Only the current list handles Enter. Screens does not trigger a chat body scan. Reload reconnects the editor to the existing screen list.

A touch on the search prefix originally focused the editor on desktop, but the enclosing phone focus trap took it back as the event bubbled. Claim only an unhandled press after the input and Clear button have had their turn. The browser keyboard can still be disarmed even with correct focus after Clear. The test checks the real keyboard receiver, its accessible name, input mode and subsequent text. Browser emulation cannot prove that a physical iPhone presents its keyboard or that VoiceOver announces these controls.


Clearing a query in Screens also used to leave a stale chat filter because a programmatic input reset suppresses Change. The clear action now emits that notification once. The regression passed Windows UI Automation plus both phone engines in `product-3kAdSe`. The activity and grouping journeys passed on all three targets in `product-trQCDW` and `product-YK9HfP`. The separate `qa/motion.mjs` run in `motion-hgaDGO` checked transitions and reduced motion, including actual held text at twice logical resolution.
