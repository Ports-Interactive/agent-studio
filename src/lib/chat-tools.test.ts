import { beforeEach, describe, expect, it, vi } from 'vitest';
import { ChatCalls, endedSenders, type ChatCallsState } from './chat-calls';
import { chatCall, reportsOf, type ChatHost, type ChatTool, type StartSpec } from './chat-tools';
import type { ChatLocation, ChatSettings, Conversation, Message, ProviderId } from './domain';
import { hasStarterInstructions } from './started-chats';
import type { WorkflowCall } from './transport';
import type { UsageSnapshot } from './usage';

const now = Date.parse('2026-12-20T12:00:00Z');
const desktop = '11111111-1111-4111-8111-111111111111';
const ubuntu = '11111111-1111-4111-8111-111111111112';
const computer = '22222222-2222-4222-8222-222222222222';
const starter = '33333333-3333-4333-8333-333333333333';
const run = '44444444-4444-4444-8444-444444444444';
const account = (n: number) => `aaaaaaaa-0000-4000-8000-00000000000${n}`;

/** A page with a chat that replies, accounts on two computers, and chats that answer when told. */
function page() {
  const at = (path: string): ChatLocation => ({
    computerId: computer,
    environmentId: desktop,
    path,
  });
  const settings: ChatSettings = {
    provider: 'claude',
    model: 'opus',
    reasoning: 'high',
    instructions: 'Be short.',
    connectionId: account(1),
  };
  const chats: Conversation[] = [
    {
      id: starter,
      title: 'Fix the login',
      settings,
      location: at('C:\\game'),
      createdAt: new Date(now).toISOString(),
      updatedAt: new Date(now).toISOString(),
      messages: [
        {
          id: crypto.randomUUID(),
          role: 'assistant',
          blocks: [],
          status: 'running',
          runId: run,
          settings,
          createdAt: new Date(now).toISOString(),
        },
      ],
    },
  ];
  const usage = new Map<string, UsageSnapshot>();
  const signedOut = new Set<string>();
  const specs: StartSpec[] = [];
  const read: string[][] = [];
  const accounts = [
    { n: 1, name: 'vinporb', provider: 'claude', environmentId: desktop },
    { n: 2, name: 'Edvisor', provider: 'claude', environmentId: desktop },
    { n: 3, name: 'ChatGPT', provider: 'codex', environmentId: desktop },
    { n: 4, name: 'Edvisor', provider: 'claude', environmentId: ubuntu },
  ] as { n: number; name: string; provider: ProviderId; environmentId: string }[];
  const model = (id: string, name: string, ...levels: string[]) => ({ id, name, levels });
  let listed = true;
  let balanced: string | undefined;
  let workflow = false;
  const answer = (chat: Conversation, text: string, by: Conversation) => {
    const base = { status: 'complete' as const, createdAt: new Date(now).toISOString() };
    chat.messages.push(
      {
        ...base,
        id: crypto.randomUUID(),
        role: 'user',
        blocks: [{ type: 'markdown', text }],
        senders: [{ chatId: by.id, name: by.title }],
      },
      {
        ...base,
        id: crypto.randomUUID(),
        role: 'assistant',
        blocks: [],
        status: 'running',
        runId: crypto.randomUUID(),
        settings: { ...chat.settings },
        modelName: 'Opus 5.5',
      },
    );
  };
  const host: ChatHost = {
    self: () => ({ environmentId: desktop, computerId: computer, server: false, name: 'Desktop' }),
    now: () => now,
    conversation: (id) => chats.find((c) => c.id === id),
    conversations: () => chats,
    computers: () =>
      [
        { environmentId: desktop, name: 'Desktop', platform: 'windows' },
        { environmentId: ubuntu, name: 'Ubuntu', platform: 'wsl' },
      ].map((c) => ({
        ...c,
        computerId: computer,
        online: true,
        server: false,
        providers: ['claude', 'codex'] as ProviderId[],
        folders: [],
      })),
    accounts: () =>
      accounts.map((a) => ({
        connectionId: account(a.n),
        name: a.name,
        provider: a.provider,
        environmentId: a.environmentId,
        ready: !signedOut.has(account(a.n)),
        detail: 'Sign in',
      })),
    usage: (id) => usage.get(id ?? ''),
    connections: (location, provider) =>
      accounts
        .filter((a) => a.environmentId === location.environmentId && a.provider === provider)
        .map((a) => ({ id: account(a.n), name: a.name })),
    newAccount: (provider, location, _model, own) =>
      balanced ?? own ?? host.connections(location, provider)[0]?.id,
    remembered: (provider, chosen) =>
      chosen !== undefined
        ? { model: chosen, reasoning: 'low' }
        : provider === 'codex'
          ? { model: 'gpt-6.3-astra', reasoning: 'medium' }
          : { model: '', reasoning: '' },
    models: async (provider) => ({
      listed,
      models:
        provider === 'codex'
          ? [
              model('', 'CLI default'),
              model('gpt-6.3-astra', 'GPT-6.3-Astra', 'low', 'medium', 'high'),
            ]
          : [model('opus', 'Opus 5.5', 'low', 'high', 'max'), model('haiku', 'Haiku 5.5')],
    }),
    readiness: (wanted) =>
      signedOut.has(wanted.connectionId ?? '')
        ? { ready: false, reason: 'Edvisor needs sign-in', account: true }
        : { ready: true },
    freshUsage: async (ids) => void read.push(ids),
    neverWoken: () => workflow,
    async start(spec) {
      specs.push(spec);
      const chat: Conversation = {
        id: spec.id,
        title: spec.title,
        settings: spec.settings,
        location: spec.location,
        startedBy: spec.startedBy,
        createdAt: new Date(now + specs.length * 1000).toISOString(),
        updatedAt: new Date(now).toISOString(),
        messages: [],
      };
      chats.unshift(chat);
      answer(
        chat,
        spec.text,
        chats.find((c) => c.id === spec.startedBy.chatId)!,
      );
    },
    async send(id, text, from, next) {
      const chat = chats.find((c) => c.id === id)!;
      chat.settings = next;
      answer(chat, text, from);
    },
    async stop(id) {
      const reply = chats.find((c) => c.id === id)!.messages.at(-1)!;
      reply.status = 'cancelled';
    },
  };
  return {
    host,
    chats,
    specs,
    usage,
    signedOut,
    read,
    own: () => chats.find((c) => c.id === starter)!,
    unlisted: () => void (listed = false),
    balance: (id: string) => void (balanced = id),
    inWorkflow: () => void (workflow = true),
    /** A chat's running reply ends with this answer. */
    end(id: string, text: string, more: Partial<Message> = {}) {
      const reply = chats.find((c) => c.id === id)!.messages.at(-1)!;
      Object.assign(reply, {
        status: 'complete',
        blocks: text ? [{ type: 'markdown', text }] : [],
        ...more,
      });
      return reply;
    },
  };
}
const used = (percent: number): UsageSnapshot => {
  const limit = (id: string, label: string, minutes: number, model: string | null = null) => ({
    id,
    label,
    usedPercent: percent,
    resetsAt: new Date(now + 3_600_000).toISOString(),
    windowMinutes: minutes,
    model,
    bucket: 'claude',
  });
  return {
    provider: 'claude',
    checkedAt: now / 1000,
    windows: [limit('five-hour', '5-hour', 300), limit('fable', 'Fable weekly', 10_080, 'fable')],
    context: null,
    detail: '',
  };
};
const fresh = (): ChatCallsState => ({ waits: [], unheard: {} });
const call = (
  on: ReturnType<typeof page>,
  tool: Exclude<ChatTool, 'chat_wait'>,
  input: unknown = {},
  id: string = crypto.randomUUID(),
) => chatCall(on.host, tool, { id, runId: run, input }, on.own());

