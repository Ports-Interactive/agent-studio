import { describe, expect, it } from 'vitest';
import {
  choiceTime,
  composerMessage,
  enqueueMessage,
  goesWith,
  holdQueued,
  mergeQueued,
  queueStep,
  queuedPreview,
  queuesByChat,
  restoreToDraft,
  sameProcess,
  sameQueued,
  takeOverTarget,
  withoutChat,
  withoutQueued,
  type QueuedMessage,
} from './queue';
import { storedImage, type DraftImage } from './images';
import {
  queuedMessagesSchema,
  workspaceSchema,
  initialWorkspace,
  type ChatSettings,
  type Conversation,
  type Message,
} from './domain';

const bytes = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
// An attached image, whose bytes stay in memory until it goes to the image store.
const image = (name: string): DraftImage => ({
  id: crypto.randomUUID(),
  name,
  mediaType: 'image/png',
  hash: 'a'.repeat(64),
  bytes: 8,
  blob: new Blob([bytes]),
});
const chat = crypto.randomUUID();
const device = crypto.randomUUID();
const at = (second: number) => `2026-12-30T12:00:0${second}.000Z`;
const add = (
  queue: QueuedMessage[],
  text: string,
  more: Partial<Parameters<typeof enqueueMessage>[1]> = {},
  now?: Date,
) =>
  enqueueMessage(queue, { conversationId: chat, text, images: [], from: device, ...more }, now)
    .queue;

