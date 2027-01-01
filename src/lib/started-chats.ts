import { cutOffReply, workSince } from './cut-off.ts';
import type { Conversation, Message } from './domain.ts';
import { limitedReply, limitWait } from './limit-resets.ts';
import { awaitingAnswer } from './notifications.ts';
import type { ResultKind, Sender } from './started-by.ts';

export type { ResultKind, Sender, StartedBy } from './started-by.ts';

/**
 * Chats agents start (docs/promises/agents-and-chats.md; requested 2026-12-20: "I would like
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
 *
 * An agent may also write to a chat it did not start (docs/promises/agents-and-chats.md), which stays
 * the user's, in its place: what it answers that agent is that agent's news as well.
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
/**
 * Whether a message brings its chat what came of something its own agent had asked others for, with
 * which it goes on: none of these asks it for anything, whoever wrote it (`brings` in the app).
 */
const brings = (message: Pick<Message, 'goesOnWith' | 'askedFor'>) =>
  !!message.goesOnWith || !!message.askedFor;
/** The chats whose ends a message of a chat tells, none for what the chat that started it asks. */
export const endedChats = (
  message: Pick<Message, 'role' | 'senders' | 'goesOnWith' | 'askedFor'>,
  starter?: string,
): Sender[] =>
  message.role !== 'user' || (starter && !brings(message) && fromStarter(message, starter))
    ? []
    : (message.senders?.filter((s) => s.result) ?? []);

/** What tells whether somebody asks a chat for something by a message, and who. */
type Asking = { role: string } & Partial<
  Pick<Message, 'sentBy' | 'afterStop' | 'idleCompact' | 'senders' | 'answerTo'>
>;
/**
 * Where the message stands that a reply answers, by where that stands among its chat's messages: the last
 * one before it by which somebody asks for something, rather than the app has the chat go on or compacts
 * it. Below zero where there is none.
 */
function askedAt(messages: readonly Asking[], reply: number): number {
  let at = Math.min(reply, messages.length) - 1;
  for (; at >= 0; at--) {
    const m = messages[at];
    if (m.role === 'user' && m.sentBy !== 'limit' && !m.afterStop && !m.idleCompact) break;
  }
  return at;
}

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
  const asked = messages[askedAt(messages, at)];
  return !!asked && worksForBy(chat, asked) === startedBy.chatId;
}

/**
 * Whether a reply, by where it stands among its chat's messages, answers an agent of another chat that
 * wrote there because it needs that answer (`answerTo`; the user's pick on 2026-12-29: an agent may
 * write to any chat of theirs at rest where it needs something from it). It leaves the chat as its user
 * had it, with the mark of the reply before it.
 */
export const answersAgent = (messages: readonly Asking[], reply = messages.length): boolean =>
  !!messages[askedAt(messages, reply)]?.answerTo;

/**
 * Where the messages of a chat end as far as its user is told of them: before what it answered other chats'
 * agents since. Those can ask it something the moment its reply to the user ended, whose end is news all
 * the same.
 */
export function toldEnd(messages: readonly Asking[]): number {
  let end = messages.length;
  let at = askedAt(messages, end);
  while (at >= 0 && messages[at].answerTo) {
    end = at;
    at = askedAt(messages, end);
  }
  return end;
}
/**
 * The latest reply of a chat that its user is told of, which its alert, its mark and whether it failed go
 * by. A compaction Agent Studio ran while the chat was idle is none.
 */
export function toldReply<M extends Asking>(messages: readonly M[]): M | undefined {
  for (let at = toldEnd(messages) - 1; at >= 0; at--)
    if (messages[at].role === 'assistant' && !messages[at].idleCompact) return messages[at];
  return undefined;
}

/**
 * The chat whose agent hears what a reply of a chat came to, its latest one unless `run` names another, so
 * that nobody else is told: the one that needs its answer, or the one that started this chat and has it
 * work (`works_for` in the app).
 */
