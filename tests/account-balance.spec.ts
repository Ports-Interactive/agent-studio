import { test, expect, type Locator, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';

type Usage = {
  '5-hour'?: number | null;
  Weekly?: number | null;
  /**
   * Hours until a limit resets, where a test gives them; an hour otherwise, as the mock has it,
   * so every week is on its last day and the accounts compare among themselves.
   */
  resets?: { '5-hour'?: number; Weekly?: number };
};

// Each account reports the usage a test gives it, read again whenever the app asks.
async function prepare(page: Page, mode?: string) {
  await mockDesktop(page, mode);
  await page.addInitScript(() => {
    const native = (window as any).__TAURI_INTERNALS__;
    const invoke = native.invoke;
    native.invoke = async (command: string, args: any) => {
      const result = await invoke(command, args);
      const own = JSON.parse(
        localStorage.getItem(`test-usage-percent-${args?.connectionId}`) ?? 'null',
      );
      if (command === 'read_usage' && own)
        for (const window of result.windows) {
          if (window.label in own) window.usedPercent = own[window.label];
          const hours = own.resets?.[window.label];
          if (hours != null) window.resetsAt = Math.floor(Date.now() / 1000) + hours * 3600;
        }
      return result;
    };
  });
  await page.goto('/');
}

// Adds a separate profile in Connections, stays there, and returns its connection id.
async function addAccount(page: Page, provider: 'Claude' | 'Codex', name: string) {
  // The Connections button leaves Connections when it is already open.
  if (!(await page.getByRole('heading', { name: 'Connections', exact: true }).isVisible()))
    await page.getByRole('button', { name: 'Connections', exact: true }).click();
  await page.getByRole('button', { name: 'Add account', exact: true }).first().click();
  const dialog = page.getByRole('dialog', { name: 'Add account', exact: true });
  await dialog.getByRole('combobox', { name: 'Account provider' }).click();
  await page.getByRole('option', { name: provider, exact: true }).click();
  await dialog.getByRole('textbox', { name: 'Account name', exact: true }).fill(name);
  await dialog.getByRole('button', { name: 'Add account', exact: true }).click();
  await expect(dialog).toHaveCount(0);
  // Adding opens its sign-in; an account still to sign in to takes no chats.
  const id = await connectionOf(page, name);
  const row = page
    .locator('.fleet-account')
    .filter({ has: page.getByRole('heading', { name, exact: true }) });
  await expect(row).toContainText('Sign-in needed');
  await page.evaluate((id) => (window as any).finishSignIn(id, 'connected'), id);
  await expect(row).not.toContainText('Sign-in needed');
  return id;
}
const connectionOf = (page: Page, name: string) =>
  page.evaluate((name) => {
    const fleet = JSON.parse(localStorage.getItem('test-workspace')!).fleet;
    const account = fleet.accounts.find((a: { name: string }) => a.name === name);
    return fleet.connections.find((c: { accountId: string }) => c.accountId === account.id)
      .id as string;
  }, name);
const setUsage = (page: Page, connection: string, usage: Usage) =>
  page.evaluate(
    ([connection, usage]) => localStorage.setItem(`test-usage-percent-${connection}`, usage),
    [connection, JSON.stringify(usage)],
  );
// How often an account's usage was read.
const readings = (page: Page, connection: string) =>
  page.evaluate(
    (connection) =>
      JSON.parse(localStorage.getItem('test-usage-requests') ?? '[]').filter(
        (request: { connectionId: string }) => request.connectionId === connection,
      ).length,
    connection,
  );
// Returning to the window reads usage again; resolves once `connection` was read after it.
async function returnToWindow(page: Page, connection: string) {
  const before = await readings(page, connection);
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await expect.poll(() => readings(page, connection)).toBeGreaterThan(before);
}

const agent = (page: Page) => page.getByRole('combobox', { name: 'Agent', exact: true });
const message = (page: Page) => page.getByLabel('Message', { exact: true });
const newChat = (page: Page) =>
  page.getByRole('button', { name: 'New conversation', exact: true }).click();
async function pick(page: Page, name: string) {
  await agent(page).click();
  await page.getByRole('option', { name, exact: true }).click();
}
async function send(page: Page, text: string) {
  await message(page).fill(text);
  await page.getByRole('button', { name: 'Send message' }).click();
  await expect(page.locator('[data-testid="message"][data-status="complete"]')).toHaveCount(2);
}
// Sends a message whose reply goes on running, as the desktop mock's `slow` replies do.
async function start(page: Page, text: string) {
  await message(page).fill(text);
  await page.getByRole('button', { name: 'Send message' }).click();
  await expect(page.locator('[data-testid="message"][data-status="running"]')).toHaveCount(1);
}
async function balance(page: Page, enabled = true) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const option = page.getByRole('checkbox', { name: 'Start on the least used account' });
  await option.setChecked(enabled);
  await expect(option).toBeEnabled();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
}
const saved = (page: Page) =>
  page.evaluate(() => JSON.parse(localStorage.getItem('test-workspace')!).preferences);
