import { describe, expect, it } from 'vitest';
import { listedPendingCount } from './comparisons';
import { conversationSchema, historyFor, type Conversation, type Message } from './domain';
import { forkConversation } from './forks';
import {
  answeredNext,
  answersAgent,
  atWork,
  endedChats,
  goesOnFor,
  hasStarterInstructions,
  resultText,
  standing,
  startedFrom,
  startedRows,
  starterInstructions,
  starters,
  through,
  toldEnd,
  toldReply,
  withStarted,
  worksForAgent,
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
  it('is its own user’s where the chat that started it brought it something back', () => {
    const [mine, reply] = [message('user', 'Which color?'), message('assistant', 'I ask it.')];
    const answers = message('assistant', 'Blue.');
    const by = [{ chatId: id(1), name: 'Chat 1' }];
    // What that one came to, and what its agent wrote back.
    const came = message('user', 'It has finished.', {
      senders: [{ ...by[0], result: 'complete' }],
      goesOnWith: mine.id,
    });
    const back = message('user', 'Blue.', { senders: by, askedFor: true, goesOnWith: mine.id });
    for (const brought of [came, back]) {
      const work = started(2, 1, { messages: [asked(1), reply, mine, reply, brought, answers] });
      expect(worksForStarter(work)).toBe(false);
      expect(worksForAgent(work)).toBe(false);
      expect(goesOnFor(work, answers.id)).toEqual({ goesOnWith: mine.id });
    }
    expect(endedChats(came, id(1))).toEqual(came.senders);
    expect(endedChats(back, id(1))).toEqual([]);
    // That one reads on all that came of what it had asked.
    const both = started(2, 1, { messages: [asked(1), message('assistant', 'Two.'), back, answers] });
    expect(resultText(both)).toContain('has finished. Its reply:\n\nTwo.\n\nBlue.');
    // Where it had asked that for its starter, it goes on for that one.
    const first = asked(1);
    const on = { ...came, answerTo: id(1), goesOnWith: first.id };
    const work = started(2, 1, { messages: [first, reply, on, answers] });
    expect(worksForStarter(work)).toBe(true);
    expect(goesOnFor(work, answers.id)).toEqual({
      answerTo: id(1),
      goesOnWith: first.id,
      askedThrough: [id(1)],
    });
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

describe('whose news it is what an agent asked a chat it did not start', () => {
  const from = { senders: [{ chatId: id(3), name: 'Chat 3' }] };
  it('is that agent’s where it needs the answer, and the user’s where they had it written', () => {
    const mine = [message('user', 'Move it'), message('assistant', 'Moved.')];
    expect(worksForAgent(chat(1, { messages: mine }))).toBe(false);
    const asks = message('user', 'Did it fail there too?', { ...from, answerTo: id(3) });
    const answers = message('assistant', '', { status: 'running' });
    const work = [...mine, asks, answers];
    expect(worksForAgent(chat(1, { messages: work }))).toBe(true);
    // It is no chat that one started, and the reply before stays the user's.
    expect(worksForStarter(chat(1, { messages: work }))).toBe(false);
    expect([1, 3].map((reply) => answersAgent(work, reply))).toEqual([false, true]);
    // Going on after a limit answers the same message, the user's next one does not.
    const limit = message('user', 'Continue where you left off.', { sentBy: 'limit' });
    expect(worksForAgent(chat(1, { messages: [...work, limit] }))).toBe(true);
    expect(worksForAgent(chat(1, { messages: [...work, message('user', 'And?')] }))).toBe(false);
    const wished = message('user', 'The computer restarted, go on.', from);
    expect(worksForAgent(chat(1, { messages: [...mine, wished] }))).toBe(false);
    // One a chat started may be asked by another as well.
    expect(worksForAgent(started(2, 1, { messages: [asked(1), ...mine] }))).toBe(false);
    expect(worksForAgent(started(2, 1, { messages: [asked(1)] }))).toBe(true);
    expect(worksForAgent(started(2, 1, { messages: [asked(1), asks] }))).toBe(true);
  });
  it('is told reply by reply, since an agent may ask the moment the one before it ended', () => {
    const theirs = [message('user', 'Move it'), message('assistant', 'Moved.')];
    const asks = message('user', 'Did it fail there too?', { ...from, answerTo: id(3) });
    const limit = message('user', 'Continue where you left off.', { sentBy: 'limit' });
    const quiet = [asks, message('assistant', 'Half'), limit, message('assistant', 'Yes.')];
    const own = chat(1, { messages: [...theirs, ...quiet] });
    const runs = own.messages.map((m) => m.runId);
    expect([runs[1], runs[3], runs[5]].map((run) => worksForAgent(own, run))).toEqual([
      false,
      true,
      true,
    ]);
    expect(worksForAgent(own)).toBe(true);
    // A run the chat does not hold yet is judged as its latest reply.
    expect(worksForAgent(own, crypto.randomUUID())).toBe(true);
    // Its user is told of it as far as their own reply, whoever asks how often after that.
    const asked = [...own.messages, asks, message('assistant', 'No.')];
    const goesOn = [...own.messages, message('user', 'And now?')];
    expect([own.messages, asked, theirs, goesOn, quiet].map(toldEnd)).toEqual([2, 2, 2, 7, 0]);
    expect([own.messages, asked, theirs, quiet].map(toldReply)).toEqual([
      theirs[1],
      theirs[1],
      theirs[1],
      undefined,
    ]);
    // Nor is a compaction Agent Studio ran by itself a reply of theirs.
    const compacted = [
      ...theirs,
      message('user', '/compact', { idleCompact: true }),
      message('assistant', '', { idleCompact: true }),
    ];
    expect(toldReply(compacted)).toBe(theirs[1]);
  });
  it('is the user’s where a chat goes on with what it had asked another for', () => {
    const came = message('user', 'Yes, twice.', {
      senders: [{ chatId: id(3), name: 'Chat 3' }],
      askedFor: true,
    });
    const reply = message('assistant', '', { status: 'error' });
    const mine = [message('user', 'Move it'), message('assistant', 'I asked.'), came];
    expect(worksForAgent(chat(1, { messages: mine }))).toBe(false);
    // Its words show, rather than a line that the other one ended.
    expect(endedChats(came)).toEqual([]);
    const goesOnWith = came.id;
    expect(goesOnFor(chat(1, { messages: [...mine, reply] }), reply.id)).toEqual({ goesOnWith });
    const saved = conversationSchema.parse(chat(1, { messages: mine }));
    expect(saved.messages[2].askedFor).toBe(true);
  });
});

describe('for whom an agent needs what it asks of another', () => {
  const asks = (by: number, more: Partial<Message>) =>
    message('user', 'Did it fail there too?', {
      senders: [{ chatId: id(by), name: `Chat ${by}` }],
      answerTo: id(by),
      ...more,
    });
  const [theirs, reply] = [message('user', 'Move it'), message('assistant', 'Moved.')];
  it('came through the chats that the message it answers names, whatever became of those', () => {
    const by = (asked: Message, ...more: Message[]) => {
      const answers = message('assistant', 'Yes.');
      const own = chat(1, { messages: [theirs, reply, asked, ...more, answers] });
      return through(own, answers.id);
    };
    const chats = [id(3), id(4)];
    // Whether the agent there needs it or the user reads it here.
    for (const more of [{ answerTo: id(3) }, { answerTo: undefined }]) {
      const first = asks(3, { ...more, askedThrough: chats });
      expect(by(first)).toEqual(chats);
      expect(by(first, message('user', 'Go on.', { sentBy: 'limit' }))).toEqual(chats);
      const reports = message('user', 'The build ended.', { fromWork: { kind: 'work' } });
      expect(by(first, reply, reports)).toEqual(chats);
      const again = message('user', 'Continue.', { answerTo: id(3), goesOnWith: first.id });
      expect(by(first, reply, again)).toEqual(chats);
    }
    // What a chat goes on with names those above it alone.
    const goesOn = message('user', 'Blue.', { goesOnWith: theirs.id, askedThrough: [] });
    expect(by(asks(3, {}), reply, goesOn)).toEqual([]);
    expect(by(message('user', 'And now?'))).toEqual([]);
    // Versions that did not say so name who wrote it.
    expect(by(asks(3, {}))).toEqual([id(3)]);
    expect(by(message('user', 'Hi', { fromChat: { chatId: id(5), name: 'It' } }))).toEqual([id(5)]);
    const ended = [{ chatId: id(6), name: 'It', result: 'complete' as const }];
    expect(by(message('user', 'It has finished.', { senders: ended }))).toEqual([]);
  });
  it('goes with the request for a reply, whose computer may have it before the chat', () => {
    const says = (messages: Message[], more: Partial<Conversation> = {}) =>
      JSON.parse(JSON.stringify(answeredNext(chat(2, { messages, ...more })) ?? null));
    const limit = message('user', 'Go on.', { sentBy: 'limit' });
    const running = message('assistant', '', { status: 'running' });
    expect(says([theirs, running])).toEqual({ id: theirs.id, role: 'user' });
    const first = asks(3, { neededFor: theirs.id, askedThrough: [id(3)] });
    const { blocks: _blocks, status: _status, createdAt: _at, ...marks } = first;
    expect(says([theirs, reply, first, reply, limit, running])).toEqual(marks);
    // What started its chat is told with it.
    const review = asked(1);
    const { id: own, role, senders } = review;
    const starts = { startedBy: { chatId: id(1) } };
    expect(says([review, running], starts)).toEqual({ id: own, role, senders, answerTo: id(1) });
    expect(says([])).toBeNull();
  });
  it('is the same where a reply is tried again', () => {
    const failed = message('assistant', '', { status: 'error' });
    const first = asks(3, {});
    const goesOn = message('user', 'It is blue.', { answerTo: id(3), goesOnWith: first.id });
    const on = { answerTo: id(3), goesOnWith: first.id, askedThrough: [id(3)] };
    const of = (messages: Message[], more: Partial<Conversation> = {}) =>
      goesOnFor(chat(2, { messages: [...messages, failed], ...more }), failed.id);
    expect(of([first])).toEqual(on);
    expect(of([first, reply, goesOn])).toEqual(on);
    expect(of([first, reply, theirs])).toEqual({ goesOnWith: theirs.id });
    // Where that went on with several things at once, one of them may have come another way than the one it names.
    const both = message('user', 'Two ended.', { goesOnWith: theirs.id, askedThrough: [id(8)] });
    expect(of([theirs, reply, both])).toEqual({ goesOnWith: theirs.id, askedThrough: [id(8)] });
    expect(of([])).toEqual({});
    const starts = { startedBy: { chatId: id(1) } };
    const review = asked(1);
    const by = { goesOnWith: review.id, askedThrough: [id(1)] };
    expect(of([review], starts)).toEqual({ ...by, answerTo: id(1) });
    const apart = { startedBy: { chatId: id(1), apart: true as const } };
    expect(of([review], apart)).toEqual(by);
    // So it is known whose it was, also where its user reads the answer.
    for (const more of [{ senders: review.senders }, { sentBy: 'workflow' as const }]) {
      const wished = message('user', 'Report.', { ...more, askedThrough: [id(8), id(9)] });
      const again = message('user', 'Continue.', goesOnFor(chat(2, { messages: [wished, failed] }), failed.id));
      const answers = message('assistant', 'Done.');
      const own = chat(2, { messages: [wished, failed, again, answers] });
      expect(through(own, answers.id)).toEqual([id(8), id(9)]);
      expect(worksForAgent(own)).toBe(false);
    }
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
    // With what a Retry sends it goes on with what the agent asked: nobody wrote anything new.
    const first = asked(1);
    const again = message('user', 'Review it.', { goesOnWith: first.id });
    expect(told([first, stopped, again, message('assistant', 'Both.')])).toContain(
      'Its reply:\n\nOne bug.\n\nBoth.',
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
