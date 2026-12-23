// How a script writes the scenes it makes. What it says nothing of stays as it was added to them, such as
// what differs on purpose, and so do the scenes it does not make.
import { existsSync, readFileSync, writeFileSync } from 'node:fs';

/** Writes `scenes` into <name>.json, over those it has. */
export function writeScenes(name, scenes) {
  const file = new URL(`${name}.json`, import.meta.url);
  const all = existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : {};
  for (const [scene, made] of Object.entries(scenes)) {
    const before = all[scene] ?? {};
    all[scene] = { ...before, ...made };
    for (const part of ['measures', 'shots'])
      if (made[part]) all[scene][part] = { ...before[part], ...made[part] };
  }
  writeFileSync(file, `${JSON.stringify(all, null, 1)}\n`);
}
