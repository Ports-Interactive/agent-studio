import { describe, expect, it } from 'vitest';
import { applyRunEvent, retainRunEvent, savesAtOnce, type ToolActivity } from './activity';
import { closingComment, groupActivityEntries, liveAction, replyParts } from './activity-groups';
import {
  historyFor,
  initialWorkspace,
  restoreWorkspace,
  type Conversation,
  type Message,
  type RunEvent,
} from './domain';
import { restoreMessage } from './light-chats';
import { replyContent, sentContent } from './markdown';
import {
  chatNotification,
  messageKeys,
  notificationContent,
  pendingChatCount,
} from './notifications';
import {
  interimTexts,
  latestResting,
  mergeInterim,
  persists,
  restingLabel,
  restOf,
  restsNow,
  samePersistence,
  timeBeside,
} from './persistent-mode';
import { heldForAnswer } from './questions';

const at = '2026-12-16T12:00:00.000Z';
const runId = '10000000-0000-4000-8000-000000000001';
const reply = (extra: Partial<Message> = {}): Message => ({
  id: '10000000-0000-4000-8000-000000000002',
  role: 'assistant',
  runId,
  status: 'running',
  createdAt: at,
  blocks: [],
  settings: {
    provider: 'codex',
    model: 'gpt-6.3-astra',
    reasoning: 'high',
    instructions: '',
    persistent: true,
  },
  ...extra,
});
const tool = (id: string, extra: Partial<ToolActivity> = {}): ToolActivity => ({
  id,
  revision: 1,
  category: 'tool',
  name: 'Bash',
  operation: 'command',
  commandRun: true,
  status: 'complete',
  facts: [],
  sources: [],
  agents: [],
  ...extra,
});
const rest = (id: string, extra: Partial<ToolActivity> = {}) =>
  tool(id, { name: 'Rest', operation: 'rest', commandRun: false, ...extra });
const told = (id: string, text: string, interim = at): RunEvent => ({
  kind: 'progress',
  id,
  revision: 1,
  text,
  interim,
});

