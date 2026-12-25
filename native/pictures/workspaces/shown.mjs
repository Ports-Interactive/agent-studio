// Writes what the scenes of what an agent shows on the way are pictured over (shown.json beside this
// file), and the scenes: a reply that runs, with a comparison below the call that sent it and a picture
// where a comment places it, and one that ended with a short word on what it had reported before.
//
//   node native/pictures/workspaces/shown.mjs
import { readFileSync, writeFileSync } from 'node:fs';
import { writeScenes } from '../scenes/written.mjs';

const base = JSON.parse(readFileSync(new URL('chat.json', import.meta.url), 'utf8'));
const id = (n) => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`;
const running = base.conversations.find(({ id }) => id.endsWith('0209'));
const { settings, location } = running;

const words = (text) => ({ type: 'markdown', text });
const said = (id, text) => ({ type: 'activity', text, progress: { id, revision: 1 } });
const thought = (id, text) => ({ type: 'reasoning', id, revision: 1, text, truncated: false });
const call = (id, name, more = {}) => ({
  type: 'activity',
  text: name,
  tool: {
    ...{ id, revision: 1, category: 'tool', name, status: 'complete' },
    ...{ facts: [], sources: [], agents: [], ...more },
  },
});
const run = (id, command, more = {}) =>
  call(id, 'Run command', {
    ...{ operation: 'command', commandRun: true, command, shell: 'bash', elapsedMs: 4200 },
    ...more,
  });
const compares = (tool) => call(`claude:${tool}`, 'mcp__agent_studio__compare_files');
const sends = (tool) => call(`claude:${tool}`, 'mcp__agent_studio__send_files');
// The pictures are samples of the viewers' scenes (shown.mjs), by the name of their call.
const image = (index, name, width, height, more = {}) => ({
  ...{ index, name, mediaType: 'image/png', bytes: 310000, width, height, ...more },
});
const group = (name, runId, files, more = {}) => ({
  ...{ id: name, revision: 1, runId, toolId: name, ...more, files },
});
const pair = (runId) =>
  group(
    'pair',
    runId,
    [
      image(0, 'before.png', 1000, 700, { label: 'Before' }),
      image(1, 'after.png', 1000, 700, { label: 'After' }),
    ],
    { compare: true, caption: 'The harbour at three in the afternoon' },
  );
const lone = (runId) =>
  group('lone', runId, [image(0, 'harbour.png', 1440, 900)], { caption: 'As the page opens' });

const chat = (n, title, status, asked, blocks, more) => {
  const [question, answer, runId] = [n * 10 + 1, n * 10 + 2, n * 10 + 3].map(id);
  const createdAt = '2026-12-22T14:48:00.000Z';
  return {
    ...{ id: id(n), title, titleStatus: 'generated', settings, location },
    ...{ createdAt, updatedAt: createdAt },
    messages: [
      { id: question, role: 'user', blocks: [words(asked)], status: 'complete', createdAt },
      {
        ...{ id: answer, role: 'assistant', blocks, status, createdAt, runId, settings },
        ...{ modelName: 'Opus 5.6', executionLabel: 'Personal · Desktop / Windows' },
        ...{ durationMs: 640000, sentFiles: more(runId) },
      },
    ],
  };
};
const conversations = [
  chat(
    301,
    'Match the harbour to the sketch',
    'running',
    'Make the harbour look as it does in the sketch.',
    [
      run('shot1', 'npm run shots -- harbour'),
      thought('r1:0', 'The water is darker than in the sketch. I crop both to compare them.'),
      run('crop1', 'node crop.mjs harbour.png'),
      compares('pair'),
      call('look1', 'View image', {
        operation: 'viewImage',
        path: 'C:\\Projects\\atlas\\crop.png',
      }),
      thought('r2:0', 'The light falls from the other side there, which turns the water dark.'),
      sends('lone'),
      said(
        'p1',
        'The light falls as in the sketch now:\n\n<!-- files:lone -->\n\n- **Boats:** they come next.\n- **Tide:** after them.',
      ),
      run('test1', 'npm test', { status: 'running', elapsedMs: 21000 }),
    ],
    (run) => [pair(run), lone(run)],
  ),
  chat(
    302,
    'Give the harbour its boats',
    'complete',
    'Give the harbour its boats, and push it.',
    [
      run('shot2', 'npm run shots -- boats'),
      sends('lone'),
      said('p1', 'The boats still float above the water.'),
      run('edit2', 'node boats.mjs'),
      compares('pair'),
      said(
        'p2',
        'The boats lie in the water now, and the push is under way:\n\n<!-- files:pair -->\n\n- **Shadows:** each boat has its own.\n- **Tide:** they rise with it.',
      ),
      run('push2', 'git push'),
      said('p3', 'It is pushed. Is there anything else the harbour needs?'),
      words('It is pushed. Is there anything else the harbour needs?'),
    ],
    (run) => [lone(run), pair(run)],
  ),
];

const live = conversations.flatMap(({ id: conversationId, messages }) =>
  messages
    .filter(({ status, runId }) => status === 'running' && runId)
    .map(({ runId }) => ({ runId, conversationId, job: false, ended: false, seq: 0 })),
);
const workspace = {
  ...base,
  conversations,
  answers: { ...base.answers, live_runs: live },
  // What its calls kept are samples by their names, which a workspace with images has served.
  images: {},
  pins: [],
  appSessions: [],
};
const file = new URL('shown.json', import.meta.url);
writeFileSync(file, `${JSON.stringify(workspace, null, 1)}\n`);

const [runs, ended] = conversations.map(({ messages }) => messages[1].id);
const scene = (place, size, measures, shots) => ({
  ...{ app: 'shown', place, size, window: size, whole: true, samples: true },
  ...{ measures: { messages: '.chat-scroll', ...measures }, shots },
});
const reply = '.message:not(.user)';
writeScenes('shown', {
  'shown-running': scene(
    id(301),
    [1200, 1520],
    { mark: `${reply} .message-avatar`, heading: `${reply} .message-heading` },
    { rest: [] },
  ),
  'shown-report': {
    ...scene(
      id(302),
      [1200, 1420],
      { [`${ended}/work//history`]: `${reply} .activity-summary > summary` },
      { rest: [], history: [['click', `${ended}/work//history`], ['away']] },
    ),
    differs: [
      {
        why: 'Edge leaves a dot here and there in a picture it draws smaller as the history opens',
        shots: ['history'],
        at: [349, 316, 513, 320],
        bits: true,
      },
    ],
  },
});
console.log(`${conversations.length} chats, replies ${runs} and ${ended}`);
