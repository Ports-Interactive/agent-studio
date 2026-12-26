// What the app's own time report (src-tauri/core/src/time_report, which agents read) is compared with:
// what Copy report answers for every kind of call there is and for chats made at random. Recorded
// beside the app's, where a change of the rules shows as a difference:
//   UPDATE_TIME_REPORT_CASES=1 npx vitest run src/lib/time-report-cases.test.ts
//
// Opt-in: many more of them.
//   TIME_REPORT_CASES_OUT=<file.jsonl> npx vitest run src/lib/time-report-cases.test.ts
//   TIME_REPORT_CASES=<file.jsonl> cargo test --manifest-path src-tauri/Cargo.toml -p agent-studio-core time_report::differential -- --ignored
import { readFileSync, writeFileSync } from 'node:fs';
import { expect, test } from 'vitest';
import type { ToolActivity } from './activity';
import type { Message } from './domain';
import { timeReport, timeReportMarkdown } from './time-report';

const recorded = new URL('../../src-tauri/core/src/time_report/cases.jsonl', import.meta.url);

/** A seeded generator, so a run can be made again. */
function random(seed: number) {
  let state = seed >>> 0;
  const next = () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const below = (n: number) => Math.floor(next() * n);
  const pick = <T>(items: readonly T[]): T => items[below(items.length)];
  return { below, pick, chance: (p: number) => next() < p };
}
type Random = ReturnType<typeof random>;

const commands = [
  ...['npm test -- --run', 'npm run test:unit', 'npx vitest run src/lib', 'uv run pytest'],
  ...['cargo test -p core', 'go test ./...', 'gradlew test', 'python -m pytest -q', 'vite build'],
  ...[
    'FOO=1 npm run build',
    'npm run verify',
    'cargo build --release',
    'msbuild a.sln',
    'yarn tsc',
  ],
  ...['pnpm lint', 'npx --yes prettier --check .', 'cargo clippy -- -D warnings', 'ruff check'],
  ...['git status --short', 'cd /repo && git log --oneline', '& "C:\\Git\\bin\\git.exe" diff'],
  ...[
    'git grep x',
    'gh pr view 12',
    'npm ci',
    'npm',
    'pnpm add x',
    'python -m pip list',
    'uv sync',
  ],
  ...['yarn dev', 'npm start', 'npx vite', 'tauri dev', 'python -m http.server', 'npx', 'npx -y'],
  ...['node scripts/a.mjs', 'node --test', 'deno test', 'bun x eslint .', 'npm exec -- jest'],
  ...[
    'docker compose up -d',
    'kubectl get pods',
    'curl -s https://example.com',
    'iwr x',
    'ssh vps ls',
  ],
  ...['Get-ChildItem -Recurse | Select-Object -First 5', 'ls -la', 'Test-Path a', 'pwd; ls'],
  ...['Get-Content -Raw a.md', 'sed -n 1,80p a.ts', "sed -i 's/a/b/' a.ts", 'cat a | head -5'],
  ...['rg -n "a|b" src', 'Select-String x', 'Remove-Item -Recurse build', 'mkdir -p out', 'mv a b'],
  ...['tee out.txt', 'Set-Content a b', 'Get-Process x', 'taskkill /PID 1', 'sleep 5', 'timeout 5'],
  ...[
    'timeout 60 npm test',
    'sudo apt-get install jq',
    'claude -p "hi"',
    'codex exec',
    './configure',
  ],
  ...['$env:NODE_ENV = "test"; npx vitest', 'echo "---" && git status', 'echo hello', 'export A=1'],
  ...['cat <<EOF > a.txt\nhello\nEOF', '\n\n  make all  \n', 'echo `done` ``x``', 'A=1 B=2', '   '],
  // What only looks, by all it does, and what does more.
  "cd /repo/src && sed -n '95,330p' lib/story/items.rs | cut -c1-200",
  'cat src/a.ts src/b/mod.rs C:/work/c/mod.rs; grep -rn "x|y" src docs | head -20',
  'for f in a.rs b.rs; do echo "== $f"; sed -n 1,50p src/$f; done',
  'git diff --stat main -- src\ngit log --oneline -5',
  'cat $FILE',
  'Get-Content C:\\work\\notes.md | Select-Object -First 20',
  'cd C:/work/one && npm run build > out.log; tail -5 out.log',
  'node "C:/Users/me/.codex/hooks/claude/hook.cjs" --record 3f\r\nGet-Content notes.txt',
  "& 'node.exe' C:\\me\\hook\\one.js",
  'nodemon src/hooks/index.js && npx playwright test tests/a.spec.ts',
];