describe('chat_start', () => {
  const task = { title: 'Review of the diff', message: 'Review C:\\game for bugs.' };

  it('starts a chat as this one is, in its folder, that answers to it', async () => {
    const on = page();
    const id = crypto.randomUUID();
    const { text } = await call(on, 'chat_start', task, id);
    expect(on.specs[0]).toMatchObject({
      id,
      title: 'Review of the diff',
      text: 'Review C:\\game for bugs.',
      location: { environmentId: desktop, path: 'C:\\game' },
      settings: { provider: 'claude', model: 'opus', reasoning: 'high', connectionId: account(1) },
      startedBy: { chatId: starter, runId: run },
    });
    // Its own instructions say who writes to it, not the instructions of the chat that started it.
    expect(hasStarterInstructions(on.specs[0].settings.instructions)).toBe(true);
    expect(on.specs[0].settings.instructions).not.toContain('Be short.');
    expect(text).toContain(
      `(id ${id}) with Claude, Opus 5.5, High reasoning, on the account vinporb`,
    );
    expect(text).toContain('in C:\\game on Desktop');
    expect(text).toContain('comes back to you as a message');
    // A window that took the call up again after a reload does not start it twice.
    await call(on, 'chat_start', task, id);
    expect(on.specs).toHaveLength(1);
  });
  it('belongs to the reply that started it, one this window has yet to hear of included', async () => {
    const on = page();
    // The phone asked for it, and its message follows with the next sync.
    const [reply] = on.own().messages.splice(0);
    await call(on, 'chat_start', task);
    expect(on.specs[0]).toMatchObject({
      settings: { provider: 'claude', model: 'opus' },
      startedBy: { chatId: starter, runId: run },
    });
    // What it runs on is the reply's own, whatever the chat's next one would.
    on.own().messages.push({
      ...reply,
      settings: { ...reply.settings!, model: 'haiku', connectionId: account(2) },
    });
    await call(on, 'chat_start', task);
    expect(on.specs[1].settings).toMatchObject({ model: 'haiku', connectionId: account(2) });
  });
  it('takes another provider, account, model and level, by name', async () => {
    const on = page();
    await call(on, 'chat_start', { ...task, provider: 'codex' });
    // Another provider starts as a new chat of it would.
    expect(on.specs[0].settings).toMatchObject({
      provider: 'codex',
      model: 'gpt-6.3-astra',
      reasoning: 'medium',
      connectionId: account(3),
    });
    await call(on, 'chat_start', {
      ...task,
      account: 'edvisor',
      model: 'opus 5.5',
      reasoning: 'Max',
    });
    expect(on.specs[1].settings).toMatchObject({
      model: 'opus',
      reasoning: 'max',
      connectionId: account(2),
    });
    // A model of its own takes the level last chosen for it.
    await call(on, 'chat_start', { ...task, model: 'haiku' });
    expect(on.specs[2].settings).toMatchObject({ model: 'haiku', reasoning: 'low' });
  });
  it('runs on another computer and in a folder named, else in a folder of its own', async () => {
    const on = page();
    await call(on, 'chat_start', { ...task, computer: 'ubuntu', folder: '/home/v/app' });
    expect(on.specs[0]).toMatchObject({
      location: { environmentId: ubuntu, path: '/home/v/app' },
      settings: { connectionId: account(1) },
    });
    const { text } = await call(on, 'chat_start', { ...task, folder: '' });
    expect(on.specs[1].location).toMatchObject({ environmentId: desktop, path: '' });
    expect(text).toContain('in a Standalone folder of its own on Desktop');
  });
  it('goes on in the worktree of its starter, and not in another folder’s', async () => {
    const on = page();
    const worktree = { folder: 'C:\\app', branch: 'agent-studio/fix' } as Conversation['worktree'];
    on.own().worktree = worktree;
    await call(on, 'chat_start', task);
    expect(on.specs[0].worktree).toEqual(worktree);
    await call(on, 'chat_start', { ...task, folder: 'C:\\other' });
    expect(on.specs[1].worktree).toBeUndefined();
  });
  it('starts a chat of its own when asked to', async () => {
    const on = page();
    const { text } = await call(on, 'chat_start', { ...task, separate: true });
    expect(on.specs[0].startedBy).toEqual({ chatId: starter, runId: run, apart: true });
    expect(on.specs[0].settings.instructions).toBe('');
    expect(text).toContain('listed among the user’s chats');
  });
  it('says what it cannot do, and starts nothing', async () => {
    const on = page();
    const refused = async (input: object) =>
      call(on, 'chat_start', { ...task, ...input }).then(
        () => '',
        (error) => String(error),
      );
    expect(await refused({ provider: 'gemini' })).toContain('Desktop has no Gemini account');
    expect(await refused({ account: 'nobody' })).toContain('It has vinporb, Edvisor');
    expect(await refused({ model: 'gpt-9' })).toContain(
      'It offers Opus 5.5 (opus), Haiku 5.5 (haiku)',
    );
    expect(await refused({ reasoning: 'ultra' })).toContain('It has low, high, max');
    expect(await refused({ computer: 'Laptop' })).toContain('There are Desktop, Ubuntu');
    expect(await refused({ provider: 'codex', computer: 'Ubuntu' })).toContain(
      'Ubuntu has no Codex',
    );
    expect(await refused({ title: ' ' })).toContain('Invalid chat_start input: title');
    on.signedOut.add(account(2));
    expect(await refused({ account: 'Edvisor' })).toContain('Edvisor needs sign-in');
    on.usage.set(account(1), used(100));
    expect(await refused({})).toContain('vinporb is at its usage limit until 2026-12-20T13:00');
    on.own().messages[0].settings!.planMode = true;
    expect(await refused({})).toContain('Plan mode');
    expect(on.specs).toHaveLength(0);
  });
  it('lets the CLI judge a model while no list of its own is known', async () => {
    const on = page();
    on.unlisted();
    await call(on, 'chat_start', { ...task, model: 'claude-next', reasoning: 'xhigh' });
    expect(on.specs[0].settings).toMatchObject({ model: 'claude-next', reasoning: 'xhigh' });
  });
  it('tells a workflow’s agent that nothing wakes it', async () => {
    const on = page();
    on.inWorkflow();
    const { text } = await call(on, 'chat_start', task);
    expect(text).toContain('call chat_wait for its reply first');
  });
});

