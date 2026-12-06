import { test, expect, type Locator, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';

const windows = '11111111-1111-4111-8111-111111111111';
const ubuntu = '33333333-3333-4333-8333-333333333333';
const saved = (page: Page) =>
  page.evaluate(() => JSON.parse(localStorage.getItem('test-workspace')!));

async function claudeOnUbuntu(page: Page) {
  await page.getByRole('button', { name: 'Connections', exact: true }).click();
  return page
    .getByRole('article', { name: 'WSL · Ubuntu computer' })
    .getByRole('article', { name: 'Claude connections' });
}

// Checks every account again, and waits until each check answered.
async function refreshConnections(page: Page) {
  const refresh = page.getByRole('button', { name: 'Refresh connections', exact: true });
  await page.evaluate(() => ((window as any).holdCli = ['detect_connection']));
  await refresh.click();
  await expect(refresh).toHaveAttribute('aria-busy', 'true');
  await page.evaluate(() => {
    const state = window as any;
    state.holdCli = [];
    for (const request of (state.pendingCli ?? []).splice(0)) request.resolve();
  });
  await expect(refresh).not.toHaveAttribute('aria-busy', 'true');
}

test('installs a CLI missing in WSL, where the Desktop accounts join and sign in once', async ({
  page,
}) => {
  await mockDesktop(page, 'computer-routing');
  await page.addInitScript(() => {
    if (sessionStorage.getItem('seeded')) return;
    sessionStorage.setItem('seeded', '1');
    localStorage.setItem('test-account-claude', 'me@example.com');
    localStorage.setItem('test-auth-wsl-claude', 'login');
  });
  await page.goto('/');
  const claude = await claudeOnUbuntu(page);
  await expect(claude.locator('.installation-status')).toHaveText('Not installed');
  await page.evaluate(() => ((window as any).holdInstall = true));
  await claude.getByRole('button', { name: 'Install Claude', exact: true }).click();
  await expect(claude.getByRole('button', { name: 'Installing…' })).toBeDisabled();
  await page.evaluate(() => (window as any).releaseInstall());
  await expect(claude.locator('.installation-status')).toHaveText('Installed');
  await expect(claude.getByRole('button', { name: 'Install Claude', exact: true })).toHaveCount(0);
  expect(await page.evaluate(() => (window as any).installCalls)).toEqual([
    { provider: 'claude', environmentId: ubuntu },
  ]);

  // The Desktop's Claude account joins Ubuntu by itself, under the same name, as a separate
  // profile that signs in once there through Claude Code's own login: the Windows login is never
  // lent to it.
  const workspace = await saved(page);
  const provider = (accountId: string) =>
    workspace.fleet.accounts.find((a: any) => a.id === accountId)?.provider;
  const desktopClaude = workspace.fleet.connections.find(
    (c: any) => c.environmentId === windows && provider(c.accountId) === 'claude',
  );
  const added = workspace.fleet.connections.filter(
    (c: any) => c.environmentId === ubuntu && provider(c.accountId) === 'claude',
  );
  // It is the only Claude account there: Ubuntu's own signed-out login does not join beside it.
  expect(added).toEqual([expect.objectContaining({ accountId: desktopClaude.accountId })]);
  expect(added[0]).toMatchObject({ profile: 'isolated' });
  const row = claude.locator(`[data-connection="${added[0].id}"]`);
  await expect(row).toContainText('Sign-in needed');
  await expect(claude.getByRole('button', { name: /^Add .+ here$/ })).toHaveCount(0);
  await row.getByRole('button', { name: 'Open sign-in' }).click();
  await expect
    .poll(() => page.evaluate(() => (window as any).signInCalls))
    .toEqual([added[0].id]);
  const connected = (id: string) =>
    page.evaluate((id) => {
      localStorage.setItem(`test-auth-connection-${id}`, 'ready');
      (window as any).finishSignIn(id, 'connected');
    }, id);
  await connected(added[0].id);
  // Connected: no status or sign-in line under the account.
  await expect(row.locator('.connection-hint')).toHaveCount(0);
  await page.screenshot({ path: 'artifacts/wsl-setup-connections.png', animations: 'disabled' });

  // Removed there, it stays removed through later refreshes.
  await claude.getByRole('button', { name: 'Manage account' }).click();
  const management = page.getByRole('dialog', { name: 'Manage account', exact: true });
  await management.getByRole('button', { name: 'Disconnect account' }).click();
  await management.getByRole('button', { name: 'Remove connection' }).click();
  await expect(management).toHaveCount(0);
  await expect(claude.locator('.fleet-account')).toHaveCount(0);
  await refreshConnections(page);
  await expect(claude.locator('.fleet-account')).toHaveCount(0);
  await expect(claude.getByRole('button', { name: 'Add account', exact: true })).toBeVisible();

  // Manage account on Desktop brings it back on request, and it signs in there again.
  await page
    .getByRole('article', { name: 'Desktop computer' })
    .getByRole('article', { name: 'Claude connections' })
    .getByRole('button', { name: 'Manage account' })
    .click();
  await management.getByRole('button', { name: 'Connect on WSL · Ubuntu', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Add account', exact: true });
  await dialog.getByRole('button', { name: 'Add account', exact: true }).click();
  await expect(dialog).toHaveCount(0);
  const again = (await saved(page)).fleet.connections.find(
    (c: any) => c.environmentId === ubuntu && c.accountId === desktopClaude.accountId,
  );
  expect(again).toMatchObject({ profile: 'isolated' });
  await expect
    .poll(() => page.evaluate(() => (window as any).signInCalls))
    .toEqual([added[0].id, again.id]);
  await connected(again.id);
  const back = claude.locator(`[data-connection="${again.id}"]`);
  await expect(back.locator('.connection-hint')).toHaveCount(0);

  // Its login is its own: the Windows login signing out leaves Ubuntu's alone.
  await page.evaluate(
    (id) => localStorage.setItem(`test-auth-connection-${id}`, 'login'),
    desktopClaude.id,
  );
  await refreshConnections(page);
  await expect(back.locator('.connection-hint')).toHaveCount(0);
  await expect(back).not.toContainText('Sign-in needed');
});

test('renames an account on every computer it is on, or on one of them alone', async ({ page }) => {
  // Reported 2026-12-06: with two accounts on Windows and one signed in inside WSL, a new name
  // for one showed on both computers at once, since the accounts that join a distribution are
  // the Windows ones under the same names.
  await mockDesktop(page, 'computer-routing');
  await page.addInitScript(() => {
    localStorage.setItem('test-wsl-installed-claude', '1');
    localStorage.setItem('test-account-claude', 'me@example.com');
    const native = (window as any).__TAURI_INTERNALS__;
    const original = native.invoke;
    native.invoke = async (command: string, args: any, options: any) => {
      if (command.startsWith('save_workspace') && (window as any).failSaves)
        throw new Error('Disk full');
      return original(command, args, options);
    };
  });
  await page.goto('/');
  const ubuntuCard = await claudeOnUbuntu(page);
  const desktop = page.getByRole('article', { name: 'Desktop computer' });
  const desktopCard = desktop.getByRole('article', { name: 'Claude connections' });
  const names = (card: Locator) => card.locator('.fleet-account h4');
  const row = (card: Locator, name: string) =>
    card
      .locator('.fleet-account')
      .filter({ has: page.getByRole('heading', { name, exact: true }) });
  const color = (card: Locator, name: string) =>
    row(card, name)
      .locator('.account-dot')
      .evaluate((dot) => (dot as HTMLElement).style.getPropertyValue('--account-color'));
  const dialog = page.getByRole('dialog', { name: 'Manage account', exact: true });
  const everywhere = dialog.getByRole('checkbox', { name: /^Also rename on / });
  const manage = (card: Locator, name: string) =>
    row(card, name).getByRole('button', { name: 'Manage account' }).click();
  const save = async (name: string) => {
    await dialog.getByRole('textbox', { name: 'Edit account name' }).fill(name);
    await dialog.getByRole('button', { name: 'Save account', exact: true }).click();
  };

  await desktop.getByRole('button', { name: 'Add account', exact: true }).click();
  const added = page.getByRole('dialog', { name: 'Add account', exact: true });
  await added.getByRole('textbox', { name: 'Account name', exact: true }).fill('Work');
  await added.getByRole('button', { name: 'Add account', exact: true }).click();
  await expect(added).toHaveCount(0);
  await refreshConnections(page);
  await expect(names(desktopCard)).toHaveText(['Claude CLI login', 'Work']);
  await expect(names(ubuntuCard)).toHaveText(['Claude CLI login', 'Work']);
  const before = (await saved(page)).fleet;

  // Manage account names the other computers a new name goes to.
  await manage(ubuntuCard, 'Work');
  await expect(everywhere).toHaveAccessibleName('Also rename on Desktop');
  await expect(everywhere).toBeChecked();
  await dialog.screenshot({ path: 'artifacts/manage-account-rename.png', animations: 'disabled' });
  await save('Company');
  await expect(dialog).toHaveCount(0);
  await expect(names(desktopCard)).toHaveText(['Claude CLI login', 'Company']);
  await expect(names(ubuntuCard)).toHaveText(['Claude CLI login', 'Company']);

  // Without them, the name is this computer's alone. A save that fails changes neither name and
  // keeps what was entered.
  const shared = await color(desktopCard, 'Company');
  await manage(desktopCard, 'Company');
  await expect(everywhere).toHaveAccessibleName('Also rename on WSL · Ubuntu');
  await everywhere.uncheck();
  await page.evaluate(() => ((window as any).failSaves = true));
  await save('Company on Windows');
  await expect(dialog.getByRole('alert')).toContainText('Disk full');
  await expect(names(desktopCard)).toHaveText(['Claude CLI login', 'Company']);
  await expect(names(ubuntuCard)).toHaveText(['Claude CLI login', 'Company']);
  await expect(everywhere).not.toBeChecked();
  await page.evaluate(() => ((window as any).failSaves = false));
  await dialog.getByRole('button', { name: 'Save account', exact: true }).click();
  await expect(dialog).toHaveCount(0);
  await expect(names(desktopCard)).toHaveText(['Claude CLI login', 'Company on Windows']);
  await expect(names(ubuntuCard)).toHaveText(['Claude CLI login', 'Company']);
  for (const [card, name] of [
    [desktopCard, 'Company on Windows'],
    [ubuntuCard, 'Company'],
  ] as const)
    expect(await color(card, name)).toBe(shared);

  // Both keep their connection, with its login and chats, and the renamed account does not join
  // Ubuntu a second time.
  await refreshConnections(page);
  await expect(names(desktopCard)).toHaveText(['Claude CLI login', 'Company on Windows']);
  await expect(names(ubuntuCard)).toHaveText(['Claude CLI login', 'Company']);
  const connections = (fleet: any) =>
    fleet.connections.map(({ accountId: _, ...connection }: any) => connection);
  expect(connections((await saved(page)).fleet)).toEqual(connections(before));
  await manage(desktopCard, 'Company on Windows');
  await expect(dialog.getByRole('textbox', { name: 'Edit account name' })).toBeVisible();
  await expect(everywhere).toHaveCount(0);
  await dialog.getByRole('button', { name: 'Cancel', exact: true }).click();

  // An account signed in to another login in Ubuntu is renamed there alone unless asked.
  const login = before.accounts.find((a: any) => a.name === 'Claude CLI login');
  const other = before.connections.find(
    (c: any) => c.environmentId === ubuntu && c.accountId === login.id,
  );
  await page.evaluate(
    (id) => localStorage.setItem(`test-account-connection-${id}`, 'other@example.com'),
    other.id,
  );
  await refreshConnections(page);
  await manage(ubuntuCard, 'Claude CLI login');
  await expect(everywhere).not.toBeChecked();
  await save('Other');
  await expect(dialog).toHaveCount(0);
  await expect(names(desktopCard)).toHaveText(['Claude CLI login', 'Company on Windows']);
  await expect(names(ubuntuCard)).toHaveText(['Other', 'Company']);
});

test('an installer failure says why and can be tried again', async ({ page }) => {
  await mockDesktop(page, 'computer-routing');
  await page.addInitScript(() =>
    localStorage.setItem(
      'test-install-error',
      'curl is not installed in this distribution. Install it with its package manager, then try again.',
    ),
  );
  await page.goto('/');
  const claude = await claudeOnUbuntu(page);
  await claude.getByRole('button', { name: 'Install Claude', exact: true }).click();
  await expect(claude).toContainText('curl is not installed in this distribution.');
  await expect(claude.locator('.installation-status')).toHaveText('Not installed');
  await page.evaluate(() => localStorage.removeItem('test-install-error'));
  await claude.getByRole('button', { name: 'Install Claude', exact: true }).click();
  await expect(claude.locator('.installation-status')).toHaveText('Installed');
});
