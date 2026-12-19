/**
 * What this computer's app does with the changes a window asks for (src-tauri/core/src/chats.rs),
 * for the tests that stand in for the app.
 */
import type { ChatChange } from './chat-changes';
import type { Conversation, Message } from './domain';

export const needsWholeWorkspace = 'The whole workspace is needed to save this change.';
export const mustSendWhole = 'These chats must be sent whole:';
export const needsSavedWork = 'These chats must be saved whole:';

/**
 * Gives a message sent light the work its saved copy holds, or nothing where the two do not
 * belong together (src-tauri/core/src/light.rs).
 */
export type Restore = (sent: Message, saved: Message) => Message | undefined;

/**
 * The conversations once `changes` are applied to `saved`, in `order`, with the ids of those that
 * changed; or the app's refusal, thrown as its answer. Without `restore`, the app keeps no work
 * apart and takes messages as they come.
 */
export function applyChanges(
  saved: Map<string, Conversation>,
  order: string[],
  changes: ChatChange[],
  restore?: Restore,
): { chats: Map<string, Conversation>; changed: string[] } {
  const asked = new Map(changes.map((change) => [change.id, change]));
  if (new Set(order).size !== order.length || [...asked.keys()].some((id) => !order.includes(id)))
    throw needsWholeWorkspace;
  const whole: string[] = [];
  const work: string[] = [];
  const changed: string[] = [];
  const chats = new Map<string, Conversation>();
  for (const id of order) {
    const before = saved.get(id);
    const change = asked.get(id);
    if (!change) {
      if (!before) throw needsWholeWorkspace;
      chats.set(id, before);
      continue;
    }
    const held = new Map<string, Message>(
      [...(before?.messages ?? []), ...(before?.rewind?.removed ?? [])].map((m) => [m.id, m]),
    );
    const kept = new Set(change.kept ?? []);
    let refused = false;
    const withWork = (message: Message) => {
      if (!kept.has(message.id) || !restore) return message;
      const found = held.get(message.id);
      const restored = found && restore(message, found);
      if (!restored) refused = true;
      return restored || message;
    };
    const rewound = (head: Conversation) =>
      head.rewind && kept.size
        ? { rewind: { ...head.rewind, removed: head.rewind.removed.map(withWork) } }
        : {};
    let chat: Conversation;
    if (change.whole)
      chat = {
        ...change.whole,
        messages: change.whole.messages.map(withWork),
        ...rewound(change.whole),
      };
    else {
      if (!before) {
        whole.push(id);
        continue;
      }
      const put = new Map((change.put ?? []).map((m) => [m.id, m]));
      const messages: Message[] = [];
      let missing = false;
      for (const messageId of change.messages ?? before.messages.map((m) => m.id)) {
        const message = put.get(messageId);
        const kept = held.get(messageId);
        if (message) messages.push(withWork(message));
        else if (kept) messages.push(kept);
        else missing = true;
        put.delete(messageId);
      }
      if (missing || put.size) {
        whole.push(id);
        continue;
      }
      const head = change.head ?? before;
      chat = { ...head, messages, ...(change.head ? rewound(change.head) : {}) };
    }
    if (refused) work.push(id);
    chats.set(id, chat);
    if (JSON.stringify(chat) !== JSON.stringify(before)) changed.push(id);
  }
  if (whole.length) throw `${mustSendWhole} ${whole.join(' ')}`;
  if (work.length) throw `${needsSavedWork} ${work.join(' ')}`;
  return { chats, changed };
}
