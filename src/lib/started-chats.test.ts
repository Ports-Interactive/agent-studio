import { describe, expect, it } from 'vitest';
import { listedPendingCount } from './comparisons';
import { conversationSchema, historyFor, type Conversation, type Message } from './domain';
import { forkConversation } from './forks';
import {
  atWork,
  endedChats,
  hasStarterInstructions,
  resultText,
  standing,
  startedFrom,
  startedRows,
  starterInstructions,
  starters,
  withStarted,
  worksForStarter,
} from './started-chats';
import { emptyShared, mergeShared, sameOrigin } from './sync';

const id = (n: number) => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`;
let made = 0;
/** A message, the newest so far. */
function message(role: Message['role'], text: string, more: Partial<Message> = {}): Message {
  const at = new Date(Date.parse('2026-12-20T12:00:00Z') + ++made * 1000).toISOString();
  return {
    id: crypto.randomUUID(),
    role,
    blocks: text ? [{ type: 'markdown', text }] : [],
    status: 'complete',
    createdAt: at,
    ...(role === 'assistant' ? { runId: crypto.randomUUID() } : {}),
    ...more,
  };
}
function chat(n: number, more: Partial<Conversation> = {}): Conversation {
  return {
    id: id(n),
    title: `Chat ${n}`,
    settings: { provider: 'claude', model: '', reasoning: '', instructions: '' },
    createdAt: `2026-12-20T12:00:${String(n).padStart(2, '0')}.000Z`,
    updatedAt: `2026-12-20T12:00:${String(n).padStart(2, '0')}.000Z`,
    messages: [],
    ...more,
  };
}
/** A chat `starter`'s agent started, with the messages it wrote and the replies. */
const started = (n: number, starter: number, more: Partial<Conversation> = {}) =>
  chat(n, { startedBy: { chatId: id(starter) }, ...more });
const asked = (starter: number) =>
  message('user', 'Review it.', {
    senders: [{ chatId: id(starter), name: `Chat ${starter}` }],
  });
const question = { status: 'pending' } as NonNullable<Message['questions']>[number];

describe('where the lists show started chats', () => {
  const places = (chats: Conversation[], options?: Parameters<typeof startedRows>[2]) =>
    Object.fromEntries(startedRows(chats, () => true, options).under);

  it('puts them under the chat they were started for, with those they started', () => {
    const chats = [started(4, 1), started(3, 2), started(2, 1), chat(1), chat(5)];
    // Oldest first, a chat a started one started included.
    expect(places(chats)).toEqual({ [id(1)]: [id(2), id(3), id(4)] });
    expect(startedFrom(id(1), starters(chats))).toEqual([id(4), id(3), id(2)]);
    expect(startedFrom(id(2), starters(chats))).toEqual([id(3)]);
  });
  it('leaves one that stands apart, whose starter is gone, or that is pinned on its own', () => {
    const apart = started(2, 1, { startedBy: { chatId: id(1), apart: true } });
    const orphan = started(3, 9);
    expect(places([chat(1), apart, orphan])).toEqual({});
    expect(places([chat(1), started(2, 1)], { alone: (chat) => chat === id(2) })).toEqual({});
    // What a pinned one started stays with the chat above them all.
    expect(
      places([chat(1), started(2, 1), started(3, 2)], { alone: (chat) => chat === id(2) }),
    ).toEqual({ [id(1)]: [id(3)] });
  });
  it('keeps one put away with its chat, and one in use apart from a chat in History', () => {
    const away = { archived: true };
    // Put away by itself, or by a start of the app, it stays under its chat wherever that is.
    expect(places([chat(1), started(2, 1, away)])).toEqual({ [id(1)]: [id(2)] });
    expect(places([chat(1, away), started(2, 1, away)])).toEqual({ [id(1)]: [id(2)] });
    expect(places([chat(1, away), started(2, 1)])).toEqual({});
    // One in use whose nearest chat is in History lies under the next one in use.
    expect(places([chat(1), started(2, 1, away), started(3, 2)])).toEqual({
      [id(1)]: [id(2), id(3)],
    });
  });
  it('lists one a search finds without its chat by itself, and follows a comparison’s row', () => {
    const chats = [chat(1), started(2, 1)];
    expect(startedRows(chats, (chat) => chat === id(2)).hosts.size).toBe(0);
    // The second run of a comparison, whose row is its first run's.
    const runs = [chat(1), chat(2), started(3, 2)];
    const { hosts } = startedRows(runs, (chat) => chat !== id(2), {
      row: (chat) => (chat === id(2) ? id(1) : chat),
    });
    expect(Object.fromEntries(hosts)).toEqual({ [id(3)]: id(1) });
  });
  it('never loops where copies name each other', () => {
    const chats = [started(1, 2), started(2, 1)];
    expect(() => places(chats)).not.toThrow();
    expect(startedFrom(id(1), starters(chats))).toEqual([id(2)]);
  });
  it('counts a workflow’s chats with those their agents started', () => {
    const chats = [chat(1), started(2, 1), started(3, 2), chat(4)];
    expect([...withStarted(new Set([id(1)]), chats)]).toEqual([id(1), id(2), id(3)]);
    const none = new Set<string>();
    expect(withStarted(none, chats)).toBe(none);
  });
});

describe('whom a started chat’s reply works for', () => {
  it('works for its starter while it answers that chat’s agent, limits included', () => {
    const work = started(2, 1, { messages: [asked(1), message('assistant', 'Done.')] });
    expect(worksForStarter(work)).toBe(true);
    // It went on by itself once its usage limit reset.
    const limit = message('user', 'Continue where you left off.', { sentBy: 'limit' });
    const went = { ...work, messages: [...work.messages, limit, message('assistant', 'More.')] };
    expect(worksForStarter(went)).toBe(true);
    // The user wrote in it: that reply is theirs, the one before was not.
    const mine = { ...work, messages: [...work.messages, message('user', 'And tests?')] };
    expect(worksForStarter(mine)).toBe(false);
    expect(worksForStarter(mine, work.messages[1].id)).toBe(true);
    // Results a chat it started brought it are no words of its own starter.
    const back = message('user', 'It finished.', {
      senders: [{ chatId: id(3), name: 'Chat 3', result: 'complete' }],
    });
    expect(worksForStarter({ ...work, messages: [...work.messages, back] })).toBe(false);
    const apart = { ...work, startedBy: { chatId: id(1), apart: true as const } };
    expect(worksForStarter(apart)).toBe(false);
    expect(worksForStarter(chat(1, { messages: [message('user', 'Hi')] }))).toBe(false);
  });
  it('reads the starter’s words that 1.5.10 to 2.0.1 saved with a result as its words', () => {
    const saved = message('user', 'Review it.', {
      senders: [{ chatId: id(1), name: 'Chat 1', result: 'complete' }],
    });
    const work = started(2, 1, { messages: [saved, message('assistant', 'Done.')] });
    expect(worksForStarter(work)).toBe(true);
    expect(resultText(work)).toContain('has finished. Its reply:\n\nDone.');
    // Its own chats' ends are told, that message is not one of them.
    expect(endedChats(saved, id(1))).toEqual([]);
    const back = message('user', 'It finished.', {
      senders: [{ chatId: id(3), name: 'Chat 3', result: 'error' }],
    });
    expect(endedChats(back, id(1))).toEqual(back.senders);
    expect(endedChats(back)).toEqual(back.senders);
    expect(endedChats(asked(1), id(1))).toEqual([]);
    expect(endedChats(message('assistant', 'Done.'), id(1))).toEqual([]);
  });
  it('is at work while a reply of it runs, but for a compaction run while it was idle', () => {
    const running = message('assistant', '', { status: 'running' });
    expect(atWork(started(2, 1, { messages: [asked(1), running] }))).toBe(true);
    expect(atWork(started(2, 1, { messages: [asked(1), message('assistant', 'Done.')] }))).toBe(
      false,
    );
    const compacting = { ...running, compact: true, idleCompact: true as const };
    expect(atWork(started(2, 1, { messages: [asked(1), compacting] }))).toBe(false);
  });
});

describe('what its starter’s agent reads', () => {
  const told = (messages: Message[], account?: string) =>
    resultText(started(2, 1, { title: 'Review of the diff', messages }), account);

  it('says how it ended and all it wrote', () => {
    const name = `The chat "Review of the diff" (id ${id(2)}), which you started,`;
    expect(told([asked(1), message('assistant', 'Two bugs.\n\nBoth in `a.ts`.')])).toBe(
      `${name} has finished. Its reply:\n\nTwo bugs.\n\nBoth in \`a.ts\`.`,
    );
    expect(told([asked(1), message('assistant', '')])).toBe(
      `${name} has finished without writing an answer.`,
    );
    expect(
      told([asked(1), message('assistant', 'One bug', { status: 'error', error: 'CLI exited.' })]),
    ).toBe(`${name} failed: CLI exited. What it wrote before:\n\nOne bug`);
    expect(told([asked(1), message('assistant', '', { status: 'cancelled' })])).toBe(
      `${name} was stopped. It wrote nothing before.`,
    );
    // One a stop cut off waits to go on, though it had saved where it stood and ended its reply.
    const cutOff = { at: '2026-12-28T20:46:00.000Z', by: 'computer' };
    const cut = message('assistant', 'One bug', { status: 'cancelled', cutOff });
    expect(told([asked(1), cut])).toBe(
      `${name} was cut off as the computer or Agent Studio stopped, and waits to go on. Send it a message with chat_message to have it go on. What it wrote before:\n\nOne bug`,
    );
    const saved = message('assistant', 'One file left.', { cutOff: { ...cutOff, saved: true } });
    expect(standing({ messages: [asked(1), saved] })).toBe('cancelled');
    expect(told([asked(1), saved])).toBe(
      `${name} saved where it stood for a restart of the computer, and waits to go on. Once that has restarted, send it a message with chat_message to have it go on. What it wrote before:\n\nOne file left.`,
    );
    expect(told([asked(1), message('assistant', 'So far', { status: 'running' })])).toBe(
      `${name} is still working. What it wrote so far:\n\nSo far`,
    );
    expect(told([])).toBe(`${name} has not replied yet.`);
  });
  it('holds all it wrote since the agent last wrote to it', () => {
    // It went on after a usage limit, then the user asked it something more.
    const stopped = message('assistant', 'One bug.', { status: 'error', error: 'Limit.' });
    const work = [
      asked(1),
      message('assistant', 'Looked around.'),
      { ...asked(1), id: crypto.randomUUID() },
      stopped,
      message('user', 'Continue where you left off.', { sentBy: 'limit' }),
      message('assistant', 'And another.'),
    ];
    const text = told(work);
    expect(text).toContain('has finished. Its reply:\n\nOne bug.\n\nAnd another.');
    expect(text).not.toContain('Looked around.');
    expect(text).not.toContain('Continue where');
    const more = told([
      ...work,
      message('user', 'And the tests?'),
      message('assistant', 'They pass.'),
    ]);
    expect(more).toBe(
      `${text}\n\nThe user then wrote there:\n\nAnd the tests?\n\nIts reply:\n\nThey pass.`,
    );
  });
  it('says when a usage limit lets it go on, and how to go on now', () => {
    const limited = message('assistant', 'Half of it', {
      status: 'error',
      error: 'You’ve hit your session limit',
      usageLimit: { revision: 1, text: 'You’ve hit your session limit' },
      autoContinue: { changedAt: '2026-12-20T12:00:00.000Z', at: '2026-12-20T15:01:00.000Z' },
      settings: { provider: 'claude', model: '', reasoning: '', instructions: '' },
    });
    const text = told([asked(1), limited], 'vinporb');
    expect(standing(started(2, 1, { messages: [asked(1), limited] }))).toBe('limited');
    expect(text).toContain('stopped at a usage limit of its account vinporb, which resets at');
    expect(text).toContain('It goes on by itself then');
    expect(text).toContain('chat_message, naming another account');
    expect(text).toContain('Half of it');
    // One that will not go on by itself says nothing of it.
    limited.autoContinue!.off = true;
    expect(told([asked(1), limited])).not.toContain('It goes on by itself');
  });
  it('asks nothing of a user it waits for', () => {
    const asking = message('assistant', '', { status: 'running', questions: [question] });
    expect(standing(started(2, 1, { messages: [asked(1), asking] }))).toBe('asking');
    expect(told([asked(1), asking])).toContain('waits for the user to answer');
  });
});

