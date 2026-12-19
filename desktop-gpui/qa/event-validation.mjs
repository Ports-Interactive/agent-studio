// Probe the Rust stream boundary against the original parsers. Exercise
// each level, including optional records that normal happy paths omit.
import { strict as assert } from 'node:assert';
import { z } from 'zod';
import { contracts } from './event-shapes.mjs';
const names = {
  goalSnapshot: 'goal',
  toolActivity: 'tool',
  tokenUsage: 'usage',
  artifactRecord: 'artifact',
  screenCard: 'screen',
  questionRequest: 'question',
  elicitationReceipt: 'elicitation',
  steeringReceipt: 'steering',
  workflowProgress: 'workflow',
};
const guid = '30a465b8-67c8-4f49-97b7-e095376438a1';
function example(s, name) {
  if (s.const !== undefined) return s.const;
  if (s.enum) return s.enum[0];
  if (s.anyOf) return example(s.anyOf[0], name);
  const type = Array.isArray(s.type) ? s.type[0] : s.type;
  if (type === 'integer' || type === 'number') return 1;
  if (type === 'boolean') return false;
  if (type === 'array') return [example(s.items, name)];
  if (type === 'object') {
    if (!s.properties) return { waiting: example(s.additionalProperties) };
    const fields = Object.entries(s.properties).map(([key, field]) => [key, example(field, key)]);
    const value = Object.fromEntries(fields);
    if (value.response) value.status = 'answered';
    return value;
  }
  assert.equal(type, 'string');
  if (s.format === 'uuid') return guid;
  if (name === 'lines') return ' common';
  if (!s.pattern) return 'value';
  if (name === 'id') return guid;
  if (name === 'currency') return 'USD';
  if (name === 'mediaType') return 'image/png';
  if (name === 'url') return 'https://claude.ai/code/artifact/' + guid;
  if (name === 'hash') return 'a'.repeat(64);
  throw Error('Missing example for ' + name);
}

function* changes(value, path = []) {
  if (!value || typeof value !== 'object') return;
  for (const [key, child] of Object.entries(value)) {
    const at = [...path, key];
    yield* changes(child, at);
    for (const variant of [undefined, -1, 0, 0.5, null, false, '', 'test\n', [], {}, 2 ** 53])
      yield [at, variant];
  }
}

export async function admission() {
  const probe = [],
    known = [];
  for (const [file, list] of Object.entries(contracts)) {
    const source = await import('../../src/lib/' + file + '.ts');
    for (const name of [list].flat()) {
      if (name === 'storedImage') continue; // Invalid images preserve the steering receipt.
      const schema = source[name + 'Schema'];
      const base = example(z.toJSONSchema(schema, { io: 'input' }));
      schema.parse(base);
      const key = names[name] ?? name;
      const kind = name === 'nativeWorkflows' ? 'nativeworkflow' : key.toLowerCase();
      function add(data, label) {
        const valid = schema.safeParse(data).success;
        probe.push(kind === 'usage' ? { kind, ...data } : { kind, [key]: data });
        known.push({ label: name + label, valid });
      }
      add(base, ' initial');
      for (const [path, variant] of changes(base)) {
        const data = structuredClone(base);
        const node = path.slice(0, -1).reduce((v, k) => v[k], data);
        const last = path.at(-1);
        if (variant !== undefined) node[last] = variant;
        else if (Array.isArray(node)) node.splice(Number(last), 1);
        else delete node[last];
        add(data, '.' + path.join('.') + ' = ' + JSON.stringify(variant));
      }
    }
  }
  function compare(results) {
    assert.equal(results.length, known.length);
    const differences = known.filter((v, i) => v.valid !== results[i]);
    assert.deepEqual(differences, []);
    console.log(
      results.length + ' event shapes matched, ' + results.filter((v) => !v).length + ' malformed',
    );
  }
  return { probe, compare };
}

