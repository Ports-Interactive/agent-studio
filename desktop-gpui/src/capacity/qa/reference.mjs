// Chromium desktop rendering of the static Svelte build. Tauri calls use the
// repository's existing desktop mock. No installed application is involved.
import assert from 'node:assert/strict';
import { join } from 'node:path';
import { existsSync, readFileSync } from 'node:fs';
import { chromium } from 'playwright';
import sirv from 'sirv';
import { fixture as serve } from '../../../relay-client/tests/fixture.mjs';
import { mockDesktop } from '../../../../tests/desktop-helper.ts';
import { chooseTestFolder } from '../../../../tests/folder-helper.ts';
import { capacityFixture } from './fixture.mjs';

export async function renderReference({ build, profile, out, scale = 1.5 }) {
  assert(existsSync(join(profile, '.studio-qa')));
  const record = JSON.parse(readFileSync(join(profile, 'workspace.json'), 'utf8'));
  const { ids, snapshot, resources, history } = capacityFixture();
  assert.deepEqual(
    record.chats.map((c) => c.id),
    Object.values(ids),
  );
  const conversations = record.chats.map(({ id, file }) => {
    assert.equal(file, id + '.1.json');
    return JSON.parse(readFileSync(join(profile, 'chats', file), 'utf8'));
  });
  const workspace = { ...record.rest, conversations };
  const server = await serve({ serve: sirv(build, { single: true }) });
  let browser;
  try {
    browser = await chromium.launch();
    const context = await browser.newContext({
      viewport: { width: 1200, height: 760 },
      deviceScaleFactor: scale,
      locale: 'pt-BR',
      timezoneId: 'America/Sao_Paulo',
    });
    const page = await context.newPage();
    page.setDefaultTimeout(12000);
    await page.route('**/*', (r) =>
      new URL(r.request().url()).origin === server.origin ? r.continue() : r.abort(),
    );
    await mockDesktop(page, 'capabilities');
    await page.addInitScript(
      ({ workspace, snapshot, history, resources }) => {
        for (const [key, value] of Object.entries({
          'test-workspace': workspace,
          'test-pc-state': snapshot,
          'test-pc-history': history,
          'test-resources': resources,
        }))
          localStorage.setItem(key, JSON.stringify(value));
      },
      { workspace, snapshot, history, resources },
    );
    const button = (name) => page.getByRole('button', { name, exact: true });
    const shot = async (name) => {
      await page.evaluate(() => document.fonts.ready);
      await page.waitForTimeout(440);
      await page.screenshot({ path: join(out, 'reference-pc-' + name + '.png') });
      console.log(
        name,
        await page.evaluate(() =>
          [
            ...document.querySelectorAll(
              'dialog[open], dialog[open] > header, dialog[open] .body, .pc-dialog .identity, .pc-dialog .entry, .resources-dialog .tile, .pc-active, .pc-hold',
            ),
          ]
            .filter((e, i, all) => all.findIndex((x) => x.className === e.className) === i)
            .map((e) => {
              const b = e.getBoundingClientRect();
              const c = getComputedStyle(e);
              return [
                e.className,
                [b.x, b.y, b.width, b.height].map(Math.round).join(' '),
                c.fontSize,
                c.lineHeight,
              ];
            }),
        ),
      );
    };
    const bottom = async (selector) =>
      page
        .locator(selector + ' .body')
        .evaluate((e) => e.scrollTo({ top: e.scrollHeight, behavior: 'instant' }));
    try {
      await page.goto(server.origin);
      await page.locator('.pc-button').waitFor();
      await page.locator('.resource-compact').waitFor();
      await page.getByText('History', { exact: true }).first().click();
      await page.locator('.conversation-item', { hasText: 'Review the sidebar' }).first().click();
      await page.locator('.pc-button').click();
      await page.getByLabel('Builds and runs').first().waitFor();
      await shot('live');
      await bottom('.pc-dialog');
      await shot('history');
      await page.locator('.pc-dialog button.row').first().click();
      await page.locator('.pc-dialog .identity').waitFor();
      await shot('detail');
      await bottom('.pc-dialog');
      await shot('processes');
      await button('Close reservations').click();
      await page.locator('.resource-compact').click();
      await page.locator('.resources-dialog .owner-row').first().waitFor();
      await shot('resources');
      await button('GPU memory').click();
      await button('Programs of Build desktop app').click();
      await bottom('.resources-dialog');
      await shot('programs');
      await page.keyboard.press('Escape');
      await button('Shut down when chats finish').click();
      await page.locator('.shutdown-countdown').waitFor();
      await shot('countdown');
      await button('Cancel').click();

      // Use the native tests' synthetic provider channel and actual app turn
      // handling to exercise wait and active cards inside a running response.
      await button('New conversation').click();
      await chooseTestFolder(page);
      await page.getByRole('textbox', { name: 'Message', exact: true }).fill('Review the sidebar');
      await button('Send message').click();
      await page.waitForFunction(() => Object.keys(window.capabilityRuns ?? {}).length > 0);
      const project = async (id, holding) =>
        page.evaluate(
          ({ snapshot, id, holding }) => {
            const run = Object.values(window.capabilityRuns)[0];
            const data = JSON.parse(
              JSON.stringify(snapshot, (_key, value) =>
                value === id ? run.conversationId : value,
              ),
            );
            data.revision = holding ? 32 : 33;
            run.emit({
              kind: 'tool',
              tool: {
                category: 'tool',
                revision: holding ? 1 : 2,
                status: holding ? 'running' : 'complete',
                facts: [],
                sources: [],
                agents: [],
                id: 'claude:wait',
                name: 'Wait for the computer',
                operation: 'pcWait',
              },
            });
            window.emitTauriEvent('studio-pc', data);
          },
          { snapshot, id, holding },
        );
      await project(ids.ui, true);
      await page.locator('.pc-hold').waitFor();
      await shot('wait');
      await project(ids.app, false);
      await page.locator('.pc-active').waitFor();
      await shot('active');
    } catch (e) {
      await shot('problem');
      throw new Error(e.message.split('\n').slice(0, 4).join('\n'));
    }
  } finally {
    await browser?.close();
    await server.close();
  }
}