describe('messages a reply sends while it goes on', () => {
  it('keeps each with its time, at once and in every job, and replays it to a new session', () => {
    const message = reply();
    applyRunEvent(message, { kind: 'tool', tool: tool('t1') });
    applyRunEvent(message, { kind: 'progress', id: 'p1', revision: 1, text: 'Deploying.' });
    const event = told('m1', 'Deployed.');
    applyRunEvent(message, event);
    applyRunEvent(message, event);
    expect(message.interim).toEqual([{ id: 'm1', at }]);
    expect(interimTexts(message)).toEqual(['Deployed.']);
    expect(savesAtOnce(event)).toBe(true);
    expect(savesAtOnce({ kind: 'progress' })).toBe(false);
    // A job's window holds only the first comments, and every message.
    const events: RunEvent[] = [];
    for (let i = 0; i < 100; i++)
      retainRunEvent(events, { kind: 'progress', id: `c${i}`, revision: 1, text: 'Comment' });
    const comments = events.length;
    expect(comments).toBeLessThan(100);
    for (let i = 0; i < 100; i++) retainRunEvent(events, told(`sent${i}`, 'Message'));
    expect(events).toHaveLength(comments + 100);

    const user: Message = {
      id: '10000000-0000-4000-8000-000000000003',
      role: 'user',
      status: 'complete',
      createdAt: at,
      blocks: [{ type: 'markdown', text: 'Deploy it' }],
    };
    const conversation: Conversation = {
      id: '10000000-0000-4000-8000-000000000004',
      title: 'Deploy',
      createdAt: at,
      updatedAt: at,
      settings: message.settings!,
      messages: [user, { ...message, status: 'cancelled' }],
    };
    // A stopped reply has no entry of its own; what it said was said.
    expect(historyFor(conversation)).toEqual([
      { role: 'user', text: 'Deploy it', interim: ['Deployed.'] },
    ]);
    conversation.messages[1] = {
      ...message,
      status: 'complete',
      blocks: [...message.blocks, { type: 'markdown', text: 'All healthy.' }],
    };
    expect(historyFor(conversation)).toEqual([
      { role: 'user', text: 'Deploy it', interim: ['Deployed.'] },
      { role: 'assistant', text: 'All healthy.' },
    ]);
  });

  it('merges two copies in one order and comes back to an upload that left it out', () => {
    const a = { id: 'a', at: '2026-12-16T12:00:01.000Z' };
    const b = { id: 'b', at: '2026-12-16T12:00:02.000Z' };
    expect(mergeInterim([b], [a, b])).toEqual([a, b]);
    expect(mergeInterim([a, b], [b])).toEqual([a, b]);
    expect(mergeInterim([{ id: 'a' }], [a])).toEqual([a]);
    const held = reply({
      interim: [a],
      blocks: [{ type: 'activity', text: 'Deployed.', progress: { id: 'a', revision: 1 } }],
    });
    const { interim: _interim, ...older } = held;
    expect(restoreMessage(older, held).interim).toEqual([a]);
  });

  it('divides the reply after each message, which ends the work that led to it', () => {
    const message = reply();
    for (const event of [
      { kind: 'tool', tool: tool('t1') },
      { kind: 'progress', id: 'p1', revision: 1, text: 'Deploying.' },
      told('m1', 'Deployed.'),
      { kind: 'tool', tool: rest('r1', { detail: 'Check again' }) },
      told('m2', 'Still healthy.', '2026-12-16T13:00:00.000Z'),
    ] as RunEvent[])
      applyRunEvent(message, event);
    const tools = message.blocks.flatMap((b) => (b.type === 'activity' && b.tool ? [b.tool] : []));
    const parts = replyParts(message.blocks, tools, '', [], [], message.interim);
    expect(
      parts.map((part) => [
        part.key,
        part.since,
        groupActivityEntries(part.entries).map((group) => group.kind),
        part.message?.text,
      ]),
    ).toEqual([
      ['', undefined, ['tools', 'comment'], 'Deployed.'],
      ['after:m1', at, ['tools'], 'Still healthy.'],
      ['after:m2', '2026-12-16T13:00:00.000Z', [], undefined],
    ]);
    // Releases before kept no such list: its messages read as the comments they are.
    expect(replyParts(message.blocks, tools, '')).toHaveLength(1);
    // The last message shows as one, so it never stands in for a missing answer too.
    expect(closingComment(message.blocks, [], message.interim)).toBe('');
    expect(closingComment(message.blocks)).toBe('Still healthy.');
  });

  it('shows what a message places in it, and the rest with the answer', () => {
    const visual = (id: string) => ({ id, revision: 1, title: id, source: `<p>${id}</p>` });
    const visuals = [visual('first'), visual('second'), visual('third')];
    const keys = (content: { parts: { key: string }[] }) => content.parts.map((part) => part.key);
    const first = sentContent('<!-- visualize:first -->', visuals);
    expect(keys(first)).toEqual(['visual:first']);
    // A message shows only what it places, and nothing an earlier one shows.
    const second = sentContent(
      '<!-- visualize:first -->\n\n<!-- visualize:second -->',
      visuals,
      [],
      [],
      [first],
    );
    expect(keys(second)).toEqual(['visual:second']);
    expect(keys(sentContent('', visuals))).toEqual([]);
    expect(keys(replyContent('', visuals, [], false, [], [first, second]))).toEqual([
      'visual:third',
    ]);
  });

  it('alerts with its own words while it is news', () => {
    const now = Date.parse(at) + 60_000;
    const message = reply({
      interim: [
        { id: 'old', at: '2026-12-16T11:00:00.000Z' },
        { id: 'a-long-id-of-more-than-forty-characters-0123456789', at },
      ],
      blocks: [
        {
          type: 'activity',
          text: '**Deployed** to production.',
          progress: { id: 'a-long-id-of-more-than-forty-characters-0123456789', revision: 1 },
        },
        { type: 'activity', text: 'Watching.', progress: { id: 'p', revision: 1 } },
      ],
    });
    const [key, ...others] = messageKeys(message, now);
    expect(others).toEqual([]);
    expect(key.length).toBeLessThan(60);
    expect(chatNotification('complete', { title: 'Deploy' }, message, key)).toEqual({
      title: 'Deploy',
      body: 'Deployed to production.',
    });
    // A reply that ended without another word had told it all.
    expect(chatNotification('complete', { title: 'Deploy' }, message).body).toBe(
      'Deployed to production.',
    );
    expect(notificationContent({ kind: 'complete', tag: 't' }).title).toBe('Reply ready');
    expect(messageKeys({}, now)).toEqual([]);
  });
});