describe('message queue', () => {
  it('queues trimmed text, image references and skills in order, however many', () => {
    let queue: QueuedMessage[] = [];
    const first = enqueueMessage(queue, {
      conversationId: chat,
      text: '  first  ',
      images: [],
      from: device,
    });
    expect(first.error).toBeUndefined();
    queue = first.queue;
    queue = add(queue, '/review', {
      images: [image('a.png')],
      skills: [{ name: 'review', path: '/skills/review/SKILL.md' }],
    });
    expect(queue.map((m) => m.text)).toEqual(['first', '/review']);
    expect(queue[1].skills).toEqual([{ name: 'review', path: '/skills/review/SKILL.md' }]);
    expect(queue[0].skills).toBeUndefined();
    expect(queue[0].images).toBeUndefined();
    // Only the reference is kept: the bytes stay in the image stores.
    expect(queue[1].images).toEqual(
      [storedImage(image('a.png'))].map((i) => ({ ...i, id: queue[1].images![0].id })),
    );
    expect(Object.keys(queue[1].images![0]).sort()).toEqual([
      'bytes',
      'hash',
      'id',
      'mediaType',
      'name',
    ]);
    expect(queue[0].id).not.toBe(queue[1].id);
    expect(queue.every((m) => m.conversationId === chat && m.from === device)).toBe(true);
    expect(queuedMessagesSchema.safeParse(queue).success).toBe(true);
    expect(
      enqueueMessage(queue, { conversationId: chat, text: '   ', images: [], from: device }).error,
    ).toMatch(/Enter a message/);
    expect(
      enqueueMessage(queue, {
        conversationId: chat,
        text: '',
        images: [image('only.png')],
        from: device,
      }).error,
    ).toBeUndefined();
    while (queue.length < 30) queue = add(queue, `m${queue.length}`);
    queue = add(queue, 'one more');
    expect(queue).toHaveLength(31);
    expect(
      queuesByChat(queue)
        [chat].map((m) => m.text)
        .at(-1),
    ).toBe('one more');
  });

  it('keeps the order messages were written in, whatever the clock says', () => {
    const now = new Date('2026-12-06T10:00:00.000Z');
    let queue = add([], 'first', {}, now);
    queue = add(queue, 'second', {}, now);
    queue = add(queue, 'third', {}, new Date('2026-12-06T09:00:00.000Z'));
    expect(queuesByChat(queue)[chat].map((m) => m.text)).toEqual(['first', 'second', 'third']);
    expect(queue.map((m) => m.at)).toEqual([
      '2026-12-06T10:00:00.000Z',
      '2026-12-06T10:00:00.001Z',
      '2026-12-06T10:00:00.002Z',
    ]);
    // Another chat's queue keeps its own times.
    const other = crypto.randomUUID();
    queue = enqueueMessage(
      queue,
      { conversationId: other, text: 'x', images: [], from: device },
      now,
    ).queue;
    expect(queuesByChat(queue)[other][0].at).toBe('2026-12-06T10:00:00.000Z');
    expect(withoutChat(queue, chat).map((m) => m.text)).toEqual(['x']);
    const first = queue.find((m) => m.text === 'first')!;
    expect(queuesByChat(withoutQueued(queue, [first.id]))[chat].map((m) => m.text)).toEqual([
      'second',
      'third',
    ]);
  });

  it('is part of the workspace, each message once', () => {
    const queue = add(add([], 'one'), 'two');
    const workspace = { ...initialWorkspace(), queuedMessages: queue };
    expect(workspaceSchema.parse(workspace).queuedMessages).toEqual(queue);
    expect(workspaceSchema.parse(initialWorkspace()).queuedMessages).toBeUndefined();
    expect(queuedMessagesSchema.safeParse([queue[0], queue[0]]).success).toBe(false);
    expect(queuedMessagesSchema.safeParse([{ ...queue[0], from: 'phone' }]).success).toBe(false);
  });

  it('sends the oldest waiting message once the reply completes, and holds them after a stop', () => {
    const reply = (status: Message['status']): Conversation => ({
      id: chat,
      title: 'Chat',
      createdAt: '2026-12-06T00:00:00.000Z',
      updatedAt: '2026-12-06T00:00:00.000Z',
      settings: {
        provider: 'codex',
        model: '',
        reasoning: '',
        instructions: '',
        connectionId: device,
      },
      messages: [
        {
          id: crypto.randomUUID(),
          role: 'user',
          status: 'complete',
          createdAt: '2026-12-06T00:00:00.000Z',
          blocks: [{ type: 'markdown', text: 'Go' }],
        },
        {
          id: crypto.randomUUID(),
          role: 'assistant',
          status,
          createdAt: '2026-12-06T00:00:01.000Z',
          blocks: [],
        },
      ],
    });
    const queue = add(add([], 'next'), 'after');
    expect(queueStep(reply('running'), queue, true)).toEqual({ kind: 'wait' });
    expect(queueStep(reply('complete'), queue, true)).toEqual({ kind: 'wait' });
    expect(queueStep(reply('complete'), queue, false)).toEqual({ kind: 'send', message: queue[0] });
    expect(queueStep(reply('complete'), [], false)).toEqual({ kind: 'wait' });
    for (const status of ['cancelled', 'error'] as const)
      expect(queueStep(reply(status), queue, false)).toEqual({
        kind: 'hold',
        ids: queue.map((m) => m.id),
      });
    // One a stop cut off goes on first, once its user says so, and what was queued behind it after it.
    for (const [status, saved] of [
      ['cancelled', undefined],
      ['complete', true],
    ] as const) {
      const cut = reply(status);
      cut.messages[1].cutOff = { at: '2026-12-06T00:00:02.000Z', by: 'computer', saved };
      expect(queueStep(cut, queue, false)).toEqual({ kind: 'wait' });
    }
    // Held messages wait to be taken back; the rest go on.
    const held = holdQueued(queue, [queue[0].id]);
    expect(held[0].held).toBe(true);
    expect(held[1].held).toBeUndefined();
    expect(queueStep(reply('complete'), held, false)).toEqual({ kind: 'send', message: held[1] });
    expect(queueStep(reply('cancelled'), held, false)).toEqual({ kind: 'hold', ids: [held[1].id] });
    // Mentions chosen for another account are held by themselves.
    const file = { kind: 'file' as const, name: 'a.ts', path: '/a.ts', token: '@a.ts' };
    const mentioned = add(
      add([], '@a.ts', { mentions: [file], mentionConnectionId: crypto.randomUUID() }),
      'plain',
    );
    expect(mentioned[0].mentionConnectionId).toBeDefined();
    expect(queueStep(reply('complete'), mentioned, false)).toEqual({
      kind: 'hold',
      ids: [mentioned[0].id],
    });
    const fits = add([], '@a.ts', { mentions: [file], mentionConnectionId: device });
    expect(queueStep(reply('complete'), fits, false)).toEqual({ kind: 'send', message: fits[0] });
    // A mention scope without mentions names no account.
    expect(
      add([], 'plain', { mentionConnectionId: device })[0].mentionConnectionId,
    ).toBeUndefined();
    // The account its writer saw counts, though the chat's own copy still has another one.
    const done = reply('complete');
    const [settings, chosenAt] = [{ ...done.settings, connectionId: crypto.randomUUID() }, at(2)];
    const mention = { mentions: [file], mentionConnectionId: settings.connectionId };
    const [chosen] = add([], '@a.ts', { ...mention, settings, chosenAt });
    expect(queueStep(done, [chosen], false)).toEqual({ kind: 'send', message: chosen });
    expect(queueStep({ ...done, chosenAt: at(3) }, [chosen], false).kind).toBe('hold');
  });

  it('carry the settings their writer saw, which only a later choice for the chat outdoes', () => {
    const settings = (model: string): ChatSettings => ({
      provider: 'claude',
      model,
      reasoning: 'high',
      instructions: '',
    });
    const [own] = add([], 'Next', { settings: settings('own'), chosenAt: at(2) });
    expect(queuedMessagesSchema.parse([own])).toEqual([own]);
    const model = (message: QueuedMessage, chosenAt?: string) =>
      goesWith(message, { settings: settings('chat'), chosenAt }).model;
    expect([undefined, at(1), at(2), at(3)].map((time) => model(own, time))).toEqual([
      'own',
      'own',
      'own',
      'chat',
    ]);
    // One of a chat whose settings nobody chose since the count began goes with its own as well, and
    // one an older app queued with the chat's.
    const [plain, older] = [add([], 'Next', { settings: settings('own') })[0], add([], 'Next')[0]];
    expect([model(plain), model(plain, at(1))]).toEqual(['own', 'chat']);
    expect(model(older)).toBe('chat');
    // What a later release may choose keeps no message, and with it no setting, from an older app.
    const later = { ...own, settings: { ...own.settings, reasoning: 'beyond', more: [1] } };
    expect(queuedMessagesSchema.parse([later])).toEqual([later]);
    // A choice comes after all it follows, whatever the clocks say.
    const now = new Date(at(5));
    expect(choiceTime([], now)).toBe(at(5));
    expect(choiceTime([undefined, at(4)], now)).toBe(at(5));
    expect(choiceTime([at(4), at(6), undefined], now)).toBe('2026-12-30T12:00:06.001Z');
  });

  it("merges each side's queued, sent, taken back and held messages", () => {
    const base = add(add([], 'one'), 'two');
    const [one, two] = base;
    // This side sent the first and queued another; the other held the second.
    const local = add(withoutQueued(base, [one.id]), 'three');
    const remote = holdQueued(base, [two.id]);
    const merged = mergeQueued(base, local, remote)!;
    expect(merged.map((m) => [m.text, !!m.held])).toEqual([
      ['two', true],
      ['three', false],
    ]);
    // A message sent or taken back stays gone, even when the other side held it meanwhile.
    expect(mergeQueued(base, withoutQueued(base, [two.id]), remote)!.map((m) => m.text)).toEqual([
      'one',
    ]);
    // Both sides queued at once.
    const theirs = add(base, 'theirs');
    expect(
      mergeQueued(base, local, theirs)!
        .map((m) => m.text)
        .sort(),
    ).toEqual(['theirs', 'three', 'two']);
    // A side without the list predates queued messages and removes nothing.
    expect(mergeQueued(base, local, undefined)).toBe(local);
    // Whom one is about stays, though the page that saved the other copy knew nothing of that.
    const about = { id: 'gaps', name: '/root/gaps' };
    const [asked] = local;
    const told = [{ ...asked, about }];
    expect(sameQueued(told, [asked])).toBe(false);
    expect(mergeQueued([], told, [asked])).toEqual(told);
    expect(mergeQueued([], [asked], told)).toEqual(told);
    expect(mergeQueued(base, undefined, remote)).toBe(remote);
    expect(mergeQueued(undefined, [one], [two])!.map((m) => m.text)).toEqual(['one', 'two']);
    expect(sameQueued(base, [...base].reverse())).toBe(true);
    expect(sameQueued(base, remote)).toBe(false);
    expect(sameQueued(base, [one])).toBe(false);
    expect(sameQueued(undefined, [])).toBe(true);
  });

  it('reads a queued message back for a composer, counting images it cannot read', async () => {
    const file = { kind: 'file' as const, name: 'a.ts', path: '/a.ts', token: '@a.ts' };
    const account = crypto.randomUUID();
    const [queuedItem] = add([], 'look @a.ts', {
      images: [image('kept.png'), { ...image('lost.png'), hash: 'b'.repeat(64) }],
      skills: [{ name: 'review', path: '/skills/review/SKILL.md' }],
      mentions: [file],
      mentionConnectionId: account,
    });
    const { message, unread } = await composerMessage(queuedItem, async (hash) => {
      if (hash !== 'a'.repeat(64)) throw new Error('not here');
      return new Blob([bytes]);
    });
    expect(unread).toBe(1);
    expect(message.text).toBe('look @a.ts');
    expect(message.images.map((i) => i.name)).toEqual(['kept.png']);
    expect(new Uint8Array(await message.images[0].blob!.arrayBuffer())).toEqual(bytes);
    expect(message.skills).toEqual(queuedItem.skills);
    expect(message.mentions).toEqual([file]);
    expect(message.mentionConnectionId).toBe(account);
  });

  it('returns queued messages to the draft ahead of the current text, with every image', () => {
    const queue = [
      { text: 'earlier', images: [image('1.png'), image('2.png')] },
      { text: 'later', images: [image('3.png')] },
    ];
    const restored = restoreToDraft(queue, '  typing now ', [image('4.png'), image('5.png')]);
    expect(restored.draft).toBe('earlier\n\nlater\n\ntyping now');
    expect(restored.images.map((i) => i.name)).toEqual([
      '1.png',
      '2.png',
      '3.png',
      '4.png',
      '5.png',
    ]);
    expect(restoreToDraft([], '', [])).toEqual({ draft: '', images: [] });
    expect(restoreToDraft(queue, '', []).draft).toBe('earlier\n\nlater');
  });

  it('previews queued messages on one line with image counts', () => {
    const [long] = add([], `a\n\n${'b'.repeat(200)}`);
    const preview = queuedPreview(long, 40);
    expect(preview).toHaveLength(40);
    expect(preview.startsWith('a b')).toBe(true);
    expect(preview.endsWith('…')).toBe(true);
    const [images] = add([], '', { images: [image('x.png')] });
    expect(queuedPreview(images)).toBe('Image message (1 image)');
    const [both] = add([], 'look', { images: [image('x.png'), image('y.png')] });
    expect(queuedPreview(both)).toBe('look (2 images)');
  });
});

