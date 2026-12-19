// Use the actual 1.x parsers and reducers as the oracle for both target builds.
import { strict as assert } from 'node:assert';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { randomUUID as id } from 'node:crypto';
import { fileURLToPath } from 'node:url';
import { largeWorkspace } from '../../tests/large-workspace.ts';
import { applyRunEvent } from '../../src/lib/activity.ts';
import { historyFor, restoreWorkspace, messageSchema } from '../../src/lib/domain.ts';
import { checkShapes } from './event-shapes.mjs';
import { admission, replayCases } from './event-validation.mjs';

await checkShapes();
const { probe, compare } = await admission();
const runId = id(),
  at = '2026-12-18T06:35:32.765Z',
  requestId = id(),
  article = id();
const message = {
  id: id(),
  runId,
  role: 'assistant',
  blocks: [],
  createdAt: at,
  status: 'running',
};
const tool = { id: 'call1', category: 'tool', name: 'Read', revision: 1, status: 'running' };
const question = {
  id: requestId,
  revision: 1,
  status: 'pending',
  questions: [
    { id: 'delivery', header: 'Delivery', question: 'Where?', options: [], multiSelect: false },
  ],
};
const caption = { id: 'picture', title: 'View', source: '<p>Hi</p>', revision: 1 };
const files = { id: 'show', toolId: 'call2', runId };
const compaction = { id: 'c', revision: 1, status: 'running', trigger: 'manual' };
const steering = { id: id(), runId, sequence: 1, text: 'Also check the other folder.' };
const events = [
  { kind: 'text', text: 'A' },
  { kind: 'text', text: 'A 👋🏻' },
  { kind: 'text', text: '' },
  { kind: 'activity', text: 'Starting' },
  { kind: 'activity', text: 'Starting' },
  { kind: 'progress', revision: 1, id: 'p', text: 'first' },
  { kind: 'progress', revision: 3, id: 'p', text: 'second', interim: at },
  { kind: 'progress', revision: 2, id: 'p', text: 'late' },
  { kind: 'reasoning', id: 'r', text: 'Investigate', truncated: false, revision: 1 },
  { kind: 'tool', tool },
  { kind: 'tool', tool: { ...tool, revision: 2, elapsedMs: 1000 } },
  { kind: 'tool', tool: { ...tool, revision: 3, status: 'complete' } },
  { kind: 'tool', tool },
  { kind: 'plan', plan: { revision: 4, steps: [] } },
  { kind: 'plan', plan: { revision: 3, steps: [] } },
  {
    kind: 'proposedplan',
    proposedPlan: { id: 'p', revision: 1, complete: true, truncated: false, text: '## Old plan' },
  },
  { kind: 'usage', revision: 4, contextInput: 100, output: 15 },
  { kind: 'usage', revision: 1, output: 2 },
  { kind: 'compaction', compaction },
  {
    kind: 'compaction',
    compaction: { ...compaction, status: 'complete', revision: 2, usageRevision: 4 },
  },
  {
    kind: 'accountusage',
    accountUsage: { version: 1, revision: 1, runId, before: null, after: null },
  },
  { kind: 'question', question },
  {
    kind: 'question',
    question: {
      ...question,
      revision: 2,
      status: 'answered',
      response: { requestId, answers: [{ id: 'delivery', values: ['Here'] }], skipped: false },
    },
  },
  { kind: 'questiondraft', draft: 'Test' },
  {
    kind: 'elicitation',
    elicitation: {
      id: id(),
      runId,
      revision: 1,
      status: 'pending',
      mode: 'form',
      serverName: 'Example',
    },
  },
  { kind: 'steering', steering, at },
  { kind: 'steering', steering },
  { kind: 'steering', steering: { ...steering, id: id(), runId: id() } },
  { kind: 'visualization', visualization: caption },
  { kind: 'artifact', artifact: { ...caption, language: 'html' }, open: true },
  {
    kind: 'publishedartifact',
    publishedArtifact: {
      id: article,
      title: 'My page',
      revision: 1,
      url: 'https://claude.ai/code/artifact/' + article,
    },
  },
  { kind: 'screen', screen: { id: id(), revision: 1, title: 'Panel', environmentId: id() } },
  ...['image/png', 'model/gltf-binary', 'text/csv', 'audio/ogg', 'application/x-future'].map(
    (mediaType, i) => ({
      kind: 'sentfiles',
      sentFiles: {
        ...files,
        revision: i + 1,
        files: [{ mediaType, index: 0, name: 'item', bytes: 128 }],
      },
    }),
  ),
  { kind: 'workflow', workflow: { revision: 1, name: 'Flow', steps: [] } },
  { kind: 'nativeworkflow', nativeWorkflows: { revision: 1, runs: [] } },
  { kind: 'backgroundwait', wait: 4 },
  { kind: 'backgroundwait', wait: null },
  { kind: 'takeover' },
  { kind: 'skillschanged' },
  { kind: 'usagelimit', usageLimit: { revision: 1, text: 'Try later.' } },
  { kind: 'timespent', timeSpent: { runId, version: 1, revision: 1, spent: { tools: 500 } } },
  { kind: 'filechanges', fileChanges: { revision: 1, edits: [] } },
  { kind: 'rerouted', rerouted: { from: 'model', to: 'alternative' } },
  {
    kind: 'goal',
    goal: {
      revision: 1,
      objective: 'Complete review',
      status: 'active',
      tokensUsed: 42,
      timeUsedSeconds: 20,
    },
  },
  { kind: 'error', text: 'Failed to connect' },
  { kind: 'text', text: 'Done' },
];
assert.equal(new Set(events.map((e) => e.kind)).size, 30);
const response = structuredClone(message);
const expected = events.map((e) => {
  applyRunEvent(response, e);
  return structuredClone(response);
});
messageSchema.parse(response);
const large = largeWorkspace();
const demo = structuredClone(large.conversations[0]);
demo.messages = [demo.messages[0], { ...response, status: 'complete', filesUndone: true }];
const legacyAgent = {
  id: id(),
  name: 'Legacy',
  provider: 'gemini',
  model: 'gemini-pro-high',
  instructions: 'Write clearly',
  description: '',
};
const oldChat = { ...demo, agent: legacyAgent };
delete oldChat.settings;
const legacy = { version: 1, agents: [legacyAgent], conversations: [oldChat] };
const second = { version: 2, preferences: large.preferences, conversations: [demo] };
const partial = structuredClone(second);
partial.conversations[0].messages[1].status = 'cancelled';
const workspaces = [large, legacy, second, partial];
const { withMove, orderSpaces } = await import('../../src/lib/sidebar-order.ts');
const moves = [];
const order = {
  chats: ['aa','bb','cc'].map((id) => ({id,rank:'Q',at})),
};
let current=order;
const sequences=[];
for (const space of orderSpaces) {
  const ids=['aa','bb','cc','dd','ee','ff'];
  for(let i=0;i<160;i++) {
    const from=i%3===0 ? 0 : ids.length-1;
    const to=i%3===0 ? ids.length-1 : (i%3===1 ? 0 : 1);
    const id=ids[from], now=Date.parse(at)+moves.length;
    moves.push({space,ids:[...ids],id,to,now});
    current=withMove(current,space,ids,id,to,new Date(now));
    sequences.push(current);
    ids.splice(from,1);
    ids.splice(to,0,id);
    if(i%29===0) ids.unshift('new-'+i);
  }
}
const replay = replayCases(events);
const currentReply = structuredClone(response);
const replayStates = replay.map((event) => {
  applyRunEvent(currentReply, event);
  messageSchema.parse(currentReply);
  return structuredClone(currentReply);
});
const jobs = [
  { message, events },
  { probe },
  { message: response, events: replay, mixed: true },
  { moves, order },
  ...workspaces.map((workspace) => ({ workspace })),
];
const child = spawn(
  'cargo',
  ['run', '--locked', '--release', '--quiet', '-p', 'studio-domain', '--example', 'compare'],
  {
    cwd: fileURLToPath(new URL('..', import.meta.url)),
    stdio: ['pipe', 'pipe', 'inherit'],
    windowsHide: true,
  },
);
const exited = once(child, 'close');
const chunks = [];
child.stdout.on('data', (chunk) => chunks.push(chunk));
for (const job of jobs)
  if (!child.stdin.write(JSON.stringify(job) + '\n')) await once(child.stdin, 'drain');