describe('the other tools', () => {
  let on: ReturnType<typeof page>;
  const id = '55555555-5555-4555-8555-555555555555';
  beforeEach(async () => {
    on = page();
    await call(on, 'chat_start', { title: 'Review', message: 'Review it.' }, id);
  });

  it('reads a chat by its id, the start of it or its title, and only its own', async () => {
    expect((await call(on, 'chat_read', { chat: 'review' })).text).toContain('is still working');
    on.end(id, 'Two bugs.');
    for (const chat of [id, id.slice(0, 8), 'Review', `the chat "Review" (id ${id})`]) {
      const { text, heard } = await call(on, 'chat_read', { chat });
      expect(text).toContain('has finished. Its reply:\n\nTwo bugs.');
      expect(heard).toEqual([id]);
    }
    const { text } = await call(on, 'chat_read', { chat: id, count: 5 });
    expect(text).toContain('A chat’s agent:\nReview it.');
    expect(text).toContain('Its agent:\nTwo bugs.');
    await expect(call(on, 'chat_read', { chat: 'Fix the login' })).rejects.toThrow(
      'No chat you started is called "Fix the login"',
    );
  });
  it('lists the chats it started', async () => {
    await call(on, 'chat_start', { title: 'Review', message: 'Again.', provider: 'codex' });
    const { text, heard } = await call(on, 'chat_read');
    expect(text.split('\n')).toHaveLength(3);
    expect(text).toContain(`- "Review" (id ${id}): working, Claude, Opus 5.5, vinporb`);
    expect(heard).toEqual([]);
    // Two of one title are told apart by their ids.
    await expect(call(on, 'chat_read', { chat: 'Review' })).rejects.toThrow('Name one by its id');
  });
  it('stops one, and sends an idle one on, on another account when asked', async () => {
    await expect(call(on, 'chat_message', { chat: id, message: 'More.' })).rejects.toThrow(
      'is replying on another computer',
    );
    expect((await call(on, 'chat_stop', { chat: id })).text).toBe('Stopped "Review".');
    expect((await call(on, 'chat_stop', { chat: id })).text).toContain('is not replying now');
    on.usage.set(account(1), used(100));
    await expect(call(on, 'chat_message', { chat: id, message: 'Go on.' })).rejects.toThrow(
      'usage limit',
    );
    const { text, heard } = await call(on, 'chat_message', {
      chat: id,
      message: 'Go on.',
      account: 'Edvisor',
      reasoning: 'max',
    });
    expect(text).toContain('works on it now, on the account Edvisor');
    expect(heard).toEqual([]);
    const chat = on.host.conversation(id)!;
    expect(chat.settings).toMatchObject({
      connectionId: account(2),
      reasoning: 'max',
      model: 'opus',
    });
    expect(chat.messages.at(-2)!.senders).toEqual([{ chatId: starter, name: 'Fix the login' }]);
  });
  it('writes to no chat it did not start', async () => {
    const alone = page();
    await expect(call(alone, 'chat_message', { chat: 'Level art', message: 'Hi' })).rejects.toThrow(
      'Only a chat you started with chat_start takes one while idle',
    );
    await expect(call(on, 'chat_message', { chat: id })).rejects.toThrow('Write the message');
  });
  it('lists accounts with how much they used, models and computers', async () => {
    on.usage.set(account(1), used(92));
    on.usage.set(account(2), used(100));
    on.signedOut.add(account(3));
    const listed = JSON.parse((await call(on, 'chat_accounts')).text);
    // Readings are asked for again where they are old, of the accounts that can answer.
    expect(on.read).toEqual([[account(1), account(2), account(4)]]);
    expect(listed.accounts[0]).toMatchObject({
      name: 'vinporb',
      provider: 'claude',
      computer: 'Desktop',
      thisChat: true,
      ready: true,
    });
    // Fable's own weekly limit among them, which an agent choosing a model for it needs.
    expect(listed.accounts[0].limits).toMatchObject([
      { limit: '5-hour', usedPercent: 92 },
      { limit: 'Fable weekly', usedPercent: 92 },
    ]);
    expect(listed.accounts[1].atItsLimitUntil).toBe('2026-12-20T13:00:00.000Z');
    expect(listed.accounts[2]).toMatchObject({ ready: false, detail: 'Sign in' });
    expect(listed.accounts[3].limits).toBe('not read yet');
    expect(listed.models.claude[0]).toEqual({
      id: 'opus',
      name: 'Opus 5.5',
      reasoning: ['low', 'high', 'max'],
    });
    // No account of it can answer, so nothing lists its models.
    expect(listed.models.codex).toBeUndefined();
    expect(listed.computers.map((c: { name: string }) => c.name)).toEqual(['Desktop', 'Ubuntu']);
  });
});

