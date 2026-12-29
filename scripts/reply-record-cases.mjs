// Records every event the window's unit tests apply to a reply, for the app's port of those rules to
// be compared with (src-tauri/core/src/reply_record/differential_tests.rs,
// docs/decisions/one-core.md):
//
//   node scripts/reply-record-cases.mjs <cases.jsonl>
//   REPLY_RECORD_CASES=<cases.jsonl> cargo test -p agent-studio-core reply_record::differential -- --ignored
//
// It wraps `applyRunEvent` in src/lib/activity.ts while `vitest run src/lib` runs, so each call
// writes the message as it was, the event, what the call answered and the message it left, and
// puts the file back as it was however the run ends. A call on a message of more than `LARGEST`
// characters is counted and left out, since the tests that build replies of thousands of calls
// would write each of their steps whole.
import { execFileSync } from 'node:child_process';
import { createReadStream, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { createInterface } from 'node:readline';

const LARGEST = 200_000;
const out = resolve(process.argv[2] ?? '');
if (!process.argv[2]) throw new Error('Name the file the cases go to.');
const file = 'src/lib/activity.ts';
const original = readFileSync(file);
const text = original.toString('utf8');
const head = 'export function applyRunEvent(';
if (!text.includes(head)) throw new Error('applyRunEvent is not where it was.');
const wrapped = `import { appendFileSync as __record } from 'node:fs';\n${text.replace(head, 'function applyRunEventRecorded(')}
export function applyRunEvent(message: Message, event: RunEvent): 'clock' | void {
  const before = JSON.stringify(message);
  const answer = applyRunEventRecorded(message, event);
  if (before.length > ${LARGEST}) {
    __record(${JSON.stringify(out)}, '{"skipped":true}\\n');
    return answer;
  }
  __record(
    ${JSON.stringify(out)},
    JSON.stringify({ before: JSON.parse(before), event, answer: answer ?? null, after: message }) + '\\n',
  );
  return answer;
}
`;
rmSync(out, { force: true });
writeFileSync(file, wrapped);
try {
  execFileSync('npx', ['vitest', 'run', 'src/lib'], { stdio: 'inherit', shell: true });
} catch {
  // Failing tests still recorded what they applied.
} finally {
  writeFileSync(file, original);
}
// Counted a line at a time: the cases run to more than a gigabyte.
let recorded = 0;
let skipped = 0;
for await (const line of createInterface({ input: createReadStream(out) }))
  if (line === '{"skipped":true}') skipped++;
  else if (line) recorded++;
console.log(`${recorded} events recorded in ${out}, ${skipped} on larger messages left out`);
