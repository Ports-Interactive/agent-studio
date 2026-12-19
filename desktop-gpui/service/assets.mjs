import { writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { modelBundle } from '../surfaces/assets.mjs';

const sources = new Set();
const script = await modelBundle(sources);
const target = process.argv[2];
await writeFile(join(target, 'model.js'), script);
await writeFile(join(target, 'sources.txt'), [...sources].sort().join('\n'));