describe('rests', () => {
  it('follows the latest rest of the agent whatever order copies and events arrive in', () => {
    const until = Date.parse('2026-12-16T13:00:00.000Z');
    const message = reply();
    const first = rest('r1', { status: 'running', startMs: 1000, until, detail: 'Check again' });
    applyRunEvent(message, { kind: 'tool', tool: first });
    expect(restsNow(message)).toEqual({ revision: 2000, until, upNext: 'Check again' });
    const woke = { ...first, revision: 2, status: 'complete' as const, elapsedMs: 500 };
    applyRunEvent(message, { kind: 'tool', tool: woke });
    expect(message.resting).toEqual({ revision: 2001 });
    expect(restsNow(message)).toBeUndefined();
    const second = rest('r2', { status: 'running', startMs: 4000, until: until + 5 });
    applyRunEvent(message, { kind: 'tool', tool: second });
    // A copy whose events are applied again, as one held without its work, stays where it is.
    applyRunEvent(message, { kind: 'tool', tool: first });
    expect(restsNow(message)?.until).toBe(until + 5);
    expect(latestResting({ revision: 2001 }, { revision: 2000, until })).toEqual({
      revision: 2001,
    });
    expect(latestResting(undefined, { revision: 2000, until })?.until).toBe(until);
    // A sub-agent's rest is not the reply's, and a reply that ended rests no more.
    expect(restOf({ ...first, parentId: 'child' })).toBeUndefined();
    expect(restOf(tool('t'))).toBeUndefined();
    expect(restsNow({ ...message, status: 'cancelled' })).toBeUndefined();
    const ended = reply({ status: 'complete' });
    applyRunEvent(ended, { kind: 'tool', tool: woke });
    expect(ended.resting).toBeUndefined();
  });

  it('names a rest by its end, with the day once that is another', () => {
    const now = new Date(2026, 11, 16, 16, 0).getTime();
    const time = (hours: number, minutes: number) =>
      new Date(2026, 11, 16, hours, minutes).toLocaleTimeString([], {
        hour: 'numeric',
        minute: '2-digit',
      });
    const until = new Date(2026, 11, 16, 16, 20).getTime();
    expect(restingLabel({ until }, now)).toBe(`Resting until ${time(16, 20)}`);
    expect(restingLabel({ until }, until)).toBe('Resting');
    const tomorrow = new Date(2026, 11, 17, 4, 20);
    const weekday = tomorrow.toLocaleDateString([], { weekday: 'long' });
    expect(timeBeside(tomorrow.getTime(), now)).toBe(`${weekday} ${time(4, 20)}`);
    const later = new Date(2026, 11, 30, 4, 20);
    const date = later.toLocaleDateString([], { month: 'short', day: 'numeric' });
    expect(timeBeside(later.getTime(), now)).toBe(`${date} ${time(4, 20)}`);
    const row = liveAction(
      rest('r', { status: 'running', until, detail: 'Check again' }),
      'running',
      { now },
    );
    expect(row).toEqual({
      icon: 'rest',
      verb: `Resting until ${time(16, 20)}`,
      next: 'Check again',
    });
    expect(liveAction(rest('r', { detail: 'Check again' }), 'complete')).toMatchObject({
      verb: 'Rested',
      target: 'Check again',
    });
  });

  it('ends with the app that ran the reply', () => {
    const workspace = {
      ...initialWorkspace(),
      conversations: [
        {
          id: '10000000-0000-4000-8000-000000000004',
          title: 'Deploy',
          createdAt: at,
          updatedAt: at,
          settings: reply().settings!,
          messages: [reply({ resting: { revision: 2, until: 5 } })],
        },
      ],
    };
    const [message] = restoreWorkspace(structuredClone(workspace)).conversations[0].messages;
    expect(message.status).toBe('cancelled');
    expect(message.resting).toBeUndefined();
    const followed = restoreWorkspace(structuredClone(workspace), { followsRuns: true });
    expect(followed.conversations[0].messages[0].resting?.until).toBe(5);
  });
});

describe('the mode itself', () => {
  it('is kept through copies that do not know of it, for the chat and each of its replies', () => {
    const settings = reply().settings!;
    const { persistent: _mode, ...older } = settings;
    const chat = (chatSettings: typeof settings, replySettings: typeof settings): Conversation => ({
      id: '10000000-0000-4000-8000-000000000004',
      title: 'Deploy',
      createdAt: at,
      updatedAt: at,
      settings: chatSettings,
      messages: [reply({ settings: replySettings })],
      rewind: { removed: [reply({ settings: replySettings })], createdAt: at },
    });
    const ours = chat({ ...settings, persistent: false }, settings);
    const [first, second, third] = samePersistence([undefined, ours, chat(older, older)]);
    expect(first).toBeUndefined();
    expect(second).toEqual(ours);
    // Turned off reads false, never absent.
    expect(third!.settings.persistent).toBe(false);
    expect(third!.messages[0].settings!.persistent).toBe(true);
    expect(third!.rewind!.removed[0].settings!.persistent).toBe(true);
    // Copies that name no mode are the objects they were.
    const plain = [chat(older, older), chat(older, older)];
    expect(samePersistence(plain)[0]).toBe(plain[0]);
    expect(persists(settings)).toBe(true);
    expect(persists({ ...older, persistent: undefined })).toBe(false);
    expect(persists(undefined)).toBe(false);
  });

  it('works on past a question that does not hold it up, which still needs you', () => {
    const question = (nonblocking?: boolean): Message['questions'] => [
      {
        id: '10000000-0000-4000-8000-000000000005',
        revision: 1,
        status: 'pending',
        questions: [{ id: 'q', header: '', question: 'Region?', options: [], multiSelect: false }],
        ...(nonblocking ? { nonblocking } : {}),
      },
    ];
    expect(heldForAnswer(reply({ questions: question() }))).toBe(true);
    expect(heldForAnswer(reply({ questions: question(true) }))).toBe(false);
    const chat = (questions: Message['questions']) => ({ messages: [reply({ questions })] });
    expect(pendingChatCount([chat(question(true))])).toBe(1);
    expect(pendingChatCount([chat(undefined)])).toBe(0);
  });
});
