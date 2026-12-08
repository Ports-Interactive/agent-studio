# Rust migration: removing the server's webview

Today the window does more than show the app. It also syncs chats, records replies, sends messages and runs workflows, so the server has to keep a hidden one open.

These tickets move that work to Rust. At the end, the window is only the interface, and the server runs without one.

Do them in order. After each one, the app works as it did before.

## 1. Let Rust own the chats

The window loads, changes and saves the chats today. Make Rust the only one that does, with the window showing them and asking for changes.

**Done when:** the window never saves a chat itself.

## 2. Sync in Rust

Rust keeps this computer's chats and the sync server's the same, and merges the changes when two devices edited the same chat. A mistake here could delete chats everywhere, so test it on a copy of real chats first.

**Done when:** chats sync without the window.

## 3. Record replies in Rust

What an agent writes and does goes straight into the chat, instead of passing through the window.

**Done when:** a reply is saved in full without the window.

## 4. Send messages from Rust

Rust starts every reply: the messages you send, the queued ones, and chats that continue after a usage limit.

**Done when:** a queued message is sent without the window.

## 5. Answer other devices from Rust

Rust tells the other devices that this computer is online, and does what they ask: run a chat, list folders, sign in to an account.

**Done when:** a chat started on the phone runs without the window.

## 6. Run workflows from Rust

Rust runs both kinds of workflow, including their schedules and triggers.

**Done when:** a scheduled workflow runs from start to end without the window.

## 7. Start the server without a window

In server mode, the app no longer opens a window, so it needs neither the webview nor the virtual screen.

**Done when:** the server does everything it does today with no webview running.

## 8. Switch the VPS over

The VPS installs the version without a webview, and what only the webview needed is removed.

**Done when:** there is no webview on the VPS.

## Not changing

The desktop and phone interfaces stay as they are, and so does the sync server.
