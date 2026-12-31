// What a build on this computer leaves to be published: its files, and beside them `built`, whose first line is the commit they are
// of and whose others are their fingerprints, as sha256sum writes them. linux-server.sh writes the same. It is written last and
// taken away first, so a build that was cut off has none.
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { join, resolve } from 'node:path';

/** The programs of a release, by the folder each build leaves its own in. */
export const parts: Record<'windows' | 'server', RegExp[]> = {
  windows: [/_x64-setup\.exe$/, /_x64_en-US\.msi$/],
  server: [/^agent-studio-server$/],
};
const print = (bytes: Buffer | string) => createHash('sha256').update(bytes).digest('hex');

/** Has `folder` for this program alone, or fails. Windows lets go of the name as the program ends, however it does. */
export async function alone(folder: string): Promise<void> {
  const holds = createServer();
  await new Promise<void>((begins, fails) => {
    holds.once('error', () => fails(new Error(`Something else builds or publishes in ${folder}.`)));
    const name = print(resolve(folder).toLowerCase()).slice(0, 32);
    holds.listen(`\\\\.\\pipe\\agent-studio-release-${name}`, begins);
  });
  holds.unref();
}

/** Before a build: what stands in `folder` counts no more. */
export function forget(folder: string): void {
  rmSync(join(folder, 'built'), { force: true });
}

/** After it: `folder` holds `names`, built of `commit`. */
export function record(folder: string, commit: string, names: string[]): void {
  const lines = names.map((name) => `${print(readFileSync(join(folder, name)))}  ${name}`);
  writeFileSync(join(folder, 'built.new'), `${[commit, ...lines].join('\n')}\n`);
  renameSync(join(folder, 'built.new'), join(folder, 'built'));
}

/** The programs in `folder` with their bytes: just those it has to hold, built of `commit`, and as they were built. */
export function taken(folder: string, part: keyof typeof parts, commit: string) {
  let lines: string[];
  try {
    lines = readFileSync(join(folder, 'built'), 'utf8').trim().split('\n');
  } catch {
    throw new Error(`There is no ${part} package: build it with scripts/release/checks.sh.`);
  }
  const [of, ...prints] = lines;
  if (of !== commit) throw new Error(`The ${part} package is of commit ${of}, not of ${commit}.`);
  const names = readdirSync(folder).filter((name) => name !== 'built');
  const wanted = parts[part];
  if (
    names.length !== wanted.length ||
    wanted.some((pattern) => names.filter((name) => pattern.test(name)).length !== 1)
  )
    throw new Error(`The ${part} package holds ${names.join(', ') || 'nothing'}.`);
  return names.map((name) => {
    const bytes = readFileSync(join(folder, name));
    if (!prints.includes(`${print(bytes)}  ${name}`))
      throw new Error(`${name} is not as it was built.`);
    return { name, bytes };
  });
}