// These events arrive after the successful stream. Deliberately use newer
// revisions on corrupt input so a revision-only check cannot pass this test.
export function replayCases(events) {
  const held = (key) => events.findLast((e) => e[key])?.[key];
  const next = (key, patch) => ({
    kind: key === 'nativeWorkflows' ? 'nativeworkflow' : key.toLowerCase(),
    [key]: { ...held(key), revision: held(key).revision + 1, ...patch },
  });
  const runId = held('timeSpent').runId;
  const tool = { ...held('tool'), revision: 4, status: 'complete' };
  const receipt = held('elicitation');
  const question = held('question');
  const field = question.questions[0];
  const response = question.response;
  const file = { name: 'proof', mediaType: 'image/png', bytes: 1, index: 0 };
  const image = { ...file, id: guid, hash: '1'.repeat(64) };
  delete image.index;
  const steer = (prefix, sequence, images, patch = {}) => ({
    kind: 'steering',
    steering: { ...held('steering'), runId, id: prefix + guid.slice(1), sequence, ...patch },
    images,
  });
  const edit = (lines, props = {}) => ({
    id: 'example',
    files: [
      {
        path: 'scope/test.rs',
        kind: 'modified',
        hunks: [{ oldStart: 1, oldLines: 1, newStart: 1, newLines: 1, lines }],
        ...props,
      },
    ],
  });
  const text = ['-previous', '+next', '\\ No newline at end of file'];
  return [
    { kind: 'tool', tool: { ...tool, facts: [{ label: 'File' }] } },
    { kind: 'tool', tool: { ...tool, output: { bytes: 1, lines: -1 } } },
    { kind: 'tool', tool: { ...tool, agents: [{ name: 'incomplete' }] } },
    { kind: 'tool', tool: { ...tool, progress: { kind: 'terminal', atElapsedMs: -2 } } },
    {
      kind: 'tool',
      tool: { ...tool, command: 'done', output: { bytes: 1, lines: 1, raw: 'excluded' } },
    },
    next('fileChanges', { edits: [edit(['-previous'])] }),
    next('fileChanges', { edits: [edit(['\\ No newline at end of file', '-a', '+b'])] }),
    next('fileChanges', { edits: [edit([...text, text[2]])] }),
    next('fileChanges', { edits: [edit(text, { previousPath: 'invalid\npath' })] }),
    next('fileChanges', { edits: [edit(text), edit(text)] }),
    next('fileChanges', { edits: [edit(text)] }),
    next('plan', { steps: [{ id: 'one', status: 'complete', title: '' }] }),
    next('plan', { steps: [{ id: 'one', status: 'running', title: 'Review' }] }),
    next('proposedPlan', { complete: false, text: 'Late partial' }),
    next('proposedPlan', { complete: true, text: 'Late duplicate' }),
    next('elicitation', { status: 'accepted', contents: { transient: true } }),
    next('elicitation', { revision: 3, status: 'pending' }),
    next('elicitation', { revision: 4, status: 'declined' }),
    next('elicitation', { id: guid, runId: guid, status: 'accepted' }),
    next('elicitation', { id: guid, runId: receipt.runId, status: 'new' }),
    next('question', { questions: [] }),
    next('question', { questions: [field, field] }),
    next('question', {
      questions: [{ ...field, options: [{ label: '\ufeff', description: 'x' }] }],
    }),
    next('question', { questions: [{ ...field, id: 'bad\0id' }] }),
    next('question', { planApproval: { action: 'exit', text: '\t' } }),
    next('question', { response: { ...response, requestId: guid } }),
    next('question', {
      response: { ...response, answers: [...response.answers, ...response.answers] },
    }),
    next('question', { status: 'pending' }),
    next('question', { response: { requestId: response.requestId, answers: response.answers } }),
    next('artifact', { source: '\t', title: 'Empty' }),
    next('artifact', { language: 'javascript' }),
    next('artifact', { title: 'Other', source: '<svg/>', language: 'svg' }),
    next('visualization', { id: '../value', source: 'x' }),
    next('visualization', { source: 'x\0y' }),
    next('visualization', { title: 'line\nbreak' }),
    next('publishedArtifact', { url: 'https://example.com/artifact/' + guid }),
    next('publishedArtifact', { url: 'https://claude.ai/artifact/123456789ABCDEFGHJKLMN?q' }),
    next('publishedArtifact', { url: 'https://claude.ai/artifact/123456789ABCDEFGHJKLMN' }),
    next('screen', { title: '  ' }),
    next('screen', { title: 'Valid', id: guid, environmentId: guid }),
    next('sentFiles', { files: [file, file] }),
    next('sentFiles', { files: [file, { ...file, label: '\n', index: 1 }] }),
    next('sentFiles', { files: [file], caption: '\tHeading' }),
    next('sentFiles', { files: [file, { ...file, mediaType: 'model/obj' }] }),
    next('sentFiles', {
      revision: 7,
      files: [
        { ...file, mediaType: 'text/csv' },
        { ...file, mediaType: 'audio/ogg' },
      ],
    }),
    next('sentFiles', {
      revision: 7,
      files: [
        { ...file, mediaType: 'application/x-one' },
        { ...file, mediaType: 'application/x-two' },
      ],
    }),
    next('timeSpent', { spent: { tools: -30 } }),
    next('timeSpent', { spent: { futureCategory: 30 }, runId: guid }),
    next('timeSpent', {
      spent: { futureCategory: 30 },
      timeline: { kinds: ['unknown'], runs: [40] },
    }),
    next('accountUsage', { after: { frames: [] } }),
    next('accountUsage', { runId: guid }),
    next('workflow', { steps: [{ status: 'active' }] }),
    next('nativeWorkflows', { runs: [{ status: 'unknown' }] }),
    next('usageLimit', { text: [] }),
    next('compaction', { status: 'failed', after: 74 }),
    next('compaction', { revision: 1, status: 'running', after: 7 }),
    next('compaction', { revision: 3, status: 'complete', after: 1 }),
    next('goal', { tokensUsed: -1 }),
    { kind: 'rerouted', rerouted: { from: '', to: 'other' } },
    steer('a', 3, [image, { ...image, hash: 'bad' }]),
    steer('b', 4, [], { extra: true }),
    steer('c', 5, [], { text: '  /new' }),
    steer('d', 6, [], { text: '   ' }),
    steer('1', 2, [image]),
    { ...steer('2', 7, null), at: 123 },
    steer('3', 8, { unexpected: true }),
    { kind: 'progress', id: 'u', text: 'Not an interim', interim: 12, revision: 1 },
    { kind: 'text', text: null },
    { kind: 'progress', id: 'p', text: 'late', interim: '', revision: 2 },
    { kind: 'progress', id: 'q', text: 'second comment', interim: '', revision: 2 },
    { kind: 'progress', id: 'q', text: 'late', interim: '2026-12-17T05:35:32.765Z', revision: 1 },
    { kind: 'text', text: 'Continues after a bad event' },
  ];
}
