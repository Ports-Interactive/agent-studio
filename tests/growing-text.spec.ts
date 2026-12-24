import { test, expect, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';

/**
 * A text still being written draws each version over the last (src/lib/growing-text.svelte.ts), so its
 * reader keeps what they do in it: a long line they scroll along, text they select, a control
 * they press.
 */
const long =
  'This is primarily an artistic challenge. I want to see how good you are at drawing, painting, composing, designing and refining pixel art using your own artistic judgment, over many rounds.';

async function start(page: Page) {
  await page.addInitScript(() => {
    const kept: string[] = [];
    (window as any).copied = kept;
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: async (text: string) => void kept.push(text) },
    });
  });
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await page.getByLabel('Message', { exact: true }).fill('Write me the prompt');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await page.waitForFunction(() => typeof (window as any).emitCapability === 'function');
}

// Each way a text still being written shows, with how its next version arrives.
const texts = {
  'a reply': {
    prose: '.progress-message',
    event: (revision: number, text: string) => ({ kind: 'progress', id: 'p', revision, text }),
  },
  reasoning: {
    prose: '.reasoning-text',
    event: (revision: number, text: string) => ({
      kind: 'reasoning',
      id: 'r',
      revision,
      text,
      truncated: false,
    }),
  },
  'a plan': {
    prose: '.proposed-plan .prose',
    event: (revision: number, text: string) => ({
      kind: 'proposedplan',
      proposedPlan: { id: 'plan', revision, text, complete: false, truncated: false },
    }),
  },
};
for (const [name, { prose, event }] of Object.entries(texts))
  test(`${name} being written keeps what its reader does in it @webkit`, async ({ page }) => {
    await start(page);
    let revision = 0;
    const write = async (text: string) => {
      const shown = page.locator(prose);
      await page.evaluate((e) => (window as any).emitCapability(e), event(++revision, text));
      await expect(shown).toContainText(
        text
          .trimEnd()
          .split(/[\n`]+/)
          .at(-1)!,
      );
    };
    const open = `Here it is.\n\n\`\`\`markdown\n${long}\n`;
    await write(open);
    const pre = page.locator(`${prose} pre`);
    const along = () => pre.evaluate((element) => element.scrollLeft);
    const box = (await pre.boundingBox())!;
    await page.mouse.move(box.x + 200, box.y + box.height / 2);
    await page.mouse.wheel(300, 0);
    await expect.poll(along).toBe(300);
    // In the very text that goes on.
    await page.evaluate((prose) => {
      const text = document.querySelector(`${prose} pre code`)!.firstChild!;
      getSelection()!.setBaseAndExtent(text, 0, text, 'This is primarily'.length);
    }, prose);
    const selected = () => page.evaluate(() => getSelection()!.toString());

    // More of the block, then a line that closes it, goes on after all and closes it again.
    for (const text of [
      `${open}\nMore`,
      `${open}\nMore words`,
      `${open}\nMore words\n\`\`\``,
      `${open}\nMore words\n\`\`\`bash`,
      `${open}\nMore words\n\`\`\`bash\nls\n\`\`\`\n\nAfter`,
    ]) {
      await write(text);
      expect(await along()).toBe(300);
      expect(await selected()).toBe('This is primarily');
    }

    // A word that arrives during a press on a finished block's Copy does not take the press.
    await pre.hover();
    const copy = (await page.locator(`${prose} .code-copy`).boundingBox())!;
    await page.mouse.move(copy.x + copy.width / 2, copy.y + copy.height / 2);
    await page.mouse.down();
    await write(`${open}\nMore words\n\`\`\`bash\nls\n\`\`\`\n\nAfter it`);
    await page.mouse.up();
    await expect
      .poll(() => page.evaluate(() => (window as any).copied))
      .toEqual([`${long}\n\nMore words\n\`\`\`bash\nls`]);
    expect(await along()).toBe(300);
  });

test('every version of a text being written looks as if drawn at once @webkit', async ({
  page,
}) => {
  // What Markdown turns into something else as it goes on: a paragraph into a heading or a table,
  // a list into a loose one, a fence into an artifact's card, a name into a link defined later.
  const text = [
    'Olá 👩‍🚀 and **bold *both* text**, `inline code`, ~~gone~~ and [a link](https://example.com/a "Title").',
    '',
    'A heading underlined',
    '====================',
    '',
    'Two spaces  ',
    'and a backslash\\',
    'break lines, <b>markup</b> <script>window.pwned = true</script> is dropped & &lt;kept&gt;.',
    '',
    '- one',
    '- two',
    '  1. nested',
    '  2. again',
    '',
    '     and loose',
    '',
    '- [ ] to do',
    '- [x] done',
    '',
    '> quoted',
    '>',
    '> ```js',
    "> const quoted = 'code';",
    '> ```',
    '',
    '````markdown',
    '# Inside',
    '',
    '```ts',
    "const inner: string = 'x';",
    '```',
    '````',
    '',
    '```markdown',
    'A fence of the same length',
    '```bash',
    'echo inside',
    '```',
    '',
    '| A | B |',
    '| --- | :-: |',
    '| 1 | 2 |',
    '| 3 | `4` |',
    '',
    '```html Report',
    '<!doctype html><html><body><h1>Hi</h1>',
    '<p>There</p></body></html>',
    '```',
    '',
    'A [reference][later], defined below.',
    '',
    '---',
    '',
    '    indented code',
    '',
    '[later]: https://example.org/late',
    '',
    'The end.',
  ].join('\n');
  await start(page);
  const result = await page.evaluate(async (text) => {
    const emit = (window as any).emitCapability;
    const messages = document.getElementsByClassName('progress-message');
    const different: string[] = [];
    let first: Element | undefined;
    let steps = 0;
    let seed = 7;
    for (let length = 1; ; length = Math.min(length + 1 + (seed % 9), text.length)) {
      seed = (seed * 1103515245 + 12345) % 2147483648;
      const written = text.slice(0, length);
      steps++;
      emit({ kind: 'progress', id: 'grown', revision: steps, text: written });
      emit({ kind: 'progress', id: `whole-${steps}`, revision: 1, text: written });
      await new Promise((resolve) => setTimeout(resolve));
      const [grown, whole] = [messages[0], messages[messages.length - 1]];
      if (messages.length !== steps + 1 || !grown.isEqualNode(whole))
        different.push(`${JSON.stringify(written.slice(-40))}: ${grown.innerHTML.slice(-200)}`);
      // The first paragraph ended, so nothing written later changes it.
      if (written.includes('\n\nA')) first ??= grown.firstElementChild!;
      if (length === text.length)
        return { steps, different, kept: first === grown.firstElementChild };
    }
  }, text);
  expect(result.different).toEqual([]);
  expect(result.steps).toBeGreaterThan(150);
  expect(result.kept).toBe(true);
  // What was drawn is what the text says, not only the same twice.
  const grown = page.locator('.progress-message').first();
  await expect(grown.locator('h1')).toHaveText('A heading underlined');
  await expect(grown.locator('td')).toHaveText(['1', '2', '3', '4']);
  await expect(grown.locator('.artifact-card')).toHaveText(/Report\s*Open HTML/);
  await expect(grown.getByRole('link', { name: 'reference' })).toHaveAttribute(
    'href',
    'https://example.org/late',
  );
  expect(await page.evaluate(() => (window as any).pwned)).toBeUndefined();
});

// On 2026-12-22 a chat opened while its reply ran, and every comment and all of its reasoning stood
// blank until it was opened again: something else had failed in the same update, after which Svelte
// runs none of the effects that were still to run, and the texts were drawn by one.
test('a chat shows its texts though something else in it fails as it opens @webkit', async ({
  page,
}) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message.split('\n')[0]));
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await page.getByLabel('Image files').setInputFiles({
    name: 'screen.png',
    mimeType: 'image/png',
    buffer: Buffer.from(
      'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==',
      'base64',
    ),
  });
  await page.getByLabel('Message', { exact: true }).fill('Look at this');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await page.waitForFunction(() => typeof (window as any).emitCapability === 'function');
  const says = (event: unknown) =>
    page.evaluate((event) => (window as any).emitCapability(event), event);
  const comment = (id: string, revision: number, text: string) =>
    says({ kind: 'progress', id, revision, text });
  await comment('first', 1, 'I look at the **picture**.');
  await says({ kind: 'reasoning', id: 'r:0', revision: 1, text: 'It is small.', truncated: false });
  await comment('last', 1, 'Now');
  const texts = page.locator('.progress-message, .reasoning-text');
  await expect(texts).toHaveText(['I look at the picture.', 'It is small.', 'Now']);

  await page.keyboard.press('Control+n');
  await expect(texts).toHaveCount(0);
  // The picture of the message above the reply fails as it is drawn, once.
  await page.evaluate(() => {
    HTMLImageElement.prototype.addEventListener = () => {
      delete (HTMLImageElement.prototype as any).addEventListener;
      throw new Error('The picture failed.');
    };
  });
  await page.locator('.conversation-item').first().click();
  await expect(texts).toHaveText(['I look at the picture.', 'It is small.', 'Now']);
  expect(errors).toEqual(['The picture failed.']);
  // The one being written goes on.
  await comment('last', 2, 'Now I draw it.');
  await expect(texts.last()).toHaveText('Now I draw it.');
});
