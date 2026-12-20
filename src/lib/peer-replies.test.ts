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
import {
  peerHistory,
  peerMessage,
  peerReplyMessages,
  peerReplySchema,
  reportHistory,
  reportMessage,
} from './peer-replies';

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
    const rust = readFileSync('src-tauri/core/src/providers/sessions.rs', 'utf8');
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

describe('reports of background work that began a turn', () => {
  // 2026-12-16: a chat's agent fixed a review, pushed it and ended its watch in turns its CLI began
  // by itself, which nobody saw ("Show them as replies").
  const report = {
    kind: 'command' as const,
    text: 'Background command "Follow PR 5960\'s CI checks" completed (exit code 0)',
    at: Date.parse('2026-12-14T13:42:04.000Z'),
  };

  it('read in a run request as the computer records what the session received', () => {
    const rust = readFileSync('src-tauri/core/src/providers/sessions.rs', 'utf8');
    const constant = rust.match(/pub\(crate\) const REPORT_MESSAGE: &str = "([^"]*)";/)?.[1];
    expect(constant?.replaceAll('\\n', '\n')).toBe(reportMessage);
    expect(reportHistory('Done')).toBe(`${reportMessage}{"text":"Done"}`);
  });

  it('join the chat as a line above the reply, which runs with the last reply’s settings', () => {
    const conversation = chat([user('Watch the PR'), answer('Watching.', 'claude-opus-5-5')]);
    const runId = crypto.randomUUID();
    const { message, reply } = peerReplyMessages(conversation, { runId, report });
    expect(message).toMatchObject({
      role: 'user',
      fromWork: { kind: 'command' },
      blocks: [{ type: 'markdown', text: report.text }],
      status: 'complete',
      createdAt: '2026-12-14T13:42:04.000Z',
    });
    expect(message.fromChat).toBeUndefined();
    expect(reply).toMatchObject({ role: 'assistant', runId, status: 'running', blocks: [] });
    expect(reply.settings).toEqual(conversation.messages[1].settings);
    conversation.messages.push(message, reply);
    expect(conversationSchema.parse(conversation).messages[2].fromWork).toEqual({
      kind: 'command',
    });
    reply.status = 'complete';
    reply.blocks = [{ type: 'markdown', text: 'PR #5960 is ready for you to merge.' }];
    expect(historyFor(conversation).slice(2)).toEqual([
      { role: 'user', text: reportHistory(report.text) },
      { role: 'assistant', text: 'PR #5960 is ready for you to merge.' },
    ]);
  });

  it('take the ids the app gave them as it added them to the chat itself', () => {
    // src-tauri/core/src/reply_record.rs adds the same two, so the chat holds them once.
    const conversation = chat([user('Watch the PR'), answer('Watching.', 'claude-opus-5-5')]);
    const [messageId, replyId] = [crypto.randomUUID(), crypto.randomUUID()];
    const taken = peerReplySchema.parse({
      runId: crypto.randomUUID(),
      conversationId: conversation.id,
      report: { ...report, messageId, replyId },
    });
    const { message, reply } = peerReplyMessages(conversation, taken);
    expect([message.id, reply.id]).toEqual([messageId, replyId]);
  });

  it('keep a kind a later release names as background work', () => {
    const conversation = chat([user('Hello')]);
    const { message } = peerReplyMessages(conversation, {
      runId: crypto.randomUUID(),
      report: { ...report, kind: 'monitor' },
    });
    const later = { ...message, fromWork: { kind: 'schedule' } };
    expect(
      conversationSchema.parse({ ...conversation, messages: [later] }).messages[0].fromWork,
    ).toEqual({ kind: 'work' });
    // What the computer reports names a peer's message or a report, never both.
    const reply = { runId: crypto.randomUUID(), conversationId: crypto.randomUUID() };
    expect(peerReplySchema.safeParse({ ...reply, report }).success).toBe(true);
    expect(
      peerReplySchema.safeParse({ ...reply, report, peer: { name: 'B', text: 'Hi', at: 1 } })
        .success,
    ).toBe(false);
  });
});
