---
paths:
  - "src/lib/folders.ts"
  - "src-tauri/core/src/{folders,standalone}.rs"
  - "src-tauri/core/src/folders-*.sh"
  - "src/lib/components/FolderBrowser.svelte"
  - "native/src/chat/folders/**"
  - "native/src/model/places.rs"
---

# Folders and where a chat runs

- A chat has a computer, and a project folder if its user wants one. Without one it is Standalone, with a working folder of its own on that computer, which stays when the chat is deleted. The binding is in that computer's data alone, never taken from a request.
- Computer, folder and account stay the chat's. **A folder that is not there is an error,** never a reason for another folder, computer or the app's own.
- A WSL folder chosen on Windows moves a new chat to that distribution. A chat saved with Windows running one keeps doing so.
- Nothing of the app's is written into a project.
- Looking for a folder tells names only, with hidden and `.git` marks: never what is in a folder, and nothing is made, moved or deleted there.
- When the app starts, the chats go to History as they are, but for those waiting for a limit, and in 2.0 those cut off by a stop. A server never does this. Only a message that is really sent brings one back.
