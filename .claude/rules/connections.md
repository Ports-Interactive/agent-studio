---
paths:
  - "src/lib/components/{FleetManager,ConnectionDialog,AccountControls,AccountMark,AccountChanges,AccountUsage}.svelte"
  - "src/lib/{fleet,locations,account-colors,sign-in,installation}.ts"
  - "src-tauri/core/src/{providers,profiles,sign_in,lending,cli_queries}.rs"
  - "src-tauri/core/src/providers/login_console.rs"
  - "native/src/connections/**"
  - "native/src/model/{accounts,account_colors,sign_ins,fleet}.rs"
  - "native/src/model/accounts/**"
---

# Computers, accounts and sign-in

docs/promises/accounts.md has what is promised.

**Logins belong to the CLIs.**

- **Never read, copy, renew or keep a Claude credential:** Anthropic's terms forbid it. A Codex token is read only through the Windows Codex, to lend its login to WSL, and is written nowhere.
- What the app reads of a login is the identity the CLI reports, for this session only.
- The app leaves every login as it is: it never signs one out, removes or renames it by itself. A terminal's login is added only while no account of that agent is there, so a removed one stays away while another is there.
- Never send a chat to another account because its own is missing or offline.

**Claude logins end.**

- Whatever the app does, one ends about 30 days after its sign-in. A CLI finds out only as it next tries to renew.
- Claude Code renews as any command starts, and a quick one that exits before the new token came has spent the old one: that signed the account out every morning. So commands that answer from local files run with every connection refused (`providers::offline`), and nothing kills a CLI while it renews.

**Signing in.**

- It runs the profile's own CLI hidden, and only its page opens. Antigravity alone gets a console of its own. An account is connected once its CLI says so and its check agrees. Pages and codes stay in memory.
- Codex signs in one account at a time on a computer, since its page comes back to one fixed port. A lent login needs `experimentalApi` declared, or Codex refuses it.
- An account of another computer is signed in there, asked through the relay. Nothing opens on that computer.
- Each sign-in is followed by itself: running replies and other checks never disable the button, and a button that is off says why.
- A check that failed is "could not check", never "signed out" and never "no CLI".

**Gemini.** Antigravity keeps one login for each user of the system. A second account is kept apart by two undocumented switches, so ask an empty folder of its own first whether they still hold, and refuse the account while they do not. Ask `agy login --status` and `agy usage --json`, never `--print`, which opens Google's sign-in page each time.

**On Windows** run what a CLI's npm package declares as its entry, never npm's shell shim.

**What is shown.**

- 1.x arranges Connections by computer, in cards. 2.0 has each account once, with a column for each computer. Neither explains, both keep details in a dialog, and no setup is mixed between computers.
- One account has one name on every computer. A new name offers to change the others too, which is off at first where both logins are known and differ. A Codex login and the WSL profiles that borrow it always share one.
- Each account has one of ten named colors, which marks it wherever the app names it. An account takes the color fewest accounts beside it have, its user's own choice wins, and a color of a newer release shows as grey. Merging goes by account, not by what the base holds, since an older relay drops the list.
- The last reading of an account's limits stays on the device and shows at once as the app starts, while a new one is read.
- An option whose account is signed out says so and leads to its row.
