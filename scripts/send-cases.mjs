// Records what the window's rules for sending a message answer in its unit tests, for the app's port
// of those rules to be compared with (src-tauri/core/src/sends/differential_tests.rs,
// docs/decisions/one-core.md):
//
//   node scripts/send-cases.mjs <cases.jsonl>
//   SEND_CASES=<cases.jsonl> cargo test -p agent-studio-core sends::differential -- --ignored
//
// It wraps each rule while `vitest run src/lib` runs, so each call writes its name, its arguments
// and its answer, and puts the files back as they were however the run ends. A call whose
// arguments take more than `LARGEST` characters is counted and left out. Real chats are compared by
// src/lib/send-cases.test.ts.
import { execFileSync } from 'node:child_process';
import { createReadStream, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { createInterface } from 'node:readline';

const LARGEST = 200_000;
if (!process.argv[2]) throw new Error('Name the file the cases go to.');
const out = resolve(process.argv[2]);
const rules = {
  'src/lib/domain.ts': ['historyFor', 'lastReplyOf'],
  'src/lib/usage.ts': ['estimatePromptTokens'],
  'src/lib/queue.ts': ['queueStep', 'takeOverTarget'],
  'src/lib/auto-continue.ts': ['continueStep', 'fruitlessContinues'],
  'src/lib/limit-resets.ts': ['namedReset'],
  'src/lib/workflow-usage.ts': ['exhaustedUntil'],
  'src/lib/idle-compact.ts': ['idleCompactPlan'],
};
const originals = new Map();
for (const [file, names] of Object.entries(rules)) {
  const original = readFileSync(file);
  let text = original.toString('utf8');
  for (const name of names) {
    const head = `export function ${name}(`;
    if (text.split(head).length !== 2) throw new Error(`${name} is not where it was.`);
    text = text.replace(head, `function ${name}Recorded(`);
    text += `
export function ${name}(...args: any[]): any {
  const given = JSON.stringify(args);
  const answer = (${name}Recorded as any)(...args);
  __record(
    ${JSON.stringify(out)},
    given.length > ${LARGEST}
      ? '{"skipped":true}\\n'
      : '{"rule":"${name}","args":' + given + ',"answer":' + (JSON.stringify(answer) ?? 'null') + '}\\n',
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
rmSync(out, { force: true });
writeFileSync(out, '');
try {
  for (const [file, { text }] of originals) writeFileSync(file, text);
  execFileSync('npx', ['vitest', 'run', 'src/lib'], { stdio: 'inherit', shell: true });
} catch {
  // Failing tests still recorded what they asked.
} finally {
  for (const [file, { original }] of originals) writeFileSync(file, original);
}
const counts = new Map();
for await (const line of createInterface({ input: createReadStream(out) })) {
  if (!line) continue;
  const rule = line.startsWith('{"rule":"') ? line.slice(9, line.indexOf('"', 9)) : 'left out';
  counts.set(rule, (counts.get(rule) ?? 0) + 1);
}
console.log([...counts].map(([rule, count]) => `${rule}: ${count}`).join('\n'));
