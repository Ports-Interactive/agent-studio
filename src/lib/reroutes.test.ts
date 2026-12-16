import { describe, expect, it } from 'vitest';
import { applyRunEvent, retainRunEvent } from './activity';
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
import { reroutedSchema } from './reroutes';
import { mergeShared, sharedWorkspace } from './sync';

const rerouted = { from: 'gpt-6.3-astra', to: 'gpt-5.6-terra', reason: 'highRiskCyberActivity' };
const reply = (extra: Partial<Message> = {}): Message => ({
  id: crypto.randomUUID(),
  runId: crypto.randomUUID(),
  role: 'assistant',
  status: 'complete',
  blocks: [{ type: 'markdown', text: 'Done.' }],
  createdAt: '2026-12-16',
  settings: { ...settingsFor(initialWorkspace().preferences), provider: 'codex' },
  modelName: 'GPT-6.3 Astra',
  ...extra,
});
const chat = (messages: Message[]): Conversation => ({
  id: crypto.randomUUID(),
  title: 'Reroutes',
  createdAt: '2026-12-16',
  updatedAt: '2026-12-16',
  settings: messages[0].settings!,
  messages,
});

describe('Codex reroutes', () => {
  it('records the model that answered a reply, from a valid report alone', () => {
    expect(reroutedSchema.safeParse({ from: '', to: 'gpt-5.6-terra' }).success).toBe(false);
    const m = reply({ status: 'running' });
    applyRunEvent(m, { kind: 'rerouted', rerouted });
    expect(m.rerouted).toEqual(rerouted);
    applyRunEvent(m, { kind: 'rerouted', rerouted: { from: 'x' } as never });
    expect(m.rerouted).toEqual(rerouted);
    const user: Message = { ...reply(), role: 'user' };
    applyRunEvent(user, { kind: 'rerouted', rerouted });
    expect(user.rerouted).toBeUndefined();
    // A remote run's job keeps the latest.
    const events: RunEvent[] = [];
    retainRunEvent(events, { kind: 'rerouted', rerouted: { ...rerouted, to: 'first' } });
    retainRunEvent(events, { kind: 'rerouted', rerouted });
    expect(events).toEqual([{ kind: 'rerouted', rerouted }]);
  });

  it('survives save, export and copies that lost it, and is never replayed', () => {
    const m = reply({ rerouted });
    const conversation = chat([
      { ...reply(), role: 'user', blocks: [{ type: 'markdown', text: 'Go' }] },
      m,
    ]);
    const workspace = initialWorkspace();
    workspace.conversations = [conversation];
    const restored = restoreWorkspace(JSON.parse(JSON.stringify(workspace)));
    expect(restored.conversations[0].messages[1].rerouted).toEqual(rerouted);
    expect(JSON.stringify(historyFor(conversation))).not.toContain('terra');
    const local = sharedWorkspace(workspace);
    // A relay or app from before the record stores the reply without it.
    const stripped = structuredClone(local);
    delete stripped.conversations[0].messages[1].rerouted;
    expect(mergeShared(local, local, stripped).conversations[0].messages[1].rerouted).toEqual(
      rerouted,
    );
    // Two copies of the same run, one still running without it, keep it.
    const running = structuredClone(stripped);
    running.conversations[0].messages[1].status = 'running';
    for (const [left, right] of [
      [local, running],
      [running, local],
    ])
      expect(mergeShared(left, left, right).conversations[0].messages[1].rerouted).toEqual(
        rerouted,
      );
    // The relay puts it back where an upload from before it left it out.
    const { rerouted: _, ...without } = m;
    expect(restoreMessage(without as Message, m).rerouted).toEqual(rerouted);
  });
});
