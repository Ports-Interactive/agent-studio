import { test, expect, type Locator } from '@playwright/test';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createRelay } from '../relay/server';
import { siteIcons } from '../relay/icons';
import { initialWorkspace } from '../src/lib/domain';
import { seedAndPairPwa } from './pwa-helper';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';

test('code colors update during streaming and survive saved history', async ({ page }) => {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await chooseTestFolder(page);
  await page.getByLabel('Message', { exact: true }).fill('Show highlighted code examples');
  await page.getByRole('button', { name: 'Send message' }).click();
  await page.waitForFunction(() => !!(window as any).emitCapability);
  await page.evaluate(() => {
    (window as any).emitCapability({
      kind: 'progress',
      id: 'code-progress',
      revision: 1,
      text: 'Checking the data shape:\n\n```json\n{"ready": true}\n```',
    });
    (window as any).emitCapability({
      kind: 'text',
      text: 'TypeScript\n\n```TS example.ts\n// A friendly greeting\nconst greeting: string = "Hello, world!";',
    });
  });
  await expect(page.locator('.prose code.language-json .hljs-literal')).toHaveText('true');
  const code = page.locator('.message:not(.user) .prose code.language-ts').first();
  await expect(code.locator('.hljs-keyword').first()).toHaveText('const');
  await expect(code.locator('.hljs-string')).toHaveText('"Hello, world!"');
  const colors = await code.evaluate((element) =>
    ['.hljs-keyword', '.hljs-string', '.hljs-comment'].map(
      (selector) => getComputedStyle(element.querySelector(selector)!).color,
    ),
  );
  expect(new Set(colors).size).toBe(3);
  await page.evaluate(() => {
    // Typed text events carry cumulative snapshots, not raw provider deltas.
    (window as any).emitCapability({
      kind: 'text',
      text: 'TypeScript\n\n```TS example.ts\n// A friendly greeting\nconst greeting: string = "Hello, world!";\nconsole.log(greeting);\n```\n\nPython\n\n```py\ndef greet(name):\n    return f"Hello, {name}!"\n\nprint(greet("Ada"))\n```',
    });
    (window as any).finishCapabilities('complete');
  });
  await expect(page.getByRole('button', { name: 'Stop response' })).toHaveCount(0);
  await expect(page.locator('.prose code.language-py .hljs-keyword').first()).toHaveText('def');
  await page.screenshot({ path: 'artifacts/syntax-highlighting-desktop.png' });
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(code).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await page.screenshot({ path: 'artifacts/syntax-highlighting-mobile.png' });
  await page.setViewportSize({ width: 1380, height: 900 });
  await page.reload();
  await page.getByRole('tab', { name: /History/ }).click();
  await page.getByRole('button', { name: /Show highlighted code examples/ }).click();
  await expect(code.locator('.hljs-string')).toHaveText('"Hello, world!"');
  await expect(code).toContainText('console.log(greeting);');
});

// What stands past the right edge of an element, other than inside a box that scrolls: boxes, and
// text that runs out of its own.
const beyond = (element: Locator) =>
  element.evaluate((root) => {
    const edge = root.getBoundingClientRect().right + 1;
    const found: string[] = [];
    if (root.scrollWidth > root.clientWidth) found.push(`${root.scrollWidth - root.clientWidth}px`);
    const look = (parent: Element) => {
      for (const child of parent.children) {
        const box = child.getBoundingClientRect();
        if (box.width > 1 && box.right > edge)
          found.push(`${child.tagName} ${child.getAttribute('class') ?? ''}`.trim());
        if (getComputedStyle(child).overflowX === 'visible') look(child);
      }
    };
    look(root);
    return found;
  });