type Call = Partial<ToolActivity>;
const facts = (label: string, value: string) => ({ facts: [{ label, value }] });
/** Every kind of call but those of commands, sub-agents and hooks. */
const other: (Call | string)[] = [
  { name: 'Run command', operation: 'command', command: 'npm test', detail: 'Run the tests' },
  { name: 'Run command', operation: 'command', command: 'git log\nnpm test', detail: '' },
  { name: 'Run command', detail: 'An older one, described' },
  { name: 'Bash' },
  { name: 'Bash', commandRun: true, command: '' },
  { name: 'View image', operation: 'viewImage', path: 'C:\\work\\shots\\home.png' },
  { name: 'view_image', path: '/tmp/shot.png' },
  { name: 'Generate image', operation: 'generateImage', ...facts('Prompt', 'A fox | in ink') },
  { name: 'Skill: verify', category: 'skill', detail: 'Skill invocation reported by Claude.' },
  { name: 'Read skill file', category: 'skill', operation: 'read', path: 'C:/skills/SKILL.md' },
  { name: 'Read', operation: 'read', path: 'c:/WORK/src/app.ts' },
  { name: 'Read', operation: 'read', path: './notes.txt' },
  { name: 'Read file', path: '//server/share/a.rs' },
  { name: 'Read', operation: 'read', command: 'cat a.txt' },
  { name: 'Shell read', operation: 'read', command: 'cat b.txt', commandRun: true },
  { name: 'Monitor', operation: 'monitor', detail: 'CI', command: 'gh run watch\nsecond' },
  { name: 'Monitor', operation: 'monitor' },
  { name: 'Run command', detail: 'See how it begins', command: 'head -20 a.rs', commandRun: true },
  { name: 'Run command', operation: 'command', shell: 'cmd', command: 'type a.txt' },
  { name: 'Run command', command: 'cat C:\\work\\a.md', shell: 'powershell', commandRun: true },
  { name: 'List files', operation: 'glob', command: 'ls src', commandRun: true, path: 'src' },
  { name: 'Read file', operation: 'read', command: 'npm t; cat a', commandRun: true, path: 'a' },
  { name: 'Write', operation: 'edit', path: 'C:\\work\\new.ts' },
  { name: 'Edit files', operation: 'edit', ...facts('Files', 'C:\\work\\a.ts\nC:\\work\\b.ts\nc') },
  { name: 'Edit files', operation: 'edit', ...facts('Files', 'C:/elsewhere/a.ts') },
  { name: 'NotebookEdit', path: '/n.ipynb' },
  { name: 'MultiEdit' },
  { name: 'Find files', operation: 'glob', query: '**/*.ts', path: '/repo' },
  { name: 'Search file contents', operation: 'grep', query: 'a | `b`' },
  { name: 'WebSearch', category: 'search', query: 'where time goes' },
  {
    name: 'Open web page',
    category: 'search',
    query: 'asked',
    sources: [{ title: 'Docs', url: 'https://example.com/docs' }],
  },
  { name: 'Open web page', category: 'search', query: 'https://example.com' },
  { name: 'Message agent', operation: 'sendMessage', detail: 'Reviewer' },
  { name: 'Message', operation: 'receivedMessage', detail: 'From a chat' },
  { name: 'Rest', operation: 'rest', detail: 'Look at the build again' },
  { name: 'List agents', operation: 'listAgents', detail: '2 agents' },
  { name: 'Search tools', operation: 'toolSearch', query: 'select:time_report' },
  ...['Wait for background tasks', 'TodoWrite', 'TaskCreate', 'TaskUpdate', 'studio_update_plan'],
  ...['EnterPlanMode', 'ExitPlanMode', 'AskUserQuestion', 'studio_ask_user'],
  ...['mcp__agent_studio__studio_ask_user', 'await_background_tasks', 'Wait for the computer'],
  { name: 'Workflow', detail: 'audit' },
  { name: 'Run a workflow', operation: 'workflow' },
  { name: 'Wait for a workflow run', operation: 'workflowWait' },
  { name: 'Start a chat', operation: 'chat', detail: 'Review of the diff' },
  { name: 'Wait for chats', operation: 'chatWait' },
  { name: 'Read the time report', operation: 'timeReport' },
  ...['visualize', 'mcp__agent_studio__visualize', 'send_files', 'mcp__agent_studio__send_files'],
  ...['compare_files', 'mcp__agent_studio__compare_files', 'list_screens', 'read_screen'],
  { name: 'show_artifact', detail: 'Release dashboard' },
  { name: 'mcp__agent_studio__show_artifact' },
  { name: 'mcp__agent_studio__save_screen', detail: 'Deploys' },
  { name: 'mcp__agent_studio__list_mcp_tools', detail: 'linear' },
  { name: 'call_mcp_tool', detail: 'Application tool call reported by Codex.' },
  ...[
    ...['publish', 'list', 'read', 'open', 'delete', 'pin', 'unpin', 'list_files', 'read_file'],
    ...['list_types', 'describe_type', 'quickstart', 'comments', 'reply', 'resolve', 'read_db'],
    ...['write_db', 'later'],
  ].map((action) => ({ name: 'Artifact', operation: `artifact:${action}`, detail: 'A page' })),
  { name: 'ArtifactComments' },
  { name: 'ArtifactData', operation: 'other' },
  { name: 'mcp__claude-artifacts__publish_files', operation: 'artifact:publish', detail: 'B' },
  { name: 'mcp__claude-artifacts__guide' },
  { name: 'mcp__linear__save_issue', query: 'not shown' },
  { name: 'mcp__a___b' },
  { name: 'mcp__broken' },
  { name: 'Connected tool: fetch', ...facts('Connection', 'docs') },
  { name: 'Connected tool: alone' },
  { name: 'Release the computer', operation: 'pc', ...facts('Measurement', 'Clean') },
  {
    name: 'Release the computer',
    operation: 'pc',
    facts: [
      { label: 'Measurement', value: 'Ran beside other heavy work' },
      { label: 'Ran beside', value: 'another chat ran `npm test`\nprograms of yours | more' },
    ],
  },
  { name: 'Something later', query: 'a query', path: '/p', detail: 'a detail' },
  { name: 'Something later', path: '/repo/inside.txt', detail: 'a detail' },
  { name: 'Something later', detail: 'a  spaced\n detail' },
  { name: 'Something later' },
];
const others = other.map((call): Call => (typeof call === 'string' ? { name: call } : call));

