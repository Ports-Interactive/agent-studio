---
paths:
  - "src-tauri/core/src/sends.rs"
  - "src-tauri/core/src/sends/**"
  - "src/lib/{app-sends,queue,auto-continue,idle-compact,domain,usage}.ts"
  - "native/src/composer/{send,sending,queue}.rs"
---

# Sending messages

The app starts every reply this computer runs (`sends.rs`): what the user sends, what waits in the queue, and what it goes on with by itself. A window only asks, and follows the reply by its run.

- A send takes the chat's place, adds message and reply in one save, and then starts the CLI. One that does not go leaves nothing in the chat. One that fails later says why in its reply.
- The window asks after every change made before the message was written, and names the settings as they were then: a later choice is the next reply's. A queued message carries them too, but a later choice for its chat counts more (`queue::goes_with`).
- **One computer alone sends what waits in a chat:** the one that runs the chat by its own copy of it. No chat goes from one computer to another, so what a message says of its account never decides that: were each to go by it, two could send.
- **What the app decided from a chat is looked at again in the save that carries it out** (`Own::still`): the user, another device or a turn of the CLI may have come first. Do the same for anything new it sends.
- A queued message keeps its id as it is sent, by which the sender and every merge tell that it went (`holds`): the device that wrote it may have heard nothing of it, and queue it again.
- A reply's end is noted before its place is free. A step of a chat reads what runs, takes the ends, and then reads the queue, in that order, or what waits behind a stopped reply is sent.
- After a start nothing goes by itself until a window has saved what its start changed and the workflows said which chats they drive, or for a minute where neither comes. Nothing goes while the app quits, updates or turns the computer off.
- A panic as it looks at a chat leaves that chat alone for five minutes: uncaught, one chat would close the app after every start.
- **The rules stand twice,** in Rust and in the page's modules (`queue.ts`, `auto-continue.ts`, `idle-compact.ts`, `historyFor` and their neighbours), for the phone and for chats on another computer's account: change both together, to the byte, since a session tells by its history whether it goes on. `node scripts/send-cases.mjs` records the page's answers, and `sends/differential_tests.rs` compares them, only when asked.
