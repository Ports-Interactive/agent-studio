---
paths:
  - "src/lib/{seen-end,answer-top,chat-places,chat-recall,disclosures,chat-days,virtual-space}.ts"
  - "src/lib/components/MessageView.svelte"
  - "native/src/chat/*.rs"
  - "native/src/chat/{column,find,tests}/**"
---

# The chat view

What both windows promise:

- **A chat follows its end** until its reader scrolls up, or opens something that takes the end out of sight. Nothing else ends that: a press goes nowhere, so it only holds the view while the button is down. Going back to the end follows it again, also where the end moved on while the wheel was still on its way. A sub-agent's panel follows by the same rules.
- **What its reader opens or closes stays where it is,** over blank room near the end. Scrolling up and new content use that room up.
- **As a reply ends the chat shows its answer from the top,** where it is longer than the view, since it is read from there. What the agent said on the way is no answer. There the chat follows its end no longer, and what comes by itself leaves its reader with the answer. One that shows whole stays at the end. A reply that failed or met a limit shows its end, where that is told. Whoever was reading the words as they were written reads on at the same line.
- **Whoever is further up in a reply as it ends sees nothing move, to the pixel** (2.0): it stands as they read it, its work unfolded and without its heading, until they are back at the chat's end and none of that work shows (`story::stays_as_read`, `MessageList::stands_no_more`).
- **Coming back finds the same place,** held while content that sizes itself later grows around it. A chat left at its end is at its end, or at the first answer that came since; nothing that came meanwhile is gone through before its reader's eyes. Places are this window's memory: never saved, synced or exported.
- **What an agent said is shown whole,** also while its reply waits for background work.
- **Closed content stays out of the page** until it is first opened (work, groups, calls, edited files, diffs), and what was opened is found open again. A running reply's work and the Work history it becomes are remembered apart, so that history still starts closed.
- **Day divisions** follow each message's recorded time on the reader's own clock. They stand between messages, never inside one, and are worked out in the window, never saved, exported or replayed.
- The message box grows with its draft and then scrolls, and a followed chat keeps its end in view as it does.

In the page (1.x and the phone):

- What a reply streams is followed at once, never by an animation. A message sent from the end glides into view, one sent from above it moves nothing.
- The end to follow is the one the reader saw as they asked to go down: the browser glides there for some 200 ms while a reply moves the end on. Moves under a pixel add up, since a scaled display ends a glide in such steps.
- A scroll event comes a frame after its scroll, and a resize can lay the chat out twice. So an event that reports a place the chat was already read at changes nothing, and one from before the resize observer ran takes a followed chat to its end: read as the reader's, both left it short of its end, no longer followed.
- Content that gets shorter during a glide moves the position by itself: a move counts as the reader's only beyond what the scroll range changed by.
- A disclosure takes its state through `bind:open` with `disclosures`, never by an `open={…}` attribute, which Svelte writes again with whatever else changes and so closes what its reader opened.
- Closed `<details>` content is `display: none` (`styles.css`): Chromium's `content-visibility: hidden` froze long chats for seconds as text was selected.
- Size the message box with CSS `field-sizing`, never by measuring at each key.

In 2.0's column (`chat/column`):

- **What its user sends comes into view quickly, from wherever they are, and all else slowly** (the owner's words: "the rest keeps slow as now"): what a reply brings, a message the app sends by itself or that waited for the end of a reply, and the way back by the button.
- Whether it follows is `Column::following`, never how far it is from the end: it glides, so it is short of the end nearly all the time. A frame that leaves it short asks for the next one.
- Tell what the reader did from what comes by itself where each comes from: a press goes through `recall::set_open` or `Lane::set_open`, and what it had to read is told by `opened::moved`, in the same update as what came; `chat::changed` and `opened::comes` tell of what shows by itself.
- A place is remembered by the text's name, never by where it lies. The answer is another row once its reply ends, so whatever says the same under another key says which text it is (`Piece::begins`).
- A window out of sight is asked for no frame. With the first one back the chat stands where it would have got to (`comes_back`), and whatever else moves with frames has to do the same.
- **Find** (Ctrl+F) goes through all that the chat shows, out of sight too, and of folded work only what is open. While its bar is open the view moves only as the reader goes to a match. A piece that shows text to choose from says it (`Piece::says`) in the order it shows it.
- `chat/tests/{pressed,sent,ends,returns}.rs`, `column/state/sessions.rs`, `node scripts/native-follow-smoke.mjs` and `native-web-smoke.mjs returns` hold all of this. Give them what is new.
