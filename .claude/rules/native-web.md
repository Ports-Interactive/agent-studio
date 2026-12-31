---
paths:
  - "native/src/web/**"
  - "native/web/**"
  - "native/src/chat/ahead.rs"
  - "native/src/viewers/{video,sound,player,visual,surface,room}.rs"
  - "native/src/panels/{artifact,page}.rs"
  - "native/pictures/window/{hands,opens,on_mac}.rs"
  - "scripts/{native-web,native-web-smoke}.mjs"
---

# Web content in the native window

- **Web content shows through `web_view` and `WebPage` alone,** whose pool keeps few pages live. The browser makes and frees graphics memory as views are made, sized, hidden and shown, and the display then shows every window's frames late. So a page that opens takes the view of one out of sight, whose last picture stands for it; a view for visuals never gets smaller; and none is hidden while anything moves. A dialog dims the live page and has it take no press. Screens, claude.ai pages and what plays stay live.
- **Whatever takes the browser time happens before its reader asks for it.** It starts in one to two seconds and loads no video or sound for a page nobody could see. So from when the window has settled until a minute after it was hidden one view waits, awake and empty (`web::wait_in`), and the two videos or sounds nearest the view get ready beside it once the chat lies still, never while it moves (`chat/ahead.rs`).
- **No press is lost or needed twice.** One on what stands for a page, a still or the room a video comes into, is the page's as soon as that is there (`WebPage::press`). The keyboard moves at the press, never as the page comes: to a reader who went elsewhere since, a video only plays and any other page does nothing, and under a dialog, off the screen or in a hidden window nothing comes of it (`take_press`).
- A video gets its controls with its first picture, since Chromium turns a ring over it otherwise, and plays at a press without the 300 ms in which Chromium waits for a second one (`native/web/src/media.ts`). A page that opens again goes on where the one before it was, and begins again if that was over.
- **A page shows in one place at a time.** Where a frame draws one twice, only the first has it: what opens a page larger leaves its room where it was empty (`panel/page.rs`). One opened as large as the window was blank until then, on every system.
- **On a Mac WebKit takes calls on the window's thread alone** (`webkit/`), so nothing there waits for a page, and the view for the next one is made while nobody is at the keyboard or the pointer: the first holds the thread for 100 to 200 ms. The system stops a view that is hidden, so one that goes on out of sight lies in the window with no opacity.
- **There the app does what WebView2 does by itself.** A stroke of two fingers stays with what it began over, though AppKit gives each part to whatever is under the pointer by then. A page beneath a menu hears nothing of the pointer, and a key it has no use for does nothing in the window. Each view takes back only what was written in it.
- **Escape is a page's where something comes of it there,** and else closes what the page fills. Most pages close with it what they have open and say so to nobody, so `inside.js` compares the page before and after. `tests/native-escape.spec.ts` has the cases, in both browsers.
- **A request is known by a number, never by where it lies:** another may lie there while its answer is on the way, and WebKit ends the app over a piece of an answer nobody waits for (`serves.rs`).
- The views' page (`native/web`) uses 1.x's own modules and policies from `src/lib`: build it with `node scripts/native-web.mjs` after changing either, and never give a frame more than 1.x gives it. What differs between WebView2 and WebKit is in its `system.ts`, `media.ts` and `older.js`.
