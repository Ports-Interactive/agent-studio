// Opt-in: what a real reply reported, applied by the window's rules, against what this computer's
// app saved of it with no window (src-tauri/core/src/reply_record.rs, docs/decisions/one-core.md).
// REPLY_RECORD_REAL names the folder `installed_claude_reply_is_saved_in_full_without_a_window`
// wrote with REPLY_RECORD_REAL_OUT:
//   REPLY_RECORD_REAL=<folder> npx vitest run src/lib/reply-record-real.test.ts
import { expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { applyRunEvent } from './activity';
import { messageSchema, type Message, type RunEvent } from './domain';

const folder = process.env.REPLY_RECORD_REAL ?? '';
const read = (file: string) => readFileSync(join(folder, file), 'utf8');

test.skipIf(!folder)('the app saves a real reply as the window would have', () => {
  const message = JSON.parse(read('placeholder.json')) as Message;
  for (const line of read('events.jsonl').split('\n').filter(Boolean))
    applyRunEvent(message, JSON.parse(line) as RunEvent);
  // Its end, as the window recorded it once the reply answered.
  message.status = 'complete';
  const saved = JSON.parse(read('saved.json')) as Message;
  message.durationMs = message.accountUsage?.runDurationMs ?? saved.durationMs;
  delete message.backgroundWait;
  delete message.resting;
  // The same data, whichever order their fields come in.
  const sorted = (value: unknown): unknown =>
    Array.isArray(value)
      ? value.map(sorted)
      : value && typeof value === 'object'
        ? Object.fromEntries(
            Object.entries(value)
              .filter(([, field]) => field !== undefined)
              .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
              .map(([key, field]) => [key, sorted(field)]),
          )
        : value;
  expect(sorted(saved)).toEqual(sorted(message));
  expect(messageSchema.safeParse(saved).success).toBe(true);
});
