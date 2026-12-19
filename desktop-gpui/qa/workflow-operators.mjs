// A disposable desktop drives two manual workflows through a real loopback
// relay and a simulated provider. The only command is a fixed expression
// that reads PARAM_CITY. Screen "count" emits a constant JSON object.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { setTimeout as pause } from 'node:timers/promises';
import { definitionSchema, graphIssues, runSchema } from '../../src/lib/workflow-model.ts';
import { travelChecklist } from './workflow-journey.mjs';

function manual(name, steps, paths) {
  const body = travelChecklist();
  const [start] = body.graph.nodes;
  start.config.inputs[0].default = 'Paris';
  body.name = name;
  body.automatic = false;
  body.graph.nodes = [
    start,
    ...steps.map(([key, type, config, settings], i) => ({
      ...start,
      ...settings,
      key,
      id: key,
      type,
      config,
      title: key,
      position: { x: 144, y: (i + 1) * 150 },
    })),
  ];
  body.graph.edges = paths.map(([source, target, sourcePort = 'out']) => ({
    id: randomUUID(),
    source,
    target,
    sourcePort,
  }));
  const parsed = definitionSchema.parse(body);
  assert.deepEqual(graphIssues(parsed.graph), []);
  return parsed;
}

const encodedBranch = '['.repeat(512) + '{"city":"Salvador"}' + ']'.repeat(512);

function operations(child, screenId, conn) {
  const screen = { screenId, environmentId: conn.environmentId };
  return manual(
    'Trip operator',
    [
      [
        'ask_agent',
        'agent',
        { provider: 'codex', connectionId: conn.id, prompt: 'Tell me about {{input.city}}.' },
      ],
      ['more', 'message', { step: 'ask_agent', text: 'Continue in {{input.city}}.' }],
      ['latest', 'read', { step: 'ask_agent', what: 'reply' }],
      [
        'command',
        'command',
        {
          shell: 'powershell',
          script: `Write-Output ('{"city":"' + $env:PARAM_CITY + '"}')`,
          params: { city: '{{input.city}}' },
        },
      ],
      [
        'write',
        'screenData',
        { ...screen, op: 'save', key: 'destination', json: true, value: '{{command.output}}' },
      ],
      ['load', 'screenData', { ...screen, op: 'load', key: 'destination' }],
      [
        'write_tree',
        'screenData',
        { ...screen, op: 'save', key: 'tree', json: true, value: encodedBranch },
      ],
      ['read_tree', 'screenData', { ...screen, op: 'load', key: 'tree' }],
      [
        'clear_tree',
        'screenData',
        { ...screen, op: 'save', key: 'tree', json: true, value: 'null' },
      ],
      ['after_clear', 'screenData', { ...screen, op: 'load', key: 'tree' }],
      ['count', 'screenAction', { ...screen, action: 'count' }],
      [
        'nested',
        'workflow',
        {
          workflowId: child,
          wait: true,
          inputs: { city: '{{load.json.city}} ({{count.json.count}})' },
        },
      ],
      ['names', 'loop', { items: 'Athens\nParis\nLondon', parallel: true }],
      [
        'location',
        'set',
        {
          values: [
            { name: 'city', value: '{{item}}' },
            { name: 'position', value: '{{index}}', json: true },
          ],
        },
      ],
      ['join', 'merge', {}],
      [
        'invalid',
        'screenData',
        { ...screen, op: 'save', key: 'bad', json: true, value: '{{input.city}}' },
        { retries: 1, retryDelay: 0.2 },
      ],
      ['check', 'condition', { left: '{{count.json.count}}', op: 'greater', right: '2' }],
      [
        'pattern',
        'condition',
        {
          left: '{{load.json.city}} / paris',
          op: 'matches',
          right: '^(?=P)(?<city>\\w+) / \\k<city>$',
          ignoreCase: true,
        },
      ],
      ['malformed', 'condition', { left: 'Paris', op: 'matches', right: '(?' }],
      ['brief', 'wait', { unit: 'seconds', amount: 1 }],
      ['note', 'notify', { title: 'Ready', text: '{{nested.output}}' }],
      ['finish', 'end', { output: '{{latest.output}}. {{nested.output}}.' }],
      ['fail', 'end', { status: 'failed', output: 'The screen did not return a count.' }],
    ],
    [
      ['start', 'ask_agent'],
      ['ask_agent', 'more'],
      ['more', 'latest'],
      ['latest', 'join'],
      ['start', 'command'],
      ['command', 'write'],
      ['write', 'load'],
      ['load', 'write_tree'],
      ['write_tree', 'read_tree'],
      ['read_tree', 'clear_tree'],
      ['clear_tree', 'after_clear'],
      ['after_clear', 'count'],
      ['count', 'nested'],
      ['nested', 'join'],
      ['start', 'names'],
      ['names', 'location', 'each'],
      ['names', 'join', 'done'],
      ['join', 'invalid'],
      ['invalid', 'check', 'error'],
      ['check', 'pattern', 'true'],
      ['pattern', 'malformed', 'true'],
      ['pattern', 'fail', 'false'],
      ['malformed', 'brief', 'false'],
      ['malformed', 'fail', 'true'],
      ['check', 'fail', 'false'],
      ['brief', 'note'],
      ['note', 'finish'],
    ],
  );
}

