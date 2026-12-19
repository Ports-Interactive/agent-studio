import { readFileSync } from 'node:fs';
import { mergeDefinition, mergeRun } from '../../../src/lib/workflow-merge.ts';
import { definitionSchema, runSchema } from '../../../src/lib/workflow-model.ts';

import { originalReviews } from './preset.mjs';

const { definitions, runs, preset } = JSON.parse(readFileSync(0, 'utf8'));
const body = definitionSchema.parse(preset);
const definition = mergeDefinition(...definitions.map((v) => definitionSchema.parse(v)));
const run = mergeRun(...runs.map((v) => runSchema.parse(v)));
process.stdout.write(JSON.stringify({ definition, run, body, original: originalReviews(preset) }));
