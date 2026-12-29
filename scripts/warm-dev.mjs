// node scripts/warm-dev.mjs <repo> <port>: opens the app and loads every module it loads on demand, so Vite
// has prepared all dependencies before the suite begins.
import { readdirSync, readFileSync } from 'node:fs';
import { join, dirname, resolve, relative, sep } from 'node:path';
import { pathToFileURL } from 'node:url';
const [repo, port] = process.argv.slice(2);
const { chromium } = await import(
  pathToFileURL(resolve(repo, 'node_modules/@playwright/test/index.mjs')).href
);
const walk = (dir) =>
  readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? walk(join(dir, e.name)) : [join(dir, e.name)],
  );
const found = new Set();
for (const file of walk(join(repo, 'src'))) {
  if (!/\.(ts|svelte)$/.test(file) || /\.test\.ts$/.test(file)) continue;
  for (const [, name] of readFileSync(file, 'utf8').matchAll(/import\(\s*['"]([^'"]+)['"]\s*\)/g)) {
    if (name.startsWith('$lib/')) found.add(`/src/lib/${name.slice(5)}`);
    else if (name.startsWith('.'))
      found.add(
        '/' +
          relative(repo, resolve(dirname(file), name))
            .split(sep)
            .join('/'),
      );
  }
}
const modules = [...found].sort();
const browser = await chromium.launch({ channel: 'msedge' });
const page = await browser.newPage();
let loads = 0;
page.on('load', () => loads++);
for (let tries = 0; ; tries++) {
  try {
    await page.goto(`http://127.0.0.1:${port}/`, { timeout: 60000 });
    break;
  } catch (error) {
    if (tries > 20) throw error;
    await new Promise((r) => setTimeout(r, 1000));
  }
}
await page.waitForTimeout(3000);
for (let round = 1; round <= 3; round++) {
  const before = loads;
  const failed = [];
  for (const name of modules) {
    const url = /\.\w+$/.test(name) ? name : `${name}.ts`;
    const message = await page
      .evaluate(
        (u) =>
          import(u).then(
            () => '',
            (e) => String(e.message),
          ),
        url,
      )
      .catch((e) => `page: ${e.message.split('\n')[0]}`);
    if (message) failed.push(`${url}: ${message}`);
  }
  await page.waitForTimeout(1500);
  console.log(
    `round ${round}: ${modules.length} modules, ${failed.length} failed, page loaded ${loads - before} more times`,
  );
  for (const line of failed.slice(0, 6)) console.log('  ', line);
  if (loads === before && round > 1) break;
}
await browser.close();
