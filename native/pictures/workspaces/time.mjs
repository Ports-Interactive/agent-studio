// Writes time.json, the chats the scenes of time reports are of: one whose first reply took two hours
// over a plan, with sub-agents, waits and measurements, one that recorded nothing, and one of many
// replies. Made at random from one seed, so it is the same each time:
//   node native/pictures/workspaces/time.mjs
import { writeFileSync } from 'node:fs';

const NOW = Date.parse('2026-12-22T15:00:00.000Z');
const id = (n) => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`;

let state = 20261223;
const next = () => {
  state = (state + 0x6d2b79f5) >>> 0;
  let t = state;
  t = Math.imul(t ^ (t >>> 15), t | 1);
  t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const between = (from, to) => Math.round(from + next() * (to - from));
const pick = (items) => items[Math.floor(next() * items.length)];
const [SECOND, MINUTE] = [1000, 60_000];

let ids = 5000;
const newId = () => id(++ids);
let at = NOW - 9 * 60 * MINUTE;
const iso = (ms) => new Date(ms).toISOString();

const asked = (text) => ({
  ...{ id: newId(), role: 'user', status: 'complete', createdAt: iso(at) },
  blocks: [{ type: 'markdown', text }],
});
const settings = {
  ...{ provider: 'claude', model: 'opus', reasoning: 'high', instructions: '' },
  connectionId: id(121),
};

/** A reply as its computer kept the time of it, event by event. */
class Reply {
  constructor() {
    this.runId = newId();
    this.runs = [];
    this.kinds = [];
    this.blocks = [];
    this.steps = [];
    this.notes = [];
    this.groups = [];
    this.at = 0;
    this.requests = 0;
    this.calls = 0;
  }
  spend(kind, ms) {
    let place = this.kinds.indexOf(kind);
    if (place < 0) place = this.kinds.push(kind) - 1;
    this.runs.push(place, ms);
    this.at += ms;
  }
  step(title) {
    this.steps.push(title ? { at: this.at, title } : { at: this.at });
  }
  note(text) {
    const note = `note-${this.notes.length + 1}`;
    this.notes.push({ at: this.at, id: note });
    this.blocks.push({ type: 'activity', text, progress: { id: note, revision: 1 } });
    this.spend('writing', between(2, 14) * SECOND);
  }
  think() {
    this.requests++;
    this.spend('waiting', between(1200, 6000));
    this.spend('thinking', between(3, 50) * SECOND);
  }
  tool(fields, more = {}) {
    this.blocks.push({
      ...{ type: 'activity', text: fields.name },
      tool: {
        ...{ id: `call-${++this.calls}`, revision: 1, category: 'tool', status: 'complete' },
        ...{ facts: [], sources: [], agents: [], ...fields, ...more },
      },
    });
  }
  /** Something it ran, written first. */
  run(kind, fields, [least, most], write = between(800, 6000)) {
    const startMs = this.at;
    this.spend('calls', write);
    const own = between(least, most);
    this.spend(kind, own);
    this.tool(fields, { startMs, elapsedMs: write + own, writeMs: write });
  }
  command(command, seconds, more = {}) {
    const fields = { name: 'Bash', command, commandRun: true, ...more };
    this.run('commands', fields, [seconds * 700, seconds * 1300]);
  }
  /** Sub-agents side by side, whose own calls ran while it waited. */
  agents(list) {
    const startMs = this.at;
    this.spend('calls', 9000);
    const longest = Math.max(...list.map(({ minutes }) => minutes ?? 0));
    const agents = list.map(({ minutes, name, calls = 0, ...agent }, n) => {
      const agentId = `agent-${this.calls}-${n}`;
      const began = startMs + 9000 + n * 700;
      for (let call = 0; call < calls; call++)
        this.tool(
          { name: 'Read', operation: 'read', path: `C:\\work\\parser\\src\\part${call}.ts` },
          {
            parentId: agentId,
            startMs: began + call * 21_000 + 4000,
            elapsedMs: between(2000, 19_000),
            ...(call % 9 === 5 ? { status: 'error' } : {}),
          },
        );
      return {
        ...{ id: agentId, name, status: 'complete', ...agent },
        ...(minutes ? { startMs: began, elapsedMs: Math.round(minutes * MINUTE) } : {}),
      };
    });
    this.tool({ category: 'agent', name: 'Agents', agents }, { startMs });
    this.spend('agents', Math.round(longest * MINUTE));
  }
  release(verdict, beside) {
    const facts = [{ label: 'Measurement', value: verdict }];
    if (beside) facts.push({ label: 'Ran beside', value: beside });
    this.tool({ name: 'Release the computer', operation: 'pc', facts }, { elapsedMs: 180 });
  }
  message(more = {}) {
    const spent = {};
    for (let index = 0; index < this.runs.length; index += 2) {
      const kind = this.kinds[this.runs[index]];
      spent[kind] = (spent[kind] ?? 0) + this.runs[index + 1];
    }
    const createdAt = iso(at);
    at += this.at + between(1, 9) * MINUTE;
    return {
      ...{ id: newId(), role: 'assistant', status: 'complete', createdAt, runId: this.runId },
      ...{ settings, executionLabel: 'Personal · Desktop / Windows' },
      blocks: [...this.blocks, { type: 'markdown', text: 'Done.' }],
      durationMs: this.at,
      timeSpent: {
        ...{ version: 1, revision: 9, runId: this.runId, spent, requests: this.requests },
        ...(more.retries ? { retries: more.retries } : {}),
        timeline: { kinds: this.kinds, runs: this.runs },
        ...(this.steps.length ? { steps: this.steps } : {}),
        ...(this.notes.length ? { notes: this.notes } : {}),
      },
      ...more.message,
    };
  }
}

const read = (name) => ({
  name: 'Read',
  operation: 'read',
  path: `C:\\work\\parser\\src\\${name}`,
});
const edit = (name) => ({
  name: 'Edit',
  operation: 'edit',
  path: `C:\\work\\parser\\src\\${name}`,
});
const files = ['lexer.ts', 'tokens.ts', 'parser.ts', 'ast/nodes.ts', 'ast/visitor.ts', 'errors.ts'];

// ---- Two hours over a plan -----------------------------------------------------------------------

const long = new Reply();
long.spend('startup', 2400);
long.think();
long.note('I will read what is there first.');
long.step('Read how the lexer and the parser share their tokens');
for (let n = 0; n < 9; n++) {
  long.think();
  long.run('tools', read(files[n % files.length]), [900, 4200], 700);
  if (n % 3 === 1) long.command('rg -n "nextToken|peekToken" src --glob "*.ts"', 3);
}
long.note('**The tokens are read twice**: once to find the ends of blocks.');
long.agents([
  { name: 'Explore the callers', task: 'Find who calls peekToken.', minutes: 6.4, calls: 14 },
  { name: 'Explore the tests', task: 'List what the tests cover.', minutes: 4.1, calls: 9 },
  { name: 'Look for other parsers', minutes: 2.2, calls: 3, status: 'error' },
]);
long.step('Write the parser in a single pass over the tokens');
for (let n = 0; n < 12; n++) {
  long.think();
  long.run('tools', edit(files[(n * 5) % files.length]), [300, 1900], between(4, 40) * SECOND);
  if (n % 2)
    long.command('npx tsc --noEmit -p tsconfig.json', 24, n === 7 ? { status: 'error' } : {});
  if (n % 4 === 3) long.command('npm test -- parser', 95);
}
long.note('## The tests pass\nbut two of them are slower.');
long.spend('compaction', 52_000);
long.step('Measure it beside the old one');
long.think();
long.spend('held', 4.2 * MINUTE);
long.spend('slot', 1.6 * MINUTE);
for (let n = 0; n < 3; n++)
  long.command('node scripts/bench.mjs --rounds 40 --only parser,lexer', 210);
long.release('Clean');
long.release(
  'Ran beside other heavy work',
  'another chat ran `cargo build --release --features pictures,checks` for 3m 4s\nprograms of yours (chrome.exe)',
);
long.note('- It is **2.4 times** as fast.');
long.step();
long.think();
long.spend('user', 6.5 * MINUTE);
long.step('Write the parser in a single pass over the tokens');
for (let n = 0; n < 5; n++) {
  long.think();
  long.run('tools', edit(files[n]), [300, 1900], between(4, 22) * SECOND);
  long.command('npx vitest run src/parser.test.ts src/lexer.test.ts src/errors.test.ts', 41);
}
long.agents([
  { name: 'Review the change', task: 'Read the change for bugs.', minutes: 7.3, calls: 21 },
  { name: 'Check the errors', minutes: 3.6, calls: 5, status: 'cancelled' },
  { name: 'Read the old issues', minutes: 1.4, calls: 2 },
  { name: 'Try the fuzzer', status: 'running', background: true },
  { name: 'Compare the trees', minutes: 0.9, calls: 1 },
  { name: 'Port the docs', minutes: 0.4 },
]);
long.step('Fix what the review found, and tidy up');
for (let n = 0; n < 7; n++) {
  long.think();
  if (n % 3) long.run('tools', edit(files[n % 6]), [300, 1500], between(3, 28) * SECOND);
  else
    long.run(
      'tools',
      { name: 'Write', operation: 'write', path: `C:\\work\\parser\\docs\\pass-${n}.md` },
      [300, 900],
      between(30, 75) * SECOND,
    );
  long.command(
    pick(['npx prettier --write src docs', 'git diff --stat', 'npx eslint src --max-warnings 0']),
    between(2, 9),
  );
}
long.note('Now everything at once.');
long.command('docker compose up --build --wait fuzzer', 74);
long.command('npm run verify && node scripts/release-notes.mjs --since v2.3.0 --write', 340);
long.spend('background', 2.8 * MINUTE);
long.command('git add -A && git commit -m "Read each file once"', 3);
long.command('gh pr create --fill --base main', 6);
long.command('curl -sSf https://example.com/status.json -o status.json', 4);
long.spend('turn', 45_000);
long.command('git push', 5);
long.spend('hooks', 1800);
long.note('1. Done: the parser reads each file once.');

// ---- What the others of its chat were ------------------------------------------------------------

const notes = new Reply();
notes.spend('startup', 1900);
notes.think();
for (const text of [
  '**Reading** the changes since the last release.',
  'Now the notes themselves.',
  'They are too long; cutting them down.',
]) {
  notes.note(text);
  for (let n = 0; n < 4; n++) {
    notes.think();
    notes.run('tools', edit(`../notes/${n}.md`), [400, 2000], between(5, 60) * SECOND);
  }
}
const cut = new Reply();
cut.spend('startup', 2100);
cut.think();
cut.command('npm run build', 80);
cut.think();

const parser = [
  asked('Rework the parser so that it reads each file once, and keep every test passing'),
  long.message({ retries: 3 }),
  asked('## Now the release notes\nas short as the last ones'),
  notes.message(),
  asked('Why did that take so long?'),
  new Reply().message({ message: { durationMs: 45_000, timeSpent: undefined } }),
  asked('Go on.'),
  new Reply().message({ message: { durationMs: undefined, timeSpent: undefined } }),
  asked(
    'Build the whole of it again with the flags the continuous integration uses, then tell me which of the packages grew, by how much, and what in them did',
  ),
  cut.message({ message: { durationMs: cut.at + 95_000 } }),
];

// ---- Many replies --------------------------------------------------------------------------------

const requests = [
  'Fix the next one',
  'And the one after that',
  'Try it on Linux',
  'Go on',
  'Undo that',
];
const many = Array.from({ length: 90 }, (_, n) => {
  const reply = new Reply();
  reply.spend('startup', between(900, 2600));
  reply.think();
  if (n % 4) reply.command(pick(['npm test', 'cargo check', 'git status']), between(4, 160));
  if (n % 11 === 3) reply.spend('user', between(20, 200) * SECOND);
  return [asked(pick(requests)), reply.message()];
}).flat();

const chat = (n, title, messages) => ({
  ...{ id: id(n), title, archived: false, settings, messages },
  ...{ createdAt: messages[0].createdAt, updatedAt: messages.at(-1).createdAt },
  location: { computerId: id(101), environmentId: id(102), path: 'C:\\work\\parser' },
});
const nothing = [
  asked('What is the capital of Portugal?'),
  new Reply().message({ message: { durationMs: undefined, timeSpent: undefined } }),
];
const workspace = {
  version: 3,
  installation: { id: id(102), computerId: id(101), name: 'Desktop', platform: 'windows' },
  fleet: {
    computers: [{ id: id(101), name: 'Desktop' }],
    environments: [{ id: id(102), computerId: id(101), name: 'Windows', platform: 'windows' }],
    accounts: [{ id: id(111), name: 'Personal', provider: 'claude', purpose: 'personal' }],
    connections: [{ id: id(121), environmentId: id(102), accountId: id(111), profile: 'existing' }],
  },
  preferences: { lastProvider: 'claude', modelByProvider: {}, reasoningByProvider: {} },
  conversations: [
    chat(401, 'A parser that reads each file once', parser),
    chat(402, 'A quick question', nothing),
    chat(403, 'One small fix after another', many),
  ],
};
const text = `${JSON.stringify(workspace)}\n`;
writeFileSync(new URL('time.json', import.meta.url), text);
console.log(`${Math.round(long.at / MINUTE)} minutes, ${long.calls} calls, ${text.length} bytes`);