// A reply's work and a sub-agent's conversation are grids, and a grid's column is as wide as the
// longest line of code in it unless the column says otherwise.
for (const mobile of [false, true])
  test(`code and tables wider than a reply scroll in their own boxes ${mobile ? 'mobile' : 'desktop'} @webkit`, async ({
    page,
  }) => {
    if (mobile) await page.setViewportSize({ width: 390, height: 844 });
    const shot = (name: string) =>
      page.screenshot({
        path: `artifacts/wide-content/${name}-${mobile ? 'mobile' : 'desktop'}.png`,
      });
    await mockDesktop(page, 'capabilities');
    await page.goto('/');
    await page.getByLabel('Message', { exact: true }).fill('Write me the prompt');
    await page.getByRole('button', { name: 'Send message', exact: true }).click();
    await page.waitForFunction(() => !!(window as any).emitCapability);
    const emit = (event: unknown) => page.evaluate((e) => (window as any).emitCapability(e), event);
    const path = `C:/Projects/${'averylongfoldername/'.repeat(12)}notes.md`;
    const line =
      'This is primarily an artistic challenge. I want to see how good you are at drawing, painting, composing, designing and refining pixel art using your own artistic judgment.';
    const row = (cell: (column: number) => string) =>
      `| ${Array.from({ length: 14 }, (_, column) => cell(column)).join(' | ')} |`;
    // Ends in a block still being written, as a prompt an agent is writing does.
    const wide = [
      'I’d approach this as an **artistic challenge with a strict production technique**, giving the agent creative freedom while making it impossible to substitute image processing for actual pixel artistry.',
      '',
      row((column) => `Column ${column}`),
      row(() => '---'),
      row((column) => `Value ${column}`),
      '',
      '- In a list:',
      '',
      '  ```text',
      `  ${line}`,
      '  ```',
      '',
      '```markdown',
      line,
      '',
      '## The assignment',
    ].join('\n');
    const reply = page.locator('.message:not(.user) .message-content');
    const panel = page.locator('.subagent-panel .panel-content');
    const agents = (revision: number, status: string, fields: Record<string, unknown>) =>
      emit({
        kind: 'tool',
        tool: {
          id: 'agents',
          name: 'Sub-agents',
          category: 'agent',
          revision,
          status,
          detail: `Reads ${path}`,
          sources: [],
          agents: [
            { id: 'reader', name: 'Read the notes', status, task: `Read ${path}`, ...fields },
          ],
        },
      });

    // As the reply is written, where the code scrolls within its block.
    await emit({ kind: 'activity', text: `Reviewing ${path}` });
    await emit({ kind: 'reasoning', id: 'thought', revision: 1, text: wide, truncated: false });
    await emit({ kind: 'progress', id: 'prompt', revision: 1, text: wide });
    await expect(reply.locator('pre')).toHaveCount(4);
    expect(await beyond(reply)).toEqual([]);
    for (const box of await reply.locator('pre, table').all())
      expect(await box.evaluate((el) => el.scrollWidth > el.clientWidth)).toBe(true);
    await page.locator('.chat-scroll').evaluate((el) => el.scrollTo(0, el.scrollHeight));
    await shot('live');

    // In a sub-agent's conversation, its messages and then its result.
    await agents(1, 'running', {
      messages: [{ id: 'm', text: wide, complete: true, after: 0 }],
    });
    await page.locator('.reply-footer .progress-toggle', { hasText: 'Sub-agents' }).click();
    await page.getByRole('region', { name: 'Sub-agents' }).getByRole('button').click();
    await expect(panel.locator('.progress-message pre')).toHaveCount(2);
    expect(await beyond(panel)).toEqual([]);
    await agents(2, 'complete', { result: wide });
    await expect(panel.locator('.result pre')).toHaveCount(2);
    expect(await beyond(panel)).toEqual([]);
    await shot('sub-agent');
    await page.getByRole('button', { name: 'Close sub-agent' }).click();

    // And in the Work history of the finished reply.
    await emit({ kind: 'text', text: 'There it is.' });
    await page.evaluate(() => (window as any).finishCapabilities('complete'));
    await page.getByLabel('Work history', { exact: true }).click();
    await page.locator('.activity-group > summary').click();
    await expect(reply.locator('.group-note')).toHaveText(`Reads ${path}`);
    await expect(reply.locator('pre')).toHaveCount(4);
    expect(await beyond(reply)).toEqual([]);
    await shot('history');
  });

