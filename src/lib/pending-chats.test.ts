import { expect, it, vi } from 'vitest';
import { applyAppBadge, pendingChatCount } from './notifications';
import type { Conversation, Message } from './domain';
import { listedPendingCount } from './comparisons';

function chat(status?: Message['status'], archived = false) {
  return {
    archived,
    messages: status ? [{ role: 'assistant', status, runId: 'run' }] : [],
  } as Pick<Conversation, 'archived' | 'messages'>;
}
it('counts all idle Active chats, including stopped and failed chats, independently of reading', () => {
  const chats = [
    chat('complete'),
    chat('error'),
    chat('cancelled'),
    chat(),
    chat('running'),
    chat('complete', true),
    chat('running', true),
  ];
  expect(pendingChatCount(chats)).toBe(4);
  chats[0].messages[0].status = 'running';
  expect(pendingChatCount(chats)).toBe(3);
  chats[1].archived = true;
  expect(pendingChatCount(chats)).toBe(2);
  chats.splice(2, 1);
  expect(pendingChatCount(chats)).toBe(1);
  expect(pendingChatCount([])).toBe(0);
});
it('counts a running reply that waits for an answer to a question or an MCP form', () => {
  const asking = chat('running');
  const question = { status: 'pending' } as NonNullable<Message['questions']>[number];
  asking.messages[0].questions = [question];
  const form = chat('running');
  form.messages[0].elicitations = [
    { status: 'pending' } as NonNullable<Message['elicitations']>[number],
  ];
  const chats = [asking, form, chat('running'), chat('running', true)];
  chats[3].messages[0].questions = [question];
  expect(pendingChatCount(chats)).toBe(2);
  // An answer sends the reply back to work.
  asking.messages[0].questions = [{ ...question, status: 'answered' }];
  form.messages[0].elicitations![0].status = 'accepted';
  expect(pendingChatCount(chats)).toBe(0);
  // A relay job that reports a waiting question is newer than the chat's checkpoint either way.
  expect(pendingChatCount(chats, new Map([['run', 'waiting']]))).toBe(3);
  asking.messages[0].questions = [question];
  expect(pendingChatCount([asking], new Map([['run', 'running']]))).toBe(0);
});
it('uses a matching relay run result before its final checkpoint, never an unrelated job', () => {
  const chats = [chat('running'), chat('complete', true)];
  expect(pendingChatCount(chats, new Map([['other-run', 'complete']]))).toBe(0);
  expect(pendingChatCount(chats, new Map([['run', 'queued']]))).toBe(0);
  expect(pendingChatCount(chats, new Map([['run', 'complete']]))).toBe(1);
  expect(pendingChatCount(chats, new Map([['run', 'error']]))).toBe(1);
});
it('sets exact web counts, clears zero, and tolerates unsupported browser APIs', async () => {
  const target = {
    setAppBadge: vi.fn(async (_count: number) => {}),
    clearAppBadge: vi.fn(async () => {}),
  };
  await applyAppBadge(target, 12);
  await applyAppBadge(target, 0);
  await applyAppBadge(target, -1);
  await applyAppBadge(target, NaN);
  await applyAppBadge(target, 1.5);
  expect(target.setAppBadge).toHaveBeenCalledExactlyOnceWith(12);
  expect(target.clearAppBadge).toHaveBeenCalledTimes(1);
  await expect(applyAppBadge({}, 3)).resolves.toBeUndefined();
});
it('counts what the chat lists show: never a workflow chat, and a comparison once', () => {
  // Requested 2026-12-01, after the app's icon counted every chat a workflow had started.
  const listed = (id: string, status?: Message['status']) => ({ id, ...chat(status) });
  const chats = [
    listed('mine', 'complete'),
    listed('art', 'complete'),
    listed('first', 'complete'),
    listed('second', 'complete'),
  ];
  const comparison = {
    id: '66666666-6666-4666-8666-666666666666',
    createdAt: '2026-12-01T12:00:00.000Z',
    isolation: 'standalone' as const,
    runs: [{ conversationId: 'first' }, { conversationId: 'second' }],
    at: '2026-12-01T12:00:00.000Z',
  };
  expect(listedPendingCount(chats, [], new Set())).toBe(4);
  expect(listedPendingCount(chats, [comparison], new Set(['art']))).toBe(2);
  // A comparison waits while a run of it works.
  chats[3].messages[0].status = 'running';
  expect(listedPendingCount(chats, [comparison], new Set(['art']))).toBe(1);
  expect(listedPendingCount(chats, undefined, new Set(['art', 'mine']))).toBe(1);
});
