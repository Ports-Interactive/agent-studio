import { describe, expect, it } from 'vitest';
import { createDesktopNotificationTracker, questionGrace } from './desktop-notifications';
import { interruptedReplyError } from './domain';
import type { Conversation, Message } from './domain';

const time = Date.now();
function chat(status: Message['status'] = 'running', createdAt = time): Conversation {
  return {
    id: crypto.randomUUID(),
    messages: [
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
function question(c: Conversation, parentId?: string) {
  c.messages[0].blocks.push({
    type: 'activity',
    text: 'Question',
    tool: {
      id: crypto.randomUUID(),
      name: 'mcp.request_user_input_async',
      parentId,
      status: 'running',
      category: 'tool',
      revision: 1,
    },
  } as Message['blocks'][number]);
}
it('does not notify on initial history, archival changes, title updates or old imports', () => {
  const observe = createDesktopNotificationTracker(() => time);
  const old = chat('complete', time - 1000);
  expect(observe({ conversations: [old] })).toEqual([]);
  old.archived = true;
  expect(observe({ conversations: [old, chat('complete', time - 86_400_000)] })).toEqual([]);
});
it('never reads the calls of a reply that ended', () => {
  // Reading them through the page's state would make every call of every chat reactive.
  const ended = chat('complete', time - 1000);
  Object.defineProperty(ended.messages[0], 'blocks', {
    get: () => {
      throw new Error('Read the calls of a reply that ended');
    },
  });
  const running = chat('running', time - 1000);
  question(running);
  const observe = createDesktopNotificationTracker(() => time);
  expect(observe({ conversations: [ended, running] })).toEqual([]);
  // The question already asked when the app started raises no alert later either.
  expect(observe({ conversations: [ended, running] })).toEqual([]);
});
it('delivers every terminal kind once across repeated checkpoints and stale running snapshots', () => {
  const observe = createDesktopNotificationTracker(() => time);
  observe({ conversations: [] });
  const conversations = [chat(), chat(), chat()];
  expect(observe({ conversations })).toEqual([]);
  for (const [i, kind] of (['complete', 'error', 'cancelled'] as const).entries())
    conversations[i].messages[0].status = kind;
  const result = observe({ conversations });
  expect(result.map((n) => n.kind)).toEqual(['complete', 'error', 'cancelled']);
  expect(result.map((n) => n.conversationId)).toEqual(conversations.map((c) => c.id));
  expect(observe({ conversations })).toEqual([]);
  conversations[0].messages[0].status = 'running';
  question(conversations[0]);
  expect(observe({ conversations })).toEqual([]);
  conversations[0].messages[0].status = 'complete';
  expect(observe({ conversations })).toEqual([]);
});
it('notifies for explicit parent questions once, then completion, but never child activity or prose', () => {
  let clock = time;
  const observe = createDesktopNotificationTracker(() => clock);
  observe({ conversations: [] });
  const c = chat();
  c.messages[0].blocks.push({ type: 'markdown', text: 'A question?' });
  question(c, 'child');
  expect(observe({ conversations: [c] })).toEqual([]);
  question(c);
  // A question tool alone waits a moment for its question, then alerts on its own.
  expect(observe({ conversations: [c] })).toEqual([]);
  clock += questionGrace;
  expect(observe({ conversations: [c] }).map((n) => n.kind)).toEqual(['attention']);
  expect(observe({ conversations: [c] })).toEqual([]);
  c.messages[0].status = 'complete';
  expect(observe({ conversations: [c] }).map((n) => n.kind)).toEqual(['complete']);
});
it('names the chat and starts with its reply in each notice', () => {
  let clock = time;
  const observe = createDesktopNotificationTracker(() => clock);
  observe({ conversations: [] });
  const c = chat();
  c.title = 'Fix the login flow';
  question(c);
  observe({ conversations: [c] });
  clock += questionGrace;
  const [attention] = observe({ conversations: [c] });
  expect(attention).toMatchObject({
    kind: 'attention',
    title: 'Fix the login flow',
    body: 'Your agent asked for your input.',
  });
  c.messages[0].blocks.push({ type: 'markdown', text: 'The **session** now survives reloads.' });
  c.messages[0].status = 'complete';
  expect(observe({ conversations: [c] })).toEqual([
    {
      kind: 'complete',
      conversationId: c.id,
      tag: `${c.messages[0].runId}:terminal`,
      title: 'Fix the login flow',
      body: 'The session now survives reloads.',
    },
  ]);
});
it('alerts with what the agent tells the user while its reply goes on, and with its end', () => {
  let clock = time;
  const observe = createDesktopNotificationTracker(() => clock);
  const c = chat();
  c.title = 'Deploy it';
  const tell = (id: string, text: string) => {
    const message = c.messages[0];
    message.blocks.push({ type: 'activity', text, progress: { id, revision: 1 } });
    message.interim = [
      ...(message.interim ?? []),
      { id, at: new Date((clock += 1000)).toISOString() },
    ];
  };
  // What it had told when the window started is no news.
  tell('before', 'Starting.');
  expect(observe({ conversations: [c] })).toEqual([]);
  tell('m1', 'Deployed to **production**.');
  expect(observe({ conversations: [c] })).toEqual([
    {
      kind: 'complete',
      conversationId: c.id,
      tag: `${c.messages[0].runId}:message:m1`,
      title: 'Deploy it',
      body: 'Deployed to production.',
    },
  ]);
  expect(observe({ conversations: [c] })).toEqual([]);
  // Two at once: the latest stands for both.
  tell('m2', 'One check is slow.');
  tell('m3', 'It recovered.');
  expect(observe({ conversations: [c] }).map((n) => n.body)).toEqual(['It recovered.']);
  // One that arrives long after it was sent, as from a computer that slept, is history.
  tell('m4', 'Hours ago.');
  clock += 3_600_000;
  expect(observe({ conversations: [c] })).toEqual([]);
  tell('m5', 'All done.');
  c.messages[0].status = 'complete';
  expect(observe({ conversations: [c] }).map((n) => [n.tag.split(':')[1], n.body])).toEqual([
    ['terminal', 'All done.'],
  ]);
});
it('alerts with the question a question tool records a moment after it starts', () => {
  let clock = time;
  const wakes: number[] = [];
  const observe = createDesktopNotificationTracker(
    () => clock,
    (delay) => wakes.push(delay),
  );
  observe({ conversations: [] });
  const c = chat();
  question(c);
  expect(observe({ conversations: [c] })).toEqual([]);
  // The window is asked to look again once the wait is over.
  expect(wakes).toEqual([questionGrace]);
  clock += 2_000;
  c.messages[0].questions = [
    {
      id: crypto.randomUUID(),
      revision: 1,
      status: 'pending',
      questions: [
        {
          id: 'q',
          header: 'Branch',
          question: 'Merge into main?',
          options: [],
          multiSelect: false,
        },
      ],
    },
  ];
  const notices = observe({ conversations: [c] });
  expect(notices.map((n) => n.body)).toEqual(['Question: Merge into main?']);
  clock += questionGrace;
  expect(observe({ conversations: [c] })).toEqual([]);
});

it('alerts for a reply restored as interrupted once another computer finishes it', () => {
  // The window starts while the reply runs elsewhere: its saved copy reads interrupted.
  const c = chat('cancelled', time - 30_000);
  c.messages[0].error = interruptedReplyError;
  const observe = createDesktopNotificationTracker(() => time);
  expect(observe({ conversations: [c] })).toEqual([]);
  // Sync brings the running copy back, and later its end.
  c.messages[0].status = 'running';
  c.messages[0].error = undefined;
  expect(observe({ conversations: [c] })).toEqual([]);
  c.messages[0].status = 'complete';
  expect(observe({ conversations: [c] }).map((n) => n.kind)).toEqual(['complete']);
});

it('alerts for a long reply first seen finished, and never twice across thousands of chats', () => {
  let clock = time;
  const observe = createDesktopNotificationTracker(() => clock);
  observe({ conversations: [] });
  // A reply that ran twenty minutes while this computer slept is still news.
  clock += 30 * 60_000;
  expect(observe({ conversations: [chat('complete', time + 60_000)] })).toHaveLength(1);
  const many = Array.from({ length: 3000 }, () => chat('complete', clock - 1000));
  expect(observe({ conversations: many })).toHaveLength(3000);
  for (let pass = 0; pass < 3; pass++) expect(observe({ conversations: many })).toEqual([]);
});

it('handles fast remote completion without a running checkpoint and excludes future timestamps', () => {
  const observe = createDesktopNotificationTracker(() => time);
  observe({ conversations: [] });
  expect(observe({ conversations: [chat('complete')] })).toHaveLength(1);
  expect(observe({ conversations: [chat('complete', time + 5000)] })).toHaveLength(0);
});
it('keeps known long-running tasks eligible and only inspects the current reply', () => {
  let clock = time;
  const observe = createDesktopNotificationTracker(() => clock);
  const c = chat('running', time - 50_000);
  observe({ conversations: [c] });
  clock += 3_600_000;
  c.messages[0].status = 'complete';
  expect(observe({ conversations: [c] })).toHaveLength(1);
  c.messages.push({
    ...c.messages[0],
    id: crypto.randomUUID(),
    runId: crypto.randomUUID(),
    createdAt: new Date(clock).toISOString(),
    status: 'running',
  });
  expect(observe({ conversations: [c] })).toHaveLength(0);
});

describe('a chat that another chat’s agent asks something', () => {
  const asker = crypto.randomUUID();
  const asks = (c: Conversation) =>
    c.messages.push(
      {
        id: crypto.randomUUID(),
        role: 'user',
        status: 'complete',
        createdAt: new Date(time).toISOString(),
        senders: [{ chatId: asker, name: 'Its agent' }],
        answerTo: asker,
        blocks: [],
      } as unknown as Message,
      { ...chat().messages[0] },
    );
  it('is told of as far as its user waited for it, though that came at once', () => {
    const observe = createDesktopNotificationTracker(() => time);
    const c = chat();
    observe({ conversations: [c] });
    const own = c.messages[0];
    own.status = 'complete';
    asks(c);
    const told = observe({ conversations: [c] });
    expect(told.map(({ kind, tag }) => [kind, tag])).toEqual([
      ['complete', `${own.runId}:terminal`],
    ]);
    // What it answers that agent is no news to them, whatever becomes of it.
    c.messages.at(-1)!.status = 'error';
    expect(observe({ conversations: [c] })).toEqual([]);
    asks(c);
    expect(observe({ conversations: [c] })).toEqual([]);
    // But what it asks them meanwhile is.
    c.messages.at(-1)!.questions = [
      {
        id: crypto.randomUUID(),
        revision: 1,
        status: 'pending',
        questions: [
          { id: 'q', header: '', question: 'Which part?', multiSelect: false, options: [] },
        ],
      },
    ] as Message['questions'];
    expect(observe({ conversations: [c] }).map(({ kind }) => kind)).toEqual(['attention']);
  });
  it('is told of where it answers the chat that started it as little', () => {
    const observe = createDesktopNotificationTracker(() => time);
    const c = chat();
    c.startedBy = { chatId: asker };
    asks(c);
    delete c.messages.at(-2)!.answerTo;
    observe({ conversations: [c] });
    c.messages.at(-1)!.status = 'complete';
    expect(observe({ conversations: [c] })).toEqual([]);
  });
});
describe('a chat its monitors keep at work', () => {
  const started = () => {
    const monitors = new Set<string>();
    const c = chat();
    c.title = 'Watch the release';
    const observe = createDesktopNotificationTracker(() => time);
    const look = () => observe({ conversations: [c] }, (id) => monitors.has(id));
    look();
    monitors.add(c.id);
    return { monitors, c, look };
  };

  it('alerts once they no longer do, with the answer its reply ended with', () => {
    const { monitors, c, look } = started();
    c.messages[0].blocks.push({ type: 'markdown', text: 'The PR is up; I watch its **checks**.' });
    c.messages[0].status = 'complete';
    expect(look()).toEqual([]);
    expect(look()).toEqual([]);
    monitors.clear();
    expect(look()).toEqual([
      {
        kind: 'complete',
        conversationId: c.id,
        tag: `${c.messages[0].runId}:terminal`,
        title: 'Watch the release',
        body: 'The PR is up; I watch its checks.',
      },
    ]);
    // Told once, also when its agent arms another Monitor after that.
    monitors.add(c.id);
    expect(look()).toEqual([]);
    monitors.clear();
    expect(look()).toEqual([]);
  });

  it('alerts for the reply that came after, never for the one it replaced', () => {
    const { monitors, c, look } = started();
    c.messages[0].status = 'complete';
    expect(look()).toEqual([]);
    const next = { ...c.messages[0], id: crypto.randomUUID(), runId: crypto.randomUUID() };
    c.messages.push({ ...next, status: 'running' });
    monitors.clear();
    expect(look()).toEqual([]);
    c.messages[1].status = 'complete';
    expect(look().map((n) => n.tag)).toEqual([`${next.runId}:terminal`]);
  });

  it('alerts at once when its reply asks, fails or was stopped', () => {
    for (const status of ['cancelled', 'error'] as const) {
      const { c, look } = started();
      c.messages[0].status = status;
      expect(look().map((n) => n.kind)).toEqual([status]);
    }
    const { c, look } = started();
    c.messages[0].questions = [
      { id: crypto.randomUUID(), revision: 1, status: 'pending', questions: [] },
    ] as unknown as Message['questions'];
    expect(look().map((n) => n.kind)).toEqual(['attention']);
  });

  it('waits for the word of another computer, and raises nothing for what ended before', () => {
    const [before, during] = [chat('complete', time - 600_000), chat()];
    const observe = createDesktopNotificationTracker(() => time);
    const look = (said?: boolean) => observe({ conversations: [before, during] }, () => said);
    observe({ conversations: [during] }, () => false);
    during.messages[0].status = 'complete';
    expect(look()).toEqual([]);
    expect(look(false).map((n) => n.conversationId)).toEqual([during.id]);
  });

  it('stays quiet once its reader moved it to History, unlike a start of the app', () => {
    const moved = started();
    moved.c.messages[0].status = 'complete';
    expect(moved.look()).toEqual([]);
    moved.c.archived = true;
    moved.c.updatedAt = new Date(time + 1000).toISOString();
    moved.monitors.clear();
    expect(moved.look()).toEqual([]);
    moved.c.archived = false;
    expect(moved.look()).toEqual([]);
    const swept = started();
    swept.c.messages[0].status = 'complete';
    expect(swept.look()).toEqual([]);
    swept.c.archived = true;
    expect(swept.look()).toEqual([]);
    swept.monitors.clear();
    expect(swept.look().map((n) => n.kind)).toEqual(['complete']);
  });
});