test('production PWA keeps highlighted HTML inert and preserves plain code fallbacks', async ({
  page,
}) => {
  const directory = mkdtempSync(join(tmpdir(), 'studio-markdown-web-'));
  const token = 'synthetic-markdown-fixture-pairing-key';
  const server = createRelay({
    token,
    directory,
    webDirectory: resolve('build'),
  });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  const url = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
  const html =
    '<script>window.codeExecuted = true</script>\n<img src=x onerror="window.codeExecuted=true">\n<p>&lt;literal&gt; & text</p>';
  const plain = '<b>const plain = "keep this literal";</b> &amp;';
  const large = '// long code block\n' + 'const value = 1;\n'.repeat(4200);
  // The last, a named fence, is an artifact the reply shows as a card; the rest stay code.
  const snippets = [
    ['html', html],
    ['ps1', '$greeting = "Hello"\nWrite-Output $greeting'],
    ['rs', 'fn main() { let count = 42; }'],
    ['unknown-language', plain],
    ['', plain],
    ['text', plain],
    ['js" onclick="window.codeExecuted=true', plain],
    ['js', large],
    ['html Large source', '<!--\n' + large + '-->'],
  ];
  const workspace = initialWorkspace(),
    now = new Date().toISOString();
  workspace.conversations.push({
    id: crypto.randomUUID(),
    title: 'Syntax highlighting fixture',
    createdAt: now,
    updatedAt: now,
    archived: true,
    settings: { provider: 'claude', model: '', reasoning: '', instructions: '' },
    messages: [
      {
        id: crypto.randomUUID(),
        role: 'assistant',
        status: 'complete',
        createdAt: now,
        blocks: [
          {
            type: 'markdown',
            text:
              snippets
                .map(([lang, source]) => '```' + lang + '\n' + source + '\n```')
                .join('\n\n') +
              '\n\nInline `const untouched = true`\n\n<script>window.codeExecuted=true</script>\n<a href="javascript:window.codeExecuted=true">Unsafe link</a>',
          },
        ],
      },
    ],
  });
  try {
    await seedAndPairPwa(page, url, token, workspace);
    await page.getByRole('tab', { name: /History/ }).click();
    await page.getByRole('button', { name: /Syntax highlighting fixture/ }).click();
    const codes = page.locator('.prose .code-block pre code');
    await expect(codes).toHaveCount(snippets.length - 1);
    await expect(page.locator('.prose .artifact-card')).toHaveCount(1);
    for (const [index, [, source]] of snippets.slice(0, -1).entries()) {
      expect((await codes.nth(index).textContent())?.trimEnd()).toBe(source.trimEnd());
      if (index < 3) expect(await codes.nth(index).locator('span').count()).toBeGreaterThan(0);
      else await expect(codes.nth(index).locator('span')).toHaveCount(0);
    }
    await expect(page.locator('.prose p > code span')).toHaveCount(0);
    await expect(
      page.locator(
        '.prose script, .prose img, .prose [onclick], .prose [onerror], .prose a[href^="javascript:"]',
      ),
    ).toHaveCount(0);
    expect(await page.evaluate(() => (window as any).codeExecuted)).toBeUndefined();
    const firstCode = codes.first();
    expect(
      await firstCode
        .locator('.hljs-name')
        .first()
        .evaluate((el) => getComputedStyle(el).color),
    ).not.toBe(await firstCode.evaluate((el) => getComputedStyle(el).color));
    // The source viewer bypasses Markdown parsing, preserving entities and inert markup exactly.
    await page.getByRole('button', { name: 'HTML artifact 1 Open HTML', exact: true }).click();
    const viewer = page.getByRole('dialog', { name: 'HTML artifact 1', exact: true });
    await viewer.getByRole('tab', { name: 'Source', exact: true }).click();
    expect(await viewer.locator('pre code').textContent()).toBe(html);
    expect(await viewer.locator('pre code span').count()).toBeGreaterThan(0);
    await expect(viewer.locator('pre code :not(span)')).toHaveCount(0);
    expect(await page.evaluate(() => (window as any).codeExecuted)).toBeUndefined();
    await viewer.getByRole('button', { name: 'Close artifact' }).click();
    await page.getByRole('button', { name: 'Large source Open HTML', exact: true }).click();
    const largeViewer = page.getByRole('dialog', { name: 'Large source', exact: true });
    await largeViewer.getByRole('tab', { name: 'Source', exact: true }).click();
    expect(await largeViewer.locator('pre code').textContent()).toBe(snippets.at(-1)![1]);
    await expect(largeViewer.locator('pre code span')).toHaveCount(0);
  } finally {
    server.closeAllConnections();
    await new Promise<void>((resolve) => server.close(() => resolve()));
    rmSync(directory, { recursive: true, force: true });
  }
});

