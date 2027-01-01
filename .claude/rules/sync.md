---
paths:
  - "src/lib/{sync,incremental-sync,change-marks,chat-snapshots,json-equal,chat-bytes,pieces}.ts"
  - "relay/**"
  - "src-tauri/core/src/{relay,sent,sync_state,relay_sync}.rs"
  - "src-tauri/core/src/relay_sync/**"
  - "src/lib/sync-schema.test.ts"
  - "tests/app-sync.spec.ts"
  - "src-tauri/src/forward.rs"
  - "src-tauri/core/src/relay/**"
  - "src/lib/components/WorkspaceAdministration.svelte"
  - "native/src/connections/{sync,pair}.rs"
  - "native/src/model/link.rs"
  - "native/src/administration/**"
  - "docs/promises/sync-and-phone.md"
---

# Sync over the relay, and private workspaces

**A workspace is its own.**

- What a client may see follows from its key or session, never from a workspace id it names. Chat, job and device calls stay inside one workspace for the admin too.
- There is exactly one enabled admin. Giving the role to another takes it from the first in one step, and roles nobody can read are refused.
- A key is shown once and stands in no log and no saved data. Pairing with another workspace is refused before anything local is published or replaced. Revoking keeps the data.
- HTTPS, except on this computer itself. No provider credential ever goes through the relay. The pairing lies in Windows' Credential Manager or the Mac's keychain (`src-tauri/core/src/relay/credentials.rs`); Linux keeps it in memory.

**What a merge promises.**

- Nothing one side lacks is deleted for that, unless the base says that side deleted it. A chat this version cannot read is neither saved, merged nor taken for deleted.
- Two copies of one reply never make two chats: the later one wins (`laterReply`). A copy that holds nothing new is the earlier one.
- What the computer that ran a reply says of its end counts most, and while it runs one no other device ends it (`Options::own_run`). One that a later reply follows runs no longer, whichever device says so. A reply saved as running that nobody runs is ended without an alert.
- A conflict copy never keeps a reply running. Remote work is not run again by itself.
- **A chat's settings travel apart from its queued messages,** so each message carries those its writer saw, and when they were chosen, and goes with the later of those and its chat's (`goesWith`). Whatever changes a chat's settings says when (`chosenAt`), after all it knows of, and a merge keeps the two together. Others that come with no later time came through an older app or relay and count as chosen last. Not so where a sync's result is merged once more over what changed here since (`newerHere`, `merge_since`): there the other side did not come from the base. To hold a message back until its chat went, or to let it wait for the chat, was built and left ([why](../../docs/decisions/waiting-messages-belong-to-the-workspace.md)).
- What the relay took counts as taken, also where a later upload, the checkpoint or a second merge fails, or its answer never comes: or a message that was sent comes back, a choice is undone, and what changes once more is doubled. So an upload with a change of this device's own is written down before it goes and until the checkpoint holds it (`Sent`), and the relay says which ones it took of whoever asks (`took`). It is written down as this device has it, and as merged only once that is saved here: an upload carries other devices' changes too, which the older copy here would undo. One that nobody heard of is settled before anything else goes, by an upload that carries nothing: the relay then stands past the revision it names. After a change to what a sync sends or reads, run many of the random syncs, which found what reading didn't: `RANDOM_SYNCS=1000` before the tests of that name, in `transport.test.ts` and `relay_sync/tests/random.rs`.
- **A new saved field works between devices only once a released relay knows it:** the relay drops what its schema does not name, and the VPS gets new code only with a beta. Until then a side without the field is an older one: keep ours, and don't write it back each time. Add the field to the schemas and to the relay, and say so when a development build is tried with the phone.

**What a poll may cost.**

- Nothing, while nothing changed: only the revision is asked for. Never copy, compare or save the whole workspace, and never ask a relay that has the routes for chats for the whole state.
- A running reply is no reason to sync: only its events are, and a call's running time counts as none.
- **What changed goes over, never the whole chat.** A chat names the work of its replies and their pages, which the relay keeps as pieces, each once ([why](../../docs/decisions/work-goes-over-once.md)). Neither send, load, save nor compare a piece that both sides name. Large changes take turns, one its reader waits for goes at once, and none is refused for its size. A first sync takes the chats in parts.
- **The same data has the same names,** or two computers send each other a chat for ever: cut a message as the copy beside it was (`cut`, `cutChat`), and change the rules or the canonical text only in both languages. `pieces.cases.json` holds them to each other, and `random_edits` in `relay_sync/tests/cut.rs` holds the merges of named chats to those of whole ones.
- No schema takes a name, so what is not whole is neither shown nor saved here. Make it whole first (`whole`, `wholeChat`). On the relay a chat's pieces are written before the chat.
- Compare settings by the ids of their items, never by their order: two computers once sent the same list back and forth at every poll.
- The checkpoint is written after the workspace and names the revisions it stands for, so that a crash between the two never lets an old copy win.
- In the page, change a message by replacing its parts, never in place, and mark the message: the copies share what did not change.

**The rules stand twice,** in `relay_sync/` for the desktop and in TypeScript for the phone and older relays: change both together. `node scripts/sync-merge-cases.mjs` records the page's merges and `relay_sync/differential_tests.rs` compares them, only when asked; `sync-schema.test.ts` holds the schemas together at every run. A mistake in a merge deletes chats on every device: run the tests of `relay_sync/tests.rs` that take `RELAY_SYNC_REAL=<a copy of the app's data>` as well, never over the data itself.
