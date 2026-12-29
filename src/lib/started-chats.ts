import { cutOffReply, workSince } from './cut-off.ts';
import type { Conversation, Message } from './domain.ts';
import { limitedReply, limitWait } from './limit-resets.ts';
import { awaitingAnswer } from './notifications.ts';
import type { ResultKind, Sender } from './started-by.ts';

export type { ResultKind, Sender, StartedBy } from './started-by.ts';

/**
 * Chats agents start (docs/CAPABILITIES.md, Chats agents start; requested 2026-12-20: "I would like
 * the agents to be able to start new chats, but they would show as subchats by default
 * (associated), in this way they can start reviews, make assets or call other providers, use other
 * account models when usage limit is near, without needing to use a entire workflow for this"). An
 * agent starts one with its chat_start tool (src/lib/chat-tools.ts): an ordinary chat, which the
 * user opens, reads and writes in, that names the chat that started it. The lists show it under that
 * chat's row while it works, and the chat's Sub-chats list it for good (src/lib/related.ts). The two
 * go to History and are deleted together. What it does for its starter is that chat's news, so its
 * end alerts nobody, and it never counts as a chat that waits for the user but while it asks them
 * something (requested 2026-12-24: "sub-chats spawned by a parent chat shouldn't notify neither
 * count as pending chat"). The relay reads this too, for its alerts and the pending count they carry.
 */

type Chat = Pick<Conversation, 'id' | 'startedBy'>;
type Listed = Chat & { archived?: boolean; createdAt?: string };

/** The chat each of them was started by, those that stand apart or whose starter is gone left out. */
export function starters(chats: readonly Chat[]): Map<string, string> {
  const started = chats.filter((c) => c.startedBy && !c.startedBy.apart);
  if (!started.length) return new Map();
  const known = new Set(chats.map((c) => c.id));
  return new Map(
    started.flatMap(({ id, startedBy }): [string, string][] =>
      known.has(startedBy!.chatId) && startedBy!.chatId !== id ? [[id, startedBy!.chatId]] : [],
    ),
  );
}
/** The chats above one, the chat that started it first. */
export function startersOf(id: string, started: ReadonlyMap<string, string>): string[] {
  const above: string[] = [];
  for (let at = started.get(id); at && at !== id && !above.includes(at); at = started.get(at))
    above.push(at);
  return above;
}
/** The chats one started, and those they started, in the order of `started`. */
export const startedFrom = (id: string, started: ReadonlyMap<string, string>): string[] =>
  started.size ? [...started.keys()].filter((chat) => startersOf(chat, started).includes(id)) : [];

/** These chats and those their agents started, such as the chats of workflows and theirs. */
export function withStarted(ids: ReadonlySet<string>, chats: readonly Chat[]): ReadonlySet<string> {
  if (!ids.size) return ids;
  const started = starters(chats);
  const more = [...started.keys()].filter(
    (id) => !ids.has(id) && startersOf(id, started).some((above) => ids.has(above)),
  );
  return more.length ? new Set([...ids, ...more]) : ids;
}

/**
 * Where the lists show started chats: under the row of the chat they were started for, the topmost
 * one listed, oldest first. A chat in use while the chats above it are in History stands on its own,
 * as does one `alone` names, such as a pinned one, and one none of whose starters is listed, as while
 * a search finds it alone. `row` names the chat whose row stands for another, such as a comparison's
 * first run.
 */
export function startedRows(
  chats: readonly Listed[],
  listed: (id: string) => boolean,
  {
    alone = () => false,
    row = (id) => id,
  }: { alone?: (id: string) => boolean; row?: (id: string) => string } = {},
): { under: Map<string, string[]>; hosts: Map<string, string> } {
  const under = new Map<string, string[]>();
  const hosts = new Map<string, string>();
  const started = starters(chats);
  if (!started.size) return { under, hosts };
  const byId = new Map(chats.map((c) => [c.id, c]));
  const nested = chats
    .filter((c) => started.has(c.id) && !alone(c.id))
    .sort((a, b) => (a.createdAt ?? '').localeCompare(b.createdAt ?? ''));
  for (const chat of nested) {
    const host = startersOf(chat.id, started)
      .map(row)
      .findLast(
        (id) => id !== chat.id && listed(id) && (!byId.get(id)?.archived || !!chat.archived),
      );
    if (!host) continue;
    hosts.set(chat.id, host);
    under.set(host, [...(under.get(host) ?? []), chat.id]);
  }
  return { under, hosts };
}

