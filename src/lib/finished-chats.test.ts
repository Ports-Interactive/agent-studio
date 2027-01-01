import { describe, expect, it } from 'vitest';
import { createFinishedChatTracker, type FinishedChats } from './finished-chats';
import { interruptedReplyError, type Conversation, type Message } from './domain';

const time = Date.now();
function chat(status: Message['status'] = 'running', createdAt = time): Conversation {
  return {
    id: crypto.randomUUID(),
    messages: [
      { id: crypto.randomUUID(), role: 'user', status: 'complete', createdAt: '', blocks: [] },
      {
        id: crypto.randomUUID(),
        role: 'assistant',
        runId: crypto.randomUUID(),
        status,
        createdAt: new Date(createdAt).toISOString(),
        blocks: [],
      },
    ],
  } as unknown as Conversation;
}
const reply = (c: Conversation) => c.messages[1];

it('marks nothing for restored history, archival changes or replies older than this session', () => {
  const observe = createFinishedChatTracker(() => time);
  const old = chat('complete', time - 1000);
  expect(observe([old], {})).toEqual({});
  old.archived = true;
  const imported = chat('complete', time - 86_400_000);
  expect(observe([old, imported], {})).toEqual({});
});

it('marks each finished chat once, keeps the open one clear, and clears it when opened', () => {
  const observe = createFinishedChatTracker(() => time);
  const [first, second, third] = [chat(), chat(), chat()];
  const chats = [first, second, third];
  expect(observe(chats, {})).toEqual({});
  for (const [index, status] of (['complete', 'error', 'cancelled'] as const).entries())
    reply(chats[index]).status = status;
  // The chat on screen is read where it stands; the others are marked by their finished run.
  let marks = observe(chats, {}, third.id);
  expect(marks).toEqual({
    [first.id]: reply(first).runId,
    [second.id]: reply(second).runId,
  });
  // Repeated updates neither mark the open chat later nor replace the record.
  expect(observe(chats, marks, third.id)).toBe(marks);
  expect(observe(chats, marks)).toBe(marks);

  delete marks[first.id];
  expect(observe(chats, marks)).toEqual({ [second.id]: reply(second).runId });
});

it('tells the end its user waited for though another chat’s agent asked at once', () => {
  const observe = createFinishedChatTracker(() => time);
  const own = chat();
  observe([own], {});
  const ended = reply(own).runId!;
  reply(own).status = 'complete';
  const asker = crypto.randomUUID();
  const [question, answer] = chat().messages;
  Object.assign(question, { answerTo: asker, senders: [{ chatId: asker, name: 'Another' }] });
  own.messages.push(question, answer);
  const marks = observe([own], {});
  expect(marks).toEqual({ [own.id]: ended });
  answer.status = 'error';
  expect(observe([own], marks)).toBe(marks);
});

it('leaves a chat as it was where it answered another chat’s agent', () => {
  const observe = createFinishedChatTracker(() => time);
  const [read, unread] = [chat(), chat()];
  observe([read, unread], {});
  reply(read).status = reply(unread).status = 'complete';
  const marks = observe([read, unread], {}, read.id);
  expect(marks).toEqual({ [unread.id]: reply(unread).runId });
  const asked = chat();
  const asker = crypto.randomUUID();
  for (const own of [read, unread]) {
    const [question, answer] = structuredClone(asked.messages);
    Object.assign(question, { answerTo: asker, senders: [{ chatId: asker, name: 'Another' }] });
    answer.runId = crypto.randomUUID();
    own.messages.push(question, answer);
  }
  expect(observe([read, unread], marks)).toBe(marks);
  for (const own of [read, unread]) own.messages[3].status = 'complete';
  expect(observe([read, unread], marks)).toBe(marks);
  // What its user is told next is news again.
  read.messages.push(...chat().messages);
  expect(observe([read, unread], marks)).toBe(marks);
  read.messages[5].status = 'complete';
  expect(observe([read, unread], marks)).toEqual({ ...marks, [read.id]: read.messages[5].runId });
});

it('marks no chat a stop cut off, or whose agent ended its reply for a restart', () => {
  const observe = createFinishedChatTracker(() => time);
  const [cut, saved] = [chat(), chat()];
  expect(observe([cut, saved], {})).toEqual({});
  const at = new Date(time).toISOString();
  Object.assign(reply(cut), { status: 'cancelled', cutOff: { at, by: 'app' } });
  Object.assign(reply(saved), { status: 'complete', cutOff: { at, by: 'computer', saved: true } });
  expect(observe([cut, saved], {})).toEqual({});
});