export function worksFor(
  chat: Pick<Conversation, 'startedBy' | 'messages'>,
  run?: string,
): string | undefined {
  const { messages } = chat;
  const at = run ? messages.findLastIndex((m) => m.runId === run) : -1;
  const asked = messages[askedAt(messages, at < 0 ? messages.length : at)];
  return asked && worksForBy(chat, asked);
}
/** The chat whose agent hears what comes of a message of a chat: none where that is for the user. */
const worksForBy = (
  { startedBy }: Pick<Conversation, 'startedBy'>,
  asked: Pick<Message, 'answerTo' | 'senders' | 'goesOnWith' | 'askedFor'>,
): string | undefined =>
  asked.answerTo ??
  (startedBy && !startedBy.apart && !brings(asked) && fromStarter(asked, startedBy.chatId)
    ? startedBy.chatId
    : undefined);
/**
 * What a message says by which a chat goes on with what its reply was at work on, as Retry has it do: with the
 * message that had asked for that, for whoever hears of it where that is an agent, and through whom it all came,
 * of which that first message may say less.
 */
export function goesOnFor(
  chat: Pick<Conversation, 'startedBy' | 'messages'>,
  replyId: string,
): Pick<Message, 'answerTo' | 'goesOnWith' | 'askedThrough'> {
  const { messages } = chat;
  const reply = messages.findLastIndex((m) => m.id === replyId);
  const asked = messages[askedAt(messages, reply)];
  if (!asked) return {};
  const by = worksForBy(chat, asked);
  const came = through(chat, replyId);
  return {
    goesOnWith: asked.goesOnWith ?? asked.id,
    ...(by ? { answerTo: by } : {}),
    ...(came.length ? { askedThrough: came } : {}),
  };
}
/**
 * The chats through whose agents a reply of one came to be, whoever it is for, and the workflow whose
 * step asked for it, as the message it answers names them (`through` in the app): none where its user
 * had it done. What a chat left running reports is part of what that was asked before.
 */
export function through(
  { messages }: Pick<Conversation, 'messages'>,
  replyId: string,
): string[] {
  let at = messages.findLastIndex((m) => m.id === replyId);
  do at = askedAt(messages, at);
  while (messages[at]?.fromWork);
  const asked = messages[at];
  if (!asked) return [];
  // One that has a reply tried again says with what that goes on.
  const first = asked.askedThrough ? undefined : messages.find((m) => m.id === asked.goesOnWith);
  return cameThrough(first ?? asked);
}
/** The same of a message by itself. One of a version that did not say so names who wrote it. */
const cameThrough = (message: Message): string[] =>
  message.askedThrough ??
  [
    ...(brings(message) ? [] : (message.senders?.filter((s) => !s.result) ?? [])),
    ...(message.fromChat ? [message.fromChat] : []),
  ].flatMap(({ chatId }) => chatId ?? []);
/**
 * What the next reply of a chat answers, without its words, for the computer that runs it to know before
 * its copy of the chat has that (`without_words` in the app).
 */
export function answeredNext(
  chat: Pick<Conversation, 'startedBy' | 'messages'>,
): Partial<Message> | undefined {
  const asked = chat.messages[askedAt(chat.messages, chat.messages.length)];
  if (!asked) return undefined;
  const { id, role, senders, neededFor, goesOnWith, askedFor, askedThrough, fromChat } = asked;
  const own = { id, role, senders, neededFor, goesOnWith, askedFor, askedThrough, fromChat };
  // Whoever reads it may not know what started its chat.
  return { ...own, answerTo: worksForBy(chat, asked) };
}
/** Whether it is another chat's news. */
export const worksForAgent = (
  chat: Pick<Conversation, 'startedBy' | 'messages'>,
  run?: string,
): boolean => !!worksFor(chat, run);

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
    (m) => m.role === 'user' && !!startedBy && !brings(m) && fromStarter(m, startedBy.chatId),
  );
  const last = messages.findLastIndex((m) => m.role === 'assistant' && !m.idleCompact);
  const parts: string[] = [];
  let theirs = '';
  for (const message of messages.slice(asked < 0 ? last : asked + 1)) {
    const text = words(message);
    if (message.role === 'user') {
      const user =
        !message.sentBy &&
        !message.goesOnWith &&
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
