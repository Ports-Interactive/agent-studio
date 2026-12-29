---
paths:
  - "src/lib/{notifications,desktop-notifications}.ts"
  - "src-tauri/core/src/notifications.rs"
  - "src-tauri/src/{alerts,badges}.rs"
  - "native/src/{alerts,badge}.rs"
  - "native/src/badge/**"
  - "native/src/sidebar/{alerts,alert_text,finished,waiting,watch}.rs"
  - "native/src/settings/notifications.rs"
  - "relay/push.ts"
  - "relay/devices.ts"
  - "src/service-worker.ts"
  - "src/lib/components/{DesktopNotifications,PushNotifications}.svelte"
  - "docs/promises/notifications.md"
---

# Alerts, the badge and the phone

**Who is told.**

- One alert for each end of a reply and each question, but not for the chat somebody looks at in a focused window. What that held back is never told later.
- Never told: how a chat ended that works for the agent that started it, a workflow's single chats, a compaction, what a start or a sync brings from before. Told later: a chat whose Monitor still works, once that is over, and a comparison, once its last run ends. What any of them asks its user, or answers them, is told at once, and so is a failure.
- An alert carries the chat's title and one line of the reply. No account, no server's name, and of a CLI only the error of a reply that failed. Only a delivery queue keeps that text.
- **A test app tells its user nothing** (the owner's words). Only the released app alerts from the first. Any build with an identity of its own neither alerts nor chimes until that is chosen in it, and a check whose subject is alerts turns them on itself (`set_desktop_notifications`), with the chime off. Which app Windows ever showed an alert of has a key under `HKCU\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings`.

**The badge** counts the chats in use whose turn is their user's. In 1.x it is the same number in the sidebar, on the icon and on the phone. In 2.0 the icon also counts the runs of workflows that ask, and the sidebar only what needs its user.

- Reading a chat never changes the number. A question counts, a chat whose Monitor works or whose limit is used up does not, and a comparison counts once, as does a chat for all that ask of those its agent started.
- In 2.0 its color tells more (the owner's picks): amber while something needs them, a failed reply they have not seen among it; else blue while something was never read; else dark. Count by the chats, never by the lights or by what stands on Now.
- It is drawn at the very pixels the taskbar has, since Windows blurs any other size. After a change run `cargo test --lib badge::tests::the_taskbar_shows_it -- --ignored`, which shows it on the real taskbar for some seconds.

**The phone.**

- Pushes are opted into on each device. Every push shows an alert: **iOS ends a subscription after three that show nothing,** so none is sent only to take one away or to change the badge. A chat read anywhere has its older alerts closed with the next push.
- An alert waits a moment before it goes, so that opening the chat on a computer drops it. It asks for immediate delivery, or a phone at rest gets it minutes late.
- The computer that runs a reply tells its end at once, since a hidden window's timers go once a minute.
- Keys, subscriptions and receipts stay in the relay's private data.
