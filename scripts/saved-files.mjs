// What the app saved in its data folder, whole: the workspace and the sync checkpoint list their
// conversations, and a folder beside each holds every one of them in a file of its own
// (src-tauri/core/src/chat_files.rs). Releases up to 1.5.0 kept the conversations in the two files.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { withAdditions } from './chat-additions.ts';

/** A conversation of the workspace, which the list names by `entry`, as the app reads it (chat-additions.ts). */
export function savedChat(data, entry) {
  // What was added first: it goes after the conversation's own file, so whoever finds that has all of it.
  let added = Buffer.alloc(0);
  try {
    added = readFileSync(join(data, 'chat-additions', `${entry.file}l`));
  } catch (error) {
    if (error.code !== 'ENOENT') throw error;
  }
  return withAdditions(readFileSync(join(data, 'chats', entry.file)), added);
}

function read(data, list, folder) {
  for (let attempt = 0; ; attempt++) {
    try {
      const file = JSON.parse(readFileSync(join(data, list), 'utf8'));
      if (file.version !== 4) return { value: file };
      const chats = file.chats.map((chat) =>
        folder === 'chats'
          ? savedChat(data, chat)
          : JSON.parse(readFileSync(join(data, folder, chat.file), 'utf8')),
      );
      return { value: file.rest, chats, files: file.chats.map((chat) => chat.file) };
    } catch (error) {
      // A save gave a conversation another file since its list was read.
      if (attempt >= 20 || !['ENOENT', 'EPERM', 'EBUSY'].includes(error.code)) throw error;
    }
  }
}

/** The workspace, with its conversations. */
export function savedWorkspace(data) {
  const { value, chats } = read(data, 'workspace.json', 'chats');
  return chats ? { ...value, conversations: chats } : value;
}

/** The sync checkpoint, with the conversations of its baseline. */
export function savedCheckpoint(data) {
  const { value, chats } = read(data, 'sync-state.json', 'sync-chats');
  return chats ? { ...value, base: { ...value.base, conversations: chats } } : value;
}

/** The names of the files the workspace's conversations have. */
export const chatFiles = (data) => read(data, 'workspace.json', 'chats').files;
