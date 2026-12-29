---
paths:
  - "src/lib/{mentions,commands,drafts,draft-exchange,input-templates,queue,images,mobileViewport}.ts"
  - "src/lib/components/{ComposerCommands,InputTemplates,ImageAttachments,TemplateField}.svelte"
  - "relay/{drafts,images}.ts"
  - "src-tauri/core/src/{drafts,mentions,chat_images}.rs"
  - "native/src/composer/**"
---

# The composer

**What its user wrote is never lost.**

- It is saved somewhere at every moment: in its message once the app saved that, until then as the draft. A message nothing could keep comes back to its composer with the reason in 2.0, and stays in its chat with it in the page. In 2.0 a message on its way stays the draft until then (`composer/drafts/going.rs`), and one that begins a workflow or a comparison is saved before anything is made of it.
- Drafts belong to a chat, or to a new chat not sent yet, which stands in its folder as a row of its own and is no conversation: no count, no badge, no History. Several can stand in one folder. Emptying one or sending it takes it away.
- Never put drafts into the workspace, its exports or its sync: the relay keeps them in a store of their own. That store takes a draft only from a device that had seen the one it replaces. A device that had not puts both texts together and sends that.
- A draft that was sent, emptied or discarded is remembered for a month, so that a device that missed it does not bring it back. Clocks differ, so a change is stamped after every version its device knows.
- `draft-exchange.test.ts` plays three devices at random against the real store. Keep it passing, over many seeds after a change.
- An image is in the relay's store before a draft names it for others, and in the device's before a message names it, so nobody is shown one they cannot read. Text waits for no image.

**Images.**

- The chat data keeps only `{id, name, mediaType, hash, bytes}`. The bytes stand once on each computer and once in the relay's store, as they came: nothing makes them smaller, and nothing refuses a message for their number or size. A provider that takes fewer says so itself.
- Before a chat syncs, or a reply for another computer is sent, the relay has to have its images. A chat naming one nobody has stays unpublished, with a notice.
- They go to a provider as structured data on stdin, never as a path or as text, and never into titles, token estimates or tool activity.
- An image nothing saved names goes after an hour (a day in the relay), counting rewinds, waiting runs and drafts. Keeping one again renews its hour, since nothing names it between the end of its draft and the save of its message.
- The base64 check has no group repeated for every four characters: that overflows the regex engine on a large image.
- Drops reach the page only with Tauri's own drag handling off.

**Mentions, commands, templates.**

- Choosing one only edits the draft. It never sends, starts a run, brings a chat back from History or changes settings. A command that cannot be used keeps the draft and says why; never send it as prose.
- Finding names never reads a file's body, starts a turn or changes an app's settings. The catalogs belong to the account, computer and folder at hand and are never saved.
- What Codex knows natively (a skill, an app, a file) goes with the message it was chosen for, and never again with a later one.

**The box.**

- In 2.0 it is Tall from the start, with room for three lines, and has Templates beside its + (both the owner's words). Who chose another shape or other buttons keeps them.
- What stands beside it moves nothing. A press on it beside its text and its buttons goes on writing.
- On a phone the composer of an open chat rests as one line until somebody writes in it, with the send button always beside it (the owner's words). Focus has to come within the tap, or the phone opens no keyboard. A message that was refused stays there with its reason.
- Choosing the same computer or folder again changes nothing. A check that comes late never replaces a newer choice.

**Going on.**

- Retry never goes over a chat that lacks the message it answers: it reads one the window does not hold whole first. The chat is held from the press until its next reply is there, so a second press does nothing.
- Stop is for one reply, by its run. Pressed before the app took the message, it keeps that from going.
