// Writes usage.json, the workspace the scenes of what accounts used stand over: months of replies of
// a few accounts whose limits climb with what they cost, and a chat for each state of the panel
// under the composer. Made at random from one seed, so it is the same each time:
//   node native/pictures/workspaces/usage.mjs
import { writeFileSync } from 'node:fs';

const NOW = Date.parse('2026-12-22T15:00:00.000Z');
const HOUR = 3600;
const DAY = 24 * HOUR;
const id = (n) => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`;
const iso = (seconds) => new Date(Math.round(seconds) * 1000).toISOString();

let state = 20261222;
const next = () => {
  state = (state + 0x6d2b79f5) >>> 0;
  let t = state;
  t = Math.imul(t ^ (t >>> 15), t | 1);
  t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const between = (from, to) => from + next() * (to - from);
const pick = (items) => items[Math.floor(next() * items.length)];
const cents = (value) => Math.round(value * 100) / 100;

const [computer, here] = [id(101), id(102)];
/** Where its chats work: in no project's folder. */
const location = { computerId: computer, environmentId: here, path: '' };
const accounts = [
  { id: id(111), name: 'Personal', provider: 'claude', purpose: 'personal' },
  { id: id(112), name: 'Codex', provider: 'codex', purpose: 'personal' },
  { id: id(113), name: 'Work', provider: 'claude', purpose: 'work' },
  { id: id(114), name: 'Lab', provider: 'gemini', purpose: 'work' },
  { id: id(115), name: 'Spare', provider: 'claude', purpose: 'work' },
];
const connections = accounts.map((account, n) => ({
  ...{ id: id(121 + n), environmentId: here, accountId: account.id },
  profile: n < 2 || n === 3 ? 'existing' : 'isolated',
}));
const [personal, codex, work, lab, spare] = connections.map((connection) => connection.id);
const accountOf = (connection) =>
  accounts[connections.findIndex((known) => known.id === connection)];

// ---- Months of replies ---------------------------------------------------------------------------

const models = {
  [personal]: ['claude-opus-5-5', 'claude-opus-5-5', 'claude-fable-5-2', 'claude-haiku-5-5'],
  [work]: ['claude-opus-5-5', 'claude-sonnet-5-5'],
  [codex]: ['gpt-6.3-astra', 'gpt-6.3-astra', 'gpt-6.2-sol'],
  [lab]: ['gemini-4-neon'],
};
const hoursOfDay = [11, 12, 13, 14, 14, 16, 17, 18, 19, 20, 21, 23, 1];
const now = NOW / 1000;
const made = [];
for (let day = 96; day >= 0; day--) {
  // Quieter on weekends, busier of late.
  const midnight = Math.floor(now / DAY) * DAY - day * DAY;
  const weekend = [0, 6].includes(new Date(midnight * 1000).getUTCDay());
  const count = Math.round(between(0, weekend ? 0.9 : 1.7) + (day < 9 ? between(1, 3) : 0));
  for (let n = 0; n < count; n++) {
    const connection = pick([personal, personal, personal, codex, codex, work, lab]);
    const model = pick(models[connection]);
    const start = midnight + pick(hoursOfDay) * HOUR + between(0, 3000);
    const end = start + (next() < 0.25 ? between(4000, 11_000) : between(40, 1800));
    if (end > now - 600) continue;
    const dear = model.includes('fable') ? 2.2 : model.includes('haiku') ? 0.08 : 1;
    made.push({ connection, model, start, end, cost: cents(between(0.4, 22) * dear) });
  }
}
made.sort((a, b) => a.start - b.start);

const limits = [
  { id: 'five_hour', label: '5-hour', long: 5 * HOUR, rate: 1.1 },
  { id: 'seven_day', label: 'Weekly', long: 7 * DAY, rate: 0.34 },
];
/** What an account's limits read at a moment, in whole points. */
function reading(connection, at) {
  return {
    checkedAt: Math.floor(at),
    windows: limits.map(({ id, label, long, rate }) => {
      const began = Math.floor(at / long) * long;
      let level = 0;
      for (const reply of made) {
        if (reply.connection !== connection || reply.start >= at || reply.end <= began) continue;
        const ran = Math.min(reply.end, at) - Math.max(reply.start, began);
        const line = reply.model.includes('fable') ? 1.8 : 1;
        level += (reply.cost * line * rate * ran) / Math.max(1, reply.end - reply.start);
      }
      const usedPercent = Math.min(100, Math.floor(level));
      return { id, label, usedPercent, resetsAt: iso(began + long) };
    }),
    ...{ balance: null, extraUsed: null, currency: null },
  };
}

let ids = 1000;
const newId = () => id(++ids);
const executionLabel = (connection) => `${accountOf(connection).name} · Desktop / Windows`;
const settingsOf = (connection, model = '') => ({
  ...{ provider: accountOf(connection).provider, model, reasoning: '', instructions: '' },
  connectionId: connection,
});

const history = Array.from({ length: 9 }, () => []);
const titles = ['Rework the parser', 'Garden planner', 'Release notes', 'Fix flaky tests'];
for (const [n, reply] of made.entries()) {
  const { connection, model, start, end, cost } = reply;
  const { provider } = accountOf(connection);
  const runId = newId();
  const durationMs = Math.round((end - start) * 1000);
  const usage = {
    ...{ revision: 1, scope: 'reply', model },
    ...{ input: Math.round(cost * 88_000), cachedInput: Math.round(cost * 61_000) },
    output: Math.round(cost * 8_800),
    ...(provider === 'claude' ? { costUsd: cost, costFrom: 0 } : {}),
    ...(provider === 'codex' ? { replyCredits: cents(cost * 22) } : {}),
  };
  // Now and then one told no cost.
  if (n % 23 === 7) delete usage.costUsd;
  history[n % history.length].push({
    ...{ id: newId(), role: 'assistant', blocks: [], status: 'complete', runId },
    ...{ createdAt: iso(start), durationMs, executionLabel: executionLabel(connection) },
    ...{ settings: settingsOf(connection), usage },
    ...(provider === 'gemini'
      ? {}
      : {
          accountUsage: {
            ...{ version: 1, revision: 2, runId },
            ...{ before: reading(connection, start), after: reading(connection, end) },
          },
        }),
    ...(now - start < 40 * DAY
      ? {
          timeSpent: {
            ...{ version: 1, revision: 1, runId },
            spent: { startup: 2000, thinking: durationMs - 2000 },
            timeline: { kinds: ['startup', 'thinking'], runs: [0, 2000, 1, durationMs - 2000] },
          },
        }
      : {}),
  });
}
const months = history.map((messages, n) => ({
  ...{ id: id(201 + n), title: titles[n % titles.length], archived: true, location },
  ...{ createdAt: messages[0].createdAt, updatedAt: messages.at(-1).createdAt },
  ...{ settings: messages.at(-1).settings, messages },
}));

// ---- The panel's states --------------------------------------------------------------------------

const asked = (text, at) => ({
  ...{ id: newId(), role: 'user', status: 'complete', createdAt: iso(at) },
  blocks: [{ type: 'markdown', text }],
});
/** A chat whose replies measured these contexts, and their account as `reads` has it. */
function filling(n, title, settings, contexts, reads) {
  const messages = contexts.flatMap((usage, at) => {
    const start = now - (contexts.length - at) * 900;
    const runId = newId();
    const observed = reads && {
      ...{ version: 1, revision: 2, runId },
      ...{ before: reads(at, start), after: reads(at + 1, start + 240) },
    };
    return [
      asked('Go on.', start - 5),
      {
        ...{ id: newId(), role: 'assistant', status: 'complete', runId },
        ...(observed ? { accountUsage: observed } : {}),
        blocks: [{ type: 'markdown', text: 'Done.' }],
        ...{ createdAt: iso(start), durationMs: 240_000, settings, promptTokensEstimate: 400 },
        executionLabel: executionLabel(settings.connectionId),
        usage: { revision: 1, scope: 'reply', output: 4200, ...usage },
      },
    ];
  });
  return {
    ...{ id: id(n), title, archived: false, settings, location, messages },
    ...{ createdAt: messages[0].createdAt, updatedAt: messages.at(-1).createdAt },
  };
}
const claude = (contextInput, more) => ({
  ...{ model: 'claude-fable-5-2', input: contextInput, cachedInput: contextInput - 9000 },
  ...{ contextInput, contextWindow: 400_000, compactWindow: 400_000, compactAt: 368_000 },
  ...{ costUsd: 1.84, costFrom: 0, cache: { at: iso(now - 600), ttl: 3600 } },
  ...more,
});
const astra = (contextInput) => ({
  ...{ model: 'gpt-6.3-astra', input: contextInput, cachedInput: contextInput - 20_000 },
  ...{ contextInput, contextWindow: 272_000 },
  ...{ own: { input: 61_000, output: 4200 }, sessionCredits: 1284.6125, sessionCostUsd: 51.3845 },
});
const fable = { ...settingsOf(personal, 'fable'), autoCompactTokens: 400_000 };
const opus = { model: 'claude-opus-5-5', compactWindow: undefined, compactAt: undefined };
/** The limits of the first account's bars as its replies moved them. */
const climbing = (step, at) => ({
  ...{ checkedAt: Math.floor(at), balance: null, extraUsed: null, currency: null },
  windows: [
    { id: 'five_hour', label: '5-hour', usedPercent: 12 + 3 * step, reset: 2.2 * HOUR },
    { id: 'seven_day', label: 'Weekly', usedPercent: 50 + 4 * step, reset: 2.4 * DAY },
    { id: 'fable-weekly', label: 'Fable weekly', usedPercent: 70 + 6 * step, reset: 2.4 * DAY },
  ].map(({ reset, ...limit }) => ({ ...limit, resetsAt: Math.round(now + reset) })),
});
const states = [
  filling(301, 'Nearly full', fable, [claude(286_000), claude(312_400), claude(341_250)], climbing),
  filling(302, 'Limit reached', settingsOf(codex, 'gpt-6.3-astra'), [
    ...[astra(88_000), astra(131_000), astra(176_500)],
  ]),
  filling(303, 'Last reported', settingsOf(work, 'opus'), [claude(52_300, opus)]),
  filling(304, 'Being checked', settingsOf(spare, 'opus'), [
    { model: 'claude-opus-5-5', input: 1200, contextInput: 23_400 },
  ]),
  filling(305, 'No limits', settingsOf(lab), [
    { model: 'gemini-4-neon', input: 9100, contextInput: 9100, contextWindow: 1_048_576 },
  ]),
];

// ---- What the accounts say -----------------------------------------------------------------------

const limit = (id, label, usedPercent, resetsIn, windowMinutes, more = {}) => ({
  ...{ id, label, usedPercent, resetsAt: Math.round(now + resetsIn), windowMinutes },
  ...{ model: null, bucket: 'claude', ...more },
});
const says = (connection, more) => ({
  ...{ provider: accountOf(connection).provider, connectionId: connection, checkedAt: now - 40 },
  ...{ context: null, detail: 'Fixture', credits: null, ...more },
});
const usage = {
  [personal]: says(personal, {
    windows: [
      limit('five_hour', '5-hour', 21.5, 2.2 * HOUR, 300),
      limit('seven_day', 'Weekly', 62, 2.4 * DAY, 10080),
      limit('fable-weekly', 'Fable weekly', 88, 2.4 * DAY, 10080, { model: 'fable' }),
    ],
    credits: {
      ...{ kind: 'claude', enabled: true, used: 12.5, limit: 100, currency: 'USD' },
      usedPercent: 12.5,
    },
  }),
  [codex]: says(codex, {
    windows: [
      limit('primary', '5-hour', 64, 3.1 * HOUR, 300, { bucket: 'codex' }),
      limit('secondary', 'Weekly', 100, 1.7 * DAY, 10080, { bucket: 'codex' }),
    ],
    credits: {
      ...{ kind: 'codex', balance: 1250.4687, hasCredits: true, unlimited: false },
      resetCredits: 2,
    },
  }),
  [work]: says(work, {
    checkedAt: now - 4000,
    windows: [
      limit('five_hour', '5-hour', 8, 0.9 * HOUR, 300),
      limit('seven_day', 'Weekly', 44, 4.6 * DAY, 10080),
    ],
    credits: {
      ...{ kind: 'claude', enabled: false, used: null, limit: null, currency: null },
      usedPercent: null,
    },
  }),
  [lab]: says(lab, { windows: [] }),
};
const levels = { reasoningLevels: ['low', 'high'], defaultReasoning: '' };
const opusAndFable = [
  { id: 'opus', name: 'Opus 5.5', ...levels },
  { id: 'fable', name: 'Fable 5.2', ...levels },
];
const signedIn = { installed: true, version: '2.1.340', auth: 'ready', location: null };
const every = [personal, codex, work, lab, spare];

const workspace = {
  version: 3,
  installation: { id: here, computerId: computer, name: 'Desktop', platform: 'windows' },
  fleet: {
    computers: [{ id: computer, name: 'Desktop' }],
    environments: [{ id: here, computerId: computer, name: 'Windows', platform: 'windows' }],
    ...{ accounts, connections },
  },
  preferences: {
    ...{ lastProvider: 'claude', modelByProvider: { claude: 'opus' }, reasoningByProvider: {} },
    connectionByProvider: { claude: personal, codex, gemini: lab },
    idleCompactTokens: 100_000,
  },
  accountColors: ['orange', 'teal', 'violet', 'blue', 'pink'].map((color, n) => ({
    ...{ accountId: accounts[n].id, color },
  })),
  conversations: [...states, ...months],
  accounts: {
    clis: ['codex', 'claude', 'gemini'].map((provider) => ({
      ...{ id: provider, detail: 'Signed in', ...signedIn },
    })),
    statuses: Object.fromEntries(
      every.map((connection) => {
        const { provider, name } = accountOf(connection);
        const account = `${name.toLowerCase()}@example.com`;
        return [connection, { id: provider, detail: 'Signed in', account, ...signedIn }];
      }),
    ),
    models: { [personal]: opusAndFable },
    usage,
    // The account whose reading fails, and the one whose first reading is under way.
    fails: { [work]: 'Claude Code did not answer within 30 seconds.' },
    waits: [spare],
  },
  answers: {
    list_models: {
      claude: opusAndFable,
      codex: [{ id: 'gpt-6.3-astra', name: 'GPT-6.3 Astra', ...levels }],
      gemini: [{ id: 'gemini-4-neon', name: 'Gemini 4 Neon', ...levels }],
    },
  },
};
const text = `${JSON.stringify(workspace)}\n`;
writeFileSync(new URL('usage.json', import.meta.url), text);
console.log(`${made.length} replies, ${text.length} bytes`);
