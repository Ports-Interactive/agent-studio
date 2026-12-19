// Synthetic chats and process samples for a fresh host fixture only.
import assert from 'node:assert/strict';
import { existsSync, readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';

const roster = {
  ui: 'Review the sidebar',
  app: 'Build desktop app',
  bench: 'Frame timing',
  game: 'Scene tests',
  land: 'Publish search',
  bridge: 'Run bridge tests',
  design: 'Check the layout',
  data: 'Generate fixtures',
  review: 'Check pull requests',
  docs: 'Documentation',
  engine: 'Engine changes',
  map: 'Measure startup',
  stats: 'Inspect results',
  tests: 'Update assertions',
  phone: 'Test touch controls',
  agent: 'Verify tool calls',
  seed: 'Restore test data',
  small: 'Compile libraries',
  free: 'Phone simulator',
  kit: 'Check components',
  models: 'Model picker',
};
const uuid = (i) => 'e3a5be10-2b03-48d5-8057-' + String(i).padStart(12, '0');
const ids = Object.fromEntries(Object.keys(roster).map((key, i) => [key, uuid(i + 1)]));
const origin = 1770000000000;

export function capacityFixture(now = Date.now()) {
  const source = (name) =>
    JSON.parse(
      readFileSync(
        new URL('../../../capacity/tests/fixtures/' + name + '.json', import.meta.url),
        'utf8',
      ),
      (key, value) => {
        if (['conversationId', 'from', 'to', 'chat'].includes(key)) return ids[value] ?? value;
        if (key === 'waiting' && Array.isArray(value)) return value.map((id) => ids[id] ?? id);
        if (typeof value === 'number' && value > 1.7e12 && value < 1.8e12)
          return value + now - origin;
        return value;
      },
    );
  const resources = source('resources');
  const history = source('history');
  const snapshot = source('snapshot');
  const gib = 2 ** 30;
  resources.history = Array.from({ length: 181 }, (_, i) => [
    now - (180 - i) * 2500,
    50 + 12 * Math.sin(i / 7) + 11 * Math.sin(i / 3.5) + 6 * Math.sin(i / 0.7),
    17 + 6 * Math.sin(i / 7) + 7 * Math.sin(i / 2.2),
    Math.round(gib * (22 + Math.sin(i / 13) + i / 60)),
    Math.round(gib * (6 + Math.sin(i / 7) + i / 80)),
    35 + 14 * Math.sin(i / 5) + 11 * Math.sin(i / 2) + 4 * Math.sin(i / 0.73),
    10 + 4 * Math.sin(i / 5) + 2 * Math.sin(i / 2),
  ]);
  return { ids, roster, snapshot, resources, history };
}

export function stageCapacity(profile) {
  assert(existsSync(join(profile, '.studio-qa')), 'Fresh host test profile required');
  const path = join(profile, 'workspace.json');
  const index = JSON.parse(readFileSync(path, 'utf8'));
  assert.equal(index.version, 4);
  assert.equal(index.chats.length, 0);
  const folder = join(profile, 'chats');
  mkdirSync(folder, { recursive: true });
  const now = Date.now();
  const fixture = capacityFixture(now);
  const connection = index.rest.fleet.connections[0];
  const env = index.rest.fleet.environments.find((e) => e.id === connection.environmentId);
  const location = { computerId: env.computerId, environmentId: env.id, path: '' };
  const settings = {
    provider: 'codex',
    model: 'fixture',
    reasoning: 'medium',
    instructions: '',
    connectionId: connection.id,
  };
  for (const [i, [key, title]] of Object.entries(roster).entries()) {
    const id = ids[key];
    const at = new Date(now - 140000 - i * 650000).toISOString();
    const chat = {
      id,
      title,
      settings,
      location,
      createdAt: at,
      updatedAt: at,
      messages: [
        {
          id: uuid(100 + i),
          role: 'user',
          createdAt: at,
          status: 'complete',
          blocks: [{ type: 'markdown', text: title + '.' }],
        },
        {
          id: uuid(200 + i),
          role: 'assistant',
          settings,
          runId: uuid(300 + i),
          createdAt: at,
          status: 'complete',
          blocks: [{ type: 'markdown', text: 'I checked the latest changes.' }],
        },
      ],
    };
    const file = id + '.1.json';
    const data = JSON.stringify(chat);
    writeFileSync(join(folder, file), data, { flag: 'wx' });
    index.chats.push({ id, file, bytes: Buffer.byteLength(data) });
  }
  writeFileSync(path, JSON.stringify(index));
  const reservations = join(profile, 'reservations');
  mkdirSync(reservations, { recursive: true });
  writeFileSync(
    join(reservations, 'history.jsonl'),
    fixture.history.map((v) => JSON.stringify(v) + '\n').join(''),
    { flag: 'wx' },
  );
  return fixture;
}
