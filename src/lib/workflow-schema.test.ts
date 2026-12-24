import { expect, test } from 'vitest';
import { z } from 'zod';
import { readFileSync, writeFileSync } from 'node:fs';
import { inputs as chatInputs } from './chat-tools';
import { filledIn, leaveOut } from './schema-export';
import { inputs as dynamicInputs } from './workflow-mission';
import { configSchemas, definitionSchema, eventSchema, runSchema } from './workflow-model';
import { POST_PROMPT, REVIEWS_SCRIPT, REVIEW_PROMPT } from './workflow-presets';
import {
  DYNAMIC_FROM_CHAT,
  ORCHESTRATOR_INSTRUCTIONS,
  STATIC_FROM_CHAT,
  assistantInstructions,
  missionResume,
} from './workflow-prompts';
import { indexSchema, storedSchema } from './workflow-store';
import { inputs as generalInputs } from './workflow-tools';
import { memorySchema } from './workflow-watch';

/**
 * The app runs workflows itself (src-tauri/core/src/workflows.rs) and reads their documents, the
 * settings of their steps and the calls of their tools by the schemas the window reads them with:
 * what they refuse, and what they fill in. It reads them from this file, written from the zod
 * schemas: regenerate it with `UPDATE_WORKFLOW_SCHEMA=1 npx vitest run
 * src/lib/workflow-schema.test.ts` after changing them.
 *
 * JSON Schema cannot say what `.trim()` and `.catch()` do, which the app follows by hand
 * (`model::definition` and `model::config`, the tools' `taken`).
 */
const file = 'src-tauri/core/src/workflows/workflow.schema.json';
const texts = 'src-tauri/core/src/workflows/workflow.texts.json';

/** What the app would fill in where the window leaves it out. */
const filled: string[] = [];
function exported(schema: z.ZodType) {
  const { $schema, ...written } = z.toJSONSchema(schema, {
    unrepresentable: 'throw',
    io: 'input',
    override: (ctx) => {
      leaveOut(ctx);
      filled.push(...filledIn(ctx));
      // JavaScript's digits and words are ASCII, where Rust's are Unicode's.
      if (typeof ctx.jsonSchema.pattern === 'string')
        ctx.jsonSchema.pattern = ctx.jsonSchema.pattern
          .replace(/\[([^\]]*)\\d([^\]]*)\]/g, '[$10-9$2]')
          .replace(/\\d/g, '[0-9]')
          .replace(/\\w/g, '[A-Za-z0-9_]');
    },
  });
  return written;
}
const each = (schemas: Record<string, z.ZodType>) =>
  Object.fromEntries(Object.entries(schemas).map(([name, schema]) => [name, exported(schema)]));

test('the app reads workflows by the schemas the window reads them with', () => {
  const generated = `${JSON.stringify(
    {
      definition: exported(definitionSchema),
      run: exported(runSchema),
      event: exported(eventSchema),
      stored: exported(storedSchema),
      index: exported(indexSchema),
      memory: exported(memorySchema),
      configs: each(configSchemas),
      tools: each({ ...generalInputs, ...dynamicInputs, ...chatInputs }),
    },
    null,
    1,
  )}\n`;
  same(file, generated);
  expect(filled).toEqual([]);
});

test("the app tells a workflow's chats what the window tells them", () => {
  const told = {
    orchestrator: ORCHESTRATOR_INSTRUCTIONS,
    resume: missionResume,
    assistant: assistantInstructions('{id}'),
    staticFromChat: STATIC_FROM_CHAT,
    dynamicFromChat: DYNAMIC_FROM_CHAT,
    reviews: { script: REVIEWS_SCRIPT, review: REVIEW_PROMPT, post: POST_PROMPT },
  };
  same(texts, `${JSON.stringify(told, null, 1)}\n`);
});

function same(path: string, generated: string) {
  if (process.env.UPDATE_WORKFLOW_SCHEMA) writeFileSync(path, generated);
  expect(readFileSync(path, 'utf8').replace(/\r\n/g, '\n')).toBe(generated);
}
