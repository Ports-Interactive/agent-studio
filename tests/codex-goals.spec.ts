import { test, expect, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';

const lastRequest = (page: Page) =>
  page.evaluate(() => JSON.parse(localStorage.getItem('test-last-request')!));
const goal = (status: string, revision: number) => ({
  revision,
  objective: 'Ship the release notes',
  status,
  tokenBudget: 50000,
  tokensUsed: 1800,
  timeUsedSeconds: 45,
});

async function sendText(page: Page, text: string) {
  await page.getByLabel('Message', { exact: true }).fill(text);
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
}

test('a Codex goal starts from /goal, shows above the composer, and resumes or clears from there', async ({
  page,
}) => {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await chooseTestFolder(page);
  // Codex's own commands are offered as Codex's terminal offers them.
  await page.getByLabel('Message', { exact: true }).fill('/go');
  await expect(page.getByRole('option', { name: /\/goal/ })).toBeVisible();
  await sendText(page, '/goal Ship the release notes');
  await expect(page.getByRole('button', { name: 'Stop response' })).toBeVisible();
  const request = await lastRequest(page);
  expect(request.goal).toEqual({ action: 'set', objective: 'Ship the release notes' });
  const bar = page.getByRole('group', { name: 'Goal', exact: true });
  await page.evaluate(
    (g) => (window as any).emitCapability({ kind: 'goal', goal: g }),
    goal('active', 1),
  );
  await expect(bar).toContainText('Pursuing goal');
  await expect(bar).toContainText('Ship the release notes');
  await expect(bar).toContainText('1.8K / 50K');
  // Nothing acts on it while Codex pursues it.
  await expect(bar.getByRole('button')).toHaveCount(0);
  await page.evaluate(
    (g) => {
      const w = window as any;
      w.emitCapability({ kind: 'goal', goal: g });
      w.finishCapabilities('complete');
    },
    goal('paused', 2),
  );
  await expect(page.getByRole('button', { name: 'Stop response' })).toHaveCount(0);
  await expect(bar).toContainText('Paused goal');
  await bar.screenshot({ path: 'artifacts/codex-goals/bar.png' });
  await page.getByLabel('Message', { exact: true }).fill('A note for later');
  await bar.getByRole('button', { name: 'Resume goal', exact: true }).click();
  expect((await lastRequest(page)).goal).toEqual({ action: 'resume' });
  await expect(page.locator('.message.user').last()).toContainText('/goal resume');
  await expect(page.getByLabel('Message', { exact: true })).toHaveValue('A note for later');
  await page.evaluate(
    (g) => {
      const w = window as any;
      w.emitCapability({ kind: 'goal', goal: g });
      w.finishCapabilities('complete');
    },
    goal('complete', 3),
  );
  await expect(bar).toContainText('Goal achieved');
  await expect(bar.getByRole('button', { name: 'Resume goal' })).toHaveCount(0);
  await bar.getByRole('button', { name: 'Clear goal', exact: true }).click();
  expect((await lastRequest(page)).goal).toEqual({ action: 'clear' });
  await page.evaluate(() => {
    const w = window as any;
    w.emitCapability({
      kind: 'goal',
      goal: {
        revision: 1,
        objective: '',
        status: '',
        tokensUsed: 0,
        timeUsedSeconds: 0,
        cleared: true,
      },
    });
    w.finishCapabilities('complete');
  });
  await expect(bar).toHaveCount(0);

  // A review runs in place of a turn, of the changes or by its instructions.
  await page.getByLabel('Message', { exact: true }).fill('');
  await sendText(page, '/review Look at the parser');
  expect((await lastRequest(page)).review).toEqual({ instructions: 'Look at the parser' });
  await page.evaluate(() => (window as any).finishCapabilities('complete'));
  await expect(page.getByRole('button', { name: 'Stop response' })).toHaveCount(0);
});
