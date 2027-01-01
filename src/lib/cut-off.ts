import { z } from 'zod';
import type { Conversation, Message } from './domain.ts';
import type { QuestionRequest } from './questions.ts';

/**
 * A reply the computer or Agent Studio cut off by stopping, and how its chat goes on (asked for on
 * 2026-12-28, after a restart of the computer; the user's picks 1E and 3C). The app that ran the
 * reply marks it as it stops or as it starts again (src-tauri/core/src/cut_off.rs, whose rules
 * these are: change both together); its chat then waits for its user, who has it go on from there.
 */
export const cutOffSchema = z.object({
  /** When it stopped. */
  at: z.string(),
  /**
   * What stopped: the computer (`computer`), Agent Studio as its user closed it (`quit`) or by
   * itself (`app`). A later release may name more.
   */
  by: z.string(),
  /** Its user had Agent Studio restart the computer. */
  asked: z.boolean().optional(),
  /** The agent had saved where it stood for that, and ended the reply itself. */
  saved: z.boolean().optional(),
  /**
   * When the reply began that did: this one is of a turn the agent's CLI began by itself after that, as
   * for a Monitor's report, and leaves the chat waiting as it was.
   */
  since: z.string().optional(),
});
export type CutOff = z.infer<typeof cutOffSchema>;

/**
 * On the message Agent Studio sends a chat for that: what had stopped, as its reply names it, or
 * `none` where the restart a chat had saved for was called off.
 */
export const afterStopSchema = z.object({ by: z.string() });
export type AfterStop = z.infer<typeof afterStopSchema>;

/** The reply a chat ends in that was cut off, from where it can go on. */
export function cutOffReply(chat: Pick<Conversation, 'messages'>): Message | undefined {
  const last = chat.messages.at(-1);
  return last?.role === 'assistant' && last.status !== 'running' && last.cutOff ? last : undefined;
}

/** When the work began that a stop cut off with this reply: what other chats did for it goes on with it. */
export const workSince = (reply: Pick<Message, 'cutOff' | 'createdAt'>): string =>
  reply.cutOff?.since ?? reply.createdAt;

/**
 * Whether a reply that was cut off had asked its user what they can still answer, of what `counts`: its
 * chat goes on once they answered all of it. A plan to approve is shown again instead, by the agent that
 * goes on.
 */
export const stillAsks = (
  reply: Pick<Message, 'cutOff' | 'questions'> | undefined,
  counts: (asked: QuestionRequest) => boolean = () => true,
): boolean =>
  !!reply?.cutOff &&
  !!reply.questions?.some((q) => q.status === 'pending' && !q.planApproval && counts(q));

/**
 * The mark of a stop that goes with a reply that ended with `status`, of two copies of it. One that
 * completed was cut off by none, whatever a copy that saw less of it took it for, unless its agent
 * had saved where it stood and ended it for a restart.
 */
export function mergeCutOff(
  status: Message['status'],
  a: Pick<Message, 'cutOff'>,
  b: Pick<Message, 'cutOff'>,
): CutOff | undefined {
  const goes = (mark: CutOff) =>
    status === 'running' ||
    (status === 'cancelled' && !mark.saved) ||
    (status === 'complete' && !!mark.saved);
  return [a.cutOff, b.cutOff].find((mark) => mark && goes(mark));
}

/**
 * What a message says of itself that never changes, and that a version which knows nothing of it leaves
 * out of what it saves: the stop it goes on after, without which the words Agent Studio wrote would read
 * as the user's from then on, the chat whose agent needs its answer, which would hear nothing of it
 * while the user was told instead, what that agent needs it for and which message it goes on with, or it
 * would go on for somebody else, that its agent had asked for it, or it would read as the user's wish,
 * or through whose agents it came, or a workflow would be set off by what it had done itself.
 */
const marks = [
  'afterStop',
  'answerTo',
  'askedFor',
  'neededFor',
  'goesOnWith',
  'askedThrough',
] as const;
/** Copies of one chat, each with those marks of its messages that any of them has. */
export function sameMarks<C extends Pick<Conversation, 'messages' | 'rewind'>>(
  copies: (C | undefined)[],
): (C | undefined)[] {
  const has = (message: Message) => marks.filter((mark) => message[mark]).length;
  // Of each message the copy that says most of it.
  const known = new Map<string, Message>();
  for (const copy of copies)
    for (const message of [...(copy?.messages ?? []), ...(copy?.rewind?.removed ?? [])]) {
      const most = known.get(message.id);
      if (has(message) > (most ? has(most) : 0)) known.set(message.id, message);
    }
  if (!known.size) return copies;
  const filled = (message: Message): Message => {
    const told = known.get(message.id);
    const lacks = told ? marks.filter((mark) => told[mark] && !message[mark]) : [];
    if (!told || !lacks.length) return message;
    return { ...message, ...Object.fromEntries(lacks.map((mark) => [mark, told[mark]])) };
  };
  const all = (messages: Message[]) => {
    const next = messages.map(filled);
    return next.every((message, index) => message === messages[index]) ? messages : next;
  };
  return copies.map((copy) => {
    if (!copy) return copy;
    const messages = all(copy.messages);
    const removed = copy.rewind && all(copy.rewind.removed);
    if (messages === copy.messages && removed === copy.rewind?.removed) return copy;
    return { ...copy, messages, ...(removed ? { rewind: { ...copy.rewind!, removed } } : {}) };
  });
}

/**
 * Whether a stop was its user's own doing, who closed Agent Studio or had it restart the computer: no
 * news to them.
 */
export const ownStop = (cut: CutOff): boolean => !!cut.saved || !!cut.asked || cut.by === 'quit';

/** What stopped, within a sentence. */
export const stopCause = ({ by }: Pick<CutOff, 'by'>): string =>
  by === 'computer'
    ? 'the computer restarted'
    : by === 'quit'
      ? 'Agent Studio was closed'
      : 'Agent Studio stopped';

/** What a chat shows of the message it went on with. */
export const wentOn = ({ by }: AfterStop): string =>
  by === 'computer'
    ? 'Went on after the restart'
    : by === 'none'
      ? 'Went on: no restart'
      : 'Went on after Agent Studio started again';
