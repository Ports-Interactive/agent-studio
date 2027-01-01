// Records every merge the window's unit tests make, for the app's port of the merge rules to be
// compared with (src-tauri/core/src/relay_sync/differential_tests.rs, docs/decisions/one-core.md):
//
//   node scripts/sync-merge-cases.mjs <cases.jsonl>
//   RELAY_SYNC_CASES=<cases.jsonl> cargo test -p agent-studio-core differential -- --ignored
//
// It wraps `mergeShared` in src/lib/sync.ts while `vitest run src/lib` runs, so each call writes the
// three copies it was given, what its computer-dependent questions answered, whether what changed
// here changed last, and what it gave, and puts the file back as it was however the run ends. Writing
// them down takes long beside the usual five seconds a test has, so each has a minute.
import { execFileSync } from 'node:child_process';
import { createReadStream, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

const out = resolve(process.argv[2] ?? '');
if (!process.argv[2]) throw new Error('Name the file the cases go to.');
const file = 'src/lib/sync.ts';
const original = readFileSync(file);
const text = original.toString('utf8');
const head = 'export function mergeShared(';
if (!text.includes(head)) throw new Error('mergeShared is not where it was.');
const wrapped = `import { appendFileSync as __record } from 'node:fs';\n${text.replace(head, 'function mergeSharedRecorded(')}
export function mergeShared(
  base: SharedWorkspace,
  local: SharedWorkspace,
  remote: SharedWorkspace,
  options?: MergeOptions,
): SharedWorkspace {
  const dead: [string, string, boolean][] = [];
  const received: [string, boolean][] = [];
  const holds: [string, string, boolean][] = [];
  const asked: MergeOptions | undefined = options && {
    ...options,
    ...(options.deadRun
      ? {
          deadRun: (c: Conversation, m: Message) => {
            const answer = options.deadRun!(c, m);
            dead.push([c.id, m.id, answer]);
            return answer;
          },
        }
      : {}),
    ...(options.received
      ? {
          received: (id: string) => {
            const answer = options.received!(id);
            received.push([id, answer]);
            return answer;
          },
        }
      : {}),
    ...(options.holds
      ? {
          holds: (id: string, message: string) => {
            const answer = options.holds!(id, message);
            holds.push([id, message, answer]);
            return answer;
          },
        }
      : {}),
  };
  const input = JSON.stringify({ base, local, remote });
  let output: SharedWorkspace | undefined;
  let error: string | undefined;
  try {
    output = mergeSharedRecorded(base, local, remote, asked);
  } catch (e) {
    error = e instanceof Error ? e.message : String(e);
  }
  __record(${JSON.stringify(out)}, JSON.stringify({ input: JSON.parse(input), dead, received, holds, newerHere: options?.newerHere, output, error }) + '\\n');
  if (error !== undefined) throw new Error(error);
  return output!;
}
`;
rmSync(out, { force: true });
writeFileSync(file, wrapped);
try {
  const run = ['vitest', 'run', 'src/lib', '--testTimeout=60000'];
  execFileSync('npx', run, { stdio: 'inherit', shell: true });
} finally {
  writeFileSync(file, original);
}
// Read in parts: some cases hold 100 MB, so the file passes what one string can hold.
let cases = 0;
for await (const part of createReadStream(out)) for (const byte of part) if (byte === 10) cases++;
console.log(`${cases} merges recorded in ${out}`);
