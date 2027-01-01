import { expect, test, type Locator, type Page } from '@playwright/test';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createRelay } from '../relay/server';
import { initialWorkspace } from '../src/lib/domain';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';
import { seedAndPairPwa } from './pwa-helper';

// Settings → Appearance: themes and their colors, fonts, sizes and layout, kept on this device and
// shown before the app has loaded. See docs/standards/design-system.md.

const settingsKey = 'agent-studio.appearance';
const saved = (page: Page) =>
  page.evaluate((key) => JSON.parse(localStorage.getItem(key) ?? 'null'), settingsKey);
const background = (page: Page) =>
  page.evaluate(() => getComputedStyle(document.body).backgroundColor);
const token = (page: Page, name: string) =>
  page.evaluate(
    (name) => getComputedStyle(document.documentElement).getPropertyValue(name).trim(),
    name,
  );
const style = (locator: Locator) =>
  locator.evaluate((element) => {
    const { fontFamily, fontSize, color, lineHeight } = getComputedStyle(element);
    return { font: fontFamily.split(',')[0].replaceAll('"', ''), fontSize, color, lineHeight };
  });

async function openSettings(page: Page) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Appearance' })).toBeVisible();
}
async function start(page: Page, look: { theme?: string; settings?: object } = {}) {
  await page.addInitScript(
    ({ theme, settings, key }) => {
      // Once, so that a reload keeps what the test changed.
      if (top !== window || sessionStorage.getItem('look-given')) return;
      sessionStorage.setItem('look-given', 'yes');
      if (theme) localStorage.setItem('agent-studio.theme', theme);
      if (settings) localStorage.setItem(key, JSON.stringify(settings));
    },
    { ...look, key: settingsKey },
  );
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
}
const themes = (page: Page, mode = 'Dark') =>
  page.getByRole('radiogroup', { name: `${mode} theme`, exact: true });
const theme = (page: Page, name: string, mode = 'Dark') =>
  themes(page, mode).getByRole('radio', { name, exact: true });
const well = (page: Page, name: string) =>
  page.getByRole('button', { name: new RegExp(`^${name}, #`) });

/** A chat whose reply shows prose, code and, with `visual`, a visual of its own. */
async function reply(page: Page, visual?: string) {
  await page.getByLabel('Message', { exact: true }).fill('Why is the list slow?');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await page.waitForFunction(() => typeof (window as any).emitCapability === 'function');
  await page.evaluate((source) => {
    const emit = (window as any).emitCapability;
    if (source)
      emit({
        kind: 'visualization',
        visualization: { id: 'rows', title: 'Rows', revision: 1, source },
      });
    emit({
      kind: 'text',
      text: [
        'Every row was drawn again, as `visible` shows.',
        ...(source ? ['<!-- visualize:rows -->'] : []),
        "```ts\nconst visible = rows.filter((row) => row.kind !== 'draft');\n```",
      ].join('\n\n'),
    });
    (window as any).finishCapabilities('complete');
  }, visual);
  await expect(page.locator('.message:not(.user)[data-status="complete"]')).toHaveCount(1);
}
const prose = (page: Page) => page.locator('.message:not(.user) .prose p').first();

test('a theme shows at once, and a color changed in it makes a theme of your own @webkit', async ({
  page,
}) => {
  await start(page);
  await openSettings(page);
  await expect(theme(page, 'Leaf Dark')).toBeChecked();
  await theme(page, 'Nord').click();
  await expect(theme(page, 'Nord')).toBeChecked();
  await expect.poll(() => background(page)).toBe('rgb(46, 52, 64)');
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await expect(page.locator('meta[name="theme-color"]')).toHaveAttribute('content', '#2e3440');

  // Nord stays as it is: the change goes into a copy, which takes its place.
  await well(page, 'Accent').click();
  const picker = page.getByRole('dialog', { name: 'Accent', exact: true });
  const text = picker.getByRole('textbox', { name: 'Accent as text', exact: true });
  await text.fill('#ff9e64');
  await expect(theme(page, 'Nord copy')).toBeChecked();
  await expect(theme(page, 'Nord')).not.toBeChecked();
  expect(await token(page, '--accent')).toBe('#ff9e64');
  // Escape closes the picker alone, and its button has focus again.
  await page.keyboard.press('Escape');
  await expect(picker).toHaveCount(0);
  await expect(well(page, 'Accent')).toBeFocused();
  await expect(well(page, 'Accent')).toHaveAccessibleName('Accent, #ff9e64');

  const name = page.getByRole('textbox', { name: 'Theme name', exact: true });
  await name.fill('Fjord');
  await name.press('Enter');
  await expect(theme(page, 'Fjord')).toBeChecked();
  // A reload right after the change still keeps it.
  await page.reload();
  await expect.poll(() => background(page)).toBe('rgb(46, 52, 64)');
  // The ground is there before the app, which brings the rest.
  await expect.poll(() => token(page, '--accent')).toBe('#ff9e64');
  await page.getByLabel('Message', { exact: true }).fill('Hello');
  await expect(page.getByRole('button', { name: 'Send message', exact: true })).toHaveCSS(
    'background-color',
    'rgb(255, 158, 100)',
  );

  // The accent it began with comes back, and the theme stays the user's own.
  await openSettings(page);
  await expect(theme(page, 'Fjord')).toBeChecked();
  await well(page, 'Accent').click();
  await picker.getByRole('button', { name: 'Reset accent', exact: true }).click();
  await expect(text).toHaveValue('#88c0d0');
  await expect(picker.getByRole('button', { name: 'Reset accent', exact: true })).toHaveCount(0);
  await page.keyboard.press('Escape');

  // A copy stands beside it, its name ready to be typed over.
  await page.getByRole('button', { name: 'Duplicate theme', exact: true }).click();
  await expect(name).toHaveValue('Fjord 2');
  await expect(name).toBeFocused();
  await page.keyboard.type('Reef');
  await page.keyboard.press('Enter');
  await expect(theme(page, 'Reef')).toBeChecked();

  // Deleting asks first, until Cancel or another theme shows, and what it began as shows again.
  const remove = page.getByRole('button', { name: 'Delete theme', exact: true });
  const confirm = page.getByRole('group', { name: 'Confirm theme deletion', exact: true });
  await remove.click();
  await expect(confirm).toContainText('Delete “Reef”?');
  await confirm.getByRole('button', { name: 'Cancel', exact: true }).click();
  await expect(confirm).toHaveCount(0);
  await expect(remove).toBeFocused();
  await remove.click();
  await theme(page, 'Fjord').click();
  await theme(page, 'Reef').click();
  await expect(theme(page, 'Reef')).toBeChecked();
  await expect(confirm).toHaveCount(0);
  await remove.click();
  for (const look of ['Light', 'Dark'])
    await page.getByRole('radio', { name: look, exact: true }).click();
  await expect(theme(page, 'Reef')).toBeChecked();
  await expect(confirm).toHaveCount(0);
  for (const own of ['Reef', 'Fjord']) {
    await theme(page, own).click();
    await remove.click();
    await confirm.getByRole('button', { name: 'Delete', exact: true }).click();
    await expect(theme(page, own)).toHaveCount(0);
    await expect(theme(page, 'Nord')).toBeChecked();
    await expect(theme(page, 'Nord')).toBeFocused();
  }
  await expect.poll(() => saved(page)).toEqual({ version: 2, themes: { dark: 'nord' } });
  // The app's own look saves nothing, and one of theme.css's writes nothing over it.
  await theme(page, 'Leaf Dark').click();
  await expect.poll(() => saved(page)).toBeNull();
  const written = () =>
    page.locator('html').evaluate((html) => html.style.getPropertyValue('--accent'));
  expect(await written()).toBe('#7cdd93');
  await theme(page, 'Graphite').click();
  await expect.poll(() => saved(page)).toEqual({ version: 2, themes: { dark: 'graphite' } });
  expect(await written()).toBe('');
});