describe('what comes back by itself', () => {
  let on: ReturnType<typeof page>;
  let calls: ChatCalls;
  let state: ChatCallsState;
  const answers: { call: WorkflowCall; text: string; error: boolean }[] = [];
  let gone = false;
  const request = (tool: ChatTool, input: unknown = {}): WorkflowCall => ({
    id: crypto.randomUUID(),
    runId: run,
    conversationId: starter,
    tool,
    input,
  });
  const review = '66666666-6666-4666-8666-666666666666';
  const asset = '77777777-7777-4777-8777-777777777777';
  const ready = () => true;
  const storage = new Map<string, string>();
  beforeEach(async () => {
    storage.clear();
    vi.stubGlobal('localStorage', {
      getItem: (key: string) => storage.get(key) ?? null,
      setItem: (key: string, value: string) => void storage.set(key, value),
      removeItem: (key: string) => void storage.delete(key),
    });
    on = page();
    answers.length = 0;
    gone = false;
    state = fresh();
    calls = new ChatCalls({
      state,
      host: () => on.host,
      answer: async (call, text, error) => {
        if (gone) throw new Error('This call is no longer waiting.');
        answers.push({ call, text, error });
      },
    });
    for (const [id, title] of [
      [review, 'Review'],
      [asset, 'Asset'],
    ]) {
      await chatCall(
        on.host,
        'chat_start',
        { id, runId: run, input: { title, message: 'Go.' } },
        on.own(),
      );
      calls.follow(on.host.conversation(id)!);
    }
  });
  const end = (id: string, text: string, more?: Partial<Message>) => void on.end(id, text, more);

  it('holds a wait until its chats have ended, then answers with what each brought', async () => {
    await calls.answer(request('chat_wait'));
    expect(answers).toEqual([]);
    expect(calls.waits[0].chats).toEqual([review, asset]);
    // A reloaded window takes the same call up once.
    await calls.answer(calls.waits[0].call);
    expect(calls.waits).toHaveLength(1);
    end(review, 'Two bugs.');
    end(asset, 'Made sword.glb.');
    await calls.settle(calls.waits[0]);
    expect(answers[0].text).toContain('Two bugs.');
    expect(answers[0].text).toContain('\n\n---\n\n');
    expect(answers[0].text).toContain('Made sword.glb.');
    expect(answers[0].error).toBe(false);
    // The agent heard both, so nothing wakes it over them.
    expect(calls.due(ready)).toEqual([]);
    await calls.answer(request('chat_wait'));
    expect(answers[1]).toMatchObject({ error: true });
    expect(answers[1].text).toContain('you have heard from each');
  });
  it('wakes an idle starter with what ended unheard, once, all of it together', () => {
    expect(calls.reports(on.host.conversation(review)!)).toBe(true);
    end(review, 'Two bugs.');
    expect(calls.due(() => false)).toEqual([]);
    end(asset, '', { status: 'error', error: 'CLI exited.' });
    const [due] = calls.due(ready);
    expect(due.starter.id).toBe(starter);
    expect(due.chats.map((c) => c.id)).toEqual([review, asset]);
    expect(endedSenders(due.chats)).toEqual([
      { chatId: review, name: 'Review', result: 'complete' },
      { chatId: asset, name: 'Asset', result: 'error' },
    ]);
    const owed = { ...calls.unheard };
    calls.heard(due.chats.map((c) => c.id));
    expect(calls.due(ready)).toEqual([]);
    expect(calls.reports(on.host.conversation(review)!)).toBe(false);
    // Back among what it has yet to hear, when the message that told it did not go.
    calls.owe(owed);
    expect(calls.due(ready)[0].chats.map((c) => c.id)).toEqual([review, asset]);
  });
  it('keeps what a wait brought for an agent that no longer waited', async () => {
    await calls.answer(request('chat_wait', { chats: [review] }));
    end(review, 'Two bugs.');
    gone = true;
    await calls.settle(calls.waits[0]);
    expect(calls.waits).toEqual([]);
    expect(calls.due(ready)[0].chats.map((c) => c.id)).toEqual([review]);
  });
  it('wakes nobody over a chat the user stopped or wrote in, nor over one at work', () => {
    end(review, 'Half', { status: 'cancelled' });
    expect(calls.due(ready)).toEqual([]);
    // Its starter still hears of it when it asks.
    expect(review in calls.unheard).toBe(true);
    const chat = on.host.conversation(asset)!;
    const mine = { ...chat.messages[0], id: crypto.randomUUID(), senders: undefined };
    const reply = { ...chat.messages[1], id: crypto.randomUUID(), runId: crypto.randomUUID() };
    end(asset, 'Made it.');
    chat.messages.push(mine, reply);
    calls.follow(chat);
    expect(calls.due(ready)).toEqual([]);
    expect(calls.reports(chat)).toBe(false);
    // The user's own reply ends for the user; what came before it is still untold.
    end(asset, 'Blue now.');
    expect(calls.due(ready)[0].chats.map((c) => c.id)).toEqual([asset]);
    expect(reportsOf(on.host, [chat])).toContain('Made it.');
  });
  it('tells of a reply that went on while its agent heard the one before', async () => {
    end(review, 'Half of it.', { status: 'error', error: 'CLI exited.' });
    const chat = on.host.conversation(review)!;
    let taken = () => {};
    const answer = vi.fn(() => new Promise<void>((done) => (taken = done)));
    const slow = new ChatCalls({ state, host: () => on.host, answer });
    const reading = slow.answer(request('chat_read', { chat: review }));
    await vi.waitFor(() => expect(answer).toHaveBeenCalled());
    await on.host.send(review, 'Go on.', on.own(), chat.settings);
    slow.follow(chat);
    taken();
    await reading;
    end(review, 'All of it.');
    expect(slow.due(ready)[0].chats.map((c) => c.id)).toEqual([review]);
  });
  it('outlives a reload of the window, and not the app', () => {
    // One that ended while no window followed it, as a reply on another computer does.
    const again = new ChatCalls({ state: fresh(), host: () => on.host, answer: async () => {} });
    end(review, 'Two bugs.');
    again.restore(true);
    expect(again.due(ready)[0].chats.map((c) => c.id)).toEqual([review]);
    const anew = new ChatCalls({ state: fresh(), host: () => on.host, answer: async () => {} });
    anew.restore(false);
    expect(anew.due(ready)).toEqual([]);
    expect(storage.size).toBe(0);
  });
  it('says why a call cannot be answered', async () => {
    await calls.answer(request('chat_read', { chat: 'nobody' }));
    expect(answers[0]).toMatchObject({ error: true });
    expect(answers[0].text).toContain('No chat you started is called "nobody"');
    const early = new ChatCalls({
      state: fresh(),
      host: () => undefined,
      answer: async (call, text, error) => void answers.push({ call, text, error }),
    });
    await early.answer(request('chat_read'));
    expect(answers[1].text).toContain('still starting');
  });
});
