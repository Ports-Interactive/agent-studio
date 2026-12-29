import { readdirSync } from 'node:fs';

// What the tests that look over the repository itself go by.
const left = [
  'node_modules',
  'target',
  'build',
  'dist',
  'artifacts',
  'test-results',
  '.git',
  '.svelte-kit',
];

/** Every file of the repository that is somebody's own, with its path from the top. */
export const files = (function walk(folder: string): string[] {
  return readdirSync(folder || '.', { withFileTypes: true }).flatMap((entry) => {
    const name = folder ? `${folder}/${entry.name}` : entry.name;
    if (entry.isDirectory()) return left.includes(entry.name) ? [] : walk(name);
    return [name];
  });
})('');

/** `a/{b,c}.ts` as `a/b.ts` and `a/c.ts`: each has to name a file of its own. */
export function plain(pattern: string): string[] {
  const found = /^([^{]*)\{([^{}]*)\}(.*)$/s.exec(pattern);
  return found ? found[2].split(',').flatMap((one) => plain(found[1] + one + found[3])) : [pattern];
}
