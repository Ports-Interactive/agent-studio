import { createHash } from 'node:crypto';

// A chat as the app reads it, for the scripts that look at what a real build saved: what its file holds,
// with the lines that its running replies added beside it (src-tauri/core/src/chat_additions.rs). Both read
// src-tauri/core/src/chat_additions/cases.json alike (src/lib/chat-additions.test.ts).

type Step = string | number;
/** What changed, at the end of this way: gone without more, or this value, or so many bytes and then this text. */
type Change = [Step[]] | [Step[], unknown] | [Step[], number, string];
/** What one save added: the reply, where its message stands in the chat's file, its digest, what changed. */
type Addition = { run: string; at: [number, number]; of: string; changes: Change[] };
export type Chat = {
  messages: { role?: string; status?: string; blocks?: unknown[] }[];
} & Record<string, unknown>;

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value);
const isNumber = (value: unknown) => Number.isInteger(value) && (value as number) >= 0;

function isChange(value: unknown): value is Change {
  if (!Array.isArray(value)) return false;
  const [way, after, text, ...more] = value as unknown[];
  return (
    Array.isArray(way) &&
    way.every((step) => typeof step === 'string' || isNumber(step)) &&
    (value.length < 3 || (isNumber(after) && typeof text === 'string' && !more.length))
  );
}
function isAddition(value: unknown): value is Addition {
  if (!isObject(value)) return false;
  const { run, at, of, changes } = value;
  return (
    typeof run === 'string' &&
    Array.isArray(at) &&
    at.length === 2 &&
    at.every(isNumber) &&
    typeof of === 'string' &&
    Array.isArray(changes) &&
    changes.every(isChange)
  );
}

/** Whether the value has this field, or this place. */
function has(value: unknown, step: Step): boolean {
  if (typeof step === 'number') return Array.isArray(value) && step < value.length;
  return isObject(value) && Object.hasOwn(value, step);
}

/** A message with these changes made in it, or nothing where one is none of this message's. */
function made(before: unknown, changes: Change[]): unknown {
  let message = structuredClone(before);
  for (const [way, ...is] of changes) {
    const last = way.at(-1);
    if (last === undefined) {
      if (is.length !== 1) return undefined;
      message = structuredClone(is[0]);
      continue;
    }
    let held = message;
    for (const step of way.slice(0, -1)) {
      if (!has(held, step)) return undefined;
      held = (held as Record<Step, unknown>)[step];
    }
    const own = held as Record<Step, unknown>;
    const fits = has(held, last);
    if (is.length === 2) {
      const text = fits ? own[last] : undefined;
      if (typeof text !== 'string') return undefined;
      const bytes = Buffer.from(text);
      const stays = bytes.subarray(0, is[0]);
      // Only between two letters.
      if (is[0] > bytes.length || !Buffer.from(stays.toString()).equals(stays)) return undefined;
      own[last] = stays.toString() + is[1];
    } else if (is.length === 1) {
      const comes = typeof last === 'string' ? isObject(held) : Array.isArray(held);
      if (!comes || (Array.isArray(held) && (last as number) > held.length)) return undefined;
      own[last] = structuredClone(is[0]);
    } else if (!fits) return undefined;
    else if (Array.isArray(held)) held.length = last as number;
    else delete own[last];
  }
  return message;
}

/** The chat whose file holds `own`, with what `lines` add to it. */
export function withAdditions(own: Uint8Array, lines: Uint8Array): Chat {
  const text = Buffer.from(own);
  const messages = new Map<string, Addition[]>();
  // What is behind the last end of a line was cut short, and nothing counts behind a damaged one.
  for (const line of Buffer.from(lines).toString().split('\n').slice(0, -1)) {
    let addition: unknown;
    try {
      addition = JSON.parse(line);
    } catch {
      break;
    }
    if (!isAddition(addition)) break;
    const place = addition.at.join('-');
    messages.set(place, [...(messages.get(place) ?? []), addition]);
  }
  const parts: Uint8Array[] = [];
  let done = 0;
  for (const additions of [...messages.values()].sort(([a], [b]) => a.at[0] - b.at[0])) {
    const [begins, ends] = additions[0].at;
    const part = text.subarray(begins, ends);
    const of = createHash('sha256').update(part).digest('hex').slice(0, 16);
    if (begins < done || additions[0].of !== of) continue;
    let message: unknown = JSON.parse(part.toString());
    for (const { of: its, changes } of additions) {
      const next = its === of ? made(message, changes) : undefined;
      if (next === undefined) break;
      message = next;
    }
    parts.push(text.subarray(done, begins), Buffer.from(JSON.stringify(message)));
    done = ends;
  }
  return JSON.parse(Buffer.concat([...parts, text.subarray(done)]).toString()) as Chat;
}
