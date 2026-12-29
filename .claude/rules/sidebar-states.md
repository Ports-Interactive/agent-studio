---
paths:
  - "src/lib/{sidebar-motion,snoozes,pins,sidebar-order,reorder,row-icon,row-stand}.ts"
  - "src/lib/components/{MessageFlights,CompactingMark,MonitorMark,HourglassMark,GaugeMark,WorkMark,LimitMark}.svelte"
  - "native/src/sidebar/{lights,snoozes,groups,lines,order,pins,reorder,marks,flights,faces,waiting,top}.rs"
  - "native/src/sidebar/rows/**"
  - "native/src/now/**"
---

# How a chat stands: lights, rows, Now, snooze, pins and order

**Lights (2.0).** One light for a chat, the same on its row, its tab, in Now, in the side panel and on the rail (`sidebar/lights.rs`). The marks are the owner's picks:

- Finished: a blue disc with a check. Waiting: a still grey dot, but for the slice of a wait whose end is known. At work: a dot in the accent that beats, with a ring of the plan's steps around it once there is a plan. A chat that waits in the middle of its plan keeps its ring, in grey.
- The steps are those of the plan the agent goes through, whichever reply made it. A turn nobody asked for goes on with it; only what its user, or the chat that started it, asks for begins anew.
- A failure comes before a Monitor that still watches. A question of a chat folded away under a row shows on that row. The app's own compaction of a chat at rest is neither work nor news. A comparison goes by the run its light is about, never by the first one.
- Screens and visuals draw the same lights from a copy, `.light` in `src/lib/kit/kit.css`: change it with that of `native/look/app.css`.
- The sheet leads from one light to the next: no duration in Rust, and nothing replays as a row comes into view.

**Rows (2.0 and the phone).** White is the user's turn, seen or not, until the chat runs again. A new state gets a place in `stands` and `rowStands`.

- The grey names of chats at work, picked on 2026-12-27, were turned down after a day of use: most of the list was grey. What takes their place is picked and being built with a new Customize. Don't build on the grey.
- Judge the look of a state over a list as it mostly stands, many at work and few done, and not over one with some of each.

**Now (2.0),** which the owner calls the inbox, holds every chat in use until it is moved to History: reading one never takes it away. What was read stands under Read and is no news anywhere: no other number counts it. A chat an agent started comes here only as it needs the user. A place there follows from its light, never by hand. Whatever shows other chats while the window goes nowhere calls `sidebar::reads`, or their news counts as seen.

**Sidebar motion.**

- A message between chats runs as a wire from its sender's row to its reader's, the owner's pick after a flying envelope felt "a little childish". It says nothing of the text. An envelope stays until the message is read; the broker's states are numbered, and none is told after a newer one, or the envelope stays for good.
- The wire is one stroke on whole device pixels, moved by transforms from the layer's origin: Chromium draws an SVG laid out at a fraction of a pixel up to a device pixel off. It never crosses the bar of the open chat's row.
- A compaction the app makes by itself is grey, one of the chat's own reply is in the accent (the owner's words).
- One setting of the device turns all of it off (class `sidebar-motion`), and a new mark moves only under that. Spinners are not part of it.

**Snooze** puts a chat away until the desktop app starts again, on any computer. A reload, the tray and a server host are no start.

- It ends by itself once its chat's newest message is another one, whatever the devices' clocks say. Open on a card that is back changes nothing else: the card stays.
- Snoozed chats stand by project, in the order the lists have, and the first of a project names it for all. A chat that stands out of its folder says which that is: in Back again, Snoozed, Pinned and History by sessions.
- 2.0's History begins with its snoozed chats, those that are back since the last start among them, on the same ground as Back again. 1.x marks their rows with an alarm.

**Pins** keep a chat at the top of the tab it is in, and never move it between Active and History.

**Order.**

- Chats, folders and computers move by hand within their own list, by drag, by Alt and the arrows, and on a phone through the menu, since a drag scrolls there. Nothing moves during a search.
- **Never order a group by its latest chat** (the owner: "I want their position to be consistent"). Folders placed by hand come first, the others as they were first used, Standalone last. 1.x still has those by their latest chat. A move counts those out of sight too, so that it changes the place of the one moved alone.
- Places are `{id, rank, at}` with ranks as fractional keys, so a move writes only what it moved and what had no place yet.

**Merging.** `snoozes`, `pins` and `sidebarOrder` are optional synced fields: each side's changes since the base, the later one of the same item, and undoing yields to doing again. A side without the field, an older relay or app, removes nothing and is not written back after each foreign write. A sync applies every such setting through `applySharedMeta`: pins once stayed behind for want of it.
