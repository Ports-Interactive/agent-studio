import { describe, expect, it } from 'vitest';
import { applyRunEvent, retainRunEvent, savesAtOnce } from './activity';
import {
  chatGoal,
  goalCommand,
  goalLabel,
  goalTokens,
  resumable,
  reviewCommand,
  type GoalSnapshot,
} from './codex-goals';
import { commandChoices } from './commands';
import {
  historyFor,
  initialWorkspace,
  restoreWorkspace,
  settingsFor,
  type Conversation,
  type Message,
  type RunEvent,
} from './domain';
import { restoreMessage } from './light-chats';
import { mergeShared, sharedWorkspace } from './sync';

const goal = (extra: Partial<GoalSnapshot> = {}): GoalSnapshot => ({
  revision: 1,
  objective: 'Ship the release notes',
  status: 'active',
  tokensUsed: 1800,
  timeUsedSeconds: 45,
  ...extra,
});
const codex = { ...settingsFor(initialWorkspace().preferences), provider: 'codex' as const };
const reply = (extra: Partial<Message> = {}): Message => ({
  id: crypto.randomUUID(),
  runId: crypto.randomUUID(),
  role: 'assistant',
  status: 'complete',
  blocks: [{ type: 'markdown', text: 'Working on it.' }],
  createdAt: '2026-12-16',
  settings: codex,
  ...extra,
});
const chat = (...messages: Message[]): Conversation => ({
  id: crypto.randomUUID(),
  title: 'Goals',
  createdAt: '2026-12-16',
  updatedAt: '2026-12-16',
  settings: codex,
  messages,
});

describe('Codex goals and reviews', () => {
  it('read /goal and /review as Codex’s terminal does', () => {
    expect(goalCommand('/goal Ship the notes\nwith a changelog')).toEqual({
      action: 'set',
      objective: 'Ship the notes\nwith a changelog',
    });
    expect(goalCommand('/goal resume')).toEqual({ action: 'resume' });
    expect(goalCommand('  /goal clear ')).toEqual({ action: 'clear' });
    expect(goalCommand('/goal')).toHaveProperty('error');
    for (const other of ['/goals x', 'goal x', 'Set a /goal'])
      expect(goalCommand(other)).toBeUndefined();
    expect(reviewCommand('/review')).toEqual({});
    expect(reviewCommand('/review Look at the parser against main')).toEqual({
      instructions: 'Look at the parser against main',
    });
    expect(reviewCommand('/reviews')).toBeUndefined();
  });
  it('are Codex’s commands alone', () => {
    const names = (provider: 'codex' | 'claude' | 'gemini') =>
      commandChoices(provider).map((c) => c.name);
    expect(names('codex')).toEqual(expect.arrayContaining(['/goal', '/review']));
    for (const provider of ['claude', 'gemini'] as const)
      expect(names(provider)).not.toEqual(expect.arrayContaining(['/goal']));
  });
  it('name the goal’s state in the words of Codex’s app', () => {
    expect(goalLabel('active')).toBe('Pursuing goal');
    expect(goalLabel('paused')).toBe('Paused goal');
    expect(goalLabel('complete')).toBe('Goal achieved');
    expect(goalLabel('blocked')).toBe('Goal stalled');
    expect(goalLabel('somethingNew')).toBe('Goal');
    expect(goalTokens(goal())).toBe('1.8K tokens');
    expect(goalTokens(goal({ tokenBudget: 50_000 }))).toBe('1.8K / 50K');
    expect(resumable(goal({ status: 'paused' }))).toBe(true);
    for (const status of ['active', 'complete']) expect(resumable(goal({ status }))).toBe(false);
  });
  it('keep the latest report with the reply, and the chat’s goal is its latest reply’s', () => {
    const m = reply({ status: 'running' });
    applyRunEvent(m, { kind: 'goal', goal: goal({ revision: 2 }) });
    applyRunEvent(m, { kind: 'goal', goal: goal({ revision: 1, status: 'paused' }) });
    expect(m.goal?.revision).toBe(2);
    expect(savesAtOnce({ kind: 'goal' })).toBe(true);
    const events: RunEvent[] = [];
    retainRunEvent(events, { kind: 'goal', goal: goal({ revision: 1 }) });
    retainRunEvent(events, { kind: 'goal', goal: goal({ revision: 2 }) });
    expect(events).toHaveLength(1);
    const earlier = reply({ goal: goal({ status: 'paused' }) });
    expect(chatGoal(chat(earlier, reply()))?.status).toBe('paused');
    expect(chatGoal(chat(earlier, reply({ goal: goal({ status: 'complete' }) })))?.status).toBe(
      'complete',
    );
    const cleared = reply({ goal: { ...goal({ revision: 3 }), objective: '', cleared: true } });
    expect(chatGoal(chat(earlier, cleared))).toBeUndefined();
    expect(chatGoal(chat(reply()))).toBeUndefined();
  });
  it('survive save, export and copies that lost it, and are never replayed', () => {
    const m = reply({ goal: goal() });
    const conversation = chat(
      { ...reply(), role: 'user', blocks: [{ type: 'markdown', text: '/goal Ship' }] },
      m,
    );
    const workspace = initialWorkspace();
    workspace.conversations = [conversation];
    const restored = restoreWorkspace(JSON.parse(JSON.stringify(workspace)));
    expect(restored.conversations[0].messages[1].goal).toEqual(m.goal);
    expect(JSON.stringify(historyFor(conversation))).not.toContain('release notes');
    const local = sharedWorkspace(workspace);
    const stripped = structuredClone(local);
    delete stripped.conversations[0].messages[1].goal;
    expect(mergeShared(local, local, stripped).conversations[0].messages[1].goal).toEqual(m.goal);
    const { goal: _, ...without } = m;
    expect(restoreMessage(without as Message, m).goal).toEqual(m.goal);
  });
});
