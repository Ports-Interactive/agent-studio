import { fixture, testDevice } from '../../../relay-client/tests/fixture.mjs';
import { join } from 'node:path';
import { chromium } from 'playwright';
import sirv from 'sirv';

// Capture only public controls against a temporary loopback 1.x relay. No
// issued key, browser storage, background pages or external endpoints.
export async function reference(build, out) {
  const browser = await chromium.launch();
  try {
    for (const phone of [false, true]) {
      const size = phone ? 'phone' : 'desktop';
      const server = await fixture({ serve: sirv(build, { single: true }) });
      try {
        const actor = testDevice(server);
        const member = phone ? 'Support chromium' : 'Support desktop';
        await actor.call('v1/workspace-admin/workspaces', { name: member, role: 'member' });
        const context = await browser.newContext({
          viewport: phone ? { width: 390, height: 844 } : { width: 1200, height: 760 },
          isMobile: phone,
          hasTouch: phone,
          deviceScaleFactor: phone ? 1 : 1.5,
          locale: 'pt-BR',
          timezoneId: 'America/Sao_Paulo',
          serviceWorkers: 'block',
        });
        await context.route('**/*', (route) =>
          new URL(route.request().url()).origin === server.origin
            ? route.continue()
            : route.abort(),
        );
        const page = await context.newPage();
        page.setDefaultTimeout(15000);
        await page.goto(server.origin);
        const button = (name) => page.getByRole('button', { name, exact: true });
        const dialog = (name) => page.getByRole('dialog', { name, exact: true });
        const nav = async (name) => {
          if (phone) await button('Open conversations').click();
          await button(name).click();
        };
        const capture = async (stage, target) => {
          await target.waitFor();
          await page.evaluate(() => document.fonts.ready);
          await target.evaluate((el) => el.scrollIntoView({ block: 'center' }));
          await page.waitForTimeout(450);
          const prefix = join(out, 'reference-' + size + '-' + stage);
          await page.screenshot({ path: prefix + '.png' });
          await target.screenshot({ path: prefix + '-detail.png' });
          console.log('Reference', size, stage);
        };
        await page.getByLabel('Workspace key', { exact: true }).fill(server.key);
        await button('Sign in').click();
        await nav('Connections');
        await capture('sync', page.locator('.fleet-relay'));
        await nav('Settings');
        await capture('admin-settings', page.locator('.workspace-administration'));
        await button('Manage workspace Owner').click();
        await capture('admin-owner', dialog('Manage workspace'));
        await button('Cancel').click();
        await button('Create workspace').click();
        await dialog('Create workspace').getByLabel('Workspace name', { exact: true }).fill(member);
        await dialog('Create workspace')
          .getByRole('button', { name: 'Create workspace', exact: true })
          .click();
        await dialog('Create workspace').getByRole('alert').waitFor();
        await capture('admin-duplicate', dialog('Create workspace'));
        await button('Cancel').click();
        await button('Manage workspace ' + member).click();
        await button('Disable workspace').click();
        await capture('admin-disable', dialog('Disable workspace'));
        await button('Back').click();
        await button('Rotate key').click();
        await capture('admin-rotate', dialog('Rotate workspace key'));
        await button('Back').click();
        await page.getByRole('combobox', { name: 'Workspace role' }).click();
        await page.getByRole('option', { name: 'Administrator' }).click();
        await button('Save changes').click();
        await capture('admin-transfer', dialog('Transfer administration'));
        await context.close();
      } finally {
        await server.close();
      }
    }
  } finally {
    await browser.close();
  }
}
