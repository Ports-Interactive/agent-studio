// What the unit tests run with while a script records what the page answers (recorded-tests.mjs): all as ever,
// but for the files whose words that script wrote into the file RECORDED_TESTS names.
import { readFileSync } from 'node:fs';
import { normalizePath } from 'vite';
import { mergeConfig } from 'vitest/config';
import usual from '../vitest.config';

const words: [string, string][] = JSON.parse(readFileSync(process.env.RECORDED_TESTS!, 'utf8'));
const texts = new Map(words.map(([file, text]) => [normalizePath(file), text]));

export default mergeConfig(usual, {
  plugins: [
    {
      name: 'recorded-tests',
      enforce: 'pre',
      load: (id: string) => texts.get(id.split('?')[0]),
    },
  ],
});