it(`replaces a mark with the chat's later reply and drops it once the run is gone`, () => {
  const observe = createFinishedChatTracker(() => time);
  const conversation = chat();
  expect(observe([conversation], {})).toEqual({});
  reply(conversation).status = 'complete';
  const first = observe([conversation], {});
  expect(first).toEqual({ [conversation.id]: reply(conversation).runId });

  // A reply running again in that chat shows its elapsed time instead of a stale dot.
  const next = { ...reply(conversation), id: crypto.randomUUID(), runId: crypto.randomUUID() };
  conversation.messages.push(next as Message);
  next.status = 'running';
  expect(observe([conversation], first)).toEqual({});
  next.status = 'complete';
  const second = observe([conversation], {});
  expect(second).toEqual({ [conversation.id]: next.runId });

  // A rewind that removes the reply, and a deleted chat, take the mark with them.
  conversation.messages.pop();
  expect(observe([conversation], second)).toEqual({});
  expect(observe([], second)).toEqual({});
});

it('marks a reply that started and finished between two updates, but not an old import', () => {
  let clock = time;
  const observe = createFinishedChatTracker(() => clock);
  expect(observe([], {})).toEqual({});
  clock = time + 1000;
  const quick = chat('complete', time + 500);
  const stale = chat('complete', time - 600_000);
  expect(observe([quick, stale], {})).toEqual({ [quick.id]: reply(quick).runId });
});

it('marks a running chat each time its agent tells the user something, until it is read', () => {
  const observe = createFinishedChatTracker(() => time);
  const conversation = chat();
  const restored = chat('running', time - 3_600_000);
  reply(restored).interim = [{ id: 'before' }];
  const chats = [conversation, restored];
  // What was told before the window started is no news.
  expect(observe(chats, {})).toEqual({});
  reply(conversation).interim = [{ id: 'first' }];
  let marks = observe(chats, {});
  expect(marks).toEqual({ [conversation.id]: reply(conversation).runId });
  expect(observe(chats, marks)).toBe(marks);
  // Read, then told something else, and told something on screen.
  marks = observe(chats, {});
  expect(marks).toEqual({});
  reply(conversation).interim = [{ id: 'first' }, { id: 'second' }];
  expect(observe(chats, {}, conversation.id)).toEqual({});
  expect(observe(chats, {})).toEqual({});
  reply(restored).interim = [{ id: 'before' }, { id: 'after' }];
  expect(observe(chats, {})).toEqual({ [restored.id]: reply(restored).runId });
  // Its end is news of its own.
  reply(conversation).status = 'complete';
  expect(observe(chats, {})).toEqual({ [conversation.id]: reply(conversation).runId });
  // A reply another computer runs that this window first meets with its message.
  const synced = chat();
  reply(synced).interim = [{ id: 'm' }];
  expect(observe([...chats, synced], {})).toEqual({ [synced.id]: reply(synced).runId });
});

it('marks a reply restored as interrupted once another computer finishes it', () => {
  const conversation = chat('cancelled', time - 30_000);
  reply(conversation).error = interruptedReplyError;
  const observe = createFinishedChatTracker(() => time);
  expect(observe([conversation], {})).toEqual({});
  reply(conversation).status = 'running';
  reply(conversation).error = undefined;
  expect(observe([conversation], {})).toEqual({});
  reply(conversation).status = 'complete';
  expect(observe([conversation], {})).toEqual({ [conversation.id]: reply(conversation).runId });
});

it('marks a long reply first seen finished, and never again across thousands of chats', () => {
  let clock = time;
  const observe = createFinishedChatTracker(() => clock);
  expect(observe([], {})).toEqual({});
  clock += 30 * 60_000;
  const long = chat('complete', time + 60_000);
  expect(observe([long], {})).toEqual({ [long.id]: reply(long).runId });
  const many = Array.from({ length: 3000 }, () => chat('complete', clock - 1000));
  const marks = observe(many, {});
  expect(Object.keys(marks)).toHaveLength(3000);
  // The reader opens them all; later updates bring none of the marks back.
  for (let pass = 0; pass < 3; pass++) expect(observe(many, {})).toEqual({});
});