const record = (id: string, call: Call) => ({
  type: 'activity',
  text: call.name ?? 'Run command',
  tool: {
    ...{ id, category: 'tool', name: 'Run command', status: 'complete', sources: [] },
    ...call,
  },
});
const user = (id: string, ...texts: string[]) => ({
  ...{ id, role: 'user', status: 'complete', createdAt: '' },
  blocks: texts.map((text) => ({ type: 'markdown', text })),
});
const answer = (id: string, fields: object, blocks: object[]) => ({
  ...{ id, role: 'assistant', status: 'complete', createdAt: '', runId: id },
  ...fields,
  blocks,
});

function saved(messages: object[], folder: string | undefined, rows: number) {
  const title = 'A | chat\nof two lines';
  const scope = 'Whole chat';
  const report = timeReport(messages as unknown as Message[], { folder });
  const markdown = timeReportMarkdown(report, { title, scope, rows });
  return { title, scope, rows, folder, messages, markdown };
}

/** One reply that made each of these calls, long enough for a row of its own. */
function everyCall(calls: Call[], folder?: string) {
  const blocks = calls.map((call, at) =>
    record(`t${at}`, {
      elapsedMs: 5000 + 1000 * at,
      ...(at % 7 ? {} : { writeMs: 3500 }),
      ...call,
    }),
  );
  return saved([user('u', 'Everything'), answer('a', { durationMs: 9e6 }, blocks)], folder, 1000);
}