child.stdin.end();
assert.equal((await exited)[0], 0);
const [updates, admissionResults, replayResults, sidebar, ...restored] = Buffer.concat(chunks)
  .toString('utf8')
  .trim()
  .split('\n')
  .map((row) => JSON.parse(row));
assert.equal(sidebar.length,sequences.length);
for (const [i,result] of sequences.entries()) assert.deepEqual(sidebar[i],result,'1.x sidebar order after move '+i);
console.log(moves.length+' sidebar order updates matched');
assert.equal(updates.length, events.length);
for (let i = 0; i < expected.length; i++) {
  const keys = new Set([...Object.keys(updates[i]), ...Object.keys(expected[i])]);
  for (const key of keys)
    assert.deepEqual(
      updates[i][key],
      expected[i][key],
      'Event ' + i + ' ' + events[i].kind + ' field ' + key,
    );
}
console.log('30 event kinds, ' + events.length + ' successive states matched');
compare(admissionResults);
assert.equal(replayResults.length, replayStates.length);
for (const [i, event] of replay.entries()) {
  assert.deepEqual(replayResults[i], replayStates[i], 'Replayed event ' + i + ' ' + event.kind);
}
console.log(replay.length + ' additional states matched after replay and malformed input');
assert.equal(restored.length, workspaces.length);
for (const [i, workspace] of workspaces.entries()) {
  const normalized = restoreWorkspace(workspace, { followsRuns: true });
  const result = restored[i];
  assert.deepEqual(result.workspace, normalized, 'v' + workspace.version + ' schema');
  assert.deepEqual(
    result.prompts,
    normalized.conversations.map(historyFor),
    'v' + workspace.version + ' history',
  );
  console.log(
    'v' + workspace.version,
    normalized.conversations.length,
    'chats, storage and prompt match',
  );
}
