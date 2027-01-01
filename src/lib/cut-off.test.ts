import { describe, expect, it } from 'vitest';
import { mergeCutOff, ownStop, sameMarks, stopCause, type CutOff } from './cut-off';
import type { ChatSettings, Conversation, Message } from './domain';
import { emptyShared, mergeShared } from './sync';

const at = '2026-12-28T20:46:00.000Z';
const mark = (more: Partial<CutOff> = {}): CutOff => ({ at, by: 'computer', ...more });
const id = (n: number) => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`;
const message = (n: number, role: Message['role'], more: Partial<Message> = {}): Message => ({
  id: id(n),
  role,
  blocks: [{ type: 'markdown', text: `${n}` }],
  status: 'complete',
  createdAt: at,
  ...(role === 'assistant' ? { runId: id(100 + n), settings: settings() } : {}),
  ...more,
});
const settings = (): ChatSettings => ({
  provider: 'claude',
  model: '',
  reasoning: '',
  instructions: '',
});
const chat = (messages: Message[], more: Partial<Conversation> = {}): Conversation => ({
  id: id(0),
  title: 'A chat',
  settings: settings(),
  createdAt: at,
  updatedAt: at,
  messages,
  ...more,
});
const shared = (...conversations: Conversation[]) => ({ ...emptyShared(), conversations });
const merged = (base: Conversation, ours: Conversation, theirs: Conversation) =>
  mergeShared(shared(base), shared(ours), shared(theirs)).conversations;

describe('the mark of a stop on two copies of one reply', () => {
  it('goes with how the reply ended', () => {
    const [cut, saved] = [{ cutOff: mark() }, { cutOff: mark({ saved: true }) }];
    expect(mergeCutOff('cancelled', {}, cut)).toEqual(mark());
    // A copy that saw it complete knows better than one that saw it stop.
    expect(mergeCutOff('complete', cut, {})).toBeUndefined();
    expect(mergeCutOff('complete', cut, saved)).toEqual(saved.cutOff);
    expect(mergeCutOff('error', cut, saved)).toBeUndefined();
    // One still running elsewhere keeps it for its own computer to tell.
    expect(mergeCutOff('running', {}, cut)).toEqual(mark());
  });

  it('leaves none on a reply that completed after all', () => {
    const running = chat([message(1, 'user'), message(2, 'assistant', { status: 'running' })]);
    const ended = (more: Partial<Message>) =>
      chat([message(1, 'user'), message(2, 'assistant', more)]);
    const cut = ended({
      status: 'cancelled',
      error: 'This response was interrupted when the app closed.',
      cutOff: mark(),
    });
    const done = ended({});
    for (const [ours, theirs] of [
      [cut, done],
      [done, cut],
    ]) {
      const [own] = merged(running, ours, theirs);
      expect(own.messages[1].status).toBe('complete');
      expect(own.messages[1].cutOff).toBeUndefined();
    }
    // What an agent saved for a restart outlives an app that leaves the mark out.
    const saved = ended({ cutOff: mark({ saved: true }) });
    expect(merged(saved, saved, done)[0].messages[1].cutOff).toEqual(mark({ saved: true }));
    expect(merged(running, saved, done)[0].messages[1].cutOff).toEqual(mark({ saved: true }));
  });
});

describe('what a computer says of a stop that cut its reply off', () => {
  const chatOf = (more: Partial<Message>, extra: Partial<Conversation> = {}) =>
    chat([message(1, 'user'), message(2, 'assistant', more)], extra);
  const told = {
    status: 'cancelled' as const,
    error: 'This response was interrupted when the app closed.',
    cutOff: mark(),
  };
  const received = { received: () => true };

  it('stands over every device that saw less of its end', () => {
    const awaits = { revision: 1, chats: ['00000000-0000-4000-8000-0000000000aa'] };
    const waits = { backgroundWait: 1, awaits };
    const running = chatOf({ status: 'running', ...waits });
    const stopped = chatOf(told);
    const seen: Partial<Message>[] = [
      { status: 'running', ...waits },
      // It followed the run, whose request was lost with the computer, or ended with its app.
      { status: 'error', error: 'Error: The execution environment disconnected.' },
      { status: 'cancelled' },
    ];
    for (const own of seen)
      for (const options of [undefined, received])
        for (const flipped of [false, true]) {
          const [ours, theirs] = [chatOf(own), stopped];
          const [end] = mergeShared(
            shared(running),
            shared(flipped ? theirs : ours),
            shared(flipped ? ours : theirs),
            flipped ? undefined : options,
          ).conversations;
          expect(end.messages[1]).toMatchObject(told);
          for (const wait of Object.keys(waits)) expect(end.messages[1]).not.toHaveProperty(wait);
        }
    // Nor does one that a stale phone sent later, which its computer finds as it left it.
    for (const own of seen) {
      const [end] = merged(stopped, stopped, chatOf(own));
      expect(end.messages[1]).toMatchObject(told);
    }
    // But for one that saw it complete.
    const [done] = merged(running, chatOf({}), stopped);
    expect(done.messages[1]).toMatchObject({ status: 'complete' });
    expect(done.messages[1].cutOff).toBeUndefined();
  });

  it('keeps what a device heard of the run beyond what its computer had saved', () => {
    const text = (own: string): Partial<Message> => ({ blocks: [{ type: 'markdown', text: own }] });
    const running = chatOf({ status: 'running', ...text('The store') });
    const further = chatOf({ status: 'running', ...text('The store is moved, and') });
    const stopped = chatOf({ ...told, ...text('The store is') });
    for (const options of [undefined, received]) {
      const [end] = mergeShared(
        shared(running),
        shared(further),
        shared(stopped),
        options,
      ).conversations;
      expect(end.messages[1]).toMatchObject({ ...told, ...text('The store is moved, and') });
    }
    // Its own words stand where the two went apart.
    const other = chatOf({ status: 'running', ...text('Other words') });
    const [end] = merged(running, other, stopped);
    expect(end.messages[1]).toMatchObject({ ...told, ...text('The store is') });
  });

  it('keeps those as the device and the computer meet again', () => {
    // Both know of the stop by now, and one of them more of what came before it.
    const text = (own: string): Partial<Message> => ({ blocks: [{ type: 'markdown', text: own }] });
    const running = chatOf({ status: 'running', ...text('The store') });
    const further = chatOf({ ...told, ...text('The store is moved, and') });
    const stopped = chatOf({ ...told, ...text('The store is') });
    for (const options of [undefined, received])
      for (const [ours, theirs] of [
        [further, stopped],
        [stopped, further],
      ]) {
        const [end] = mergeShared(
          shared(running),
          shared(ours),
          shared(theirs),
          options,
        ).conversations;
        expect(end.messages[1]).toMatchObject({ ...told, ...text('The store is moved, and') });
      }
    // One that sends the shorter copy again, with what its user answered there, takes nothing back.
    const answered = structuredClone(stopped);
    const response = { requestId: 'q', answers: [], skipped: true };
    answered.messages[1].questions = [
      { id: 'q', revision: 3, status: 'answered', questions: [], response },
    ];
    for (const [ours, theirs] of [
      [answered, further],
      [further, answered],
    ]) {
      const [end] = merged(further, ours, theirs);
      expect(end.messages[1]).toMatchObject({ ...told, ...text('The store is moved, and') });
      expect(end.messages[1].questions?.[0].response).toEqual(response);
    }
    // Nor what became of a command since, which its computer heard of once the reply was over.
    const ran = (revision: number, status: string) =>
      ({
        type: 'activity',
        text: '',
        tool: { id: 'ran', revision, status, name: 'Run command', category: 'tool' },
      }) as unknown as Message['blocks'][number];
    const words = (own: string): Message['blocks'][number] => ({ type: 'markdown', text: own });
    const longer = chatOf({ ...told, blocks: [ran(1, 'running'), words('The store is moved')] });
    const later = chatOf({ ...told, blocks: [ran(2, 'complete'), words('The store')] });
    for (const [ours, theirs] of [
      [later, longer],
      [longer, later],
    ]) {
      const [end] = merged(longer, ours, theirs);
      expect(end.messages[1].blocks).toEqual([ran(2, 'complete'), words('The store is moved')]);
    }
  });

  it('stands though another account was chosen for the chat on a device that still saw it run', () => {
    const account = { settings: { ...settings(), connectionId: crypto.randomUUID() } };
    const stopped = chatOf(told);
    const saved = chatOf({ cutOff: mark({ saved: true }) });
    for (const [ended, wanted] of [
      [stopped, told],
      [saved, { status: 'complete', cutOff: mark({ saved: true }) }],
    ] as const) {
      const stale = chatOf({ status: 'running' }, account);
      for (const [ours, theirs] of [
        [ended, stale],
        [stale, ended],
      ]) {
        const [end] = merged(ended, ours, theirs);
        expect(end.settings.connectionId).toBe(account.settings.connectionId);
        expect(end.messages[1]).toMatchObject(wanted);
      }
    }
  });

  it('keeps what an agent saved for a restart over a stale copy of its reply', () => {
    const saved = chatOf({ cutOff: mark({ saved: true }) });
    for (const own of [
      { status: 'running' as const },
      { status: 'error' as const, error: 'Error: The execution environment disconnected.' },
      { status: 'cancelled' as const },
    ])
      for (const [ours, theirs] of [
        [saved, chatOf(own)],
        [chatOf(own), saved],
      ]) {
        const [end] = merged(saved, ours, theirs);
        expect(end.messages[1]).toMatchObject({
          status: 'complete',
          cutOff: mark({ saved: true }),
        });
      }
  });
});

describe('the message a chat goes on with after a stop', () => {
  const on = message(3, 'user', { afterStop: { by: 'computer' } });
  const { afterStop: _stop, ...stripped } = on;
  const before = [message(1, 'user'), message(2, 'assistant', { status: 'cancelled' })];

  it('stays Agent Studio’s own through a version that knows nothing of it', () => {
    const known = chat([...before, on]);
    const older = chat([...before, stripped]);
    expect(sameMarks([undefined, older, known])[1]!.messages[2]).toEqual(on);
    // An older app changed something else of the chat, and it here alike: no copy is made of that.
    const ours = chat([...before, on, message(4, 'assistant')]);
    const theirs = { ...older, archived: true, updatedAt: '2026-12-28T21:00:00.000Z' };
    const [own, ...more] = merged(known, ours, theirs);
    expect(more).toEqual([]);
    expect(own.messages[2].afterStop).toEqual({ by: 'computer' });
    // As it is among what a rewind took out.
    const removed = [on];
    const rewound = (messages: Message[]) =>
      chat(before, { rewind: { messageId: on.id, at, removed: messages } as never });
    const [, filled] = sameMarks([rewound(removed), rewound([stripped])]);
    expect(filled!.rewind!.removed[0]).toEqual(on);
  });

  it('is told of no message of its user', () => {
    const plain = [chat(before), chat([...before, stripped])];
    expect(sameMarks(plain)).toBe(plain);
    // One edited since keeps what it holds.
    const edited = { ...stripped, blocks: [{ type: 'markdown' as const, text: 'Other' }] };
    const [, filled] = sameMarks([chat([on]), chat([edited])]);
    expect(filled!.messages[0]).toEqual({ ...edited, afterStop: { by: 'computer' } });
  });
});

it('keeps every mark a message has through versions that know some of them', () => {
  const asker = '00000000-0000-4000-8000-0000000000aa';
  const senders = [{ chatId: asker, name: 'It' }];
  const its = { neededFor: asker, goesOnWith: asker, askedThrough: [] };
  const came = message(3, 'user', { senders, askedFor: true, answerTo: asker, ...its });
  const { askedFor: _for, neededFor: _needed, goesOnWith: _with, ...more } = came;
  const { askedThrough: _through, ...half } = more;
  const { answerTo: _to, ...none } = half;
  const [filled, whole, bare] = sameMarks([chat([half]), chat([came]), chat([none])]);
  expect([filled, whole, bare].map((own) => own!.messages[0])).toEqual([came, came, came]);
  expect(filled!.messages[0]).toEqual(came);
  // Its own words stay.
  const edited = { ...none, blocks: [{ type: 'markdown' as const, text: 'Edited' }] };
  const [own] = sameMarks([chat([edited]), chat([came])]);
  expect(own!.messages[0]).toEqual({ ...edited, answerTo: asker, askedFor: true, ...its });
  const before = [message(1, 'user'), message(2, 'assistant')];
  const theirs = {
    ...chat([...before, half]),
    archived: true,
    updatedAt: '2026-12-29T21:00:00.000Z',
  };
  const goesOn = chat([...before, came, message(4, 'assistant')]);
  const [kept] = merged(chat([...before, came]), goesOn, theirs);
  expect(kept.messages[2]).toMatchObject({ answerTo: asker, askedFor: true, ...its });
});

it('keeps which chat’s agent needs an answer through a version that knows nothing of it', () => {
  const asker = '00000000-0000-4000-8000-0000000000aa';
  const asks = message(3, 'user', { senders: [{ chatId: asker, name: 'It' }], answerTo: asker });
  const { answerTo: _to, ...stripped } = asks;
  const before = [message(1, 'user'), message(2, 'assistant')];
  const known = chat([...before, asks]);
  const older = chat([...before, stripped]);
  expect(sameMarks([undefined, older, known])[1]!.messages[2]).toEqual(asks);
  const theirs = { ...older, archived: true, updatedAt: '2026-12-29T21:00:00.000Z' };
  const [own, ...more] = merged(known, chat([...before, asks, message(4, 'assistant')]), theirs);
  expect(more).toEqual([]);
  expect(own.messages[2].answerTo).toBe(asker);
});

it('is no news where its user stopped it all themselves', () => {
  expect([mark({ saved: true }), mark({ asked: true }), mark({ by: 'quit' })].map(ownStop)).toEqual(
    [true, true, true],
  );
  expect([mark(), mark({ by: 'app' })].map(ownStop)).toEqual([false, false]);
  expect(stopCause(mark())).toBe('the computer restarted');
});