const kinds = [
  ...['agents', 'background', 'calls', 'commands', 'compaction', 'held', 'hooks', 'later-kind'],
  ...['other', 'resting', 'slot', 'startup', 'thinking', 'tools', 'turn', 'user', 'waiting'],
  'writing',
];

/**
 * Where a reply's time went, as its computer keeps it: kinds in the order of their names. The first
 * version has no time of reading, which its report tells by its calls.
 */
function someTime(r: Random, durationMs: number, notes: number) {
  const version = r.pick([1, 2]);
  const known = version === 1 ? kinds : [...kinds, 'reading', 'reading'];
  const named: string[] = [];
  const runs: number[] = [];
  let left = durationMs;
  for (let n = 2 + r.below(14); n > 0 && left > 0; n--) {
    const ms = n === 1 ? left : Math.min(left, r.below(Math.ceil((2 * left) / n)));
    const kind = r.pick(known);
    if (!named.includes(kind)) named.push(kind);
    runs.push(named.indexOf(kind), ms);
    left -= ms;
  }
  const spent = Object.fromEntries(
    [...named]
      .sort()
      .map((kind) => [
        kind,
        runs.reduce((sum, ms, at) => sum + (at % 2 && named[runs[at - 1]] === kind ? ms : 0), 0),
      ]),
  );
  const marks = (count: number) =>
    Array.from({ length: count }, () => r.below(durationMs * 1.1)).sort((a, b) => a - b);
  return {
    ...{ version, revision: 1, runId: 'r', spent },
    ...(r.chance(0.9) ? { requests: r.pick([1, r.below(40), 1000 + r.below(9000)]) } : {}),
    ...(r.chance(0.2) ? { retries: 1 + r.below(1200) } : {}),
    ...(r.chance(0.9) ? { timeline: { kinds: named, runs } } : {}),
    ...(r.chance(0.7)
      ? {
          steps: marks(r.below(6)).map((at) => ({
            at,
            ...(r.chance(0.85) ? { title: r.pick(['Read it', 'Write | it', 'Check it', '']) } : {}),
          })),
        }
      : {}),
    ...(r.chance(0.8)
      ? { notes: marks(r.below(6)).map((at, n) => ({ at, id: `note-${r.chance(0.9) ? n : 99}` })) }
      : {}),
    // A reading before the last one, for a reply cut off after it.
    ...(notes ? {} : { notes: [] }),
  };
}

const said = [
  ...['**Reading** the `build` script.\nThen the rest.', '# Plan', '- one item\nmore', '2) Next'],
  ...[
    '',
    '####### seven',
    '-not a list',
    '\r\n\r\n  __Under__lined  \r\nx',
    '10. **Do** | it',
    '#',
  ],
];

