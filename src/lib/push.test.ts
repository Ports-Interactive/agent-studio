import { afterEach, expect, it, vi } from 'vitest';
import { createECDH, randomBytes } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import webpush from 'web-push';
import { jobAwaitsAnswer, pushService, validPushEndpoint } from '../../relay/push';
import { createRelay } from '../../relay/server';
import { emptyShared, type RelayJob } from './sync';
import type { Message } from './domain';
import { MonitorReports, monitorSilence } from './monitored-chats';
import { notificationConversation, requestsAttention } from './notifications';

const cleanup: (() => Promise<void> | void)[] = [];
afterEach(async () => {
  for (const close of cleanup.splice(0)) await close();
});
function subscription() {
  const key = createECDH('prime256v1');
  key.generateKeys();
  return {
    endpoint: `https://fcm.googleapis.com/fcm/send/${crypto.randomUUID()}`,
    keys: {
      p256dh: key.getPublicKey().toString('base64url'),
      auth: randomBytes(16).toString('base64url'),
    },
  };
}
function fixture() {
  const directory = mkdtempSync(join(tmpdir(), 'studio-push-'));
  cleanup.push(() => rmSync(directory, { recursive: true, force: true }));
  let time = Date.now();
  const send = vi.fn(
    async (
      _subscription: webpush.PushSubscription,
      _payload: string,
      _options: webpush.RequestOptions,
    ) => {},
  );
  let pending = 0;
  const active = new Set(['session']);
  const titles = new Map<string, string>();
  const gone = new Set<string>();
  const passed = new Set<string>();
  const quiet = new Set<string>();
  const args = {
    directory,
    token: 'synthetic-notification-pairing-key',
    now: () => time,
    sessionActive: (id: string) => active.has(id),
    send,
    pendingCount: () => pending,
    conversationTitle: (id: string) => titles.get(id),
    conversationExists: (id: string) => !gone.has(id),
    passed: (id: string) => passed.has(id),
    quiet: (id: string) => quiet.has(id),
  };
  let monitors = new MonitorReports(time);
  let service = pushService({ ...args, monitors });
  const device = subscription();
  service.subscribe('session', crypto.randomUUID(), device, 'https://studio.example.com');
  return {
    get service() {
      return service;
    },
    send,
    active,
    titles,
    gone,
    passed,
    quiet,
    device,
    directory,
    restart: (token = args.token) => {
      monitors = new MonitorReports(time);
      return (service = pushService({ ...args, token, monitors }));
    },
    // A computer's heartbeat, which names the chats its Monitors keep at work, from the start of
    // its app the test is in.
    start: crypto.randomUUID() as string,
    async heartbeat(computer: string, ...chats: string[]) {
      monitors.hear(computer, chats, time, this.start);
      service.monitorsHeard(computer);
      await service.drain();
    },
    advance: (ms: number) => (time += ms),
    time: () => new Date(time).toISOString(),
    // The relay coming back for an alert once its hold for a computer has passed.
    settle: async () => {
      time += 20_001;
      await service.drain();
    },
    pending: (count: number) => (pending = count),
  };
}
it('sends the exact current pending count and refreshes it on retries instead of incrementing alerts', async () => {
  const f = fixture();
  f.pending(7);
  f.send.mockRejectedValueOnce({ statusCode: 503 });
  f.service.changed(emptyShared(), workspace('complete'));
  await f.settle();
  await vi.waitFor(() => expect(f.service.status('session').deliveryFailed).toBe(true));
  expect(JSON.parse(f.send.mock.calls[0][1]).pendingCount).toBe(7);
  f.pending(0);
  f.restart();
  f.advance(10_001);
  await f.service.drain();
  expect(JSON.parse(f.send.mock.calls[1][1]).pendingCount).toBe(0);
});
it('suppresses viewed chat events across devices without replay, while other chats and tests still notify', async () => {
  const f = fixture();
  const done = workspace('complete');
  const id = done.conversations[0].id;
  f.service.view('desktop:tab', 1, id);
  f.service.changed(emptyShared(), done);
  await f.service.drain();
  expect(f.send).not.toHaveBeenCalled();
  f.service.view('desktop:tab', 2, null);
  f.service.changed(emptyShared(), done);
  await f.service.drain();
  expect(f.send).not.toHaveBeenCalled();
  f.service.view('desktop:tab', 3, id);
  f.service.changed(emptyShared(), workspace('error'));
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(1));
  f.service.test('session');
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(2));
  expect(JSON.parse(f.send.mock.calls[1][1]).kind).toBe('test');
  expect(readFileSync(join(f.directory, 'web-push.json'), 'utf8')).not.toContain('desktop:tab');
});
it('tells of nothing while a computer holds alerts back, nor later of what came meanwhile', async () => {
  const f = fixture();
  const waiting = workspace('complete');
  f.service.changed(emptyShared(), waiting);
  f.service.tell(false);
  expect(f.service.tells()).toBe(false);
  const muted = workspace('error');
  f.service.changed(emptyShared(), muted);
  await f.settle();
  f.service.test('session');
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(1));
  expect(JSON.parse(f.send.mock.calls[0][1]).kind).toBe('test');
  // The relay started again still holds them back.
  f.restart();
  expect(f.service.status('session')).toMatchObject({ enabled: true, muted: true });
  f.service.tell(true);
  f.service.changed(emptyShared(), waiting);
  f.service.changed(emptyShared(), muted);
  await f.settle();
  expect(f.send).toHaveBeenCalledTimes(1);
  f.service.changed(emptyShared(), workspace('error'));
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(2));
});
it('holds a chat alert for a computer to open it, while tests and prompt delivery are immediate', async () => {
  const f = fixture();
  const done = workspace('complete');
  const id = done.conversations[0].id;
  f.service.changed(emptyShared(), done);
  f.advance(19_000);
  await f.service.drain();
  // The phone stays quiet while the reply can still be read where it was started.
  expect(f.send).not.toHaveBeenCalled();
  f.service.test('session');
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(1));
  expect(JSON.parse(f.send.mock.calls[0][1]).kind).toBe('test');
  // Push services hold a normal alert back for a dozing phone; a reply must not wait.
  expect(f.send.mock.calls[0][2]).toMatchObject({ urgency: 'high' });
  // Opening the chat on a computer during the hold drops it, even after moving on.
  f.service.view('desktop', 1, id, 'session');
  f.advance(500);
  f.service.view('desktop', 2, null, 'session');
  f.advance(20_000);
  await f.service.drain();
  expect(f.send).toHaveBeenCalledTimes(1);
  // A chat nobody opened still reaches the phone once its hold has passed.
  f.service.changed(emptyShared(), workspace('error'));
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(2));
  expect(JSON.parse(f.send.mock.calls[1][1])).toMatchObject({ kind: 'error' });
});
it('uses ordered per-tab leases, expires crashed clients, and ignores signed-out viewers', async () => {
  const f = fixture();
  const done = workspace('complete');
  const id = done.conversations[0].id;
  f.service.view('tab-a', 2, null, 'session');
  f.service.view('tab-a', 1, id, 'session'); // An older focus request arrives after blur.
  f.service.changed(emptyShared(), done);
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(1));
  const next = workspace('cancelled');
  f.service.view('tab-a', 3, next.conversations[0].id, 'session');
  f.service.view('tab-b', 1, null, 'session'); // Another tab cannot erase it.
  f.service.changed(emptyShared(), next);
  await f.service.drain();
  expect(f.send).toHaveBeenCalledTimes(1);
  const expired = workspace('complete');
  f.service.view('tab-a', 4, expired.conversations[0].id, 'session');
  f.advance(15_000);
  f.service.changed(emptyShared(), expired);
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(2));
  const signedOut = workspace('complete');
  f.active.add('viewer');
  f.service.view('signed-out', 1, signedOut.conversations[0].id, 'viewer');
  f.active.delete('viewer');
  f.service.changed(emptyShared(), signedOut);
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(3));
});
it('drops queued retries when their chat is viewed and deduplicates job/checkpoint paths', async () => {
  const f = fixture();
  const done = workspace('complete');
  const conversationId = done.conversations[0].id;
  const runId = done.conversations[0].messages[0].runId!;
  f.send.mockRejectedValueOnce({ statusCode: 503 });
  f.service.changed(emptyShared(), done);
  await f.settle();
  await vi.waitFor(() => expect(f.service.status('session').deliveryFailed).toBe(true));
  f.service.view('desktop', 1, conversationId);
  f.advance(10_001);
  await f.service.drain();
  f.service.view('desktop', 2, null);
  f.advance(30_000);
  await f.service.drain();
  expect(f.send).toHaveBeenCalledTimes(1);
  const questionRun = crypto.randomUUID();
  f.service.view('desktop', 3, conversationId);
  f.service.jobUpdated({
    id: questionRun,
    source: crypto.randomUUID(),
    target: crypto.randomUUID(),
    method: 'run',
    status: 'complete',
    cancel: false,
    events: [],
    args: { request: { runId: questionRun, conversationId } },
  });
  f.service.view('desktop', 4, null);
  done.conversations[0].messages[0].runId = questionRun;
  f.service.changed(emptyShared(), done);
  await f.service.drain();
  expect(f.send).toHaveBeenCalledTimes(1);
  expect(runId).not.toBe(questionRun);
});
function workspace(status: Message['status'] = 'running') {
  const value = emptyShared();
  value.conversations.push({
    id: crypto.randomUUID(),
    title: 'Release checklist',
    createdAt: new Date().toISOString(),
    updatedAt: new Date().toISOString(),
    settings: { provider: 'claude', model: '', reasoning: '', instructions: '' },
    messages: [
      {
        id: crypto.randomUUID(),
        runId: crypto.randomUUID(),
        role: 'assistant',
        status,
        createdAt: new Date().toISOString(),
        blocks: [{ type: 'markdown', text: 'Ready to ship **today**?' }],
      },
    ],
  });
  return value;
}
function runJob(
  conversationId: string,
  status: RelayJob['status'],
  events: unknown[],
  error?: string,
): RelayJob {
  const id = crypto.randomUUID();
  return {
    id,
    source: crypto.randomUUID(),
    target: crypto.randomUUID(),
    method: 'run',
    status,
    cancel: false,
    events,
    ...(error ? { error } : {}),
    args: { request: { runId: id, conversationId } },
  };
}
it('counts a remote reply as pending while its job reports a question waiting for an answer', () => {
  const id = crypto.randomUUID();
  const pending = {
    kind: 'question',
    question: {
      id,
      revision: 1,
      status: 'pending',
      questions: [{ id: 'q1', header: '', question: 'Which?', multiSelect: false, options: [] }],
    },
  };
  const answered = {
    kind: 'question',
    question: {
      ...pending.question,
      revision: 2,
      status: 'answered',
      response: { requestId: id, answers: [{ id: 'q1', values: ['This'] }], skipped: false },
    },
  };
  const chat = crypto.randomUUID();
  expect(jobAwaitsAnswer(runJob(chat, 'running', [pending]))).toBe(true);
  expect(jobAwaitsAnswer(runJob(chat, 'running', [answered]))).toBe(false);
  expect(jobAwaitsAnswer(runJob(chat, 'running', []))).toBe(false);
  expect(jobAwaitsAnswer(runJob(chat, 'complete', [pending]))).toBe(false);
  expect(jobAwaitsAnswer({ ...runJob(chat, 'running', [pending]), method: 'usage' })).toBe(false);
  // A malformed or another run's request waits for nothing.
  expect(jobAwaitsAnswer(runJob(chat, 'running', [{ kind: 'question', question: {} }]))).toBe(
    false,
  );
});
it('notifies once for a finished local reply, never replays history, and persists identity/dedup across restart', async () => {
  const f = fixture();
  const running = workspace(),
    done = structuredClone(running);
  done.conversations[0].messages[0].status = 'complete';
  f.service.changed(emptyShared(), running);
  expect(f.send).not.toHaveBeenCalled();
  f.service.changed(running, done);
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(1));
  // The alert names its chat and starts with the reply, as plain text.
  expect(JSON.parse(f.send.mock.calls[0][1])).toMatchObject({
    kind: 'complete',
    conversationId: done.conversations[0].id,
    title: 'Release checklist',
    body: 'Ready to ship today?',
  });
  const before = f.service.status('session').publicKey;
  f.restart();
  expect(f.service.status('session').publicKey).toBe(before);
  f.service.changed(running, done);
  f.service.changed(done, done);
  const history = workspace('complete');
  history.conversations[0].messages[0].createdAt = new Date(Date.now() - 60 * 60_000).toISOString();
  f.service.changed(emptyShared(), history);
  await f.service.drain();
  expect(f.send).toHaveBeenCalledTimes(1);
  // Only undelivered alerts keep their text, in the retry queue.
  const data = readFileSync(join(f.directory, 'web-push.json'), 'utf8');
  expect(data).not.toContain('Ready to ship');
  expect(data).not.toContain('synthetic-notification-pairing-key');
});
it('goes by what a request says it is for where its chat has yet to come', async () => {
  const f = fixture();
  const own = workspace('complete').conversations[0].id;
  const text = [{ kind: 'text', text: 'Yes, twice.' }];
  // The relay's copy of the chat ends in a reply to its user, and knows nothing of this one.
  const quiet = runJob(own, 'complete', text);
  (quiet.args.request as Record<string, unknown>).worksFor = crypto.randomUUID();
  f.service.jobUpdated(quiet);
  await f.settle();
  expect(f.send).not.toHaveBeenCalled();
  // Nor once the chat's Monitors ended, which kept it at work beside that.
  const computer = crypto.randomUUID();
  await f.heartbeat(computer, own);
  const beside = runJob(own, 'complete', text);
  (beside.args.request as Record<string, unknown>).worksFor = crypto.randomUUID();
  f.service.jobUpdated(beside);
  await f.heartbeat(computer);
  await f.settle();
  expect(f.send).not.toHaveBeenCalled();
  f.service.jobUpdated(runJob(own, 'complete', text));
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(1));
});
it('describes remote jobs from their events when they end before the final checkpoint', async () => {
  const f = fixture();
  const conversationId = crypto.randomUUID();
  f.titles.set(conversationId, 'Phone chat');
  const sent = () => JSON.parse(f.send.mock.calls.at(-1)![1]);
  f.service.jobUpdated(
    runJob(conversationId, 'complete', [
      { kind: 'progress', id: 'p1', revision: 1, text: 'Looking at the relay.' },
      { kind: 'text', text: '## Done\nThe **phone** alert names its chat.' },
    ]),
  );
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(1));
  expect(sent()).toMatchObject({
    kind: 'complete',
    conversationId,
    title: 'Phone chat',
    body: 'Done: The phone alert names its chat.',
  });
  f.service.jobUpdated(
    runJob(conversationId, 'cancelled', [
      { kind: 'progress', id: 'p1', revision: 2, text: 'Editing `push.ts`' },
      { kind: 'text', text: 42 },
    ]),
  );
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(2));
  expect(sent()).toMatchObject({ kind: 'cancelled', body: 'Stopped: Editing push.ts' });
  // Expired jobs fail with the relay's own error; a chat without a known title keeps a generic one.
  f.service.jobUpdated(
    runJob(crypto.randomUUID(), 'error', [], 'Error: The execution environment disconnected.'),
  );
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(3));
  expect(sent()).toMatchObject({
    title: 'Your agent needs attention',
    body: 'Failed: The execution environment disconnected.',
  });
  const question = {
    id: crypto.randomUUID(),
    revision: 1,
    status: 'pending',
    questions: [
      { id: 'q', header: 'Branch', question: 'Which branch?', options: [], multiSelect: false },
    ],
  };
  f.service.jobUpdated(runJob(conversationId, 'running', [{ kind: 'question', question }]));
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(4));
  expect(sent()).toMatchObject({
    kind: 'attention',
    title: 'Phone chat',
    body: 'Question: Which branch?',
  });
});
it('tells a phone what the agent says while its reply goes on, once, whichever path says it', async () => {
  const f = fixture();
  const running = workspace();
  const [conversation] = running.conversations;
  const [message] = conversation.messages;
  const told = (text: string, sent = new Date(f.advance(0)).toISOString()) => {
    const next = structuredClone(running);
    const reply = next.conversations[0].messages[0];
    reply.blocks = [{ type: 'activity', text, progress: { id: 'call_1', revision: 1 } }];
    reply.interim = [{ id: 'call_1', at: sent }];
    return next;
  };
  f.titles.set(conversation.id, conversation.title);
  f.service.changed(emptyShared(), running);
  const next = told('**Deployed.** I keep watching it.');
  f.service.changed(running, next);
  // The job of a reply another device asked for reports the same message.
  const job = {
    ...runJob(conversation.id, 'running', [
      {
        kind: 'progress',
        id: 'call_1',
        revision: 1,
        text: '**Deployed.** I keep watching it.',
        interim: next.conversations[0].messages[0].interim![0].at,
      },
    ]),
    id: message.runId!,
  };
  job.args = { request: { runId: job.id, conversationId: conversation.id } };
  f.service.jobUpdated(job);
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(1));
  expect(JSON.parse(f.send.mock.calls[0][1])).toMatchObject({
    kind: 'complete',
    conversationId: conversation.id,
    title: 'Release checklist',
    body: 'Deployed. I keep watching it.',
  });
  f.service.changed(next, next);
  f.service.jobUpdated(job);
  await f.settle();
  // One sent long before this update, as after a relay restart, is history; a workflow's chat tells
  // its workflow alone.
  const late = told('Hours ago.', new Date(f.advance(0) - 3_600_000).toISOString());
  late.conversations[0].messages[0].interim![0].id = 'call_2';
  f.service.changed(next, late);
  f.quiet.add(conversation.id);
  const quiet = told('Quiet.');
  quiet.conversations[0].messages[0].interim![0].id = 'call_3';
  f.service.changed(next, quiet);
  await f.settle();
  expect(f.send).toHaveBeenCalledTimes(1);
});
it('recognizes only explicit parent question tools and deduplicates job and workspace notifications', async () => {
  const f = fixture(),
    running = workspace();
  const question = structuredClone(running);
  const message = question.conversations[0].messages[0];
  message.blocks.push({
    type: 'activity',
    text: 'AskUserQuestion',
    tool: {
      id: 'question-1',
      revision: 1,
      category: 'tool',
      name: 'AskUserQuestion',
      status: 'running',
      facts: [],
      sources: [],
      agents: [],
    },
  });
  expect(requestsAttention(running.conversations[0].messages[0])).toBe(false);
  f.service.changed(running, question);
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(1));
  f.service.jobUpdated({
    id: message.runId!,
    source: crypto.randomUUID(),
    target: crypto.randomUUID(),
    method: 'run',
    status: 'running',
    cancel: false,
    args: { request: { runId: message.runId, conversationId: question.conversations[0].id } },
    events: [
      { kind: 'tool', tool: message.blocks[1].type === 'activity' ? message.blocks[1].tool : null },
    ],
  });
  await f.service.drain();
  expect(f.send).toHaveBeenCalledTimes(1);
  const child = structuredClone(message);
  if (child.blocks[1].type === 'activity') child.blocks[1].tool!.parentId = 'child';
  expect(requestsAttention(child)).toBe(false);
  const done = structuredClone(question);
  done.conversations[0].messages[0].status = 'complete';
  f.service.changed(question, done);
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(2));
});
/** A reply waiting on the AskUserQuestion tool, whose question is not recorded yet. */
function asking(value = workspace()) {
  const asked = structuredClone(value);
  asked.conversations[0].messages[0].blocks.push({
    type: 'activity',
    text: 'AskUserQuestion',
    tool: {
      id: 'question-1',
      revision: 1,
      category: 'tool',
      name: 'AskUserQuestion',
      status: 'running',
      facts: [],
      sources: [],
      agents: [],
    },
  });
  return asked;
}
const branchQuestion = () => ({
  id: crypto.randomUUID(),
  revision: 1,
  status: 'pending' as const,
  questions: [
    { id: 'q', header: 'Branch', question: 'Which branch?', options: [], multiSelect: false },
  ],
});
it('gives a held question alert the question recorded after its tool, on either path', async () => {
  const f = fixture();
  const running = workspace();
  const tool = asking(running);
  f.service.changed(running, tool);
  f.advance(3_000);
  const asked = structuredClone(tool);
  asked.conversations[0].messages[0].questions = [branchQuestion()];
  f.service.changed(tool, asked);
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(1));
  expect(JSON.parse(f.send.mock.calls[0][1])).toMatchObject({
    kind: 'attention',
    body: 'Question: Which branch?',
  });
  // A job reports the tool, then the question, in later updates of the same run.
  const conversationId = crypto.randomUUID();
  const job = runJob(conversationId, 'running', [
    { kind: 'tool', tool: (tool.conversations[0].messages[0].blocks[1] as { tool: unknown }).tool },
  ]);
  f.service.jobUpdated(job);
  f.advance(2_000);
  f.service.jobUpdated({
    ...job,
    events: [...job.events, { kind: 'question', question: branchQuestion() }],
  });
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(2));
  expect(JSON.parse(f.send.mock.calls[1][1]).body).toBe('Question: Which branch?');
});
it('drops an alert held for a chat deleted meanwhile', async () => {
  const f = fixture();
  const done = workspace('complete');
  f.service.changed(emptyShared(), done);
  f.gone.add(done.conversations[0].id);
  await f.settle();
  expect(f.send).not.toHaveBeenCalled();
});
it('keeps a reading by an active session when a later reader of the chat is revoked', async () => {
  const f = fixture();
  const done = workspace('complete');
  const id = done.conversations[0].id;
  f.active.add('other');
  f.service.changed(emptyShared(), done);
  f.service.view('desktop', 1, id, 'session');
  f.service.view('desktop', 2, null, 'session');
  f.service.view('laptop', 1, id, 'other');
  f.service.view('laptop', 2, null, 'other');
  f.active.delete('other');
  await f.settle();
  expect(f.send).not.toHaveBeenCalled();
});
it('says that a chat was cut off once, and nothing where its user stopped it all themselves', async () => {
  const f = fixture();
  const cut = (by: string, more: { saved?: boolean; asked?: boolean } = {}) => {
    const own = workspace(more.saved ? 'complete' : 'cancelled');
    own.conversations[0].title = 'Move the store';
    own.conversations[0].messages[0].cutOff = { at: f.time(), by, ...more };
    return own;
  };
  for (const [by, says] of [
    ['computer', 'the computer restarted'],
    ['app', 'Agent Studio stopped'],
  ]) {
    const stopped = cut(by);
    f.service.changed(emptyShared(), stopped);
    f.service.changed(emptyShared(), stopped);
    await f.settle();
    expect(JSON.parse(f.send.mock.lastCall![1])).toMatchObject({
      kind: 'attention',
      conversationId: stopped.conversations[0].id,
      title: 'Move the store',
      body: `Cut off as ${says}`,
    });
  }
  expect(f.send).toHaveBeenCalledTimes(2);
  // Closing the app, and restarting the computer from it, are their own doing.
  f.service.changed(emptyShared(), cut('quit'));
  f.service.changed(emptyShared(), cut('computer', { saved: true }));
  f.service.changed(emptyShared(), cut('computer', { asked: true }));
  // What worked for another chat is that one's.
  const quiet = cut('computer');
  f.quiet.add(quiet.conversations[0].id);
  f.service.changed(emptyShared(), quiet);
  await f.settle();
  expect(f.send).toHaveBeenCalledTimes(2);
});
it('tells of a phone’s own reply as of any that a stop cut off, whichever word of it comes first', async () => {
  const f = fixture();
  const at = f.time();
  const ends = (cutOff: { at: string; by: string; saved?: boolean; asked?: boolean }) => {
    const own = workspace(cutOff.saved ? 'complete' : 'cancelled');
    const [{ id, messages }] = own.conversations;
    messages[0].cutOff = cutOff;
    const job = runJob(id, messages[0].status, []);
    messages[0].runId = job.id;
    return { own, job: { ...job, cutOff }, plain: job };
  };
  // Its user's own doing, with the chat first or the request's end.
  for (const cutOff of [
    { at, by: 'computer', saved: true },
    { at, by: 'computer', asked: true },
    { at, by: 'quit' },
  ]) {
    const first = ends(cutOff);
    f.service.jobUpdated(first.job);
    f.service.changed(emptyShared(), first.own);
    const second = ends(cutOff);
    f.service.changed(emptyShared(), second.own);
    f.service.jobUpdated(second.job);
    // An app that says nothing of it with the request is told by the chat, before the alert goes out.
    const third = ends(cutOff);
    f.service.jobUpdated(third.plain);
    f.service.changed(emptyShared(), third.own);
  }
  await f.settle();
  expect(f.send).not.toHaveBeenCalled();
  const stopped = ends({ at, by: 'computer' });
  f.service.jobUpdated(stopped.job);
  f.service.changed(emptyShared(), stopped.own);
  await f.settle();
  expect(f.send).toHaveBeenCalledTimes(1);
  expect(JSON.parse(f.send.mock.lastCall![1])).toMatchObject({
    kind: 'attention',
    body: 'Cut off as the computer restarted',
  });
});
it('says once that commands wait for PowerShell, each time it stops starting', async () => {
  const f = fixture();
  const [computer, one, two] = [crypto.randomUUID(), crypto.randomUUID(), crypto.randomUUID()];
  const since = Date.parse(f.time());
  // Every heartbeat says it.
  for (let beat = 0; beat < 3; beat++)
    f.service.commandsHang(computer, { since, chats: [one, two] });
  await f.settle();
  f.restart();
  f.service.commandsHang(computer, { since, chats: [one, two] });
  await f.settle();
  expect(f.send).toHaveBeenCalledTimes(1);
  expect(JSON.parse(f.send.mock.calls[0][1])).toMatchObject({
    kind: 'attention',
    conversationId: one,
    title: 'PowerShell does not start',
    body: 'Commands of 2 chats wait for it. Only a restart of the computer helps.',
  });
  // Another time it is news again, but not for whoever is in that chat at a computer.
  f.service.commandsHang(computer, { since: since + 1, chats: [two] });
  f.service.view('desktop', 1, two, 'session');
  await f.settle();
  expect(f.send).toHaveBeenCalledTimes(1);
  f.service.view('desktop', 2, null, 'session');
  f.advance(60_000);
  f.service.commandsHang(computer, { since: since + 2, chats: [two] });
  await f.settle();
  expect(JSON.parse(f.send.mock.lastCall![1]).body).toBe(
    'A command waits for it. Only a restart of the computer helps.',
  );
});
it('takes an alert back on its device once its chat is read, with its next alert or in its page', async () => {
  const f = fixture();
  const first = workspace('complete');
  const id = first.conversations[0].id;
  f.service.changed(emptyShared(), first);
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(1));
  const sent = JSON.parse(f.send.mock.calls[0][1]);
  expect(sent).toMatchObject({ conversationId: id, sentAt: f.advance(0) });
  expect(sent.close).toBeUndefined();
  // Nothing is stale until the chat is read.
  expect(f.service.stale('session')).toEqual([]);
  // The chat is read on a computer after its alert reached the phone.
  const readAt = f.advance(60_000);
  f.service.view('desktop', 1, id);
  f.service.view('desktop', 2, null);
  // A push that showed nothing would count against the phone's subscription, so the stale
  // alert goes with the phone's next alert, which closes it.
  f.service.changed(emptyShared(), workspace('complete'));
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(2));
  expect(JSON.parse(f.send.mock.calls[1][1]).close).toEqual([[id, readAt]]);
  // Every alert repeats it, since a push service replaces an alert of a topic it still holds.
  f.service.test('session');
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(3));
  expect(JSON.parse(f.send.mock.calls[2][1]).close).toEqual([[id, readAt]]);
  // It survives a restart until the phone's page takes it.
  f.restart();
  expect(f.service.stale('session')).toEqual([[id, readAt]]);
  expect(f.service.stale('session')).toEqual([]);
  f.advance(30_001);
  f.service.test('session');
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(4));
  expect(JSON.parse(f.send.mock.calls[3][1]).close).toBeUndefined();
  // Signed-out browsers and computers have no alerts to take.
  expect(f.service.stale('another')).toEqual([]);
});
it('keeps an alert newer than the reading of its chat, and stales the alerts of a deleted chat', async () => {
  const f = fixture();
  const chat = workspace('complete');
  const id = chat.conversations[0].id;
  f.service.changed(emptyShared(), chat);
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(1));
  const readAt = f.advance(1_000);
  f.service.view('tab', 1, id, 'session');
  f.service.view('tab', 2, null, 'session');
  // The chat replies again after it was read; that alert is not stale.
  const reply = structuredClone(chat);
  Object.assign(reply.conversations[0].messages[0], {
    id: crypto.randomUUID(),
    runId: crypto.randomUUID(),
    createdAt: new Date(f.advance(60_000)).toISOString(),
  });
  f.service.changed(chat, reply);
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(2));
  const second = JSON.parse(f.send.mock.calls[1][1]);
  expect(second.close).toEqual([[id, readAt]]);
  expect(second.sentAt).toBeGreaterThan(readAt);
  expect(f.service.stale('session')).toEqual([[id, readAt]]);
  // Reading it once more covers the newer alert; reading again with nothing new adds nothing.
  const again = f.advance(1_000);
  f.service.view('tab', 3, id, 'session');
  f.advance(1_000);
  f.service.view('tab', 4, id, 'session');
  expect(f.service.stale('session')).toEqual([[id, again]]);
  // A deleted chat's alert leads nowhere.
  const other = workspace('complete');
  f.service.changed(emptyShared(), other);
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(3));
  const deletedAt = f.advance(1_000);
  f.service.changed(other, emptyShared());
  expect(f.service.stale('session')).toEqual([[other.conversations[0].id, deletedAt]]);
});
it('forgets alerts after a week, past 64 chats a device, and with a rotated key', async () => {
  const f = fixture();
  const chats = Array.from({ length: 65 }, () => workspace('complete'));
  for (const chat of chats) f.service.changed(emptyShared(), chat);
  await f.settle();
  // Each pass sends at most 20.
  await vi.waitFor(async () => {
    await f.service.drain();
    expect(f.send).toHaveBeenCalledTimes(65);
  });
  const readAt = f.advance(1_000);
  for (const [index, chat] of chats.entries())
    f.service.view('desktop', index + 1, chat.conversations[0].id);
  // The chat alerted longest ago gave its place to the newest.
  const stale = f.service.stale('session');
  expect(stale).toHaveLength(64);
  expect(stale.map(([id]) => id)).not.toContain(chats[0].conversations[0].id);
  expect(stale.every(([, at]) => at === readAt)).toBe(true);
  // A reply the relay sees as it ends, rather than history it receives.
  const fresh = () => {
    const chat = workspace('complete');
    chat.conversations[0].messages[0].createdAt = new Date(f.advance(0)).toISOString();
    return chat;
  };
  const old = fresh();
  f.service.changed(emptyShared(), old);
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(66));
  f.advance(7 * 24 * 60 * 60 * 1000);
  f.service.view('desktop', 100, old.conversations[0].id);
  expect(f.service.stale('session')).toEqual([]);
  const kept = fresh();
  f.service.changed(emptyShared(), kept);
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(67));
  f.service.view('desktop', 101, kept.conversations[0].id);
  f.restart('another-notification-pairing-key');
  expect(readFileSync(join(f.directory, 'web-push.json'), 'utf8')).not.toContain(
    kept.conversations[0].id,
  );
});
it('alerts for a chat its monitors keep at work once their computer says they no longer do', async () => {
  // Requested 2026-12-08: "not consider a chat as finished while it has a monitor running".
  const f = fixture();
  const computer = crypto.randomUUID();
  const done = workspace('complete');
  const id = done.conversations[0].id;
  await f.heartbeat(computer, id);
  // Whoever reads the reply as it ends has not read the chat's end.
  f.service.view('desktop', 1, id);
  f.service.changed(emptyShared(), done);
  f.service.view('desktop', 2, null);
  for (let hour = 0; hour < 30; hour++) {
    f.advance(3_600_000);
    await f.heartbeat(computer, id);
  }
  f.service.view('desktop', 3, id);
  f.service.view('desktop', 4, null);
  expect(f.send).not.toHaveBeenCalled();
  // The last Monitor's work is over: the alert waits for a computer from now, as any does.
  f.advance(2_500);
  await f.heartbeat(computer);
  f.advance(19_000);
  await f.service.drain();
  expect(f.send).not.toHaveBeenCalled();
  f.advance(1_001);
  await f.service.drain();
  expect(f.send).toHaveBeenCalledTimes(1);
  expect(JSON.parse(f.send.mock.calls[0][1])).toMatchObject({
    kind: 'complete',
    conversationId: id,
    title: 'Release checklist',
    body: 'Ready to ship today?',
  });
  f.service.changed(emptyShared(), done);
  await f.settle();
  expect(f.send).toHaveBeenCalledTimes(1);
});
it('holds an alert whose monitor it hears of after the reply ended, and other ends never', async () => {
  const f = fixture();
  const computer = crypto.randomUUID();
  const done = workspace('complete');
  const id = done.conversations[0].id;
  f.service.changed(emptyShared(), done);
  f.advance(2_500);
  await f.heartbeat(computer, id);
  f.advance(60_000);
  await f.heartbeat(computer, id);
  expect(f.send).not.toHaveBeenCalled();
  // A reply that failed or was stopped needs its reader whatever goes on, and a question always.
  for (const status of ['error', 'cancelled'] as const) {
    const ended = workspace(status);
    await f.heartbeat(computer, id, ended.conversations[0].id);
    f.service.changed(emptyShared(), ended);
  }
  await f.settle();
  expect(f.send.mock.calls.map((call) => JSON.parse(call[1]).kind)).toEqual([
    'error',
    'cancelled',
  ]);
  // A reply another device asked for, whose request ends before its chat's checkpoint arrives.
  const remote = crypto.randomUUID();
  await f.heartbeat(computer, id, remote);
  f.service.jobUpdated(runJob(remote, 'complete', [{ kind: 'text', text: 'Watching the logs.' }]));
  await f.settle();
  expect(f.send).toHaveBeenCalledTimes(2);
  await f.heartbeat(computer, id);
  await f.settle();
  expect(JSON.parse(f.send.mock.calls[2][1])).toMatchObject({
    conversationId: remote,
    body: 'Watching the logs.',
  });
});
it('drops a held alert whose chat went on, is on screen or ends quietly when its monitors end', async () => {
  const f = fixture();
  const computer = crypto.randomUUID();
  const chats = [1, 2, 3].map(() => workspace('complete'));
  const [moved, shown, quiet] = chats.map((w) => w.conversations[0].id);
  // One whose Monitor goes on is judged when it finishes, not while another run still works.
  f.quiet.add(quiet);
  await f.heartbeat(computer, moved, shown, quiet);
  for (const done of chats) f.service.changed(emptyShared(), done);
  f.passed.add(moved);
  f.service.view('desktop', 1, shown);
  await f.heartbeat(computer);
  f.service.view('desktop', 2, null);
  await f.settle();
  expect(f.send).not.toHaveBeenCalled();
  // The run of a comparison that finishes last announces it, also by its Monitor's end.
  const last = workspace('complete');
  const id = last.conversations[0].id;
  f.quiet.add(id);
  await f.heartbeat(computer, id);
  f.service.changed(emptyShared(), last);
  f.quiet.delete(id);
  await f.heartbeat(computer);
  await f.settle();
  expect(f.send).toHaveBeenCalledTimes(1);
});
it('keeps a held alert through a restart until its computer speaks, or stays silent too long', async () => {
  const f = fixture();
  const [computer, other] = [crypto.randomUUID(), crypto.randomUUID()];
  const done = workspace('complete');
  const id = done.conversations[0].id;
  await f.heartbeat(computer, id);
  f.service.changed(emptyShared(), done);
  f.restart();
  await f.settle();
  // Another computer says nothing of this one's Monitors.
  await f.heartbeat(other);
  await f.settle();
  expect(f.send).not.toHaveBeenCalled();
  await f.heartbeat(computer, id);
  await f.settle();
  expect(f.send).not.toHaveBeenCalled();
  // Turned off with its Monitor running, it leaves a reply nobody has read.
  f.advance(monitorSilence - 20_001);
  await f.service.drain();
  await f.settle();
  expect(f.send).toHaveBeenCalledTimes(1);
  // As when it never came back after the relay did.
  const lost = workspace('complete');
  lost.conversations[0].messages[0].createdAt = f.time();
  await f.heartbeat(computer, lost.conversations[0].id);
  f.service.changed(emptyShared(), lost);
  f.restart();
  f.advance(monitorSilence - 1);
  await f.service.drain();
  await f.settle();
  expect(f.send).toHaveBeenCalledTimes(1);
  await f.settle();
  expect(f.send).toHaveBeenCalledTimes(2);
});
it('alerts for no chat already read when its computer is turned off, only once that one is back', async () => {
  const f = fixture();
  const computer = crypto.randomUUID();
  const chats = [1, 2].map(() => workspace('complete'));
  const [back, gone] = chats.map((w) => w.conversations[0].id);
  await f.heartbeat(computer, back, gone);
  for (const [index, done] of chats.entries()) {
    f.service.changed(emptyShared(), done);
    f.advance(1_000);
    f.service.view('desktop', 2 * index + 1, done.conversations[0].id);
    f.service.view('desktop', 2 * index + 2, null);
  }
  f.advance(monitorSilence);
  await f.service.drain();
  await f.settle();
  f.advance(3_600_000);
  await f.service.drain();
  expect(f.send).not.toHaveBeenCalled();
  // It slept: one Monitor still runs, and the other one's work is over.
  await f.heartbeat(computer, gone);
  await f.settle();
  expect(f.send.mock.calls.map((call) => JSON.parse(call[1]).conversationId)).toEqual([back]);
  // Gone for good, it leaves nothing to wait for after a day.
  f.advance(24 * 3_600_000);
  await f.service.drain();
  await f.heartbeat(computer);
  await f.settle();
  expect(f.send).toHaveBeenCalledTimes(1);
});
it('alerts for a chat its monitor kept at work when the app ended only if nobody read it', async () => {
  // An app that starts again says that it has no Monitors, which ended with the one before it.
  const f = fixture();
  const computer = crypto.randomUUID();
  const chats = [1, 2, 3].map(() => workspace('complete'));
  const [read, unread, going] = chats.map((w) => w.conversations[0].id);
  await f.heartbeat(computer, read, unread, going);
  for (const done of chats) f.service.changed(emptyShared(), done);
  f.advance(1_000);
  f.service.view('desktop', 1, read);
  f.service.view('desktop', 2, null);
  // The relay restarts with the same release, and remembers who read what.
  f.restart();
  f.start = crypto.randomUUID();
  f.advance(9_000);
  // It started one of them again, in a reply of its own.
  await f.heartbeat(computer, going);
  await f.settle();
  expect(f.send.mock.calls.map((call) => JSON.parse(call[1]).conversationId)).toEqual([unread]);
  await f.heartbeat(computer);
  await f.settle();
  expect(f.send.mock.calls.map((call) => JSON.parse(call[1]).conversationId)).toEqual([
    unread,
    going,
  ]);
});
it('counts and alerts over HTTP by what computers say of their monitors, never browsers', async () => {
  const directory = mkdtempSync(join(tmpdir(), 'studio-push-monitors-'));
  const token = 'synthetic-notification-pairing-key';
  const send = vi.fn(async (_subscription: unknown, _payload: string) => {});
  let time = Date.now();
  const server = createRelay({ directory, token, pushSender: send, now: () => time });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  cleanup.push(async () => {
    server.closeAllConnections();
    await new Promise<void>((resolve) => server.close(() => resolve()));
    rmSync(directory, { recursive: true, force: true });
  });
  const url = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
  const [actor, host] = [crypto.randomUUID(), crypto.randomUUID()];
  const pair = await fetch(url + '/v1/browser-session', {
    method: 'POST',
    headers: { origin: url },
    body: JSON.stringify({ token, environmentId: actor }),
  });
  const phone = {
    cookie: pair.headers.get('set-cookie')!.split(';')[0],
    origin: url,
    'x-environment-id': actor,
  };
  const computer = { authorization: `Bearer ${token}`, 'x-environment-id': host };
  const call = async (headers: Record<string, string>, method: string, path: string, body: unknown) =>
    fetch(url + path, { method, headers, body: JSON.stringify(body) });
  expect((await call(phone, 'PUT', '/v1/push', subscription())).status).toBe(200);
  const beat = (headers: Record<string, string>, environmentId: string, monitoring?: string[]) =>
    call(headers, 'POST', '/v1/heartbeat', {
      environmentId,
      connections: [],
      running: [],
      ...(monitoring ? { monitoring } : {}),
    });
  const write = async (change: (value: ReturnType<typeof workspace>) => void) => {
    const state = await (await fetch(url + '/v1/state', { headers: computer })).json();
    change(state.workspace);
    const { revision } = state;
    const sent = await call(computer, 'PUT', '/v1/state', { revision, workspace: state.workspace });
    expect(sent.status).toBe(200);
  };
  const [watched, plain] = [workspace('complete'), workspace('complete')];
  const [id, other] = [watched.conversations[0].id, plain.conversations[0].id];
  expect((await beat(phone, actor, [id])).status).toBe(403);
  expect((await beat(computer, host, ['not-a-chat'])).status).toBe(400);
  // Nor does a browser say that commands hang on a computer.
  const hangs = { since: 1, chats: [id] };
  const here = { connections: [], running: [], hangs };
  const says = (headers: Record<string, string>, environmentId: string, more = {}) =>
    call(headers, 'POST', '/v1/heartbeat', { environmentId, ...here, ...more });
  expect((await says(phone, actor)).status).toBe(403);
  expect((await says(computer, host, { hangs: { since: 1, chats: [] } })).status).toBe(400);
  expect((await says(computer, host)).status).toBe(200);
  // Every device reads them with the computers' presence.
  expect(await (await beat(computer, host, [id])).json()).toEqual([
    expect.objectContaining({ environmentId: host, monitoring: [id], online: true }),
  ]);
  const seen = await (await beat(phone, actor)).json();
  expect(seen.find((p: { environmentId: string }) => p.environmentId === host).monitoring).toEqual([
    id,
  ]);
  await write((value) =>
    value.conversations.push(...watched.conversations, ...plain.conversations),
  );
  time += 20_001;
  await beat(computer, host, [id]);
  await write(() => {});
  await vi.waitFor(() => expect(send).toHaveBeenCalledTimes(1));
  // The chat without a Monitor finished; the phone's icon counts it alone.
  expect(JSON.parse(send.mock.calls[0][1])).toMatchObject({
    conversationId: other,
    pendingCount: 1,
  });
  await beat(computer, host);
  time += 20_001;
  await write(() => {});
  await vi.waitFor(() => expect(send).toHaveBeenCalledTimes(2));
  expect(JSON.parse(send.mock.calls[1][1])).toMatchObject({ conversationId: id, pendingCount: 2 });
  // A chat its reader moved to History while its Monitor ran, which ends it, alerts nobody, also
  // when the relay hears that the Monitor ended first.
  const move = (id: string, byReader: boolean) =>
    write((value) => {
      const chat = value.conversations.find((c) => c.id === id)!;
      chat.archived = true;
      if (byReader) chat.updatedAt = new Date(time).toISOString();
    });
  for (const order of ['moved first', 'ended first']) {
    const archived = workspace('complete');
    const { id } = archived.conversations[0];
    await beat(computer, host, [id]);
    await write((value) => value.conversations.push(...archived.conversations));
    if (order === 'moved first') await move(id, true);
    await beat(computer, host);
    if (order === 'ended first') await move(id, true);
  }
  // Nor does one that replied again since.
  const again = workspace('complete');
  await beat(computer, host, [again.conversations[0].id]);
  await write((value) => value.conversations.push(...again.conversations));
  await write((value) => {
    const chat = value.conversations.find((c) => c.id === again.conversations[0].id)!;
    chat.messages.push({
      ...chat.messages[0],
      id: crypto.randomUUID(),
      runId: crypto.randomUUID(),
      status: 'running',
    });
  });
  await beat(computer, host);
  time += 20_001;
  await write(() => {});
  await new Promise((resolve) => setTimeout(resolve, 200));
  expect(send).toHaveBeenCalledTimes(2);
  // A start of the desktop app moves there a chat whose Monitor goes on on the server, too.
  const swept = workspace('complete');
  await beat(computer, host, [swept.conversations[0].id]);
  await write((value) => value.conversations.push(...swept.conversations));
  await move(swept.conversations[0].id, false);
  await beat(computer, host);
  time += 20_001;
  await write(() => {});
  await vi.waitFor(() => expect(send).toHaveBeenCalledTimes(3));
  expect(JSON.parse(send.mock.calls[2][1]).conversationId).toBe(swept.conversations[0].id);
});
it('never alerts for what a started chat did for its starter, and does for what it asks and answers', async () => {
  const directory = mkdtempSync(join(tmpdir(), 'studio-push-started-'));
  const token = 'synthetic-notification-pairing-key';
  const send = vi.fn(async (_subscription: unknown, _payload: string) => {});
  let time = Date.now();
  const server = createRelay({ directory, token, pushSender: send, now: () => time });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  cleanup.push(async () => {
    server.closeAllConnections();
    await new Promise<void>((resolve) => server.close(() => resolve()));
    rmSync(directory, { recursive: true, force: true });
  });
  const url = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
  const actor = crypto.randomUUID();
  const pair = await fetch(url + '/v1/browser-session', {
    method: 'POST',
    headers: { origin: url },
    body: JSON.stringify({ token, environmentId: actor }),
  });
  const phone = {
    cookie: pair.headers.get('set-cookie')!.split(';')[0],
    origin: url,
    'x-environment-id': actor,
  };
  const body = JSON.stringify(subscription());
  expect((await fetch(url + '/v1/push', { method: 'PUT', headers: phone, body })).status).toBe(200);
  const computer = { authorization: `Bearer ${token}`, 'x-environment-id': crypto.randomUUID() };
  const write = async (change: (value: ReturnType<typeof workspace>) => void) => {
    const state = await (await fetch(url + '/v1/state', { headers: computer })).json();
    change(state.workspace);
    const sent = JSON.stringify({ revision: state.revision, workspace: state.workspace });
    const put = { method: 'PUT', headers: computer, body: sent };
    expect((await fetch(url + '/v1/state', put)).status).toBe(200);
  };
  // What reached the phone once the hold for a computer passed.
  const alerted = async () => {
    time += 20_001;
    await write(() => {});
    await new Promise((resolve) => setTimeout(resolve, 100));
    return send.mock.calls.splice(0).map((call) => {
      const { conversationId, kind, pendingCount } = JSON.parse(call[1]);
      return { conversationId, kind, pendingCount };
    });
  };
  const starter = workspace('running').conversations[0];
  const asked = (status: Message['status'] = 'complete', more: Partial<Message> = {}) => {
    const chat = workspace(status).conversations[0];
    const { id, runId, ...reply } = chat.messages[0];
    return {
      ...chat,
      startedBy: { chatId: starter.id },
      messages: [
        {
          ...reply,
          id: crypto.randomUUID(),
          role: 'user' as const,
          status: 'complete' as const,
          senders: [{ chatId: starter.id, name: starter.title }],
        },
        { ...reply, id, runId, ...more },
      ],
    };
  };
  await write((value) => value.conversations.push(starter, asked()));
  expect(await alerted()).toEqual([]);
  const question = {
    id: crypto.randomUUID(),
    revision: 1,
    status: 'pending' as const,
    questions: [
      { id: 'q', header: 'Scope', question: 'Which part?', multiSelect: false, options: [] },
    ],
  };
  const asking = asked('running', { questions: [question] });
  await write((value) => value.conversations.push(asking));
  expect(await alerted()).toEqual([
    { conversationId: asking.id, kind: 'attention', pendingCount: 1 },
  ]);
  // Whatever became of its starter, and as 1.5.10 to 2.0.1 saved it too.
  const [failed, saved] = [asked('error'), asked()];
  saved.messages[0].senders = [{ chatId: starter.id, name: starter.title, result: 'complete' }];
  await write((value) => {
    value.conversations.find((c) => c.id === starter.id)!.messages[0].status = 'error';
    value.conversations.push(failed, saved);
  });
  expect((await alerted()).filter((alert) => alert.conversationId !== starter.id)).toEqual([]);
  // Nor is what a chat of the user's own answers an agent that needs it, though what they had one
  // write there is theirs to hear of.
  const own = (more: Partial<Message>) => {
    const { startedBy: _starter, messages: all, ...chat } = asked();
    return { ...chat, messages: [{ ...all[0], ...more }, all[1]] };
  };
  const [needed, wished] = [own({ answerTo: starter.id }), own({})];
  await write((value) => value.conversations.push(needed, wished));
  expect(await alerted()).toEqual([
    expect.objectContaining({ conversationId: wished.id, kind: 'complete' }),
  ]);
  // The end its user waited for is told though an agent asked it something at once, and so is a question it
  // asks them meanwhile.
  const next = workspace('running').conversations[0];
  await write((value) => value.conversations.push(next));
  expect(await alerted()).toEqual([]);
  await write((value) => {
    const chat = value.conversations.find((c) => c.id === next.id)!;
    chat.messages[0].status = 'complete';
    const [ask, answer] = own({ answerTo: starter.id }).messages;
    chat.messages.push(ask, { ...answer, status: 'running', runId: crypto.randomUUID() });
  });
  expect(await alerted()).toEqual([
    expect.objectContaining({ conversationId: next.id, kind: 'complete' }),
  ]);
  await write((value) => {
    const chat = value.conversations.find((c) => c.id === next.id)!;
    chat.messages.at(-1)!.questions = [{ ...question, id: crypto.randomUUID() }];
  });
  expect(await alerted()).toEqual([
    expect.objectContaining({ conversationId: next.id, kind: 'attention' }),
  ]);
  // What it answers the user is told as any reply is.
  const { messages, ...work } = asked();
  const theirs = { ...messages[0], id: crypto.randomUUID(), senders: undefined };
  const answers = { ...work, messages: [messages[0], theirs, messages[1]] };
  await write((value) => value.conversations.push(answers));
  expect(await alerted()).toEqual([
    expect.objectContaining({ conversationId: answers.id, kind: 'complete' }),
  ]);
});
it('drops a saved alert it cannot read instead of refusing the whole file', async () => {
  const f = fixture();
  f.service.changed(emptyShared(), workspace('complete'));
  const file = join(f.directory, 'web-push.json');
  const saved = JSON.parse(readFileSync(file, 'utf8'));
  saved.pending.push({
    ...saved.pending[0],
    id: crypto.randomUUID(),
    notice: { ...saved.pending[0].notice, body: 'x'.repeat(5_000) },
  });
  writeFileSync(file, JSON.stringify(saved));
  f.restart();
  await f.settle();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(1));
  expect(JSON.parse(f.send.mock.calls[0][1]).body).toBe('Ready to ship today?');
});
it('retries transient delivery after restart, removes expired endpoints, and revokes on session expiry or key rotation', async () => {
  const f = fixture();
  f.send.mockRejectedValueOnce({ statusCode: 503 });
  f.service.changed(emptyShared(), workspace('error'));
  await f.settle();
  await vi.waitFor(() => expect(f.service.status('session').deliveryFailed).toBe(true));
  f.restart();
  f.advance(10_001);
  await f.service.drain();
  expect(f.send).toHaveBeenCalledTimes(2);
  expect(f.service.status('session').deliveryFailed).toBe(false);
  f.send.mockRejectedValueOnce({ statusCode: 410 });
  f.service.test('session');
  await vi.waitFor(() => expect(f.service.status('session').enabled).toBe(false));
  f.service.subscribe('session', crypto.randomUUID(), f.device, 'https://studio.example.com');
  f.active.clear();
  f.service.changed(emptyShared(), workspace('cancelled'));
  await f.service.drain();
  expect(f.send).toHaveBeenCalledTimes(3);
  f.active.add('session');
  f.service.subscribe('session', crypto.randomUUID(), f.device, 'https://studio.example.com');
  f.restart('a-new-synthetic-pairing-key-for-rotation');
  expect(f.service.status('session').enabled).toBe(false);
});
it('encrypts a standard Web Push request with generated durable VAPID keys', () => {
  const f = fixture();
  const data = JSON.parse(readFileSync(join(f.directory, 'web-push.json'), 'utf8'));
  const request = webpush.generateRequestDetails(f.device, '{"kind":"test"}', {
    TTL: 60,
    vapidDetails: { subject: 'https://studio.example.com', ...data.keys },
  });
  expect(request.headers['Content-Encoding']).toBe('aes128gcm');
  expect(request.body?.toString()).not.toContain('"kind":"test"');
  expect(request.headers.Authorization).toMatch(/^vapid /);
});
it('an in-flight expired endpoint cannot revoke a browser subscription renewed during delivery', async () => {
  const f = fixture();
  let rejectOld: (error: unknown) => void = () => {};
  f.send.mockImplementationOnce(
    () => new Promise<void>((_resolve, reject) => (rejectOld = reject)),
  );
  f.service.changed(emptyShared(), workspace('complete'));
  f.advance(20_001);
  void f.service.drain();
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(1));
  f.service.subscribe('session', crypto.randomUUID(), subscription(), 'https://studio.example.com');
  rejectOld({ statusCode: 410 });
  await vi.waitFor(() => expect(f.send).toHaveBeenCalledTimes(2));
  expect(f.service.status('session').enabled).toBe(true);
});
it('only permits known HTTPS push services and strict in-app conversation links', () => {
  for (const url of [
    'http://fcm.googleapis.com/send',
    'https://127.0.0.1/push',
    'https://fcm.googleapis.com.evil.test/send',
    'https://fcm.googleapis.com:444/send',
    'https://user@fcm.googleapis.com/send',
    'https://evil.test/push',
  ])
    expect(validPushEndpoint(url), url).toBe(false);
  expect(validPushEndpoint('https://web.push.apple.com/QABC')).toBe(true);
  const id = crypto.randomUUID();
  expect(notificationConversation(`#conversation=${id}`)).toBe(id);
  expect(notificationConversation('#conversation=https://evil.test')).toBeUndefined();
});
it('authenticates real HTTP subscription management per browser session and disconnect revokes delivery', async () => {
  const directory = mkdtempSync(join(tmpdir(), 'studio-push-http-'));
  const token = 'synthetic-notification-pairing-key';
  const send = vi.fn(async () => {});
  const server = createRelay({ directory, token, pushSender: send });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  cleanup.push(async () => {
    server.closeAllConnections();
    await new Promise<void>((resolve) => server.close(() => resolve()));
    rmSync(directory, { recursive: true, force: true });
  });
  const url = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
  const actor = crypto.randomUUID();
  expect((await fetch(url + '/v1/push')).status).toBe(401);
  expect((await fetch(url + '/v1/notification-view', { method: 'POST' })).status).toBe(401);
  const pair = await fetch(url + '/v1/browser-session', {
    method: 'POST',
    headers: { origin: url },
    body: JSON.stringify({ token, environmentId: actor }),
  });
  const headers = {
    cookie: pair.headers.get('set-cookie')!.split(';')[0],
    origin: url,
    'x-environment-id': actor,
  };
  const call = (method: string, path: string, body?: unknown) =>
    fetch(url + path, { method, headers, body: body ? JSON.stringify(body) : undefined });
  const view = { viewId: crypto.randomUUID(), revision: 1, conversationId: crypto.randomUUID() };
  expect((await call('POST', '/v1/notification-view', view)).status).toBe(200);
  expect(
    (await call('POST', '/v1/notification-view', { ...view, workspaceId: 'another' })).status,
  ).toBe(400);
  expect(
    (await call('POST', '/v1/notification-view', { ...view, conversationId: 'invalid' })).status,
  ).toBe(400);
  expect(
    (
      await fetch(url + '/v1/notification-view', {
        method: 'POST',
        headers: { ...headers, 'x-environment-id': crypto.randomUUID() },
        body: JSON.stringify(view),
      })
    ).status,
  ).toBe(403);
  expect((await call('PUT', '/v1/push', subscription())).status).toBe(200);
  expect((await (await call('GET', '/v1/push')).json()).enabled).toBe(true);
  expect(
    (
      await fetch(url + '/v1/push', {
        method: 'DELETE',
        headers: { ...headers, origin: 'https://evil.test' },
      })
    ).status,
  ).toBe(401);
  expect(
    (await call('PUT', '/v1/push', { ...subscription(), endpoint: 'https://127.0.0.1' })).status,
  ).toBe(400);
  // An allowed push service's endpoint of any length.
  const long = `https://fcm.googleapis.com/fcm/send/${'x'.repeat(5000)}`;
  expect((await call('PUT', '/v1/push', { ...subscription(), endpoint: long })).status).toBe(200);
  expect((await call('POST', '/v1/push/test')).status).toBe(202);
  await vi.waitFor(() => expect(send).toHaveBeenCalledTimes(1));
  // A test goes out each time it is asked for.
  expect((await call('POST', '/v1/push/test')).status).toBe(202);
  await vi.waitFor(() => expect(send).toHaveBeenCalledTimes(2));
  await call('DELETE', '/v1/push');
  expect((await (await call('GET', '/v1/push')).json()).enabled).toBe(false);
  await call('PUT', '/v1/push', subscription());
  await call('DELETE', '/v1/browser-session');
  const result = await fetch(url + '/v1/state', {
    method: 'PUT',
    headers: { authorization: `Bearer ${token}`, 'x-environment-id': actor },
    body: JSON.stringify({ revision: 0, workspace: workspace('complete') }),
  });
  expect(result.status).toBe(200);
  expect(send).toHaveBeenCalledTimes(2);
});
it('hands a paired browser its alerts for chats read since with its notification view, once', async () => {
  const directory = mkdtempSync(join(tmpdir(), 'studio-push-stale-'));
  const token = 'synthetic-notification-pairing-key';
  const send = vi.fn(async () => {});
  let time = Date.now();
  const server = createRelay({ directory, token, pushSender: send, now: () => time });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  cleanup.push(async () => {
    server.closeAllConnections();
    await new Promise<void>((resolve) => server.close(() => resolve()));
    rmSync(directory, { recursive: true, force: true });
  });
  const url = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
  const actor = crypto.randomUUID();
  const pair = await fetch(url + '/v1/browser-session', {
    method: 'POST',
    headers: { origin: url },
    body: JSON.stringify({ token, environmentId: actor }),
  });
  const phone = {
    cookie: pair.headers.get('set-cookie')!.split(';')[0],
    origin: url,
    'x-environment-id': actor,
  };
  const computer = { authorization: `Bearer ${token}`, 'x-environment-id': crypto.randomUUID() };
  expect(
    (
      await fetch(url + '/v1/push', {
        method: 'PUT',
        headers: phone,
        body: JSON.stringify(subscription()),
      })
    ).status,
  ).toBe(200);
  const write = async (change: (value: ReturnType<typeof workspace>) => void) => {
    const state = await (await fetch(url + '/v1/state', { headers: computer })).json();
    change(state.workspace);
    const body = JSON.stringify({ revision: state.revision, workspace: state.workspace });
    expect(
      (await fetch(url + '/v1/state', { method: 'PUT', headers: computer, body })).status,
    ).toBe(200);
  };
  const chat = workspace('complete');
  const id = chat.conversations[0].id;
  await write((value) => (value.conversations = chat.conversations));
  time += 20_001;
  await write(() => {});
  await vi.waitFor(() => expect(send).toHaveBeenCalledTimes(1));
  let revision = 0;
  const viewId = crypto.randomUUID();
  const view = async (headers: Record<string, string>, conversationId: string | null) =>
    (
      await fetch(url + '/v1/notification-view', {
        method: 'POST',
        headers,
        body: JSON.stringify({ viewId, revision: ++revision, conversationId }),
      })
    ).json();
  // The computer opens the chat after the phone was alerted; computers have no alerts to take.
  time += 1_000;
  expect(await view(computer, id)).toEqual({ ok: true, close: [] });
  expect(await view(computer, null)).toEqual({ ok: true, close: [] });
  expect((await view(phone, null)).close).toEqual([[id, time]]);
  expect((await view(phone, null)).close).toEqual([]);
});