test('links carry their site mark, keep it in saved history and open outside the app', async ({
  page,
}) => {
  await mockDesktop(page, 'capabilities');
  await page.addInitScript(() => {
    const w = window as any,
      original = w.__TAURI_INTERNALS__.invoke;
    w.openedPages = [];
    w.__TAURI_INTERNALS__.invoke = async (command: string, args: any) => {
      if (command === 'plugin:opener|open_url') {
        w.openedPages.push(args.url);
        return;
      }
      return original(command, args);
    };
  });
  await page.goto('/');
  await chooseTestFolder(page);
  await page.getByLabel('Message', { exact: true }).fill('Show a random link');
  await page.getByRole('button', { name: 'Send message' }).click();
  await page.waitForFunction(() => !!(window as any).emitCapability);
  await page.evaluate(() => {
    (window as any).emitCapability({
      kind: 'text',
      text: [
        "[Explore Wikipedia's random article](https://en.wikipedia.org/wiki/Special:Random)",
        '',
        'Also <https://github.com/tauri-apps/tauri>, [the notes](./notes.md) and',
        '[mail](mailto:someone@example.com).',
      ].join('\n'),
    });
    (window as any).finishCapabilities('complete');
  });
  const reply = page.locator('.message:not(.user) .prose').first();
  const article = reply.getByRole('link', { name: "Explore Wikipedia's random article" });
  await expect(article).toHaveAttribute('href', 'https://en.wikipedia.org/wiki/Special:Random');
  // Only links a browser would open as a page are marked, and a mark is never an image.
  await expect(reply.locator('a .link-mark')).toHaveCount(2);
  await expect(reply.locator('a[href^="mailto:"], a[href$="notes.md"]')).toHaveCount(2);
  await expect(
    reply.locator('a[href^="mailto:"] .link-mark, a[href$="notes.md"] .link-mark'),
  ).toHaveCount(0);
  await expect(reply.locator('img')).toHaveCount(0);
  // Each site is read once, by origin alone.
  await expect
    .poll(() => page.evaluate(() => (window as any).siteIconReads))
    .toEqual(['https://en.wikipedia.org', 'https://github.com']);
  const mark = article.locator('.link-mark');
  await expect
    .poll(() => mark.evaluate((element) => getComputedStyle(element).backgroundImage))
    .toContain('data:image/png;base64');
  expect(await mark.evaluate((element) => getComputedStyle(element).maskImage)).toBe('none');
  // A site that serves no icon keeps the generic mark instead of an empty space.
  const generic = reply.locator('a[href^="https://github.com"] .link-mark');
  expect(await generic.evaluate((element) => getComputedStyle(element).backgroundImage)).toBe(
    'none',
  );
  expect(await generic.evaluate((element) => getComputedStyle(element).maskImage)).toContain('svg');
  expect(
    await generic.evaluate((element) => element.getBoundingClientRect().width),
  ).toBeGreaterThan(8);
  await page.screenshot({ path: 'artifacts/link-marks.png' });
  await article.click();
  // Opening waits for the opener plugin's first import, which a busy machine can delay.
  await expect
    .poll(() => page.evaluate(() => (window as any).openedPages))
    .toEqual(['https://en.wikipedia.org/wiki/Special:Random']);
  // A restored reply is marked again from its saved Markdown.
  await page.reload();
  await page.getByRole('tab', { name: /History/ }).click();
  await page.getByRole('button', { name: /Show a random link/ }).click();
  const restored = page
    .locator('.message:not(.user) .prose')
    .first()
    .getByRole('link', { name: "Explore Wikipedia's random article" })
    .locator('.link-mark');
  await expect
    .poll(() => restored.evaluate((element) => getComputedStyle(element).backgroundImage))
    .toContain('data:image/png;base64');
});