test('fonts and sizes reach the text they are for, and Reset gives them back @webkit', async ({
  page,
}) => {
  await start(page);
  await reply(page);
  const row = page.locator('.conversation-list .conversation-item').first();
  const code = page.locator('.prose pre code').first();
  const usual = { row: await style(row), prose: await style(prose(page)), code: await style(code) };
  expect(usual.prose).toMatchObject({ font: 'Geist Variable', fontSize: '14px' });

  await openSettings(page);
  // Typing finds a font, and Enter chooses it.
  const pick = async (label: string, search: string, name: string) => {
    const font = page.getByRole('combobox', { name: label, exact: true });
    await font.click();
    const field = page.getByRole('searchbox', { name: 'Find a font', exact: true });
    await field.fill(search);
    await expect(page.getByRole('option').first()).toHaveAccessibleName(name);
    await field.press('Enter');
    await expect(field).toHaveCount(0);
    await expect(font).toHaveText(name);
    await expect(font).toBeFocused();
  };
  await pick('Interface font', 'verd', 'Verdana');
  await pick('Chat font', 'source', 'Source Serif');
  // Geist Mono has no ligatures to turn off.
  const ligatures = page.getByRole('checkbox', { name: 'Ligatures in code', exact: true });
  await expect(ligatures).toHaveCount(0);
  await pick('Code font', 'jet', 'JetBrains Mono');
  await expect(ligatures).toBeChecked();
  await ligatures.uncheck();
  await expect(page.locator('.sample .prose pre code').first()).toHaveCSS(
    'font-variant-ligatures',
    'none',
  );
  await ligatures.check();
  // Code offers only fonts whose letters have one width.
  await page.getByRole('combobox', { name: 'Code font', exact: true }).click();
  await expect(page.getByRole('option', { name: 'Consolas', exact: true })).toBeVisible();
  await expect(page.getByRole('option', { name: 'Verdana', exact: true })).toHaveCount(0);
  await page.keyboard.press('Escape');

  await page.getByRole('button', { name: 'Increase interface text size', exact: true }).click();
  const size = (name: string) =>
    page.getByRole('spinbutton', { name: `${name} text size`, exact: true });
  await expect(size('Interface')).toHaveValue('14');
  await size('Chat').fill('18');
  await size('Chat').press('Enter');
  // A size past what the interface holds takes the nearest one it does, and text stays a number.
  await size('Code').fill('300');
  await size('Code').press('Enter');
  await expect(size('Code')).toHaveValue('24');
  await size('Code').fill('15,5');
  await size('Code').press('Tab');
  await expect(size('Code')).toHaveValue('15.5');
  await size('Code').fill('large');
  await size('Code').press('Enter');
  await expect(size('Code')).toHaveValue('15.5');
  await size('Code').press('ArrowDown');
  await expect(size('Code')).toHaveValue('15');

  const shown = async () => {
    const pixels = (value: string) => Number.parseFloat(value);
    const [side, text, mono] = [await style(row), await style(prose(page)), await style(code)];
    expect(side.font).toBe('Verdana');
    expect(pixels(side.fontSize)).toBeCloseTo((pixels(usual.row.fontSize) * 14) / 13, 1);
    expect(text).toMatchObject({ font: 'Source Serif 4 Variable', fontSize: '18px' });
    expect(pixels(text.lineHeight)).toBeCloseTo(18 * 1.7, 1);
    expect(mono).toMatchObject({ font: 'JetBrains Mono Variable', fontSize: '15px' });
    // The bundled fonts are files of the app, which the page has loaded.
    await expect
      .poll(() =>
        page.evaluate(() =>
          ['18px "Source Serif 4 Variable"', '15px "JetBrains Mono Variable"'].every((font) =>
            [...document.fonts].some(
              (face) => face.status === 'loaded' && font.includes(face.family.replaceAll('"', '')),
            ),
          ),
        ),
      )
      .toBe(true);
  };
  await row.click();
  await shown();
  // The wordmark and the agents' marks are drawn, so they keep the font they were drawn with.
  expect((await style(page.locator('.sidebar .brand'))).font).toBe('Geist Variable');
  // What is written grows with the chat's text.
  expect(await style(page.getByLabel('Message', { exact: true }))).toMatchObject({
    font: 'Source Serif 4 Variable',
    fontSize: '18px',
  });
  await page.reload();
  await page.getByRole('tab', { name: /^History/ }).click();
  await row.click();
  await shown();

  await openSettings(page);
  await page.getByRole('button', { name: 'Reset text', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Reset text', exact: true })).toHaveCount(0);
  await expect.poll(() => saved(page)).toBeNull();
  await row.click();
  expect({ prose: await style(prose(page)), code: await style(code) }).toEqual({
    prose: usual.prose,
    code: usual.code,
  });
});

test('larger text folds the chat’s actions, then wraps its settings, and cuts no name @webkit', async ({
  page,
}) => {
  await start(page, { settings: { sizes: { interface: 20 } } });
  await chooseTestFolder(page);
  await reply(page);
  const actions = page.getByRole('button', { name: 'Conversation actions', exact: true });
  const context = page.getByRole('button', { name: 'Model context', exact: true });
  const settings = () =>
    page.locator('.chat-configuration').evaluate((row) => {
      const all = [...row.querySelectorAll('.chat-setting')];
      return {
        lines: new Set(all.map((each) => Math.round(each.getBoundingClientRect().top))).size,
        cut: all
          .map((each) => each.querySelector('.selected-name')!)
          .filter((name) => name.scrollWidth > name.clientWidth)
          .map((name) => name.textContent),
      };
    });
  await page.setViewportSize({ width: 1380, height: 900 });
  await expect(actions).toBeVisible();
  await expect(context).toBeHidden();
  await expect.poll(settings).toEqual({ lines: 1, cut: [] });
  // What an action opens gives focus back to the button whose menu held it.
  await actions.click();
  await context.click();
  const dialog = page.getByRole('dialog', { name: 'Model context' });
  await expect(dialog).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(dialog).toHaveCount(0);
  await expect(actions).toBeFocused();
  await page.setViewportSize({ width: 780, height: 900 });
  await expect.poll(settings).toEqual({ lines: 2, cut: [] });
  // Both lines begin with their setting, and … stays by the first.
  const wrapped = await actions.evaluate((button) => {
    const boxes = [...document.querySelectorAll('.chat-setting .picker-trigger')].map((each) =>
      each.getBoundingClientRect(),
    );
    const middle = (box: DOMRect) => (box.top + box.bottom) / 2;
    const start = Math.min(...boxes.map((box) => box.left));
    return {
      begun: boxes.filter((box) => box.left < start + 1).length,
      beside: Math.abs(Math.round(middle(button.getBoundingClientRect()) - middle(boxes[0]))),
    };
  });
  expect(wrapped).toEqual({ begun: 2, beside: 0 });

  // At the usual size a smaller window than the first holds both on one line too.
  await openSettings(page);
  await page.getByRole('button', { name: 'Reset text', exact: true }).click();
  await page.locator('.conversation-list .conversation-item').first().click();
  for (const width of [1000, 1380]) {
    await page.setViewportSize({ width, height: 900 });
    await expect(context).toBeVisible();
    await expect(actions).toBeHidden();
    await expect.poll(settings).toEqual({ lines: 1, cut: [] });
  }
});

test('a phone holds the composer’s tools and a running command at the largest text @webkit', async ({
  page,
}) => {
  await start(page, { settings: { sizes: { interface: 20, chat: 22 } } });
  await page.evaluate(() =>
    localStorage.setItem(
      'test-repository',
      JSON.stringify({
        repository: true,
        current: 'main',
        default: 'main',
        branches: [{ name: 'main' }],
      }),
    ),
  );
  await chooseTestFolder(page);
  await page.getByLabel('Message', { exact: true }).fill('Why is the list slow?');
  const row = page.locator('.composer-bottom');
  await expect(row.getByRole('combobox', { name: 'Branch', exact: true })).toBeVisible();
  for (const width of [390, 360]) {
    await page.setViewportSize({ width, height: 780 });
    await expect
      .poll(() =>
        page.locator('.composer').evaluate((composer) => {
          const edge = composer.getBoundingClientRect();
          const tools = [...composer.querySelectorAll('.composer-bottom button')]
            .map((tool) => tool.getBoundingClientRect())
            .filter((box) => box.width);
          return {
            tools: tools.length,
            cut: [...composer.querySelectorAll('.composer-send .picker-trigger')]
              .filter((trigger) => trigger.scrollWidth > trigger.clientWidth)
              .map((trigger) => trigger.textContent),
            outside: tools.filter(
              (box) => box.left < edge.left || box.right > edge.right || box.bottom > edge.bottom,
            ).length,
            touching: tools.filter((a, i) =>
              tools.some(
                (b, j) =>
                  j > i &&
                  a.left < b.right - 0.5 &&
                  b.left < a.right - 0.5 &&
                  a.top < b.bottom - 0.5 &&
                  b.top < a.bottom - 0.5,
              ),
            ).length,
          };
        }),
      )
      .toEqual({ tools: 9, cut: [], outside: 0, touching: 0 });
  }

  // The command shows whole, its signal and time below it.
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await page.waitForFunction(() => typeof (window as any).emitCapability === 'function');
  await page.evaluate(() =>
    (window as any).emitCapability({
      kind: 'tool',
      tool: {
        id: 'verify',
        name: 'Run command',
        category: 'tool',
        operation: 'command',
        commandRun: true,
        command: 'npm run verify',
        status: 'running',
        revision: 1,
        elapsedMs: 14000,
        progress: { kind: 'terminal', atElapsedMs: 12000 },
        facts: [],
        agents: [],
        sources: [],
      },
    }),
  );
  const running = page.locator('.live-row');
  await expect(running).toContainText('Terminal interaction');
  for (const width of [390, 360]) {
    await page.setViewportSize({ width, height: 780 });
    expect(
      await running.evaluate((row) => {
        const command = row.querySelector('.live-target')!;
        const signal = row.querySelector('.live-meta')!.getBoundingClientRect();
        return {
          cut: command.scrollWidth > command.clientWidth,
          below: signal.top > command.getBoundingClientRect().bottom - 2,
        };
      }),
    ).toEqual({ cut: false, below: true });
  }
});

test('controls and icons grow with the interface’s text, and a row folds once it cannot hold it @webkit', async ({
  page,
}) => {
  await page.setViewportSize({ width: 1500, height: 900 });
  await start(page);
  const button = page.getByRole('button', { name: 'Settings', exact: true });
  const measured = async () => ({
    button: (await button.boundingBox())!.height,
    icon: (await button.locator('svg').boundingBox())!.width,
    // The same row of tabs, wide enough for its names at the usual size.
    names: await page.locator('.conversation-tabs').evaluate((tabs: HTMLElement) => {
      tabs.style.width = '360px';
      const shown = getComputedStyle(tabs.querySelector('.tab-label')!).display !== 'none';
      tabs.style.width = '';
      return shown;
    }),
  });
  const usual = await measured();
  expect(usual.names).toBe(true);
  await openSettings(page);
  const size = page.getByRole('spinbutton', { name: 'Interface text size', exact: true });
  await size.fill('20');
  await size.press('Enter');
  const large = await measured();
  const grown = 0.4 + (0.6 * 20) / 13;
  expect(large.button / usual.button).toBeCloseTo(grown, 2);
  expect(large.icon / usual.icon).toBeCloseTo(grown, 2);
  expect(large.names).toBe(false);

  // A workflow's steps stay where they were put, so its graph keeps its own sizes and is zoomed.
  await page.getByRole('tab', { name: /^Workflow/ }).click();
  const card = page.locator('.workflow-canvas .svelte-flow__node').first();
  // A fresh dev server compiles the graph first.
  await expect(card).toHaveCSS('font-size', '14px', { timeout: 15_000 });
  await expect
    .poll(() =>
      card.evaluate(
        (element) => element.getBoundingClientRect().width / (element as HTMLElement).offsetWidth,
      ),
    )
    .toBeCloseTo(20 / 13, 2);

  // A menu opened in a corner of the graph still shows whole.
  await page.locator('.workflow-presets').getByRole('button', { name: 'Review requests' }).click();
  await expect(page.locator('.workflow-main .workflow-card').first()).toBeVisible();
  for (const height of [900, 620]) {
    await page.setViewportSize({ width: 1500, height });
    const canvas = (await page.locator('.workflow-main .workflow-canvas').boundingBox())!;
    await page.mouse.click(canvas.x + canvas.width - 12, canvas.y + canvas.height - 12, {
      button: 'right',
    });
    const menu = page.getByRole('menu', { name: 'Graph' });
    await expect(menu).toBeVisible();
    const box = (await menu.boundingBox())!;
    expect(box.x + box.width).toBeLessThanOrEqual(1500);
    expect(box.y).toBeGreaterThanOrEqual(0);
    expect(box.y + box.height).toBeLessThanOrEqual(height);
    expect(
      await menu
        .getByRole('menuitem')
        .evaluateAll((all) => all.filter((item) => item.scrollWidth > item.clientWidth).length),
    ).toBe(0);
    await menu.getByRole('menuitem', { name: 'Fit to view' }).click();
    await expect(menu).toHaveCount(0);
  }
});

test('the sidebar keeps its tabs apart and its names in line however large its text @webkit', async ({
  page,
}) => {
  await start(page);
  await chooseTestFolder(page);
  await reply(page);
  await page.getByRole('button', { name: 'New conversation in studio on Desktop' }).click();
  await page.getByLabel('Message', { exact: true }).fill('Not sent yet');
  const panel = page.locator('#conversation-panel-active');
  await expect(panel.locator('.scratch-item')).toHaveText('Not sent yet');
  await expect(page.locator('#mode-agent .pending-chat-count')).toHaveText('1');
  const divider = page.getByRole('separator', { name: 'Resize sidebar' });
  await divider.press('Home');
  const measured = () =>
    page.locator('.sidebar').evaluate((sidebar) => {
      const box = (selector: string) => sidebar.querySelector(selector)!.getBoundingClientRect();
      const middle = (selector: string) => (box(selector).top + box(selector).bottom) / 2;
      const folder = box('.folder-group-toggle > span').left;
      return {
        width: Math.round(sidebar.getBoundingClientRect().width),
        // How much lower Agent, beside its badge, stands than Workflow.
        modes:
          Math.round(
            10 * (middle('#mode-agent .mode-label') - middle('#mode-workflow .mode-label')),
          ) + 0,
        tabs: [...sidebar.querySelectorAll('.conversation-tabs [role="tab"]')].every(
          (tab) => tab.scrollWidth <= tab.clientWidth,
        ),
        titles: ['.conversation-item > span', '.scratch-item > span'].map(
          (title) => Math.round(box(title).left - folder) + 0,
        ),
        // Between the pen and the draft's title.
        gap: Math.round(box('.scratch-item > span').left - box('.scratch-item > svg').right),
      };
    });
  const inLine = { modes: 0, tabs: true, titles: [0, 0], gap: 6 };
  await expect.poll(measured).toEqual({ width: 180, ...inLine });
  await openSettings(page);
  const size = page.getByRole('spinbutton', { name: 'Interface text size', exact: true });
  await size.fill('20');
  await size.press('Enter');
  await expect.poll(measured).toEqual({ width: 277, ...inLine });
  await panel.locator('.conversation-item').click({ button: 'right' });
  const items = page.getByRole('menuitem');
  await expect(items.filter({ hasText: 'Delete conversation' })).toBeVisible();
  expect(
    await items.evaluateAll((all) => all.filter((item) => item.scrollWidth > item.clientWidth)),
  ).toEqual([]);
  await page.keyboard.press('Escape');
  // The width chosen for it returns with the text it was chosen for.
  await size.fill('13');
  await size.press('Enter');
  await expect.poll(async () => (await measured()).width).toBe(180);
});

test('a font the list lacks can be typed, and says when this computer does not have it', async ({
  page,
}) => {
  await start(page);
  await openSettings(page);
  const font = page.getByRole('combobox', { name: 'Interface font', exact: true });
  // Letters typed on the closed picker start the search.
  await font.focus();
  await page.keyboard.press('Z');
  const field = page.getByRole('searchbox', { name: 'Find a font', exact: true });
  await expect(field).toBeFocused();
  await expect(field).toHaveValue('Z');
  await field.fill('Zapf Nowhere');
  const option = page.getByRole('option');
  await expect(option).toHaveCount(1);
  await expect(option).toContainText('Not installed');
  await field.press('Enter');
  await expect(font).toHaveText('Zapf Nowhere');
  expect(await token(page, '--font-sans')).toMatch(/^"Zapf Nowhere", ["']Geist Variable["'],/);
  // It stays a choice, and leaving the search changes nothing.
  await font.click();
  await expect(page.getByRole('option', { name: 'Zapf Nowhere', exact: true })).toHaveAttribute(
    'aria-selected',
    'true',
  );
  await field.fill('geist');
  await field.press('Escape');
  await expect(field).toHaveCount(0);
  await expect(font).toHaveText('Zapf Nowhere');
  await expect(font).toBeFocused();
});

test('the window opens in its theme before the app has loaded @webkit', async ({ page }) => {
  await start(page);
  await openSettings(page);
  await page.getByRole('radio', { name: 'Light', exact: true }).click();
  await theme(page, 'Sepia', 'Light').click();
  await expect
    .poll(() => page.evaluate(() => localStorage.getItem('agent-studio.opening-looks')))
    .toContain('#f8f1e3');
  // Only the page itself arrives: none of its scripts and styles.
  let release = () => {};
  const held = new Promise<void>((done) => (release = done));
  await page.route('**/*', async (route) => {
    if (route.request().resourceType() !== 'document') await held;
    await route.fallback();
  });
  await page.reload({ waitUntil: 'commit' });
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  expect(
    await page.evaluate(() => getComputedStyle(document.documentElement).backgroundColor),
  ).toBe('rgb(248, 241, 227)');
  await expect(page.locator('meta[name="theme-color"]')).toHaveAttribute('content', '#f8f1e3');
  await expect(page.getByRole('button', { name: 'Settings', exact: true })).toHaveCount(0);
  release();
  // The app takes over from it: what that script wrote on the page is gone. Over the development server
  // its 600 modules come through the route above, which took a full computer 5.8 seconds.
  await expect(page.getByRole('button', { name: 'Settings', exact: true })).toBeVisible({
    timeout: 30_000,
  });
  expect(
    await page.evaluate(() => document.documentElement.style.getPropertyValue('background-color')),
  ).toBe('');
  expect(await background(page)).toBe('rgb(248, 241, 227)');
});

test('visuals follow the chat’s text and screens the interface’s @webkit', async ({ page }) => {
  const screenId = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa';
  await page.addInitScript((id) => {
    if (top !== window) return;
    localStorage.setItem(
      'test-screens',
      JSON.stringify([
        {
          id,
          revision: 1,
          title: 'Release checklist',
          description: 'The steps of a release',
          environmentId: '11111111-1111-4111-8111-111111111111',
          project: 'C:\\Projects\\studio',
          folder: 'C:\\Projects\\studio',
          conversationId: 'cccccccc-cccc-4ccc-8ccc-cccccccccccc',
          createdAt: '2026-10-02T12:00:00.000Z',
          updatedAt: '2026-10-02T12:00:00.000Z',
          html: '<h1>Steps</h1><p id="step">Build, test, deploy</p>',
          actions: [],
        },
      ]),
    );
  }, screenId);
  await start(page, {
    settings: {
      themes: { dark: 'nord' },
      fonts: { interface: 'Inter Variable', chat: 'Source Serif 4 Variable' },
      sizes: { interface: 16, chat: 21 },
    },
  });
  await reply(
    page,
    `<p id="total">Twelve rows</p><p style="color:var(--primary)">Four shown</p>
      <button id="more" style="margin-left:180px" onclick="this.textContent = 'All shown'">More</button>`,
  );
  const iframe = page.locator('iframe[title="Rows visualization"]');
  const visual = page.frameLocator('iframe[title="Rows visualization"]');
  await expect(visual.locator('#total')).toBeVisible();
  const text = await style(prose(page));
  expect(text).toMatchObject({ font: 'Source Serif 4 Variable', fontSize: '21px' });
  // The page keeps the size it was written in, and its frame shows it as large as the chat's text.
  expect(await style(visual.locator('body'))).toMatchObject({
    font: text.font,
    color: text.color,
    fontSize: '14px',
  });
  await expect
    .poll(() =>
      visual
        .locator('body')
        .evaluate(() =>
          [...document.fonts].some(
            (face) => face.status === 'loaded' && /Source Serif/.test(face.family),
          ),
        ),
    )
    .toBe(true);
  const scale = (frame: Locator) =>
    frame.evaluate(
      (element) => element.getBoundingClientRect().width / (element as HTMLElement).offsetWidth,
    );
  expect(await scale(iframe)).toBeCloseTo(1.5, 2);
  // As wide as the text around it, and as high as what it shows.
  const around = (await page.locator('.message:not(.user) .prose').first().boundingBox())!;
  const frame = (await iframe.boundingBox())!;
  expect(frame.x).toBeCloseTo(around.x, 0);
  expect(frame.width).toBeCloseTo(around.width, 0);
  await expect
    .poll(() =>
      visual.locator('html').evaluate((page) => page.scrollHeight <= page.clientHeight + 1),
    )
    .toBe(true);
  expect(
    await visual
      .locator('p')
      .nth(1)
      .evaluate((element) => getComputedStyle(element).color),
  ).toBe('rgb(136, 192, 208)');
  // The pointer lands where the reader sees what is under it.
  const more = await visual.locator('#more').evaluate((button) => {
    const { x, y, width, height } = button.getBoundingClientRect();
    return { x: x + width / 2, y: y + height / 2 };
  });
  const shownAt = (await iframe.boundingBox())!;
  await page.mouse.click(shownAt.x + more.x * 1.5, shownAt.y + more.y * 1.5);
  await expect(visual.locator('#more')).toHaveText('All shown');

  await page.getByRole('tab', { name: /^Screens/ }).click();
  await page.getByRole('button', { name: 'Release checklist', exact: true }).click();
  const screen = page.frameLocator('iframe[title="Release checklist screen"]');
  await expect(screen.locator('#step')).toBeVisible();
  expect((await style(screen.locator('body'))).font).toBe('Inter Variable');
  expect(await scale(page.locator('iframe[title="Release checklist screen"]'))).toBeCloseTo(
    16 / 13,
    2,
  );
  // Another theme reaches the open page without loading it again.
  await screen.locator('body').evaluate(() => ((window as any).kept = true));
  const before = (await style(screen.locator('body'))).color;
  await openSettings(page);
  await page.getByRole('radio', { name: 'Light', exact: true }).click();
  await page.getByRole('tab', { name: /^Screens/ }).click();
  await page.getByRole('button', { name: 'Release checklist', exact: true }).click();
  await expect.poll(async () => (await style(screen.locator('body'))).color).not.toBe(before);
  expect(await screen.locator('body').evaluate(() => (window as any).kept)).toBe(true);
});

test('a theme is copied as text and imported again, and other text is refused', async ({
  page,
}) => {
  await start(page, { settings: { themes: { dark: 'dracula' } } });
  await page.evaluate(() => {
    navigator.clipboard.writeText = async (text: string) => {
      (window as any).copied = text;
    };
  });
  await openSettings(page);
  await page.getByRole('button', { name: 'Copy theme as text', exact: true }).click();
  const copied = JSON.parse(await page.evaluate(() => (window as any).copied));
  expect(copied).toMatchObject({
    name: 'Dracula',
    mode: 'dark',
    colors: { background: '#282a36', accent: '#bd93f9' },
  });

  await page.getByRole('button', { name: 'Import theme', exact: true }).click();
  const field = page.getByRole('textbox', { name: 'Theme to import', exact: true });
  const add = page.getByRole('button', { name: 'Import', exact: true });
  await expect(field).toBeFocused();
  await expect(add).toBeDisabled();
  await field.fill('body { background: red }');
  await add.click();
  await expect(page.getByRole('alert')).toHaveText('This is not a theme.');
  await expect(field).toHaveValue('body { background: red }');
  expect(await background(page)).toBe('rgb(40, 42, 54)');
  // Escape puts it away, and what was pasted is there when it opens again.
  await field.press('Escape');
  await expect(field).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Import theme', exact: true })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(field).toBeFocused();
  await expect(field).toHaveValue('body { background: red }');

  // A light theme pasted while dark shows turns the app light, with that theme.
  await field.fill(
    '```json\n' +
      JSON.stringify({
        name: 'Mint',
        colors: { background: '#f2fbf6', text: '#123326', accent: '#128a5c' },
      }) +
      '\n```',
  );
  await expect(page.getByRole('alert')).toHaveCount(0);
  await add.click();
  await expect(field).toHaveCount(0);
  await expect(page.getByRole('radio', { name: 'Light', exact: true })).toBeChecked();
  await expect(theme(page, 'Mint', 'Light')).toBeChecked();
  await expect(theme(page, 'Mint', 'Light')).toBeFocused();
  await expect.poll(() => background(page)).toBe('rgb(242, 251, 246)');
  // The same one again has a name of its own.
  await page.getByRole('button', { name: 'Copy theme as text', exact: true }).click();
  await page.getByRole('button', { name: 'Import theme', exact: true }).click();
  await field.fill(await page.evaluate(() => (window as any).copied));
  await add.click();
  await expect(theme(page, 'Mint 2', 'Light')).toBeChecked();
});

test('System has a theme for each appearance, and another tab’s choice arrives @webkit', async ({
  page,
  context,
}) => {
  await page.emulateMedia({ colorScheme: 'dark' });
  await start(page);
  await openSettings(page);
  await expect(themes(page, 'Light')).toHaveCount(0);
  await page.getByRole('radio', { name: 'System', exact: true }).click();
  await theme(page, 'Gruvbox Dark').click();
  // The other appearance is chosen without being shown.
  await theme(page, 'Solarized Light', 'Light').click();
  await expect.poll(() => background(page)).toBe('rgb(40, 40, 40)');
  await page.emulateMedia({ colorScheme: 'light' });
  await expect.poll(() => background(page)).toBe('rgb(253, 246, 227)');
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  // Colors now edits the light theme.
  await expect(well(page, 'Background')).toHaveAccessibleName('Background, #fdf6e3');

  const other = await context.newPage();
  await mockDesktop(other, 'capabilities');
  await other.goto('/');
  await openSettings(other);
  await other.getByRole('radio', { name: 'Dark', exact: true }).click();
  await theme(other, 'Tokyo Night').click();
  await expect.poll(() => background(page)).toBe('rgb(26, 27, 38)');
  await expect(theme(page, 'Tokyo Night')).toBeChecked();
});

test('what another tab saves comes in beside what was just changed here', async ({ page }) => {
  await start(page);
  await openSettings(page);
  const kept = (key: string) =>
    page.evaluate((key) => JSON.parse(localStorage.getItem(key) ?? 'null'), key);
  const strength = page
    .getByRole('group', { name: 'Chats in the list', exact: true })
    .getByRole('slider', { name: 'Strength', exact: true });
  await strength.focus();
  await page.keyboard.press('End');
  await expect(strength).toHaveAttribute('aria-valuetext', '100');
  // Before that is saved, another tab saves something else, and what it knew of the rest.
  await page.evaluate(() => {
    const key = 'agent-studio.appearance';
    localStorage.setItem(key, JSON.stringify({ version: 1, corners: 2, sizes: { chat: 17 } }));
    dispatchEvent(new StorageEvent('storage', { key }));
  });
  await expect(strength).toHaveAttribute('aria-valuetext', '100');
  await expect.poll(() => kept('agent-studio.rows')).toMatchObject({ power: 100 });
  expect(await kept('agent-studio.appearance')).toMatchObject({ corners: 2, sizes: { chat: 17 } });
  // One it has yet to hear of is not written over either.
  await strength.focus();
  await page.keyboard.press('Home');
  await page.evaluate(() =>
    localStorage.setItem('agent-studio.appearance', JSON.stringify({ version: 1, corners: 0 })),
  );
  await expect.poll(() => kept('agent-studio.rows')).toMatchObject({ power: 10 });
  expect(await kept('agent-studio.appearance')).toEqual({ version: 2, corners: 0 });
  // Nor is what it chose of Dark, Light and System, until one of these is chosen here.
  const mode = () => page.evaluate(() => localStorage.getItem('agent-studio.theme'));
  await strength.focus();
  await page.keyboard.press('End');
  await page.evaluate(() => localStorage.setItem('agent-studio.theme', 'light'));
  await expect.poll(() => kept('agent-studio.rows')).toMatchObject({ power: 100 });
  expect(await mode()).toBe('light');
  await page.evaluate(() =>
    dispatchEvent(new StorageEvent('storage', { key: 'agent-studio.theme' })),
  );
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await page.evaluate(() => localStorage.setItem('agent-studio.theme', 'system'));
  await page.getByRole('radio', { name: 'Dark', exact: true }).click();
  await expect.poll(mode).toBe('dark');
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
});

// It is open in another tab still, or comes from a computer that has yet to be updated.
test('a page of an earlier release takes neither its first theme nor mint names away', async ({
  page,
}) => {
  await start(page);
  await openSettings(page);
  await theme(page, 'Graphite').click();
  const rows = page.getByRole('group', { name: 'Chats in the list', exact: true });
  await rows.getByRole('combobox', { name: 'Template', exact: true }).click();
  await page.getByRole('option', { name: 'Mint', exact: true }).click();
  const kept = (key: string) =>
    page.evaluate((key) => JSON.parse(localStorage.getItem(key) ?? 'null'), key);
  await expect
    .poll(() => kept('agent-studio.appearance-newer'))
    .toMatchObject({
      appearance: { themes: { dark: 'graphite' } },
      rows: { work: ['full', 'sweep'], colors: { name: 'mint', sweep: 'aqua' } },
    });
  // What 2.0.5 saves of both as its user changes the corners and how strong the light beside a row is.
  const saves = (texts: Record<string, object>) =>
    page.evaluate((texts) => {
      for (const [key, value] of Object.entries(texts)) {
        localStorage.setItem(key, JSON.stringify({ version: 1, ...value }));
        dispatchEvent(new StorageEvent('storage', { key }));
      }
    }, texts);
  const there = { work: ['sweep'], colors: { work: 'green', done: 'blue' }, power: 80 };
  await saves({ 'agent-studio.appearance': { corners: 2 }, 'agent-studio.rows': there });
  const strength = rows.getByRole('slider', { name: 'Strength', exact: true });
  await expect(strength).toHaveAttribute('aria-valuetext', '80');
  const root = page.locator('html');
  const isMint = async () => {
    await expect(theme(page, 'Graphite')).toBeChecked();
    await expect(root).toHaveAttribute('data-row-work', 'full sweep');
    await expect(root).toHaveCSS('--row-works', '#acfdd1');
    await expect(root).toHaveCSS('--row-core', '#77e8dc');
    await expect(root).toHaveCSS('--radius-scale', '2');
  };
  await isMint();
  await page.reload();
  await openSettings(page);
  await isMint();
  // What is chosen there of the very thing is the last word on it.
  await saves({
    'agent-studio.appearance': { themes: { dark: 'nord' }, corners: 2 },
    'agent-studio.rows': { ...there, work: ['white'] },
  });
  await expect(theme(page, 'Nord')).toBeChecked();
  await expect(root).toHaveAttribute('data-row-work', 'white');
});

test('themes and colors work from the keyboard', async ({ page }) => {
  await start(page);
  await openSettings(page);
  await page.getByRole('radio', { name: 'Dark', exact: true }).focus();
  await page.keyboard.press('Tab');
  await expect(theme(page, 'Leaf Dark')).toBeFocused();
  await page.keyboard.press('ArrowRight');
  await expect(theme(page, 'Graphite')).toBeFocused();
  await page.keyboard.press('ArrowRight');
  await expect(theme(page, 'Black')).toBeFocused();
  await expect(theme(page, 'Black')).toBeChecked();
  await expect.poll(() => background(page)).toBe('rgb(0, 0, 0)');
  await page.keyboard.press('End');
  await expect(theme(page, 'Solarized Dark')).toBeChecked();
  await page.keyboard.press('ArrowRight');
  await expect(theme(page, 'Leaf Dark')).toBeChecked();

  await well(page, 'Accent').focus();
  await page.keyboard.press('Enter');
  const picker = page.getByRole('dialog', { name: 'Accent', exact: true });
  const area = picker.getByRole('slider', { name: 'Saturation and brightness', exact: true });
  await expect(area).toBeFocused();
  await page.keyboard.press('End');
  await expect(area).toHaveAttribute('aria-valuetext', /^Saturation 100%/);
  await page.keyboard.press('Shift+ArrowLeft');
  await expect(area).toHaveAttribute('aria-valuetext', /^Saturation 90%/);
  await page.keyboard.press('PageDown');
  await expect(area).toHaveAttribute('aria-valuetext', /brightness 77%$/);
  // A gray has no hue of its own, and the picker stays at the one it had.
  const hue = picker.getByRole('slider', { name: 'Hue', exact: true });
  const at = await hue.inputValue();
  await page.keyboard.press('Home');
  await expect(area).toHaveAttribute('aria-valuetext', /^Saturation 0%/);
  expect(await hue.inputValue()).toBe(at);
  await page.keyboard.press('Tab');
  await expect(hue).toBeFocused();
  await page.keyboard.press('Home');
  await expect(hue).toHaveValue('0');
  // Three digits may be the start of six: Enter takes them, and Escape leaves the color as it is.
  const text = picker.getByRole('textbox', { name: 'Accent as text', exact: true });
  const before = await text.inputValue();
  await text.fill('#0af');
  await page.keyboard.press('Escape');
  await expect(picker).toHaveCount(0);
  await expect(well(page, 'Accent')).toBeFocused();
  await expect(well(page, 'Accent')).toHaveAccessibleName(`Accent, ${before}`);
  await page.keyboard.press('Enter');
  await text.fill('#0af');
  await page.keyboard.press('Enter');
  await expect(picker).toHaveCount(0);
  await expect(well(page, 'Accent')).toBeFocused();
  await expect(well(page, 'Accent')).toHaveAccessibleName('Accent, #00aaff');
  // Leaving the picker closes it.
  await page.keyboard.press('Enter');
  await expect(picker).toBeVisible();
  await page.keyboard.press('Shift+Tab');
  await page.keyboard.press('Shift+Tab');
  await expect(picker).toHaveCount(0);
});

test('text stays readable whatever colors are picked @webkit', async ({ page }) => {
  await start(page);
  await openSettings(page);
  const give = async (name: string, color: string) => {
    await well(page, name).click();
    const picker = page.getByRole('dialog', { name, exact: true });
    await picker.getByRole('textbox', { name: `${name} as text`, exact: true }).fill(color);
    return picker;
  };
  const picker = await give('Text', '#111114');
  await expect(picker.getByRole('status')).toHaveText(/^Shown as #[0-9a-f]{6}\s+to stay readable$/);
  await page.keyboard.press('Escape');
  // A white background turns the rest of the app light with it.
  await give('Background', '#ffffff');
  await page.keyboard.press('Escape');
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await give('Sidebar', '#101010');
  await page.keyboard.press('Escape');
  const least = () =>
    page.evaluate(() => {
      const channels = (color: string) => color.match(/[\d.]+/g)!.map(Number);
      const light = (color: string) => {
        const [r, g, b] = channels(color).map((value) => {
          const share = value / 255;
          return share <= 0.04045 ? share / 12.92 : ((share + 0.055) / 1.055) ** 2.4;
        });
        return 0.2126 * r + 0.7152 * g + 0.0722 * b;
      };
      const ground = (element: Element | null): string => {
        for (let at = element; at; at = at.parentElement) {
          const color = getComputedStyle(at).backgroundColor;
          if (channels(color)[3] !== 0) return color;
        }
        return 'rgb(255, 255, 255)';
      };
      return Math.min(
        ...['#appearance-heading', '#appearance-colors', '.sidebar .sidebar-tools button'].map(
          (selector) => {
            const element = document.querySelector(selector)!;
            const [a, b] = [light(getComputedStyle(element).color), light(ground(element))];
            return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
          },
        ),
      );
    });
  // Buttons fade to their new color.
  await expect.poll(least).toBeGreaterThan(4.4);
});

test('contrast, chat width and corners change the layout, and Reset gives it back @webkit', async ({
  page,
}) => {
  await start(page);
  await reply(page);
  const row = page.locator('.conversation-list .conversation-item').first();
  const composer = page.locator('.composer');
  const width = async () => (await composer.boundingBox())!.width;
  const corner = () =>
    composer.evaluate((element) => Number.parseFloat(getComputedStyle(element).borderRadius));
  const usual = { width: await width(), corner: await corner() };

  const layout = async (name: string, choice: string) => {
    await openSettings(page);
    const group = page.getByRole('radiogroup', { name, exact: true });
    await group.getByRole('radio', { name: choice, exact: true }).click();
    await expect(group.getByRole('radio', { name: choice, exact: true })).toBeChecked();
    await row.click();
  };
  await layout('Chat width', 'Narrow');
  expect(await width()).toBeCloseTo(usual.width - 140, 0);
  await layout('Chat width', 'Full');
  expect(await width()).toBeGreaterThan(usual.width + 100);
  const area = (await page.locator('#chat-area').boundingBox())!;
  expect(await width()).toBeLessThanOrEqual(area.width);
  await layout('Corners', 'Square');
  expect(await corner()).toBe(0);
  await layout('Corners', 'Round');
  expect(await corner()).toBeCloseTo(usual.corner * 1.5, 1);

  await openSettings(page);
  const reset = page.getByRole('button', { name: 'Reset layout', exact: true });
  await reset.click();
  await expect(reset).toHaveCount(0);
  // What the sidebar's animations do without it is in sidebar-motion.spec.ts.
  const animations = page.getByRole('checkbox', { name: 'Sidebar animations', exact: true });
  await animations.uncheck();
  await reset.click();
  await expect(animations).toBeChecked();
  await expect(reset).toHaveCount(0);
  // More contrast is a change to the theme, so it is the user's own from here on.
  const contrast = page.getByRole('slider', { name: 'Contrast', exact: true });
  const muted = await token(page, '--text-muted');
  await contrast.focus();
  await page.keyboard.press('End');
  await expect(contrast).toHaveAttribute('aria-valuetext', '+100%');
  await expect(theme(page, 'Leaf Dark copy')).toBeChecked();
  expect(await token(page, '--text-muted')).not.toBe(muted);
  await row.click();
  expect({ width: await width(), corner: await corner() }).toEqual(usual);
});

test('Ctrl with +, - and 0 zooms the desktop window, which keeps its look to open with', async ({
  page,
}) => {
  await start(page);
  const look = () =>
    page.evaluate(() => JSON.parse(localStorage.getItem('test-window-look') ?? 'null'));
  const graphite = { background: '#111113', theme: 'dark' };
  await expect.poll(look).toEqual({ ...graphite, zoom: 1 });
  const input = page.getByLabel('Message', { exact: true });
  await input.focus();
  await page.keyboard.press('Control+Equal');
  await expect.poll(look).toEqual({ ...graphite, zoom: 1.1 });
  await page.keyboard.press('Control+Equal');
  await page.keyboard.press('Control+Equal');
  await expect.poll(look).toEqual({ ...graphite, zoom: 1.5 });
  await page.keyboard.press('Control+Minus');
  await expect.poll(look).toEqual({ ...graphite, zoom: 1.25 });
  await expect(input).toHaveValue('');
  await openSettings(page);
  const zoom = page.getByRole('spinbutton', { name: 'Zoom', exact: true });
  await expect(zoom).toHaveValue('125%');
  await page.getByRole('button', { name: 'Increase zoom', exact: true }).click();
  await expect(zoom).toHaveValue('150%');
  await zoom.fill('95');
  await zoom.press('Enter');
  await expect(zoom).toHaveValue('95%');
  await expect.poll(look).toEqual({ ...graphite, zoom: 0.95 });
  await page.keyboard.press('Control+0');
  await expect(zoom).toHaveValue('100%');
  await theme(page, 'Midnight').click();
  await expect.poll(look).toEqual({ background: '#0e1320', theme: 'dark', zoom: 1 });
  // It keeps the background of the appearance that shows, whatever chose it, and under System it is
  // dark or light as the system is.
  await page.getByRole('radio', { name: 'Light', exact: true }).click();
  await expect.poll(look).toEqual({ background: '#ffffff', theme: 'light', zoom: 1 });
  await page.emulateMedia({ colorScheme: 'dark' });
  await page.getByRole('radio', { name: 'System', exact: true }).click();
  await expect.poll(look).toEqual({ background: '#0e1320', theme: null, zoom: 1 });
  await page.emulateMedia({ colorScheme: 'light' });
  await expect.poll(look).toEqual({ background: '#ffffff', theme: null, zoom: 1 });
});

test.describe('the Viewer on a phone', () => {
  test.use({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true });

  test('has every choice but Zoom, without scrolling sideways at any size @webkit', async ({
    page,
  }, testInfo) => {
    const directory = mkdtempSync(join(tmpdir(), 'studio-appearance-'));
    const token = 'synthetic-appearance-workspace-key';
    const server = createRelay({ token, directory, webDirectory: resolve('build') });
    await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
    const url = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
    const fits = async () => {
      const wide = await page.evaluate(() => {
        const page = document.querySelector('.page-scroll')!;
        const edge = page.getBoundingClientRect().right;
        return {
          scrolls: page.scrollWidth > page.clientWidth,
          past: [...page.querySelectorAll('section[aria-labelledby="appearance-heading"] *')]
            .filter(
              (element) =>
                element.getBoundingClientRect().right > edge + 0.5 &&
                // The light over a name goes on beyond it, where that cuts it.
                !element.closest('pre, .row-sweep'),
            )
            .map((element) => element.className || element.tagName),
        };
      });
      expect(wide).toEqual({ scrolls: false, past: [] });
    };
    try {
      await seedAndPairPwa(page, url, token, initialWorkspace());
      await page.getByRole('button', { name: 'Open conversations' }).click();
      await openSettings(page);
      await expect(page.getByRole('spinbutton', { name: 'Zoom', exact: true })).toHaveCount(0);
      await expect(page.getByRole('radiogroup', { name: 'Resources', exact: true })).toHaveCount(0);
      await expect(page.getByRole('radiogroup', { name: 'Chat width', exact: true })).toBeVisible();
      await expect(
        page.getByRole('checkbox', { name: 'Sidebar animations', exact: true }),
      ).toBeVisible();
      await fits();
      await page.screenshot({ path: testInfo.outputPath('phone-appearance.png') });
      // The sample of the rows stays above whatever one goes to of their choices.
      const rows = page.getByRole('group', { name: 'Chats in the list', exact: true });
      await rows.getByText('Each color', { exact: true }).click();
      const last = rows.getByRole('combobox', { name: 'Failed', exact: true });
      await last.scrollIntoViewIfNeeded();
      const [sample, choice] = [
        (await rows.locator('.sample').boundingBox())!,
        (await last.boundingBox())!,
      ];
      expect(sample.y).toBeGreaterThanOrEqual(0);
      expect(sample.y + sample.height).toBeLessThanOrEqual(choice.y);
      await page.screenshot({ path: testInfo.outputPath('phone-rows.png') });
      const size = page.getByRole('spinbutton', { name: 'Interface text size', exact: true });
      for (const each of ['20', '11']) {
        await size.fill(each);
        await size.press('Enter');
        await expect(size).toHaveValue(each);
        await fits();
        await page.screenshot({ path: testInfo.outputPath(`phone-appearance-${each}.png`) });
      }
      // Its own color picker opens whole within the screen.
      await well(page, 'Accent').click();
      const picker = page.getByRole('dialog', { name: 'Accent', exact: true });
      await expect(picker).toBeVisible();
      const box = (await picker.boundingBox())!;
      expect(box.x).toBeGreaterThanOrEqual(0);
      expect(box.x + box.width).toBeLessThanOrEqual(390);
      expect(box.y).toBeGreaterThanOrEqual(0);
      expect(box.y + box.height).toBeLessThanOrEqual(844);
      await page.screenshot({ path: testInfo.outputPath('phone-color.png') });
      await picker.getByRole('button', { name: 'Violet', exact: true }).click();
      await expect(theme(page, 'Leaf Dark copy')).toBeChecked();
      await page.reload();
      await expect(page.locator('.page-scroll, #chat-area').first()).toBeVisible();
      expect(
        await page.evaluate(() =>
          getComputedStyle(document.documentElement).getPropertyValue('--accent').trim(),
        ),
      ).toBe('#aa94fd');
    } finally {
      server.closeAllConnections();
      await new Promise<void>((done) => server.close(() => done()));
      rmSync(directory, { recursive: true, force: true });
    }
  });
});