export async function operators({ relay, until, press, saved, shot, device, conn }) {
  assert.match(relay.origin, /^http:\/\/127\.0\.0\.1:\d+$/);
  const list = async () => (await device.call('v1/workflows/list', { since: 0 })).docs;
  assert.equal((await list()).length, 0);
  assert.equal(saved().chats.length, 0);
  const install = async (body) => {
    const id = randomUUID();
    const result = await device.call(
      'v1/workflows/' + id,
      { kind: 'definition', body, expected: null, events: [] },
      'PUT',
    );
    assert.equal(result.ok, true);
    return id;
  };
  const read = async (id) => {
    const { docs } = await device.call('v1/workflows/read', { ids: [id], events: { [id]: 0 } });
    return runSchema.parse(docs[0].body);
  };
  const drive = async (body, count, key) => {
    const owner = await install(body);
    await until(
      (s) => s.workflows?.count === count && s.controls['flow-item-0'],
      'Host receives ' + key,
      30000,
    );
    await press('flow-item-0');
    await until(
      (s) =>
        s.workflows?.editing &&
        s.workflows.steps === body.graph.nodes.length &&
        !s.workflows.issues &&
        s.controls['flow-run'],
      'Open ' + key,
    );
    await shot(key + '-graph');
    await press('flow-run');
    await press('flow-confirm');
    let id;
    const end = Date.now() + 80000;
    while (Date.now() < end) {
      const docs = await list();
      id = docs.find((d) => d.kind === 'run' && d.definitionId === owner)?.id;
      if (id) {
        const result = await read(id);
        if (result.status === 'failed') {
          const failure = result.activations.find((s) => s.status === 'failed');
          throw Error(
            key + ' step ' + failure?.nodeId + ' failed: ' + (failure?.error ?? result.detail),
          );
        }
        if (result.status === 'completed') {
          await until(
            (s) => s.workflows?.status === 'completed' && !s.saving && !s.running,
            'Commit ' + key,
          );
          await shot(key + '-result');
          return [id, result];
        }
      }
      await pause(170);
    }
    const state = id ? await read(id) : null;
    throw Error(
      key +
        ' still pending ' +
        JSON.stringify(state?.activations.map((a) => [a.nodeId, a.status, a.wait])),
    );
  };
  await press('nav-workflow');
  const screen = manual(
    'Make a screen',
    [
      [
        'make',
        'screen',
        { provider: 'codex', connectionId: conn.id, screenTitle: 'Locations', spec: '[screen]' },
      ],
      ['done', 'end', { output: '{{make.output}}' }],
    ],
    [
      ['start', 'make'],
      ['make', 'done'],
    ],
  );
  const [, first] = await drive(screen, 1, 'screen');
  const screenId = first.output;
  assert.match(screenId, /^[0-9a-f-]{36}$/i);
  assert.equal(first.activations[1].output.json.id, screenId);
  assert.equal(saved().chats[0].messages[1].screens.at(-1).id, screenId);
  const child = await install(
    manual(
      'Count destination',
      [['say', 'end', { output: 'Visited {{input.city}}' }]],
      [['start', 'say']],
    ),
  );
  await pause(20);
  const [id, result] = await drive(operations(child, screenId, conn), 4, 'operators');
  assert.equal(result.output, 'Codex answer. Visited Paris (3).');
  const activations = (key) => result.activations.filter((a) => a.nodeId === key);
  const output = (key) => activations(key)[0].output;
  assert.equal(output('latest').text, 'Codex answer');
  assert.equal(output('ask_agent').ref.conversationId, output('more').ref.conversationId);
  assert.notEqual(output('ask_agent').ref.messageId, output('more').ref.messageId);
  const chat = saved().chats.find((c) => c.id === output('ask_agent').ref.conversationId);
  assert.deepEqual(
    chat.messages.filter((m) => m.role === 'user').map((m) => [m.sentBy, m.blocks[0].text]),
    [
      ['workflow', 'Tell me about Paris.'],
      ['workflow', 'Continue in Paris.'],
    ],
  );
  for (const key of ['command', 'write', 'load'])
    assert.deepEqual(output(key).json, { city: 'Paris' });
  for (const key of ['write_tree', 'read_tree']) {
    assert.equal(JSON.stringify(output(key).json), encodedBranch);
    assert.equal(JSON.stringify(JSON.parse(output(key).text)), encodedBranch);
  }
  assert.equal(output('clear_tree').json, null);
  assert.equal(output('after_clear').text, '');
  assert.equal(output('after_clear').json, undefined);
  assert.equal(output('count').json.count, 3);
  assert.equal(output('nested').text, 'Visited Paris (3)');
  assert.equal(result.children.length, 1);
  const [nested] = result.children;
  assert.equal(nested.status, 'completed');
  const sub = await read(nested.runId);
  assert.equal(sub.parent.runId, id);
  assert.equal(sub.parent.activationId, nested.activationId);
  assert.equal(sub.inputs.city, 'Paris (3)');
  assert.equal(sub.output, 'Visited Paris (3)');
  assert.equal(activations('location').length, 3);
  assert.deepEqual(
    output('names').json.map((x) => JSON.parse(x)),
    ['Athens', 'Paris', 'London'].map((city, position) => ({ city, position })),
  );
  assert.equal(activations('join').length, 1);
  assert.deepEqual(output('join').json, [
    'Codex answer',
    'Visited Paris (3)',
    output('names').json,
  ]);
  assert.equal(activations('invalid')[0].attempts, 2);
  assert.equal(activations('invalid')[0].status, 'failed');
  assert.equal(output('invalid').port, 'error');
  assert.equal(output('invalid').text, 'The value is not valid JSON.');
  assert.equal(output('check').port, 'true');
  assert.equal(output('pattern').port, 'true');
  assert.equal(output('malformed').port, 'false');
  assert.equal(activations('fail').length, 0);
  assert.equal(activations('brief').length, 1);
  assert(result.alerts.some((a) => a.kind === 'notify' && a.text === 'Ready: Visited Paris (3)'));
  assert.equal((await list()).length, 6);
  console.log(
    'Paired workflow verified worker replies, command parameters, screen data and action, linked child, loop, merge, condition, wait, notice and end',
  );
}
