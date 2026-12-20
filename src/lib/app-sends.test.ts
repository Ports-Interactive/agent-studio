import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { createWithheld, sendAnswerSchema, workflowRoles } from './app-sends';
import { changeSince } from './chat-changes';
import { defaultClaudeInstructions } from './claude-instructions';
import type { Conversation, Message } from './domain';

const message = (id: string, role: Message['role'] = 'user'): Message => ({
  id,
  role,
  blocks: [{ type: 'markdown', text: id }],
  status: 'complete',
  createdAt: '2026-12-20T12:00:00.000Z',
});
const chat = (id: string, messages: Message[]) => ({ id, title: id, messages }) as Conversation;

describe('Messages the app is asked to add', () => {
  it('stay out of the window’s changes of their chat until the app answers', () => {
    const withheld = createWithheld();
    const before = chat('a', [message('1'), message('2', 'assistant')]);
    expect(withheld.without(before)).toBe(before);
    withheld.hold('a', ['3', '4']);
    // A chat that does not show them yet, and any other chat, is sent as it is.
    expect(withheld.without(before)).toBe(before);
    const other = chat('b', [message('3')]);
    expect(withheld.without(other)).toBe(other);
    const shown = chat('a', [...before.messages, message('3'), message('4', 'assistant')]);
    const sent = withheld.without(shown);
    expect(sent.messages.map((m) => m.id)).toEqual(['1', '2']);
    expect(shown.messages).toHaveLength(4);
    expect(sent.title).toBe('a');
    withheld.release('a');
    expect(withheld.without(shown)).toBe(shown);
  });
  it('change nothing in a chat that holds nothing else new, and go with the first change after', () => {
    const withheld = createWithheld();
    const saved = chat('a', [message('1')]);
    const shown = chat('a', [...saved.messages, message('2')]);
    withheld.hold('a', ['2']);
    expect(changeSince(withheld.without(shown), saved, [])).toBeUndefined();
    const renamed = { ...shown, title: 'Renamed' };
    const change = changeSince(withheld.without(renamed), saved, []);
    expect(change).toEqual({ id: 'a', head: { ...renamed, messages: [] } });
    withheld.release('a');
    expect(changeSince(withheld.without(shown), saved, [])).toEqual({
      id: 'a',
      messages: ['1', '2'],
      put: [shown.messages[1]],
    });
  });
});

describe('The app’s answer', () => {
  it('carries the reply it started, or says another runs', () => {
    const reply = { ...message('r', 'assistant'), status: 'running' as const, runId: 'run' };
    const id = 'c1000000-0000-4000-8000-000000000001';
    expect(sendAnswerSchema.parse({ kind: 'sent', reply: { ...reply, id, runId: id } }).kind).toBe(
      'sent',
    );
    expect(sendAnswerSchema.parse({ kind: 'busy' })).toEqual({ kind: 'busy' });
    expect(sendAnswerSchema.safeParse({ kind: 'sent' }).success).toBe(false);
  });
});

describe('The workflows’ chats the app hears', () => {
  it('names the assistants, and each orchestrator while its session goes on', () => {
    const roles = workflowRoles(
      new Set(['z', 'a']),
      [
        { kind: 'definition', chat: 'a' },
        { kind: 'definition' },
        // One a run started for its own use has no assistant of yours.
        { kind: 'definition', chat: 'part', parent: 'run' },
        { kind: 'run', chat: 'z' },
      ] as Parameters<typeof workflowRoles>[1],
      [
        {
          id: 'mission',
          sessions: [
            { conversationId: 'earlier', endedAt: '2026-12-20T12:00:00.000Z' },
            { conversationId: 'z' },
          ],
        },
      ],
    );
    expect(roles).toEqual({ chats: ['a', 'z'], missions: { z: 'mission' }, assistants: ['a'] });
  });
});

it('the app appends the same instructions to Claude chats by default', () => {
  // src-tauri/core/src/sends/request.rs makes the request of a reply the app starts.
  const rust = readFileSync('src-tauri/core/src/sends/claude-instructions.txt', 'utf8');
  expect(rust).toBe(defaultClaudeInstructions);
});
