import { expect, test } from 'vitest';
import { readFileSync, writeFileSync } from 'node:fs';
import { messageSchema } from './domain';

/**
 * The app records each reply in its chat itself (src-tauri/core/src/reply_record.rs) and must never
 * save a part the window's schemas refuse, since the window opens no workspace holding one such
 * chat. JSON Schema, which the app checks parts against (src-tauri/core/src/relay_sync/
 * shared.schema.json), cannot say what a `.refine` checks, so the app follows each refinement of a
 * message by hand (reply_record/refinements.rs). This file lists them, each at its place, and fails
 * when they change: regenerate it with `UPDATE_REPLY_REFINEMENTS=1 npx vitest run
 * src/lib/reply-record-refinements.test.ts`, then follow the new ones there, whose test fails until
 * they are.
 */
const file = 'src-tauri/core/src/reply_record/refinements.txt';

type Schema = { _zod: { def: Record<string, any> } };

/** Each refinement under `schema`, as its place and the text of its function. */
function refinements(schema: Schema, place: string, found: string[], within: Schema[]) {
  if (!schema?._zod || within.includes(schema)) return;
  within = [...within, schema];
  const def = schema._zod.def;
  for (const check of def.checks ?? [])
    if (check?._zod?.def?.check === 'custom')
      found.push(`${place} :: ${String(check._zod.def.fn ?? '').replace(/\s+/g, ' ')}`);
  const walk = (inner: Schema, at: string) => refinements(inner, at, found, within);
  switch (def.type) {
    case 'object':
      for (const [key, value] of Object.entries(def.shape))
        walk(value as Schema, `${place}.${key}`);
      if (def.catchall) walk(def.catchall, `${place}.*`);
      break;
    case 'array':
      walk(def.element, `${place}[]`);
      break;
    case 'optional':
    case 'nullable':
    case 'default':
    case 'prefault':
    case 'catch':
    case 'readonly':
    case 'nonoptional':
      walk(def.innerType, place);
      break;
    case 'union':
      def.options.forEach((option: Schema, index: number) => walk(option, `${place}|${index}`));
      break;
    case 'record':
      walk(def.valueType, `${place}{}`);
      break;
    case 'pipe':
      walk(def.in, place);
      walk(def.out, place);
      break;
    case 'intersection':
      walk(def.left, place);
      walk(def.right, place);
      break;
    case 'lazy':
      walk(def.getter(), place);
      break;
    case 'tuple':
      def.items.forEach((item: Schema, index: number) => walk(item, `${place}[${index}]`));
      break;
    default:
      break;
  }
}

test('the app follows every refinement the window checks of a message', () => {
  const found: string[] = [];
  refinements(messageSchema as unknown as Schema, 'message', found, []);
  const listed = `${found.sort().join('\n')}\n`;
  if (process.env.UPDATE_REPLY_REFINEMENTS) writeFileSync(file, listed);
  expect(readFileSync(file, 'utf8').replace(/\r\n/g, '\n')).toBe(listed);
});