const accountOf = (page: Page, name: string) =>
  page.evaluate(
    (name) =>
      JSON.parse(localStorage.getItem('test-workspace')!).fleet.accounts.find(
        (a: { name: string }) => a.name === name,
      ).id as string,
    name,
  );
// The accounts Settings lists under the option, agent by agent and computer by computer, each
// with whether new chats there may start on it.
const accounts = (page: Page) => page.getByRole('group', { name: 'Accounts new chats start on' });
const accountsOn = (page: Page, computer = 'Desktop', agentName = 'Claude') =>
  accounts(page)
    .getByRole('group', { name: agentName, exact: true })
    .getByRole('group', { name: computer, exact: true });
async function include(page: Page, name: string, included: boolean, computer = 'Desktop') {
  const option = accountsOn(page, computer).getByRole('checkbox', { name, exact: true });
  await option.setChecked(included);
  await expect(option).toBeEnabled();
}
// Runs `act` in Settings and returns to the chat.
async function inSettings(page: Page, act: () => Promise<void>) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await act();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
}

// Two Claude accounts with the usage given, in a folder, with Claude as the agent of new chats.
async function twoClaudeAccounts(page: Page, login: Usage, second: Usage, mode?: string) {
  await prepare(page, mode);
  const ids = {
    second: await addAccount(page, 'Claude', 'Second Claude'),
    login: await connectionOf(page, 'Claude CLI login'),
  };
  await setUsage(page, ids.login, login);
  await setUsage(page, ids.second, second);
  await page.getByRole('button', { name: 'Connections', exact: true }).click();
  await chooseTestFolder(page);
  await pick(page, 'Claude · Claude CLI login');
  return ids;
}

test('new chats start on the least used account once Settings turns that on', async ({ page }) => {
  const ids = await twoClaudeAccounts(
    page,
    { '5-hour': 60, Weekly: 50 },
    { '5-hour': 20, Weekly: 40 },
  );
  // Off unless turned on: a new chat starts with the account last chosen.
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Claude CLI login/);
  expect((await saved(page)).balanceAccounts).toBeUndefined();

  // The new chat that is open follows the option at once, by what is left of each account's week
  // weighed by its 5-hour limit.
  await balance(page);
  await expect(agent(page)).toHaveText(/Claude · Second Claude/);
  await expect(agent(page)).toHaveAttribute('title', /^Account chosen by usage\. /);
  await expect.poll(async () => (await saved(page)).balanceAccounts).toBe(true);
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Second Claude/);
  // Its welcome names the account it starts on.
  await expect(page.locator('.welcome-account')).toBeVisible();
  await expect(page.getByText('A conversation with Claude · Second Claude')).toBeVisible();

  // Each new chat reads the accounts again, so it follows what they used meanwhile.
  await setUsage(page, ids.second, { '5-hour': 90, Weekly: 40 });
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Claude CLI login/);

  // The option is kept on this device, and the chat a start of the app opens follows it too,
  // whichever account was chosen last.
  await setUsage(page, ids.second, { '5-hour': 5, Weekly: 40 });
  await page.reload();
  await expect(agent(page)).toBeEnabled();
  await expect(agent(page)).toHaveText(/Claude · Second Claude/);
  expect((await saved(page)).connectionByProvider.claude).toBe(ids.login);

  // Turned off, new chats start with the account last chosen again.
  await balance(page, false);
  await expect.poll(async () => (await saved(page)).balanceAccounts).toBeUndefined();
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Claude CLI login/);
  await expect(agent(page)).not.toHaveAttribute('title', /chosen by usage/);
});