/**
 * Whether the agent of the chat `starter`, which started this one, wrote a message of it. Versions
 * 1.5.10 to 2.0.1 saved such a message with a result, as one that brings what a started chat came to
 * has. It has none: a chat never started the one that started it.
 */
const fromStarter = (message: Pick<Message, 'senders'>, starter: string) =>
  !!message.senders?.some((s) => s.chatId === starter);
/** The chats whose ends a message of a chat tells, none for one of the chat that started it. */
export const endedChats = (
  message: Pick<Message, 'role' | 'senders'>,
  starter?: string,
): Sender[] =>
  message.role !== 'user' || (starter && fromStarter(message, starter))
    ? []
    : (message.senders?.filter((s) => s.result) ?? []);

/**
 * Whether a reply of a started chat works for the chat that started it: it answers a message that
 * chat's agent wrote, going on after a usage limit included. Its end is that chat's news, which goes
 * on with it or whose reply ended before it, so nobody is told, where one that answers the user is
 * told as any reply's is.
 */
export function worksForStarter(
  chat: Pick<Conversation, 'startedBy' | 'messages'>,
  replyId?: string,
): boolean {
  const { startedBy, messages } = chat;
  if (!startedBy || startedBy.apart) return false;
  const at = replyId ? messages.findLastIndex((m) => m.id === replyId) : messages.length;
  for (let index = at - 1; index >= 0; index--) {
    const message = messages[index];
    if (
      message.role !== 'user' ||
      message.sentBy === 'limit' ||
      message.afterStop ||
      message.idleCompact
    )
      continue;
    return fromStarter(message, startedBy.chatId);
  }
  return false;
}

/** The run of a started chat's reply that is at work for the chat that started it, if one is. */
export function runForStarter(
  chat: Pick<Conversation, 'startedBy' | 'messages'>,
): string | undefined {
  if (!chat.startedBy || chat.startedBy.apart) return undefined;
  const reply = chat.messages.findLast((m) => m.role === 'assistant' && m.status === 'running');
  return reply?.runId && worksForStarter(chat, reply.id) ? reply.runId : undefined;
}

/** Whether a reply of a chat runs now, but for a compaction the app runs while it is idle. */
export const atWork = (chat: Pick<Conversation, 'messages'>) =>
  chat.messages.some((m) => m.role === 'assistant' && m.status === 'running' && !m.idleCompact);

/** How a chat stands: at work, asking the user something, or its latest reply's end. */
export type Standing = 'working' | 'asking' | 'idle' | ResultKind;
export function standing(chat: Pick<Conversation, 'messages'>): Standing {
  const running = chat.messages.filter((m) => m.role === 'assistant' && m.status === 'running');
  if (running.length) return running.some(awaitingAnswer) ? 'asking' : 'working';
  // One a stop cut off has not finished, whatever it had saved for that: it waits to go on.
  if (cutOffReply(chat)) return 'cancelled';
  const last = latestReply(chat);
  if (!last) return 'idle';
  if (limitedReply(chat)?.id === last.id) return 'limited';
  return last.status === 'error' || last.status === 'cancelled' ? last.status : 'complete';
}
const latestReply = (chat: Pick<Conversation, 'messages'>) =>
  chat.messages.findLast((m) => m.role === 'assistant' && !m.idleCompact);

/** The words of a message, as its reader sees them. */
const words = (message: Message) =>
  message.blocks
    .filter((b) => b.type === 'markdown')
    .map((b) => b.text)
    .join('\n\n')
    .trim();

type Told = Pick<Conversation, 'id' | 'title' | 'messages' | 'startedBy'> & {
  settings?: Conversation['settings'];
};

/**
 * All a started chat wrote since its starter's agent last wrote to it: its reply, the one that went
 * on after a usage limit, and what it answered the user there, each with their words before it.
 */
