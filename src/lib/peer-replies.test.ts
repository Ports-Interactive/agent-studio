import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import {
  conversationSchema,
  historyFor,
  initialWorkspace,
  settingsFor,
  type Conversation,
  type Message,
} from './domain';
import { peerHistory, peerMessage, peerReplyMessages, peerReplySchema } from './peer-replies';

const settings = settingsFor(initialWorkspace().preferences);

function chat(messages: Message[]): Conversation {
  return {
    id: crypto.randomUUID(),
    settings: { ...settings, model: 'opus', reasoning: 'max' },
    title: 'Inventory UI',
    createdAt: '2026-12-07T10:00:00.000Z',
    updatedAt: '2026-12-07T10:00:00.000Z',
    messages,
  };
}

const user = (text: string): Message => ({
  id: crypto.randomUUID(),
  role: 'user',
  blocks: [{ type: 'markdown', text }],
  status: 'complete',
  createdAt: '2026-12-07T10:00:00.000Z',
});

const answer = (text: string, model: string): Message => ({
  id: crypto.randomUUID(),
  role: 'assistant',
  settings: { ...settings, model, reasoning: 'high' },
  modelName: 'Opus 5.5',
  executionLabel: 'Desktop · Work',
  runId: crypto.randomUUID(),
  blocks: [{ type: 'markdown', text }],
  status: 'complete',
  createdAt: '2026-12-07T10:01:00.000Z',
});

describe('messages another chat sent', () => {
  it('reads in a run request as the computer records what the session received', () => {
    // The computer's binding knows such a message by how it begins (sessions.rs).
    const rust = readFileSync('src-tauri/src/providers/sessions.rs', 'utf8');
    const constant = rust.match(/pub\(crate\) const PEER_MESSAGE: &str = "([^"]*)";/)?.[1];
    expect(constant?.replaceAll('\\n', '\n')).toBe(peerMessage);
    expect(peerHistory({ name: 'Builder' }, 'Done')).toBe(
      `${peerMessage}{"from":"Builder","text":"Done"}`,
    );
    // A session that named itself nothing has no sender to name.
    expect(peerHistory({ name: '' }, 'Done')).toBe(`${peerMessage}{"text":"Done"}`);
  });

  it('joins the chat with the reply that answers it, run with the last reply’s settings', () => {
    const conversation = chat([user('Build the inventory'), answer('Built.', 'claude-opus-5-5')]);
    const sender = crypto.randomUUID();
    const runId = crypto.randomUUID();
    const at = Date.parse('2026-12-07T10:05:00.000Z');
    const { message, reply } = peerReplyMessages(conversation, {
      runId,
      peer: { chatId: sender, name: 'Fix the build', text: 'Your build passed.', at },
    });
    expect(message).toMatchObject({
      role: 'user',
      fromChat: { chatId: sender, name: 'Fix the build' },
      blocks: [{ type: 'markdown', text: 'Your build passed.' }],
      status: 'complete',
      createdAt: '2026-12-07T10:05:00.000Z',
    });
    // The process the last reply parked runs it, with that reply's model, not the next one's.
    expect(reply).toMatchObject({
      role: 'assistant',
      runId,
      status: 'running',
      blocks: [],
      modelName: 'Opus 5.5',
      executionLabel: 'Desktop · Work',
      createdAt: message.createdAt,
    });
    expect(reply.settings).toEqual(conversation.messages[1].settings);
    expect(reply.settings).not.toBe(conversation.messages[1].settings);
    // Both are saved as the chat's own.
    conversation.messages.push(message, reply);
    expect(conversationSchema.parse(conversation).messages[2].fromChat).toEqual({
      chatId: sender,
      name: 'Fix the build',
    });
    // Its history names the message as another chat's, never as the user's.
    reply.status = 'complete';
    reply.blocks = [{ type: 'markdown', text: 'Thanks, noted.' }];
    expect(historyFor(conversation).slice(2)).toEqual([
      { role: 'user', text: `${peerMessage}{"from":"Fix the build","text":"Your build passed."}` },
      { role: 'assistant', text: 'Thanks, noted.' },
    ]);
  });

  it('keeps a sender that is no chat here by its name alone', () => {
    const conversation = chat([user('Hello')]);
    const { message, reply } = peerReplyMessages(conversation, {
      runId: crypto.randomUUID(),
      peer: { chatId: 'session-7', name: 'terminal', text: 'Hi', at: 0 },
    });
    expect(message.fromChat).toEqual({ name: 'terminal' });
    // A chat without a reply yet runs it with its own settings.
    expect(reply.settings).toEqual(conversation.settings);
    expect(reply.modelName).toBe('');
    expect(conversationSchema.safeParse({ ...conversation, messages: [message] }).success).toBe(
      true,
    );
  });

  it('takes what the computer reports only when it names a run and a chat', () => {
    const peer = { name: 'Builder', text: 'Done', at: 1 };
    const runId = crypto.randomUUID();
    const conversationId = crypto.randomUUID();
    expect(peerReplySchema.safeParse({ runId, conversationId, peer }).success).toBe(true);
    expect(peerReplySchema.safeParse({ runId: 'run', conversationId, peer }).success).toBe(false);
    expect(peerReplySchema.safeParse({ runId, conversationId }).success).toBe(false);
  });
});