describe('taking over a reply that waits for background work', () => {
  const settings: ChatSettings = {
    provider: 'claude',
    model: 'opus',
    reasoning: 'high',
    instructions: '',
    connectionId: crypto.randomUUID(),
  };
  const conversation = (reply: Partial<Message> = {}): Conversation => ({
    id: crypto.randomUUID(),
    settings: { ...settings },
    title: 'Plan',
    createdAt: '2026-09-29T00:00:00.000Z',
    updatedAt: '2026-09-29T00:00:00.000Z',
    messages: [
      {
        id: crypto.randomUUID(),
        role: 'user',
        blocks: [{ type: 'markdown', text: 'Plan it' }],
        status: 'complete',
        createdAt: '2026-09-29T00:00:00.000Z',
      },
      {
        id: crypto.randomUUID(),
        role: 'assistant',
        runId: crypto.randomUUID(),
        settings: { ...settings },
        blocks: [{ type: 'markdown', text: 'Waiting for the agents' }],
        status: 'running',
        createdAt: '2026-09-29T00:00:01.000Z',
        backgroundWait: 2,
        ...reply,
      },
    ],
  });

  it('names the running Claude reply only while its turn waits for background work', () => {
    const waiting = conversation();
    const run = waiting.messages[1].runId!;
    expect(takeOverTarget(waiting)).toEqual({ reply: waiting.messages[1], wait: 2 });
    for (const reply of [
      { backgroundWait: undefined },
      { status: 'complete' as const },
      { compact: true },
      { runId: undefined },
      { settings: { ...settings, provider: 'codex' as const } },
    ])
      expect(takeOverTarget(conversation(reply))).toBeUndefined();
    // A reply that refused a message in this idle stretch takes the next one in a later one.
    const refused = { [run]: 2 };
    expect(takeOverTarget(waiting, refused)).toBeUndefined();
    waiting.messages[1].backgroundWait = 3;
    expect(takeOverTarget(waiting, refused)?.wait).toBe(3);
    // What the window heard from the reply's own events comes before the synced field.
    expect(takeOverTarget(waiting, {}, { [run]: 5 })?.wait).toBe(5);
    expect(takeOverTarget(waiting, {}, { [run]: null })).toBeUndefined();
    delete waiting.messages[1].backgroundWait;
    expect(takeOverTarget(waiting, {}, { [run]: 4 })?.wait).toBe(4);
  });

  it('keeps the process only for the same account and launch settings', () => {
    expect(sameProcess(settings, { ...settings, model: 'sonnet', maxThinkingTokens: 4096 })).toBe(
      true,
    );
    expect(sameProcess(settings, { ...settings, instructions: 'Be brief.' })).toBe(true);
    for (const change of [
      { connectionId: crypto.randomUUID() },
      { reasoning: 'low' as const },
      { planMode: true },
      { fastMode: true },
      { fallbackModel: 'sonnet' },
      { outputSchema: '{"type":"object"}' },
      { autoCompactTokens: 200_000 },
    ])
      expect(sameProcess(settings, { ...settings, ...change })).toBe(false);
    const moved = conversation();
    moved.settings.reasoning = 'low';
    expect(takeOverTarget(moved)).toBeUndefined();
    // An account chosen while the reply waits takes the next message only once it ends.
    const switched = conversation();
    switched.settings.connectionId = crypto.randomUUID();
    expect(takeOverTarget(switched)).toBeUndefined();
  });
});