test('an account chosen by hand stays, and a draft keeps the account it was written under', async ({
  page,
}) => {
  const ids = await twoClaudeAccounts(
    page,
    { '5-hour': 60, Weekly: 50 },
    { '5-hour': 20, Weekly: 40 },
  );
  await balance(page);
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Second Claude/);

  // Choosing an account for the chat is the user's call, whatever the accounts used.
  await pick(page, 'Claude · Claude CLI login');
  await expect(agent(page)).toHaveText(/Claude · Claude CLI login/);
  await returnToWindow(page, ids.login);
  await expect(agent(page)).toHaveText(/Claude · Claude CLI login/);
  await expect(agent(page)).not.toHaveAttribute('title', /chosen by usage/);

  // The next new chat is balanced again.
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Second Claude/);

  // An account does not change under a draft, even once another has far more room.
  await message(page).fill('A draft written under the second account');
  await setUsage(page, ids.second, { '5-hour': 95, Weekly: 40 });
  await returnToWindow(page, ids.second);
  await expect(agent(page)).toHaveText(/Claude · Second Claude/);
  // Empty again, the new chat moves to the account with room.
  await message(page).fill('');
  await expect(agent(page)).toHaveText(/Claude · Claude CLI login/);

  // Chat on an account's row in Connections names that account.
  await setUsage(page, ids.second, { '5-hour': 1, Weekly: 1 });
  await page.getByRole('button', { name: 'Connections', exact: true }).click();
  await page
    .locator('.fleet-account')
    .filter({ has: page.getByRole('heading', { name: 'Claude CLI login', exact: true }) })
    .getByRole('button', { name: 'Chat', exact: true })
    .click();
  await expect(agent(page)).toHaveText(/Claude · Claude CLI login/);
  await returnToWindow(page, ids.login);
  await expect(agent(page)).toHaveText(/Claude · Claude CLI login/);
});

test('level accounts take turns, then their 5-hour limits decide', async ({ page }) => {
  const ids = await twoClaudeAccounts(
    page,
    { '5-hour': 30, Weekly: 50 },
    { '5-hour': 30, Weekly: 53 },
  );
  await balance(page);
  // Three points of their week apart is level, and neither account has answered: the first one
  // listed.
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Claude CLI login/);
  await send(page, 'First chat');
  // Then the account that answered longest ago, here the one that never did.
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Second Claude/);
  await send(page, 'Second chat');
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Claude CLI login/);
  const requests = await page.evaluate(() => localStorage.getItem('test-last-request'));
  expect(JSON.parse(requests!).agent.connectionId).toBe(ids.second);

  // Between level accounts the 5-hour limit decides before whose turn it is.
  await setUsage(page, ids.login, { '5-hour': 33, Weekly: 50 });
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Second Claude/);

  // `/new` goes on with the same agent, on the account balancing chooses.
  await setUsage(page, ids.login, { '5-hour': 2, Weekly: 50 });
  await setUsage(page, ids.second, { '5-hour': 40, Weekly: 50 });
  await message(page).fill('/new Another idea');
  await message(page).press('Enter');
  await expect(message(page)).toHaveValue('Another idea');
  await expect(agent(page)).toHaveText(/Claude · Claude CLI login/);
  // The account it was typed under was balancing's choice, not one of the user's to remember.
  await balance(page, false);
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Claude CLI login/);
  expect((await saved(page)).connectionByProvider.claude).toBe(ids.login);
});

test('replies running on an account leave the next new chats to another', async ({ page }) => {
  // Replies go on until stopped, as long ones do, and the readings stay as they are.
  await twoClaudeAccounts(
    page,
    { '5-hour': 10, Weekly: 30 },
    { '5-hour': 10, Weekly: 60 },
    'slow',
  );
  await balance(page);
  // The account further behind in its week takes the chat.
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Claude CLI login/);
  await start(page, 'A long task');
  // The reply running there shares what is left of that account's 5-hour limit with a new chat,
  // which goes where it has more room of its own, however far behind the first one's week is.
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Second Claude/);
  await start(page, 'Another long task');
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Claude CLI login/);
});

test('an account without room or to sign in to is left out', async ({ page }) => {
  const ids = await twoClaudeAccounts(
    page,
    { '5-hour': 99, Weekly: 10 },
    { '5-hour': 100, Weekly: 10 },
  );
  await balance(page);
  // A limit used up, and a weekly one whatever the 5-hour limit says.
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Claude CLI login/);
  await setUsage(page, ids.second, { '5-hour': 0, Weekly: 100 });
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Claude CLI login/);
  await setUsage(page, ids.second, { '5-hour': 0, Weekly: 99 });
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Second Claude/);

  // An account that needs signing in cannot answer, however little it used.
  await page.evaluate(
    (id) => localStorage.setItem(`test-auth-connection-${id}`, 'login'),
    ids.second,
  );
  await page.getByRole('button', { name: 'Connections', exact: true }).click();
  await page.getByRole('button', { name: 'Refresh connections', exact: true }).click();
  await expect(
    page
      .locator('.fleet-account')
      .filter({ has: page.getByRole('heading', { name: 'Second Claude', exact: true }) }),
  ).toContainText('Sign-in needed');
  await page.getByRole('button', { name: 'Connections', exact: true }).click();
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Claude CLI login/);
});

