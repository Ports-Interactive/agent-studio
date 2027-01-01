---
paths:
  - "src/lib/{sidebar-motion,snoozes,pins,sidebar-order,reorder,row-icon,row-stand,row-ways}.ts"
  - "src/lib/row-templates.json"
  - "src/lib/components/{MessageFlights,CompactingMark,MonitorMark,HourglassMark,GaugeMark,WorkMark,LimitMark}.svelte"
  - "src/lib/components/Row{Title,Mark,End,Lights,Sample,Choices}.svelte"
  - "native/src/sidebar/{lights,snoozes,groups,lines,order,pins,reorder,marks,flights,faces,waiting,top}.rs"
  - "native/src/sidebar/rows/**"
  - "native/src/now/**"
  - "native/src/look/ways.rs"
  - "native/look/ways.css"
---

# How a chat stands: lights, rows, Now, snooze, pins and order

**Lights (2.0).** One light for a chat, the same on its row, its tab, in Now, in the side panel and on the rail (`sidebar/lights.rs`). The marks are the owner's picks:

- Finished: a disc with a check. Waiting: a still grey dot, but for the slice of a wait whose end is known. At work: a dot that beats, with a ring of the plan's steps around it once there is a plan. Their colors are the rows' below, wherever they show. A chat that waits in the middle of its plan keeps its ring, in grey.
- The steps are those of the plan the agent goes through, whichever reply made it. A turn nobody asked for goes on with it; only what its user, or the chat that started it, asks for begins anew.
- A failure comes before a Monitor that still watches. A question of a chat folded away under a row shows on that row. The app's own compaction of a chat at rest is neither work nor news. A comparison goes by the run its light is about, never by the first one.
- Screens and visuals draw the same lights from a copy, `.light` in `src/lib/kit/kit.css`: change it with that of `native/look/app.css`.
- The sheet leads from one light to the next: no duration in Rust, and nothing replays as a row comes into view.

**Rows (2.0 and the phone).** A row says how its chat stands by one word, `Is` in `rows/face.rs` and `rowStands` in `row-stand.ts`, and a new state gets its place in both. How that looks is its user's: any number of ways at once, a color for each state, and a light beside what is their turn.

- **A new way has to look right beside every other.** It goes into four places: `ways.rs` with `ways.css`, the design's page (`ways.js`), `row-ways.ts` with the phone's styles, and a template in `row-templates.json`. `row-ways.test.ts` holds the names and colors of the first and the third together. A phone's rows have one line, so no way that needs a second.
- Since when a question waits is what the computer that asked it noted (`askedAt`). Where an earlier release noted nothing, the mark stands without a time: never work one out from when a window came to see it.
- Judge the look of a state over a list as it mostly stands, many at work and few done, and not over one with some of each.
- Any color that is picked is made lighter or darker until it reads on the list's ground, and what is to be read never fades.
- The lights reach over the rows beside theirs, so all lie beneath all rows, in a layer of their own. What pulses or passes is moved by the window, and draws no row again.
- As the list scrolls its rows are moved as they were drawn. What shows with the pointer stays with the row it was on until the list rests, as in a browser: followed on its way, it cost a third more in the slowest frames.
- The mark on a print stands in its lower corner, and in the upper one where the lower has the sign of a sub-agent or a sub-chat: both are the owner's picks, and neither covers the other.
- A row that stands for a chat folded away beneath it looks as one that asks and says what for, with nothing of its own beside that.

**Now (2.0),** which the owner calls the inbox, holds every chat in use until it is moved to History: reading one never takes it away. What was read stands under Read and is no news anywhere: no other number counts it. A chat an agent started comes here only as it needs the user. A place there follows from its light, never by hand. Whatever shows other chats while the window goes nowhere calls `sidebar::reads`, or their news counts as seen.

**Sidebar motion.**

- A message between chats runs as a wire from its sender's row to its reader's, the owner's pick after a flying envelope felt "a little childish". It says nothing of the text. An envelope stays until the message is read; the broker's states are numbered, and none is told after a newer one, or the envelope stays for good.
- The wire is one stroke on whole device pixels, moved by transforms from the layer's origin: Chromium draws an SVG laid out at a fraction of a pixel up to a device pixel off. It never crosses the bar of the open chat's row.
- A compaction the app makes by itself is grey, one of the chat's own reply is in the color of work (the owner's words, when that was green).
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
