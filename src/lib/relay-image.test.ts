// The relay runs as plain Node, which strips its types and completes no file name: everything it
// imports needs its full name, `.ts` included, and its image holds only the files relay/Dockerfile
// copies one by one. Vite, svelte-check and the other tests are more lenient, so a relay that
// could not start passed all of them (2026-12-06).
import { execFile } from 'node:child_process';
import {
  copyFileSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  unlinkSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { afterAll, beforeAll, expect, it } from 'vitest';

const image = mkdtempSync(join(tmpdir(), 'relay-image-'));
const links: string[] = [];

beforeAll(() => {
  const stage = readFileSync('relay/Dockerfile', 'utf8')
    .split(/^FROM /m)
    .at(-1)!;
  for (const [, words] of stage.matchAll(/^COPY (?!--from)(.+)$/gm)) {
    const files = words.trim().split(/\s+/);
    const folder = join(image, files.pop()!);
    mkdirSync(folder, { recursive: true });
    for (const file of files) copyFileSync(file, join(folder, basename(file)));
  }
  // Stands in for the frontend, which is built after these tests.
  mkdirSync(join(image, 'build'));
  writeFileSync(join(image, 'build', 'index.html'), '<html>Agent Studio</html>');
  const { dependencies } = JSON.parse(readFileSync(join(image, 'package.json'), 'utf8'));
  for (const name of Object.keys(dependencies)) {
    const link = join(image, 'node_modules', name);
    mkdirSync(dirname(link), { recursive: true });
    symlinkSync(resolve('node_modules', name), link, 'junction');
    links.push(link);
  }
});
afterAll(() => {
  for (const link of links) unlinkSync(link);
  rmSync(image, { recursive: true, force: true, maxRetries: 5 });
});

/** Runs one of the image's programs and gives what it wrote, ending it once it wrote `until`. */
const run = (args: string[], until?: string) =>
  new Promise<string>((done) => {
    let written = '';
    const child = execFile(
      process.execPath,
      args,
      {
        cwd: image,
        env: {
          ...process.env,
          AGENT_STUDIO_RELAY_TOKEN: 'synthetic-relay-image-key-'.repeat(2),
          AGENT_STUDIO_RELAY_HOST: '127.0.0.1',
          AGENT_STUDIO_RELAY_PORT: '0',
          AGENT_STUDIO_RELAY_DATA: join(image, 'data'),
        },
      },
      () => done(written),
    );
    const read = (chunk: string) => {
      written += chunk;
      if (until && written.includes(until)) child.kill();
    };
    child.stdout!.on('data', read);
    child.stderr!.on('data', read);
  });

it('starts from the files its image holds, with the names plain Node takes', async () => {
  const started = 'Agent Studio relay listening';
  expect(await run(['relay/start.ts'], started)).toContain(started);
  expect(JSON.parse(await run(['relay/manage.ts', 'list']))).toEqual([
    expect.objectContaining({ role: 'admin' }),
  ]);
}, 30_000);
