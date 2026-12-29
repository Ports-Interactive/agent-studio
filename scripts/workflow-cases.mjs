// Records what the window's workflow rules answer, and what its workflow engine does, in its unit
// tests, for the app's port of both to be compared with
// (src-tauri/core/src/workflows/differential_tests.rs, docs/decisions/one-core.md):
//
//   node scripts/workflow-cases.mjs <cases.jsonl>
//   WORKFLOW_CASES=<cases.jsonl> cargo test -p agent-studio-core workflows::differential -- --ignored
//
// It wraps each rule while `vitest run src/lib` runs, so each call writes its name, its arguments
// and its answer, has the tests' drivers write what they do (src/lib/workflow-test-trace.ts) and
// src/lib/workflow-cases.test.ts drive workflows made at random, and puts the files back as they
// were however the run ends. A call whose arguments take more than `LARGEST` characters is left out.
import { execFileSync } from 'node:child_process';
import { createReadStream, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { createInterface } from 'node:readline';

const LARGEST = 200_000;
if (!process.argv[2]) throw new Error('Name the file the cases go to.');
const out = resolve(process.argv[2]);
const rules = {
  'src/lib/workflow-templates.ts': ['replyJson', 'loopItems', 'conditionHolds', 'valueText'],
  'src/lib/workflow-schedule.ts': ['latestSlot'],
  'src/lib/workflow-merge.ts': ['mergeRun'],
  'src/lib/workflow-model.ts': [
    'summarize',
    'graphIssues',
    'withinHours',
    'answerText',
    'readRun',
    'readDefinition',
  ],
  'src/lib/workflow-usage.ts': ['usageReport'],
  'src/lib/workflow-watch.ts': ['watchItems', 'watchChanges', 'stableText', 'overlapVerdict'],
  'src/lib/workflow-layout.ts': ['arrangeSteps'],
  'src/lib/workflow-prompts.ts': ['missionUpdate', 'workerTask'],
  'src/lib/workflow-engine.ts': ['untilTime', 'chatText', 'openRequests'],
  'src/lib/account-balance.ts': ['balancedAccount'],
  'src/lib/notifications.ts': ['markdownText'],
};
const originals = new Map();
for (const [file, names] of Object.entries(rules)) {
  const original = readFileSync(file);
  let text = original.toString('utf8').replace(/\r\n/g, '\n');
  for (const name of names) {
    const head = `export function ${name}(`;
    if (text.split(head).length !== 2) throw new Error(`${name} is not where it was.`);
    text = text.replace(head, `function ${name}Recorded(`);
    text += `
export function ${name}(...args: any[]): any {
  const given = JSON.stringify(args, (_, value) => (value instanceof Map ? [...value] : value));
  const answer = (${name}Recorded as any)(...args);
  const said = answer instanceof Map ? Object.fromEntries(answer) : answer;
  if (given.length <= ${LARGEST})
    __record(
      ${JSON.stringify(out)},
      '{"rule":"${name}","now":' + Date.now() + ',"args":' + given + ',"answer":' + (JSON.stringify(said) ?? 'null') + '}\\n',
    );
  return answer;
}
`;
  }
  originals.set(file, {
    original,
    text: `import { appendFileSync as __record } from 'node:fs';\n${text}`,
  });
}
{
  const file = 'src/lib/workflow-mission.ts';
  const original = readFileSync(file);
  const text = original.toString('utf8').replace(/\r\n/g, '\n');
  const head = 'export async function missionCall(';
  if (text.split(head).length !== 2) throw new Error('missionCall is not where it was.');
  originals.set(file, {
    original,
    text: `import { tracedCall as __traced } from './workflow-test-trace';
${text.replace(head, 'async function missionCallRecorded(')}
export const missionCall: typeof missionCallRecorded = (driver, tool, raw) =>
  __traced(driver, [tool, raw], () => missionCallRecorded(driver, tool, raw));
`,
  });
}
rmSync(out, { force: true });
writeFileSync(out, '');
try {
  for (const [file, { text }] of originals) writeFileSync(file, text);
  execFileSync('npx', ['vitest', 'run', 'src/lib'], {
    stdio: 'inherit',
    shell: true,
    env: { ...process.env, WORKFLOW_CASES: out },
  });
} catch {
  // Failing tests still recorded what they asked.
} finally {
  for (const [file, { original }] of originals) writeFileSync(file, original);
}
const counts = new Map();
for await (const line of createInterface({ input: createReadStream(out) })) {
  if (!line) continue;
  const { rule, op } = JSON.parse(line);
  const name = rule ?? `engine ${op}`;
  counts.set(name, (counts.get(name) ?? 0) + 1);
}
console.log([...counts].map(([name, count]) => `${name}: ${count}`).join('\n'));