test('accounts without a 5-hour limit are balanced by their weekly one', async ({ page }) => {
  await prepare(page);
  const second = await addAccount(page, 'Codex', 'Second Codex');
  const login = await connectionOf(page, 'Codex CLI login');
  // Codex as this app reads most accounts: a weekly limit and no 5-hour one.
  await setUsage(page, login, { '5-hour': null, Weekly: 70 });
  await setUsage(page, second, { '5-hour': null, Weekly: 20 });
  await page.getByRole('button', { name: 'Connections', exact: true }).click();
  await chooseTestFolder(page);
  await balance(page);
  await newChat(page);
  await expect(agent(page)).toHaveText(/Codex · Second Codex/);
  await setUsage(page, login, { '5-hour': null, Weekly: 5 });
  await newChat(page);
  await expect(agent(page)).toHaveText(/Codex · Codex CLI login/);

  // Where they report a 5-hour limit, it weighs their week: with little of it left, the account
  // furthest behind in its week leaves the chat to the other, and takes it again once it has room.
  await setUsage(page, login, { '5-hour': 95, Weekly: 5 });
  await setUsage(page, second, { '5-hour': 10, Weekly: 90 });
  await newChat(page);
  await expect(agent(page)).toHaveText(/Codex · Second Codex/);
  await setUsage(page, login, { '5-hour': 50, Weekly: 5 });
  await newChat(page);
  await expect(agent(page)).toHaveText(/Codex · Codex CLI login/);
});

test('a weekly limit that resets soon takes new chats, and comes first on its last day', async ({
  page,
}) => {
  await prepare(page);
  const second = await addAccount(page, 'Codex', 'Second Codex');
  const login = await connectionOf(page, 'Codex CLI login');
  // The report of 2026-11-28: 75% of a week used with less than a day to go, beside 40% with
  // four and a half days left. The first has 25% for today, the second 12% for each of its days.
  await setUsage(page, login, { '5-hour': null, Weekly: 75, resets: { Weekly: 20 } });
  await setUsage(page, second, { '5-hour': null, Weekly: 40, resets: { Weekly: 108 } });
  await page.getByRole('button', { name: 'Connections', exact: true }).click();
  await chooseTestFolder(page);
  await balance(page);
  await newChat(page);
  await expect(agent(page)).toHaveText(/Codex · Codex CLI login/);
  // Its bars say so: short of the earlier days' shares, with all that is left for today.
  await agent(page).click();
  await expect(
    page.getByRole('option', { name: 'Codex · Codex CLI login', exact: true }),
  ).toHaveAccessibleDescription('Weekly 75% used 25% under');
  await page.keyboard.press('Escape');
  // Nearly used up hours before its reset, it leaves new chats to the other.
  await setUsage(page, login, { '5-hour': null, Weekly: 98, resets: { Weekly: 3 } });
  await newChat(page);
  await expect(agent(page)).toHaveText(/Codex · Second Codex/);
  // On its last day it comes first while less than 95% of it is used, whatever the other has
  // for each of its days: here 10% against 90% with days to go.
  await setUsage(page, login, { '5-hour': null, Weekly: 90, resets: { Weekly: 20 } });
  await setUsage(page, second, { '5-hour': null, Weekly: 10, resets: { Weekly: 108 } });
  await newChat(page);
  await expect(agent(page)).toHaveText(/Codex · Codex CLI login/);
  // Not without room on its 5-hour limit for the chat.
  await setUsage(page, login, { '5-hour': 80, Weekly: 90, resets: { Weekly: 20 } });
  await newChat(page);
  await expect(agent(page)).toHaveText(/Codex · Second Codex/);
  await setUsage(page, login, { '5-hour': 60, Weekly: 90, resets: { Weekly: 20 } });
  await newChat(page);
  await expect(agent(page)).toHaveText(/Codex · Codex CLI login/);
});

