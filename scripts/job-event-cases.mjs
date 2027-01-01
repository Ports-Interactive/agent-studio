// Records which events a relay request keeps of a reply by the window's rules (`retainRunEvent` in
// src/lib/activity.ts), for the app's port of them to be compared with
// (src-tauri/core/src/devices/differential_tests.rs, docs/decisions/one-core.md):
//
//   node scripts/job-event-cases.mjs <cases.jsonl>
//   JOB_EVENT_CASES=<cases.jsonl> cargo test -p agent-studio-core devices::differential -- --ignored
//
// It wraps `retainRunEvent` in the src/lib/activity.ts the unit tests read (recorded-tests.mjs), so each
// call writes the events as they were, the one that came and what was kept, and `applyRunEvent` beside
// it, whose events then go through `retainRunEvent` one after the other as those of one long reply:
// after each, the file holds how many are kept and the event in the place it took.
import { appendFileSync, createReadStream, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { runnerImport } from 'vite';
import { testsRead } from './recorded-tests.mjs';

const LARGEST = 200_000;
if (!process.argv[2]) throw new Error('Name the file the cases go to.');
const out = resolve(process.argv[2]);
const applied = join(tmpdir(), `job-events-${process.pid}.jsonl`);
const file = 'src/lib/activity.ts';
let text = readFileSync(file, 'utf8');
for (const name of ['retainRunEvent', 'applyRunEvent']) {
  const head = `export function ${name}(`;
  if (text.split(head).length !== 2) throw new Error(`${name} is not where it was.`);
  text = text.replace(head, `function ${name}Recorded(`);
}
text = `import { appendFileSync as __record } from 'node:fs';
${text}
export function retainRunEvent(events: RunEvent[], event: RunEvent) {
  const before = JSON.stringify(events);
  retainRunEventRecorded(events, event);
  if (before.length > ${LARGEST}) return;
  const after = JSON.stringify(events);
  __record(${JSON.stringify(out)}, '{"before":' + before + ',"event":' + JSON.stringify(event) + ',"after":' + after + '}\\n');
}
export function applyRunEvent(message: Message, event: RunEvent): 'clock' | void {
  __record(${JSON.stringify(applied)}, JSON.stringify(event) + '\\n');
  return applyRunEventRecorded(message, event);
}
`;
writeFileSync(out, '');
writeFileSync(applied, '');
testsRead([[file, text]]);
// The events the tests applied, kept one after the other by the window's own rules.
const { module: window } = await runnerImport(resolve(file), { configFile: false });
const first = { kind: 'text', text: '' };
const events = [];
let lines = [JSON.stringify({ before: [], event: first, after: [first] })];
window.retainRunEvent(events, first);
for (const line of readFileSync(applied, 'utf8').split('\n')) {
  if (!line) continue;
  const event = JSON.parse(line);
  const before = [...events];
  window.retainRunEvent(events, event);
  let at = events.findIndex((kept, index) => kept !== before[index]);
  if (events.length < before.length) at = events.length - 1;
  lines.push(
    JSON.stringify({
      event,
      length: events.length,
      at: at < 0 ? null : at,
      after: at < 0 ? [] : [events[at]],
    }),
  );
  if (lines.length > 500) {
    appendFileSync(out, lines.join('\n') + '\n');
    lines = [];
  }
}
if (lines.length) appendFileSync(out, lines.join('\n') + '\n');
rmSync(applied, { force: true });
let recorded = 0;
for await (const line of createInterface({ input: createReadStream(out) })) if (line) recorded++;
console.log(`${recorded} events recorded in ${out}`);
