---
paths:
  - "src/lib/{chat-uses,clock,row-icon,app-sessions,folder-icons,locations}.ts"
  - "src/lib/folder-icons.json"
  - "src-tauri/core/src/folder_icons.rs"
  - "src/lib/components/{ChatUses,FolderIcon,ConversationContextMenu,SidebarEmpty,SidebarResize}.svelte"
  - "native/src/sidebar/**"
---

# The sidebar

- **A row begins with the model and the account** it uses, without text (the owner's words: "show at glance what is the model and the account being used (visually, no text)"): the model's print framed in the account's color. They are the running reply's while one runs, otherwise the next reply's. A chat whose account is gone keeps its print unframed in the same place.
- **One icon for what a chat does or waits for,** and its hover and accessible name say all of it (the owner: "I'm not sure I like multiple icons"). In the page the envelope of a message from another chat and the blue dot stand beside it; in 2.0 nothing does. A new state gets its place in the order (`rowIcon`, `lights::of`), never a place beside the others.
- A running reply shows its time, counted from the one shared clock the reply's own time reads.
- **The blue dot** marks a reply that ended while its reader was elsewhere, and goes as the chat is opened. A Monitor still at work holds it back, a failed reply does not wait. What was read is this window's memory: never saved, exported or synced.
- **Under a row lies what works for the chat now,** and not what is done (the owner's words; not yet so in 1.x): its sub-agents, the chats its agent started, the chats of runs it started. Three that ended stay: the one on screen, one with an unread answer to its user, and one a stop cut off. Sub-chats in the toolbar lists the rest. The device chooses what of it shows. In 2.0 a small robot on the print says sub-agent, a speech bubble a chat that was started, and a sub-agent whose page shows stays listed too.
- **Active and History, by computer, session and folder.** Each folder's heading begins a chat there, with the exact computer, environment and path; a new chat on a WSL folder runs inside its distribution. Never tell a folder by its shown name, and never fall back to this computer when the one meant is offline. A chat without a folder is Standalone.
- **No list has a field of its own to search it** in 2.0: Ctrl K finds those chats.
- **Move to history** stays in the folder (the owner's words): the next chat there opens, or a new one with that folder once it has none left, never another folder's chat. 2.0 goes on to the first chat of any folder instead, which nobody has asked them about (docs/plan.md). A row's action leaves the open chat, its draft and the view alone. The chats an agent started go along, and it is offered only once none of them replies. Sending a message brings a chat back by itself, so there is no Restore.
- **Deleting** is in the row's menu, never in the chat's head. It asks first (2.0 lets its user turn that off, but where work would be lost), stops the exact run and waits for its end, takes in the last results of another computer before it deletes, so that late output cannot bring the chat back, and keeps the chat if the stop fails.

**2.0's list keeps its place while it is used, and only then.** The owner asked for both: that nothing jumps as chats come and go, and, a few days later, that no holes stay.

- It is in use for three seconds from the last its reader did in it, and while they hold something or a row's menu is open. Meanwhile every line in sight stays on its pixel, what leaves by itself leaves its room blank, and what comes takes such room first.
- At any other moment the list is as its lines alone have it, and all blank room is closed. Never keep room for nobody, nor for longer.
- What the user puts away themself closes up at once with all above it in place, so that the next row is under the pointer. Mark each new way of doing that (`acts_on` in `state.rs`, `under_key` for what works under a row), give a new heading its place in `Line::is_heading` and `Line::folded_by`, and have a line that holds several chats say which one left it (`Shown::acted_on`), or a hole stays under the pointer.
- Where there is no room, lines give way away from the reader: the row under the pointer, with the keyboard or whose menu is open stays. Clicks that go on after ones that put something away act on what is alike alone (`List::is_too_many`).
- A change and the closing after it are one step, and closing asks the same question as what has it closed again: in two steps rows jumped, or the list was drawn without end.
- A drag works on a copy of the lines. What moves by itself slides unless the window has no motion (`reduce_motion`).
- The scrollbar goes by the lines, never by the room that only keeps the view.
- `sidebar/tests/{places,rests}.rs` and the tests in `list/changes.rs` hold it over random lists: give them what is new. 1.x's list has its browser's scroll anchoring alone.

**What is saved of it.**

- History groups chats by the app's starts (`appSessions`, recorded by the desktop app alone, never by a server host or the phone). A chat belongs to the latest start before its newest message.
- A small model picks a folder's icon once, from the catalog in `folder-icons.json`. It reads the folder's name and the start of the first message, never the folder. The catalog, the drawn map and the prompt change together.
- `appSessions` and `folderIcons` merge by id against the base. A side without the field is an older app or relay that drops it: keep ours, and don't write it back after each foreign write.