it('keeps marks bounded to the chats it is given', () => {
  const observe = createFinishedChatTracker(() => time);
  const marks: FinishedChats = { [crypto.randomUUID()]: crypto.randomUUID() };
  expect(observe([], marks)).toEqual({});
  expect(marks).not.toEqual({});
});

describe('a chat its monitors keep at work', () => {
  const monitors = new Set<string>();
  const monitored = (id: string) => monitors.has(id);
  const watched = () => {
    const conversation = chat();
    monitors.clear();
    monitors.add(conversation.id);
    const observe = createFinishedChatTracker(() => time);
    observe([conversation], {}, undefined, monitored);
    return {
      conversation,
      marks: (open?: string, marked: FinishedChats = {}) =>
        observe([conversation], marked, open, monitored),
    };
  };

  it('is marked once they no longer do, whether or not its reply was read meanwhile', () => {
    const { conversation, marks } = watched();
    reply(conversation).status = 'complete';
    expect(marks()).toEqual({});
    // Reading the reply is not reading the chat's end, which comes later.
    expect(marks(conversation.id)).toEqual({});
    expect(marks()).toEqual({});
    monitors.clear();
    const mark = { [conversation.id]: reply(conversation).runId };
    expect(marks()).toEqual(mark);
    // Once marked, a Monitor its agent arms later takes nothing back.
    monitors.add(conversation.id);
    expect(marks(undefined, mark as FinishedChats)).toEqual(mark);
    expect(marks()).toEqual({});
    monitors.clear();
    expect(marks()).toEqual({});
  });

  it('is never marked on screen, or once its reader moved it to History, which ends them', () => {
    const shown = watched();
    reply(shown.conversation).status = 'complete';
    shown.marks();
    monitors.clear();
    expect(shown.marks(shown.conversation.id)).toEqual({});
    expect(shown.marks()).toEqual({});
    // Both at once, or the move first.
    for (const together of [true, false]) {
      const { conversation, marks } = watched();
      reply(conversation).status = 'complete';
      marks();
      conversation.archived = true;
      conversation.updatedAt = new Date(time + 1000).toISOString();
      if (!together) expect(marks()).toEqual({});
      monitors.clear();
      expect(marks()).toEqual({});
      conversation.archived = false;
      expect(marks()).toEqual({});
    }
  });

  it('is marked though a start of the app moved it to History while another computer went on', () => {
    const { conversation, marks } = watched();
    reply(conversation).status = 'complete';
    marks();
    conversation.archived = true;
    expect(marks()).toEqual({});
    monitors.clear();
    expect(marks()).toEqual({ [conversation.id]: reply(conversation).runId });
  });

  it('is marked at once when its reply was stopped or failed', () => {
    for (const status of ['cancelled', 'error'] as const) {
      const { conversation, marks } = watched();
      reply(conversation).status = status;
      expect(marks()).toEqual({ [conversation.id]: reply(conversation).runId });
    }
  });

  it('is judged once another computer has said whether they do', () => {
    // A sync brings a reply before the word of the computer that ran it.
    const [before, during] = [chat('complete', time - 600_000), chat()];
    const observe = createFinishedChatTracker(() => time);
    const look = (said?: boolean) => observe([before, during], {}, undefined, () => said);
    observe([during], {}, undefined, () => false);
    reply(during).status = 'complete';
    expect(look()).toEqual({});
    expect(look(false)).toEqual({ [during.id]: reply(during).runId });
    // A mark stays meanwhile.
    const mark = { [during.id]: reply(during).runId! };
    expect(observe([before, during], mark, undefined, () => undefined)).toBe(mark);
  });

  it('is marked by a window that started meanwhile, which may hear of them only later', () => {
    for (const later of [false, true]) {
      const conversation = chat('complete', time - 600_000);
      monitors.clear();
      if (!later) monitors.add(conversation.id);
      const observe = createFinishedChatTracker(() => time);
      const look = () => observe([conversation], {}, undefined, monitored);
      expect(look()).toEqual({});
      expect(look()).toEqual({});
      monitors.add(conversation.id);
      expect(look()).toEqual({});
      monitors.clear();
      expect(look()).toEqual({ [conversation.id]: reply(conversation).runId });
      expect(look()).toEqual({});
    }
  });
});