function written({ messages, startedBy }: Told): string {
  const asked = messages.findLastIndex(
    (m) => m.role === 'user' && !!startedBy && fromStarter(m, startedBy.chatId),
  );
  const last = messages.findLastIndex((m) => m.role === 'assistant' && !m.idleCompact);
  const parts: string[] = [];
  let theirs = '';
  for (const message of messages.slice(asked < 0 ? last : asked + 1)) {
    const text = words(message);
    if (message.role === 'user') {
      const user =
        !message.sentBy &&
        !message.afterStop &&
        !message.senders &&
        !message.fromChat &&
        !message.fromWork;
      theirs = user ? text : '';
    } else if (message.role === 'assistant' && !message.compact && text) {
      if (theirs) parts.push(`The user then wrote there:\n\n${theirs}`, `Its reply:\n\n${text}`);
      else parts.push(text);
      theirs = '';
    }
  }
  return parts.join('\n\n');
}

/**
 * What became of a started chat, as the agent that started it reads it: how its latest reply ended
 * and all it wrote for that agent. `account` names the account a usage limit stopped it on.
 */
export function resultText(chat: Told, account?: string): string {
  const name = `The chat "${chat.title}" (id ${chat.id}), which you started,`;
  const reply = latestReply(chat);
  const text = written(chat);
  const wrote = text ? ` What it wrote before:\n\n${text}` : ' It wrote nothing before.';
  switch (standing(chat)) {
    case 'working':
      return `${name} is still working.${text ? ` What it wrote so far:\n\n${text}` : ''}`;
    case 'asking':
      return `${name} waits for the user to answer a question it asked them.${text ? ` What it wrote so far:\n\n${text}` : ''}`;
    case 'idle':
      return `${name} has not replied yet.`;
    case 'complete':
      return text
        ? `${name} has finished. Its reply:\n\n${text}`
        : `${name} has finished without writing an answer.`;
    case 'cancelled':
      if (cutOffReply(chat)?.cutOff?.saved)
        return `${name} saved where it stood for a restart of the computer, and waits to go on. Once that has restarted, send it a message with chat_message to have it go on.${wrote}`;
      return cutOffReply(chat)
        ? `${name} was cut off as the computer or Agent Studio stopped, and waits to go on. Send it a message with chat_message to have it go on.${wrote}`
        : `${name} was stopped.${wrote}`;
    case 'error':
      return `${name} failed: ${reply?.error?.trim() || 'no reason was reported.'}${wrote}`;
    case 'limited': {
      const until = reply && limitWait(reply, chat.settings?.provider)?.until;
      const plan = reply?.autoContinue;
      const goesOn = !!plan && !plan.off && !plan.held;
      return [
        `${name} stopped at a usage limit${account ? ` of its account ${account}` : ''}${until ? `, which resets at ${new Date(until).toISOString()}` : ''}.`,
        goesOn ? 'It goes on by itself then, and its reply comes back to you.' : '',
        'To go on now, send it a message with chat_message, naming another account with room.',
      ]
        .filter(Boolean)
        .join(' ')
        .concat(wrote);
    }
  }
}

/**
 * The chat instructions a started chat begins with, which the user reads and changes in Chat
 * instructions as any chat's: who writes to it, and where its answer goes.
 */
export const starterInstructions = (starter: { id: string; title: string }) =>
  `${startedChat} (chat "${starter.title}", id ${starter.id}) and wrote its first message. Your final answer goes back to that agent, which reads nothing else of this chat, so put the whole result in it. The user can read this chat too, and may write in it.`;
const startedChat = "Another chat's agent started this chat";
/** Whether a chat still has those instructions, which a copy of its own has no use for. */
export const hasStarterInstructions = (instructions: string) =>
  instructions.startsWith(startedChat);

/**
 * Whether a chat waits for its user to go on from a stop. One that works for a chat goes on with that one,
 * which `find` finds by its id, where the stop that cut that one off, or one since its reply began, cut it
 * off too (`cut_off_with` in the core's started_chats.rs).
 */
export function waitsAfterStop(
  chat: Pick<Conversation, 'archived' | 'startedBy' | 'messages'>,
  find: (id: string) => Pick<Conversation, 'messages'> | undefined,
): boolean {
  const cut = chat.archived ? undefined : cutOffReply(chat)?.cutOff;
  if (!cut) return false;
  const starter = worksForStarter(chat) ? find(chat.startedBy!.chatId) : undefined;
  const reply = starter && cutOffReply(starter);
  return !reply || !(Date.parse(cut.at) >= Date.parse(workSince(reply)));
}