test('an account left out in Settings takes new chats only when chosen', async ({ page }) => {
  await prepare(page);
  const second = await addAccount(page, 'Claude', 'Second Claude');
  const third = await addAccount(page, 'Claude', 'Third Claude');
  const login = await connectionOf(page, 'Claude CLI login');
  await setUsage(page, login, { '5-hour': 60, Weekly: 10 });
  await setUsage(page, second, { '5-hour': 5, Weekly: 10 });
  await setUsage(page, third, { '5-hour': 30, Weekly: 10 });
  await page.getByRole('button', { name: 'Connections', exact: true }).click();
  await chooseTestFolder(page);
  await pick(page, 'Claude · Claude CLI login');

  // There is nothing to leave out while new chats start with the account last chosen.
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(accounts(page)).toHaveCount(0);
  const option = page.getByRole('checkbox', { name: 'Start on the least used account' });
  await option.setChecked(true);
  await expect(option).toBeEnabled();
  // Turned on, it lists the accounts it chooses between, under their agent and computer: those
  // of an agent with several of them on a computer, so neither the one Codex account nor the
  // Gemini login.
  await expect(accounts(page).getByRole('heading', { level: 3 })).toHaveAccessibleName('Claude');
  await expect(accounts(page).getByRole('heading', { level: 4 })).toHaveText(['Desktop']);
  await expect(accountsOn(page).locator('label')).toHaveText([
    'Claude CLI login',
    'Second Claude',
    'Third Claude',
  ]);
  for (const box of await accounts(page).getByRole('checkbox').all())
    await expect(box).toBeChecked();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(agent(page)).toHaveText(/Claude · Second Claude/);

  // Left out, the least used account gives the open new chat to the next one.
  await inSettings(page, () => include(page, 'Second Claude', false));
  await expect(agent(page)).toHaveText(/Claude · Third Claude/);
  expect((await saved(page)).balanceExcludedConnections).toEqual([second]);
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Third Claude/);
  await expect(agent(page)).toHaveAttribute('title', /^Account chosen by usage\. /);

  // It still answers a chat it is chosen for, and only that one.
  await pick(page, 'Claude · Second Claude');
  await returnToWindow(page, second);
  await expect(agent(page)).toHaveText(/Claude · Second Claude/);
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Third Claude/);

  // A restart keeps it out, though it is now the account last chosen.
  await page.reload();
  await expect(agent(page)).toBeEnabled();
  await expect(agent(page)).toHaveText(/Claude · Third Claude/);
  expect((await saved(page)).connectionByProvider.claude).toBe(second);

  // Taking part again, it is the least used account once more.
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(
    accountsOn(page).getByRole('checkbox', { name: 'Second Claude', exact: true }),
  ).not.toBeChecked();
  await include(page, 'Second Claude', true);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect.poll(async () => (await saved(page)).balanceExcludedConnections).toBeUndefined();
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Second Claude/);

  // With one account left new chats start there, and with none on the account last chosen.
  await inSettings(page, async () => {
    await include(page, 'Second Claude', false);
    await include(page, 'Third Claude', false);
  });
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Claude CLI login/);
  await inSettings(page, () => include(page, 'Claude CLI login', false));
  await newChat(page);
  await expect(agent(page)).toHaveText(/Claude · Second Claude/);
  await expect(agent(page)).not.toHaveAttribute('title', /chosen by usage/);

  // Another computer has a card of its own, also for an account connected on both, whose
  // choice there is apart from this computer's. A list an earlier release saved, by account,
  // counts on every computer until it is next changed.
  await page.evaluate(
    ({ secondAccount }) => {
      const workspace = JSON.parse(localStorage.getItem('test-workspace')!);
      const laptop = { id: crypto.randomUUID(), name: 'Laptop' };
      const environment = {
        id: crypto.randomUUID(),
        computerId: laptop.id,
        name: 'Windows',
        platform: 'windows',
      };
      const added = ['Claude CLI login', 'Laptop Claude'].map((name) => ({
        id: crypto.randomUUID(),
        name,
        provider: 'claude',
        purpose: 'personal',
      }));
      workspace.fleet.computers.push(laptop);
      workspace.fleet.environments.push(environment);
      workspace.fleet.accounts.push(...added);
      const connection = (accountId: string) => ({
        id: crypto.randomUUID(),
        environmentId: environment.id,
        accountId,
        profile: 'existing',
      });
      workspace.fleet.connections.push(
        ...added.map((account) => connection(account.id)),
        connection(secondAccount),
      );
      delete workspace.preferences.balanceExcludedConnections;
      workspace.preferences.balanceExcluded = [secondAccount];
      localStorage.setItem('test-workspace', JSON.stringify(workspace));
    },
    { secondAccount: await accountOf(page, 'Second Claude') },
  );
  await page.reload();
  await expect(agent(page)).toBeEnabled();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(accounts(page).getByRole('heading', { level: 4 })).toHaveText(['Desktop', 'Laptop']);
  await expect(accountsOn(page).locator('label')).toHaveText([
    'Claude CLI login',
    'Second Claude',
    'Third Claude',
  ]);
  await expect(accountsOn(page, 'Laptop').locator('label')).toHaveText([
    'Claude CLI login',
    'Laptop Claude',
    'Second Claude',
  ]);
  const box = (computer: string, name: string) =>
    accountsOn(page, computer).getByRole('checkbox', { name, exact: true });
  await expect(box('Desktop', 'Second Claude')).not.toBeChecked();
  await expect(box('Laptop', 'Second Claude')).not.toBeChecked();
  await expect(box('Desktop', 'Third Claude')).toBeChecked();
  await expect(box('Laptop', 'Claude CLI login')).toBeChecked();
  // Taking it back on the laptop leaves it out here, now by its connection.
  await include(page, 'Second Claude', true, 'Laptop');
  await expect(box('Desktop', 'Second Claude')).not.toBeChecked();
  await expect.poll(async () => (await saved(page)).balanceExcludedConnections).toEqual([second]);
  expect((await saved(page)).balanceExcluded).toBeUndefined();
  await include(page, 'Third Claude', false);
  await expect(box('Laptop', 'Second Claude')).toBeChecked();

  // An account that needs signing in says so where it does.
  await page.evaluate((id) => localStorage.setItem(`test-auth-connection-${id}`, 'login'), third);
  await page.getByRole('button', { name: 'Connections', exact: true }).click();
  await page.getByRole('button', { name: 'Refresh connections', exact: true }).click();
  await expect(
    page
      .locator('.fleet-account')
      .filter({ has: page.getByRole('heading', { name: 'Third Claude', exact: true }) }),
  ).toContainText('Sign-in needed');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(accountsOn(page).locator('label')).toHaveText([
    'Claude CLI login',
    'Second Claude',
    'Third ClaudeSign-in needed',
  ]);
  await expect(accountsOn(page, 'Laptop')).not.toContainText('Sign-in needed');
  await page
    .locator('section[aria-labelledby="new-chats-heading"]')
    .screenshot({ path: 'artifacts/balance-accounts.png' });

  // Turned off, the list goes, and the accounts left out are kept for the next time.
  await option.setChecked(false);
  await expect(accounts(page)).toHaveCount(0);
  await expect.poll(async () => (await saved(page)).balanceAccounts).toBeUndefined();
  expect((await saved(page)).balanceExcludedConnections).toEqual([second, third]);
});