describe('the pending count', () => {
  const done = () => message('assistant', 'Done.');
  const running = (more: Partial<Message> = {}) =>
    message('assistant', '', { status: 'running', ...more });
  const count = (chats: Conversation[], hidden = new Set<string>()) =>
    listedPendingCount(chats, undefined, hidden);

  it('counts none of the chats a chat’s agent started but for what one asks', () => {
    const starter = chat(1, { messages: [message('user', 'Go'), done()] });
    const work = started(2, 1, { messages: [asked(1), done()] });
    expect(count([starter, work])).toBe(1);
    // At work, the chat waits for nobody, and neither does one that did its work.
    const busy = chat(1, { messages: [message('user', 'Go'), running()] });
    expect(count([busy, work])).toBe(0);
    // One that asks the user something does, for the chat above it.
    const asks = started(3, 1, { messages: [asked(1), running({ questions: [question] })] });
    expect(count([busy, work, asks])).toBe(1);
    expect(count([starter, work, asks])).toBe(1);
    // One that answered them does not, nor one whose starter stopped or failed.
    const answered = started(4, 1, {
      messages: [asked(1), done(), message('user', 'And?'), done()],
    });
    expect(count([busy, answered])).toBe(0);
    const failed = chat(1, {
      messages: [message('user', 'Go'), message('assistant', '', { status: 'error' })],
    });
    expect(count([failed, work, answered])).toBe(1);
    // A chat of its own counts as any.
    const apart = { ...work, startedBy: { chatId: id(1), apart: true as const } };
    expect(count([starter, apart])).toBe(2);
  });
  it('leaves out what a workflow’s agents started', () => {
    const worker = chat(1, { messages: [message('user', 'Go'), done()] });
    const work = started(2, 1, { messages: [asked(1), done()] });
    expect(count([worker, work], new Set([id(1)]))).toBe(0);
  });
});

