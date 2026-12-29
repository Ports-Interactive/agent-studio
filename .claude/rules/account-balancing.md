---
paths:
  - "src/lib/account-balance.ts"
  - "src-tauri/core/src/workflows/usage.rs"
  - "native/src/settings/new_chats.rs"
  - "native/src/composer/balance.rs"
  - "native/src/composer/balance/**"
  - "native/src/model/balance.rs"
  - "src/lib/components/{NewChatSettings,PoolUsage}.svelte"
---

# Start on the least used account

Off unless its user turns it on, on that device alone. docs/decisions/which-account-a-new-chat-takes.md has why.

- **How accounts compare** is the owner's own wish, changed twice before it was right. It stands twice, in `account-balance.ts` and in `workflows/usage.rs`, by which 2.0 and the workflows go. Ask them before you change how the two limits weigh, and never let one alone decide:
  - An account's room is what its week has left for each day until the reset, times the share of its 5-hour limit the new chat would have there, divided among the replies running on it.
  - An account in the last day of its week comes first, while less than 95% of the week is used and the chat gets at least 30 points of the 5-hour limit.
  - One without a 5-hour limit takes any number of chats at once. One without a reading comes after those with room, one used up last.
  - Accounts that are nearly level take turns.
- **Only checked accounts are ever chosen** (the owner's words), also when all of those are used up. The list is by computer.
- It chooses for whatever begins without an account: a new chat, a workflow's step, a chat an agent starts. Chats that exist, retries, queued messages and forks stay where they are.
- It never moves the account under a draft with text or images, or while the picker is open. A choice by hand ends it for that chat, and one it made is never remembered as the user's.
- It chooses at once from the readings there are, and once more when fresh ones came.
- Overall usage shows what the checked accounts of one computer, in 2.0 also of all, used together, on average, each account counting once.
- In 2.0 Settings can also name one account for the new chats of an agent.