test('Settings shows what the accounts balanced on a computer used together', async ({ page }) => {
  await prepare(page);
  const second = await addAccount(page, 'Claude', 'Second Claude');
  const third = await addAccount(page, 'Claude', 'Third Claude');
  const login = await connectionOf(page, 'Claude CLI login');
  // The mock reads every limit an hour before its reset: 80% of a 5-hour window has passed, and a
  // weekly one is in its last day, whose share takes it to 100%.
  await setUsage(page, login, { '5-hour': 95, Weekly: 50 });
  await setUsage(page, second, { '5-hour': 85, Weekly: 30 });
  await setUsage(page, third, { '5-hour': 60, Weekly: 10 });
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const option = page.getByRole('checkbox', { name: 'Start on the least used account' });
  await option.setChecked(true);
  await expect(option).toBeEnabled();

  // Each limit the accounts report, as their average beside the average of what is expected.
  const used = (label: string) =>
    accountsOn(page).getByRole('progressbar', { name: `${label} limit used`, exact: true });
  await expect(used('5-hour')).toHaveAttribute(
    'aria-valuetext',
    'Average of 3 accounts: 80% used, 80% expected, on pace',
  );
  await expect(used('Weekly')).toHaveAttribute(
    'aria-valuetext',
    'Average of 3 accounts: 30% used, 100% expected, 70% under pace',
  );
  await expect(accountsOn(page).locator('.pace-words')).toHaveText(['on pace', '70% under']);

  // An account left out no longer counts: the two left used more than is expected of them.
  await include(page, 'Third Claude', false);
  await expect(used('5-hour')).toHaveAttribute(
    'aria-valuetext',
    'Average of 2 accounts: 90% used, 80% expected, 10% over pace',
  );
  await expect(accountsOn(page).locator('.pace-words').first()).toHaveText('10% over');
  await expect(accountsOn(page).locator('.pool-limit').first()).toHaveAttribute(
    'title',
    'Average of 2 accounts: 90% used, 80% expected, 10% over pace',
  );
  await page
    .locator('section[aria-labelledby="new-chats-heading"]')
    .screenshot({ path: 'artifacts/balance-pool.png' });

  // Nor does one that needs signing in, which cannot take part.
  await page.evaluate((id) => localStorage.setItem(`test-auth-connection-${id}`, 'login'), second);
  await page.getByRole('button', { name: 'Connections', exact: true }).click();
  await page.getByRole('button', { name: 'Refresh connections', exact: true }).click();
  await expect(
    page
      .locator('.fleet-account')
      .filter({ has: page.getByRole('heading', { name: 'Second Claude', exact: true }) }),
  ).toContainText('Sign-in needed');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(used('Weekly')).toHaveAttribute(
    'aria-valuetext',
    'Average of 1 account: 50% used, 100% expected, 50% under pace',
  );
});