test('the Viewer marks links with the icons its relay read', async ({ page }) => {
  const directory = mkdtempSync(join(tmpdir(), 'studio-link-marks-web-'));
  const token = 'synthetic-link-marks-fixture-pairing-key';
  const png = Buffer.from(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==',
    'base64',
  );
  const asked: string[] = [];
  const server = createRelay({
    token,
    directory,
    webDirectory: resolve('build'),
    icons: siteIcons({
      fetcher: (async (url: URL | string) => {
        asked.push(String(url));
        return String(url) === 'https://en.wikipedia.org/favicon.ico'
          ? new Response(png)
          : new Response(null, { status: 404 });
      }) as typeof fetch,
      resolve: (async () => [{ address: '93.184.216.34', family: 4 }]) as never,
    }),
  });
  await new Promise<void>((ready) => server.listen(0, '127.0.0.1', ready));
  const url = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
  const workspace = initialWorkspace(),
    now = new Date().toISOString();
  workspace.conversations.push({
    id: crypto.randomUUID(),
    title: 'Link marks fixture',
    createdAt: now,
    updatedAt: now,
    archived: true,
    settings: { provider: 'claude', model: '', reasoning: '', instructions: '' },
    messages: [
      {
        id: crypto.randomUUID(),
        role: 'assistant',
        status: 'complete',
        createdAt: now,
        blocks: [
          {
            type: 'markdown',
            text: "[Explore Wikipedia's random article](https://en.wikipedia.org/wiki/Special:Random) and [the notes](./notes.md).",
          },
        ],
      },
    ],
  });
  try {
    await seedAndPairPwa(page, url, token, workspace);
    await page.getByRole('tab', { name: /History/ }).click();
    await page.getByRole('button', { name: /Link marks fixture/ }).click();
    const article = page.getByRole('link', { name: "Explore Wikipedia's random article" });
    const mark = article.locator('.link-mark');
    await expect
      .poll(() => mark.evaluate((element) => getComputedStyle(element).backgroundImage))
      .toContain('data:image/png;base64');
    // The browser itself loads nothing from the site: only its relay asked, and only the origin.
    expect(asked).toEqual(['https://en.wikipedia.org/favicon.ico']);
    await expect(page.locator('.prose a[href$="notes.md"] .link-mark')).toHaveCount(0);
    await expect(page.locator('.prose img')).toHaveCount(0);
    await page.setViewportSize({ width: 390, height: 844 });
    await expect(article).toBeVisible();
    await page.screenshot({ path: 'artifacts/link-marks-viewer.png' });
  } finally {
    server.closeAllConnections();
    await new Promise<void>((closed) => server.close(() => closed()));
    rmSync(directory, { recursive: true, force: true });
  }
});
