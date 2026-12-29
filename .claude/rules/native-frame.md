---
paths:
  - "native/src/{frame,window,shell,palette,watchdog}/**"
  - "native/src/{shell,start,start_times,tray,instance,autostart,desktop,menu_bar,health,watchdog,palette,identity,main}.rs"
  - "native/src/model/nav.rs"
  - "native/tauri.conf.json"
---

# The native window's frame, tabs and places

- **Going somewhere takes the room of the tab that shows** (the owner's pick): a chat from a list, found, told of by an alert or begun with + or Ctrl+N, and a page. Nothing done in a place makes its tab stay, and nothing opens one nobody asked for: `nav.go`, and `How { apart: true }` only for Ctrl, the middle button, "Open in a tab" and the + beside the tabs. A place that is open already shows where it is, a tab kept from its menu stays, and a page gives the room back to its chat as it closes. Customize has the older ways (`do.row`).
- **Tabs are as wide as one another,** by the room and their number alone, and nothing that goes on in one moves another. Past the narrowest width they scroll (the owner's pick of five): each end counts those out of sight and lists them, and the + stays in sight. The tab that shows comes into sight as it does, but not again for whoever scrolled it away. After one closed under the pointer the others keep their width until it leaves, so that the next has its × there.
- **What takes room beside a place stands with it.** The side panel goes by `Nav::on_screen`, never by `Nav::place`, and `Shown::turn` decides before anything is laid out, or the next chat shows unread first and then as it is. What a place shows is let go of as the next one can be seen (`Came`), and a page kept while a chat shows asks for nothing meanwhile.
- **What the app looks for right after a start moves nothing:** nothing stands over the message box while agents are looked for or other computers are yet to be heard of, a message sent meanwhile waits, says so and goes by itself, and the models each account listed last are kept on the device.
- **Ctrl K finds everything** (`palette.rs`): a chat in use or in History by its title and note, then by the words around it (agent, model, account, folder, worktree, computer), and unsent drafts, settings, looks and commands. Whatever a search of 1.x found by, this finds by, since no list has a field of its own.
- **The window's own buttons** are 46 pixels wide each and reach the very corner in every arrangement, as Windows has them, with a rounded square under the pointer as any icon button (the owner's words). Whatever shares a head with them gives way: a row of tabs in a head is `kit::tabs_within`, never `kit::tabs`. What lies over the head they end, as the side panel of a narrow window does, ends with them itself.
- **On a Mac** the system draws those buttons at the upper left. A head that can come to stand there goes through `frame::clear`, or `frame::clear_over` where it lies over the end of the page. `shell_tests/buttons.rs` holds every arrangement to both, on Windows too (`frame::AS_ON_A_MAC`).
- **Keys.** What the app does by a key wherever the keyboard is, is an action and never a key handler, so that Customize and the menu bar know it. Command is `Ctrl` in what Customize keeps, the Mac's own Control is `Control`. With Option a field gets the letter that writes, so such a key of the window does nothing while one writes.
- **The app ends through `window::quit` alone,** whoever asked. What a quit waits for says so in `has_owned_work` and never waits for good.
- **One app with 1.x:** the same identifier, app data, release feed and signing key, so each version updates to the other's next; `native-package.test.ts` holds the two together. Its own are Start with Windows (off unless chosen, starting hidden in the tray) and one Reload window, which builds the window again.
- The system draws the frame as dark or light as the app is, and as itself under System (`look::frame`).
- Try a change of the heads, the keys or the end of the app on a Mac too, with `native-window-smoke.mjs` and `native-composer-smoke.mjs`.