test('Connections shows what an agent’s accounts on a computer used together', async ({ page }) => {
  await prepare(page);
  const second = await addAccount(page, 'Claude', 'Second Claude');
  const login = await connectionOf(page, 'Claude CLI login');
  // An hour before every reset, as above: 80% of a 5-hour limit is expected and 100% of a weekly one.
  await setUsage(page, login, { '5-hour': 95, Weekly: 50 });
  await setUsage(page, second, { '5-hour': 85, Weekly: 30 });
  // Opened again, Connections reads its accounts again.
  await page.getByRole('button', { name: 'Connections', exact: true }).click();
  await page.getByRole('button', { name: 'Connections', exact: true }).click();
  const card = (agentName: string) =>
    page
      .getByRole('article', { name: 'Desktop computer', exact: true })
      .getByRole('article', { name: `${agentName} connections`, exact: true });
  const overall = card('Claude').getByRole('region', { name: 'Overall usage', exact: true });
  const used = (label: string) =>
    overall.getByRole('progressbar', { name: `${label} limit used`, exact: true });
  // As Settings shows it for the accounts balanced there.
  await expect(used('5-hour')).toHaveAttribute(
    'aria-valuetext',
    'Average of 2 accounts: 90% used, 80% expected, 10% over pace',
  );
  await expect(used('Weekly')).toHaveAttribute(
    'aria-valuetext',
    'Average of 2 accounts: 40% used, 100% expected, 60% under pace',
  );
  await expect(overall.locator('.pace-words')).toHaveText(['10% over', '60% under']);
  // An agent with a single account there has nothing to add up.
  await expect(card('Codex').getByRole('region', { name: 'Overall usage' })).toHaveCount(0);
  // Its bars line up with each account's own below.
  const left = (locator: Locator) =>
    locator.evaluate((element) => Math.round(element.getBoundingClientRect().left));
  const own = page.getByRole('region', { name: 'Usage for Second Claude', exact: true });
  const inLine = async () =>
    (await left(overall.locator('.pool-limit').nth(1))) ===
    (await left(own.locator('.account-limit').nth(1)));
  expect(await inLine()).toBe(true);
  await card('Claude').screenshot({ path: 'artifacts/connections-overall-usage.png' });
  // With larger text both still go one below the other in windows of the same width.
  const textSize = async (size: string) => {
    await page.getByRole('button', { name: 'Settings', exact: true }).click();
    const field = page.getByRole('spinbutton', { name: 'Interface text size', exact: true });
    await field.fill(size);
    await field.press('Enter');
    await page.getByRole('button', { name: 'Connections', exact: true }).click();
  };
  await textSize('18');
  const stacked = [];
  for (const width of [1380, 1180, 1060, 960, 860, 780]) {
    await page.setViewportSize({ width, height: 900 });
    await expect.poll(inLine, String(width)).toBe(true);
    const [first, second] = await overall
      .locator('.pool-limit')
      .evaluateAll((limits) => limits.map((limit) => limit.getBoundingClientRect().top));
    stacked.push(second > first);
  }
  expect(new Set(stacked).size).toBe(2);
  await textSize('13');
  // On a phone they go below their label, within the card.
  await page.setViewportSize({ width: 390, height: 844 });
  const box = (locator: Locator) =>
    locator.evaluate((element) => {
      const { top, bottom, right } = element.getBoundingClientRect();
      return { top, bottom, right };
    });
  const label = await box(overall.locator('.overall-label'));
  const bars = await box(overall.locator('.pool-limits'));
  expect(bars.top).toBeGreaterThanOrEqual(label.bottom);
  expect(bars.right).toBeLessThanOrEqual((await box(card('Claude'))).right);
  await overall.screenshot({ path: 'artifacts/connections-overall-usage-narrow.png' });
  await page.setViewportSize({ width: 1380, height: 900 });

  // An account Settings leaves out of balancing counts no more here than there.
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const option = page.getByRole('checkbox', { name: 'Start on the least used account' });
  await option.setChecked(true);
  await expect(option).toBeEnabled();
  await include(page, 'Second Claude', false);
  await page.getByRole('button', { name: 'Connections', exact: true }).click();
  await expect(used('5-hour')).toHaveAttribute(
    'aria-valuetext',
    'Average of 1 account: 95% used, 80% expected, 15% over pace',
  );
});