function someChat(r: Random) {
  let ids = 0;
  const someCall = (durationMs: number, parentId?: string) => {
    const elapsedMs = r.below(Math.min(durationMs, r.chance(0.2) ? 3000 : 200_000));
    return record(`t${++ids}`, {
      ...(r.chance(0.6) ? { command: r.pick(commands), commandRun: true } : r.pick(others)),
      status: r.pick(['complete', 'complete', 'complete', 'error', 'blocked', 'running'] as const),
      ...(r.chance(0.95) ? { elapsedMs } : {}),
      ...(r.chance(0.8) ? { startMs: r.below(Math.max(1, durationMs - elapsedMs)) } : {}),
      ...(r.chance(0.4) ? { writeMs: r.below(20_000) } : {}),
      ...(r.chance(0.2) ? { waitMs: r.below(5000) } : {}),
      ...(parentId ? { parentId } : {}),
      ...(r.chance(0.05) ? { background: true } : {}),
    });
  };
  const messages = Array.from({ length: 1 + r.below(4) }, (_, n) => {
    const durationMs = 1000 + r.below(r.pick([50_000, 900_000, 20_000_000]));
    const agents = Array.from({ length: r.below(4) }, (_, at) => ({
      ...{ id: `agent-${n}-${at}`, name: r.pick(['Explore', 'Review | it', '']) },
      status: r.pick(['complete', 'error', 'running', 'unknown', 'blocked', 'cancelled']),
      ...(r.chance(0.8) ? { startMs: r.below(durationMs), elapsedMs: r.below(300_000) } : {}),
      ...(r.chance(0.2) ? { background: true } : {}),
      ...(at && r.chance(0.2) ? { parentId: `agent-${n}-0` } : {}),
    }));
    const notes = r.below(6);
    const group = { name: 'Agents', category: 'agent', agents } as unknown as Call;
    return [
      ...(r.chance(0.9) ? [user(`u${n}`, ...(r.chance(0.1) ? [] : [r.pick(said), 'Then']))] : []),
      answer(
        `a${n}`,
        {
          status: r.pick(['complete', 'complete', 'complete', 'complete', 'cancelled', 'running']),
          ...(r.chance(0.9) ? { durationMs: durationMs + r.below(3000) } : {}),
          ...(r.chance(0.85) ? { timeSpent: someTime(r, durationMs, notes) } : {}),
        },
        [
          { type: 'reasoning', id: 'r', revision: 1, text: 'Thinking' },
          ...Array.from({ length: notes }, (_, at) => ({
            ...{ type: 'activity', text: r.pick(said) },
            progress: { id: `note-${at}`, revision: 1 },
          })),
          ...Array.from({ length: r.below(9) }, () => someCall(durationMs)),
          ...agents.flatMap(({ id }) =>
            Array.from({ length: r.below(4) }, () => someCall(durationMs, id)),
          ),
          ...(agents.length ? [record(`g${n}`, group)] : []),
          record(`h${n}`, { name: 'PreToolUse', category: 'hook', elapsedMs: 9000 }),
          { type: 'activity', text: 'A note of the app' },
          { type: 'markdown', text: 'Done.' },
        ],
      ),
    ];
  }).flat();
  return saved(messages, r.pick([undefined, 'C:/work', 'c:\\work\\', '/repo']), r.pick([2, 4, 20]));
}

const lines = (cases: object[]) => cases.map((item) => `${JSON.stringify(item)}\n`).join('');

test('the app reports where time went as Copy report does', () => {
  const r = random(11);
  const text = lines([
    everyCall(
      [...commands.map((command) => ({ command, commandRun: true })), ...others],
      'C:/work',
    ),
    everyCall(others.filter((call) => call.path)),
    saved([user('u', 'Nothing yet')], undefined, 20),
    ...Array.from({ length: 20 }, () => someChat(r)),
  ]);
  if (process.env.UPDATE_TIME_REPORT_CASES) writeFileSync(recorded, text);
  expect(readFileSync(recorded, 'utf8').replaceAll('\r\n', '\n')).toBe(text);
});

const out = process.env.TIME_REPORT_CASES_OUT;
test.runIf(out)('records many more made at random', { timeout: 600_000 }, () => {
  const r = random(Number(process.env.TIME_REPORT_CASES_SEED ?? 1));
  const count = Number(process.env.TIME_REPORT_CASES_COUNT ?? 5000);
  writeFileSync(out!, lines(Array.from({ length: count }, () => someChat(r))));
});
