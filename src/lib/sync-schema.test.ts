import { expect, test } from 'vitest';
import { z } from 'zod';
import { readFileSync, writeFileSync } from 'node:fs';
import { sharedChatSchema, sharedMetaSchema } from './sync';

/**
 * The app syncs this computer's chats with the relay itself (src-tauri/core/src/relay_sync.rs) and
 * checks each conversation and the settings the relay sends against the schemas the window reads
 * them with, so it never saves what the window would refuse to open. It reads them from this
 * file, written from the zod schemas: regenerate it with `UPDATE_SYNC_SCHEMA=1 npx vitest run
 * src/lib/sync-schema.test.ts` after changing them.
 */
const file = 'src-tauri/core/src/relay_sync/shared.schema.json';

function exported(schema: z.ZodType) {
  return z.toJSONSchema(schema, {
    unrepresentable: 'throw',
    io: 'input',
    // JSON Schema keeps no regex flags: a case-insensitive pattern says so the way Rust reads it.
    override: (ctx) => {
      const patterns = (ctx.zodSchema as { _zod?: { bag?: { patterns?: Set<RegExp> } } })._zod?.bag
        ?.patterns;
      for (const pattern of patterns ?? [])
        if (pattern.flags.includes('i') && ctx.jsonSchema.pattern === pattern.source)
          ctx.jsonSchema.pattern = `(?i)${pattern.source}`;
    },
  });
}

test('the app checks what the relay sends against the schemas the window reads it with', () => {
  const generated = `${JSON.stringify(
    { conversation: exported(sharedChatSchema), settings: exported(sharedMetaSchema) },
    null,
    1,
  )}\n`;
  if (process.env.UPDATE_SYNC_SCHEMA) writeFileSync(file, generated);
  expect(readFileSync(file, 'utf8').replace(/\r\n/g, '\n')).toBe(generated);
});