test('the next start shows the accounts’ last usage until it has read them all again', async ({
  page,
}) => {
  const ids = await twoClaudeAccounts(
    page,
    { '5-hour': 95, Weekly: 50 },
    { '5-hour': 85, Weekly: 30 },
  );
  const overall = page
    .getByRole('article', { name: 'Claude connections', exact: true })
    .getByRole('region', { name: 'Overall usage', exact: true });
  const used = (label: string) =>
    overall.getByRole('progressbar', { name: `${label} limit used`, exact: true });
  const own = (name: string) =>
    page
      .getByRole('region', { name: `Usage for ${name}`, exact: true })
      .getByRole('progressbar', { name: '5-hour limit used', exact: true });
  await page.getByRole('button', { name: 'Connections', exact: true }).click();
  await expect(used('5-hour')).toHaveAttribute(
    'aria-valuetext',
    'Average of 2 accounts: 90% used, 80% expected, 10% over pace',
  );
  // This device keeps the readings it took.
  await expect
    .poll(() => page.evaluate(() => localStorage.getItem('agent-studio.usage-readings') ?? ''))
    .toContain('"usedPercent":85');

  // The next start of the app reads the accounts again, which the test holds until it lets each
  // reading through, the CLI login's now lower.
  await setUsage(page, ids.login, { '5-hour': 55, Weekly: 50 });
  await page.evaluate(
    (held) => localStorage.setItem('test-hold-usage', JSON.stringify(held)),
    [ids.login, ids.second],
  );
  await page.addInitScript(() => {
    const state = window as any;
    const native = state.__TAURI_INTERNALS__;
    const invoke = native.invoke;
    native.invoke = async (command: string, args: any) => {
      const held: string[] = JSON.parse(localStorage.getItem('test-hold-usage') ?? '[]');
      if (command === 'read_usage' && held.includes(args?.connectionId))
        await new Promise((resolve) =>
          (state.heldUsage ??= []).push({ id: args.connectionId, resolve }),
        );
      return invoke(command, args);
    };
  });
  const release = (connection: string) =>
    page.evaluate((connection) => {
      const state = window as any;
      const held: string[] = JSON.parse(localStorage.getItem('test-hold-usage') ?? '[]');
      localStorage.setItem(
        'test-hold-usage',
        JSON.stringify(held.filter((id) => id !== connection)),
      );
      for (const read of state.heldUsage ?? []) if (read.id === connection) read.resolve();
    }, connection);
  await page.reload();

  // Below the composer, the CLI login's last reading shows as it was read, with its pace,
  // rather than waiting gray.
  const strip = page.locator('.composer-area .usage-strip');
  await expect(strip.getByRole('progressbar', { name: '5-hour limit used' })).toHaveAttribute(
    'aria-valuetext',
    /^95% used, 80% expected by now, 15% over pace\. Resets /,
  );
  await expect(strip).not.toContainText('Checking…');
  await page.locator('.composer-area').screenshot({ path: 'artifacts/usage-kept-composer.png' });

  // Connections shows each account's and what they used together at once.
  await page.getByRole('button', { name: 'Connections', exact: true }).click();
  await expect(own('Claude CLI login')).toHaveAttribute(
    'aria-valuetext',
    /^95% used, 80% expected by now, 15% over pace\. Resets /,
  );
  await expect(used('5-hour')).toHaveAttribute(
    'aria-valuetext',
    'Average of 2 accounts: 90% used, 80% expected, 10% over pace',
  );
  await overall.evaluate((region) => {
    const seen: string[] = ((window as any).overallSeen = []);
    const note = () => {
      const value = region.querySelector('[role="progressbar"]')?.getAttribute('aria-valuetext');
      if (value && seen.at(-1) !== value) seen.push(value);
    };
    note();
    new MutationObserver(note).observe(region, { attributes: true, childList: true, subtree: true });
  });
  // An account's newer reading shows in its own bars, while what they used together waits for
  // the other's.
  await release(ids.login);
  await expect(own('Claude CLI login')).toHaveAttribute(
    'aria-valuetext',
    /^55% used, 80% expected by now, 25% under pace\. Resets /,
  );
  await expect(used('5-hour')).toHaveAttribute(
    'aria-valuetext',
    'Average of 2 accounts: 90% used, 80% expected, 10% over pace',
  );
  await release(ids.second);
  await expect(used('5-hour')).toHaveAttribute(
    'aria-valuetext',
    'Average of 2 accounts: 70% used, 80% expected, 10% under pace',
  );
  // It changed once.
  expect(await page.evaluate(() => (window as any).overallSeen)).toEqual([
    'Average of 2 accounts: 90% used, 80% expected, 10% over pace',
    'Average of 2 accounts: 70% used, 80% expected, 10% under pace',
  ]);
});