describe('a started chat and its messages', () => {
  const work = started(2, 1, { messages: [asked(1), message('assistant', 'Done.')] });

  it('are saved, and replayed as the user’s own words', () => {
    expect(conversationSchema.parse(work)).toEqual(work);
    expect(historyFor(work)[0]).toEqual({ role: 'user', text: 'Review it.' });
    // A result a later release names otherwise reads as one that finished.
    const later = structuredClone(work) as any;
    later.messages[0].senders[0].result = 'paused';
    expect(conversationSchema.parse(later).messages[0].senders![0].result).toBe('complete');
  });
  it('keep who started it through a relay or an app that does not know of it', () => {
    const { startedBy: _startedBy, ...dropped } = structuredClone(work);
    const [back] = sameOrigin([dropped, work]);
    expect(back).toEqual({ ...dropped, startedBy: work.startedBy });
    const shared = (conversation: Conversation) => ({
      ...emptyShared(),
      conversations: [conversation],
    });
    const edited = { ...dropped, title: 'Renamed' };
    const merged = mergeShared(shared(work), shared(work), shared(edited));
    expect(merged.conversations).toEqual([{ ...edited, startedBy: work.startedBy }]);
  });
  it('leave a copy of it the user’s own', () => {
    const instructions = starterInstructions({ id: id(1), title: 'Chat 1' });
    expect(hasStarterInstructions(instructions)).toBe(true);
    const source = { ...work, settings: { ...work.settings, instructions } };
    const fork = forkConversation(source);
    expect(fork.startedBy).toBeUndefined();
    expect(fork.settings.instructions).toBe('');
    const own = forkConversation({
      ...work,
      settings: { ...work.settings, instructions: 'Short.' },
    });
    expect(own.settings.instructions).toBe('Short.');
  });
});
