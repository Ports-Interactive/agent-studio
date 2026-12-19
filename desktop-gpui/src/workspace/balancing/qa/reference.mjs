import assert from 'node:assert/strict';
import { join } from 'node:path';
import { existsSync, readFileSync } from 'node:fs';
import { chromium } from 'playwright';
import sirv from 'sirv';
import { fixture as serve } from '../../../../relay-client/tests/fixture.mjs';
import { mockDesktop } from '../../../../../tests/desktop-helper.ts';
import { balanceAccounts } from './journey.mjs';

// Original unmodified Svelte bundle, original 1.x desktop Playwright adapter
// with the same per-connection percentages returned by our native QA peers.
export async function renderReference({ build, profile, out }) {
  assert(existsSync(join(profile, '.studio-qa')));
  const index = JSON.parse(readFileSync(join(profile, 'workspace.json'), 'utf8'));
  assert.deepEqual(index.chats, []);
  const { first } = balanceAccounts(index);
  assert.equal(index.rest.preferences.connectionByProvider.codex, first);
  assert(!index.rest.preferences.balanceAccounts);
  const rates = JSON.parse(readFileSync(join(profile, '.balance-qa.json'), 'utf8'));
  const workspace = { ...index.rest, conversations: [] };
  const server = await serve({ serve: sirv(build, { single: true }) });
  let browser;
  try {
    browser = await chromium.launch();
    for (const phone of [false, true]) {
      const size = phone ? 'phone' : 'desktop';
      const context = await browser.newContext({
        viewport: phone ? { width: 390, height: 844 } : { width: 1200, height: 760 },
        isMobile: phone,
        hasTouch: phone,
        deviceScaleFactor: phone ? 1 : 1.5,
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
        ({ workspace, rates }) => {
          localStorage.setItem('test-workspace', JSON.stringify(workspace));
          const transport = window.__TAURI_INTERNALS__;
          const invoke = transport.invoke;
          transport.invoke = async (command, args) => {
            const result = await invoke(command, args);
            if (command === 'get_installation') {
              const { id, computerId } = workspace.fleet.environments[0];
              return { ...result, id, computerId, name: 'Test computer' };
            }
            if (command === 'read_usage' && rates[args.connectionId]) {
              for (const w of result.windows) {
                const short = w.label === '5-hour';
                w.resetsAt = Math.floor(Date.now() / 1000) + (short ? 9000 : 432000);
                w.usedPercent = rates[args.connectionId][short ? 0 : 1];
              }
            }
            return result;
          };
        },
        { workspace, rates },
      );
      await page.goto(server.origin);
      const button = (name) => page.getByRole('button', { name, exact: true });
      const nav = async (key) => {
        if (phone) await button('Open conversations').click();
        await button(key).click();
      };
      const capture = async (tag, element) => {
        await page.evaluate(() => document.fonts.ready);
        await element.evaluate((e) => e.scrollIntoView({ block: 'center' }));
        await page.waitForTimeout(480);
        const prefix = join(out, 'reference-' + size + '-balance-' + tag);
        await page.screenshot({ path: prefix + '.png' });
        await element.screenshot({ path: prefix + '-detail.png' });
        console.log('balance-reference', size, tag);
      };
      const check = async (group, reading) => {
        const used = group.getByRole('progressbar', { name: '5-hour limit used', exact: true });
        await used.waitFor();
        await page.waitForFunction(
          ({ group, reading }) =>
            [...document.querySelectorAll(group + ' [role="progressbar"]')].some((el) =>
              el.getAttribute('aria-valuetext')?.startsWith(reading + '% used,'),
            ),
          {
            group: reading === 45 ? 'body' : 'section[aria-labelledby="new-chats-heading"]',
            reading,
          },
        );
        assert((await used.getAttribute('aria-valuetext')).startsWith(reading + '% used,'));
      };
      await nav('Connections');
      const overall = page.getByRole('region', { name: 'Overall usage', exact: true });
      await check(overall, 45);
      await capture('overall', overall);
      await nav('Settings');
      const card = page.locator('section[aria-labelledby="new-chats-heading"]');
      await card.getByRole('checkbox', { name: 'Start on the least used account' }).check();
      await check(card, 45);
      await capture('settings', card);
      await card.getByRole('checkbox', { name: 'Codex secondary' }).uncheck();
      await check(card, 82);
      await capture('excluded', card);
      await context.close();
    }
  } finally {
    await browser?.close();
    await server.close();
  }
}
