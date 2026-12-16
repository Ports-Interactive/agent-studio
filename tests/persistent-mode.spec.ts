import { test, expect, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';
import {
  chooseReasoning,
  reasoningLevels,
  reasoningPicker,
  reasoningSlider,
} from './reasoning-helper';

// What Codex 0.178.0 lists for a profile with GPT-6.3 Astra, the model that offers the mode.
const astra = {
  id: 'gpt-6.3-astra',
  name: 'GPT-6.3 Astra',
  reasoningLevels: ['low', 'medium', 'high', 'xhigh', 'max', 'ultra'],
  defaultReasoning: 'low',
  contextWindow: 400000,
  contextSource: 'Fixture metadata',
  persistent: true,
  persistentDetail: 'Keep working on long-running tasks',
};
const sol = {
  id: 'gpt-6.2-sol',
  name: 'GPT-6.2 Sol',
  reasoningLevels: ['low', 'high'],
  defaultReasoning: 'low',
};
const models = [{ ...astra, id: '', name: 'CLI default · GPT-6.3 Astra' }, astra, sol];

const emit = (page: Page, event: unknown) =>
  page.evaluate((e) => (window as any).emitCapability(e), event);
const call = (id: string, operation: string, name: string, extra = {}) => ({
  kind: 'tool',
  tool: {
    id,
    operation,
    name,
    category: 'tool',
    revision: 1,
    status: 'complete',
    facts: [],
    sources: [],
    agents: [],
    ...extra,
  },
});
/** A message the agent sends the user while its reply goes on. */
const tell = (page: Page, id: string, text: string, at = new Date().toISOString()) =>
  emit(page, { kind: 'progress', id, revision: 1, text, interim: at });
const restEvent = (id: string, startMs: number, minutes: number, next: string, extra = {}) =>
  call(id, 'rest', 'Rest', {
    status: 'running',
    startMs,
    until: Date.now() + minutes * 60_000,
    detail: next,
    ...extra,
  });
const question = (id: string, text: string, options: string[]) => ({
  kind: 'question',
  question: {
    id,
    revision: 1,
    status: 'pending',
    nonblocking: true,
    questions: [
      {
        id: '["request_user_input_async","q1",0]',
        header: '',
        question: text,
        options: options.map((label) => ({ label, description: '' })),
        multiSelect: false,
      },
    ],
  },
});

async function open(page: Page, offered: unknown[] = models) {
  await page.addInitScript(
    (models) => localStorage.setItem('test-codex-models', JSON.stringify(models)),
    offered,
  );
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await chooseTestFolder(page);
}
const input = (page: Page) => page.getByLabel('Message', { exact: true });
const steer = (page: Page) => page.getByRole('button', { name: 'Steer', exact: true });
const picker = (page: Page, name: string) => page.getByRole('combobox', { name, exact: true });
const reasoning = reasoningPicker;
async function pickModel(page: Page, name: RegExp) {
  await picker(page, 'Model').click();
  await page.getByRole('option', { name }).click();
}
const sent = (page: Page) => page.getByTestId('sent-message');
const reply = (page: Page) => page.getByTestId('message').last();
const lastRequest = (page: Page) =>
  page.evaluate(() => JSON.parse(localStorage.getItem('test-last-request')!));
async function command(page: Page, text: string) {
  await input(page).fill(text);
  await input(page).press('Escape');
  await input(page).press('Enter');
}
/** A chat in Persistent mode whose reply has started. */
async function persistentReply(page: Page, task = 'Deploy it and keep it healthy') {
  await open(page);
  await chooseReasoning(page, 'Persistent');
  await input(page).fill(task);
  await input(page).press('Enter');
  await page.waitForFunction(() => typeof (window as any).emitCapability === 'function');
}
/** It deployed, told the user so and rests. */
async function deployed(page: Page) {
  await emit(
    page,
    call('build', 'command', 'Bash', { command: 'npm run build', commandRun: true, startMs: 900 }),
  );
  await emit(page, {
    kind: 'progress',
    id: 'p1',
    revision: 1,
    text: 'The build passes, so I deploy it now.',
  });
  await emit(
    page,
    call('deploy', 'command', 'Bash', {
      command: './deploy.sh production',
      commandRun: true,
      startMs: 40_000,
    }),
  );
  await tell(
    page,
    'm1',
    'Version 2.4 is live in **production**. I keep watching its health checks and tell you if one fails.',
  );
  await emit(page, restEvent('rest1', 60_000, 30, 'I’ll check the health checks again.'));
}
const woke = restEvent('rest1', 60_000, 30, 'I’ll check the health checks again.', {
  revision: 2,
  status: 'complete',
  elapsedMs: 240_000,
});

test('a persistent reply tells, rests and wakes, and what you send reaches it', async ({
  page,
}) => {
  await persistentReply(page);
  expect((await lastRequest(page)).agent).toMatchObject({ persistent: true });
  await deployed(page);
  // Its message ends the work that led to it, which reads as history though the reply goes on.
  await expect(sent(page)).toHaveText(/Version 2\.4 is live in production\./);
  await expect(reply(page).getByText('Work history', { exact: true })).toHaveCount(1);
  await expect(reply(page).locator('.message-heading')).toHaveCount(2);
  await expect(reply(page).locator('.live-label')).toHaveText('Resting');
  await expect(reply(page).locator('.live-row')).toContainText(/Resting until .*\d/);
  await expect(reply(page).locator('.live-row')).toContainText(
    'I’ll check the health checks again.',
  );
  await page.waitForTimeout(400);
  await page.screenshot({ path: 'artifacts/persistent/resting.png' });

  // It asks and works on meanwhile: only the question asks for you.
  await emit(
    page,
    question(
      '30000000-0000-4000-8000-000000000001',
      'Should I roll back by myself if a check fails?',
      ['Yes, roll back', 'Ask me first'],
    ),
  );
  await expect(page.getByText('Should I roll back by myself')).toBeVisible();
  await expect(reply(page).locator('.live-label')).toHaveText('Resting');
  await expect(page.locator('.conversation-waiting')).toHaveCount(1);
  await page.waitForTimeout(300);
  await page.screenshot({ path: 'artifacts/persistent/question.png' });

  // Enter reaches it instead of waiting for an end that may be days away.
  await expect(input(page)).toHaveAttribute('placeholder', 'Message Codex to wake it…');
  await expect(steer(page)).toHaveCount(0);
  await input(page).fill('Also watch the error rate');
  await expect(page.getByRole('button', { name: 'Send message', exact: true })).toHaveAttribute(
    'title',
    'Send to the running reply',
  );
  await input(page).press('Enter');
  await expect(page.getByRole('group', { name: 'Steering message' })).toContainText('error rate');
  expect(await page.evaluate(() => (window as any).steeringSent[0].input.text)).toBe(
    'Also watch the error rate',
  );
  await expect(page.getByRole('list', { name: 'Queued messages' })).toHaveCount(0);
  await emit(page, woke);
  await emit(
    page,
    call('logs', 'command', 'Bash', {
      command: './errors.sh --last 10m',
      commandRun: true,
      startMs: 310_000,
      status: 'running',
    }),
  );
  await expect(reply(page).locator('.live-label')).toHaveText('Responding');
  await expect(input(page)).toHaveAttribute('placeholder', 'Message Codex…');
  await page.waitForTimeout(400);
  await page.screenshot({ path: 'artifacts/persistent/woken.png' });
  await page.setViewportSize({ width: 390, height: 844 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await page.waitForTimeout(400);
  await page.screenshot({ path: 'artifacts/persistent/phone.png' });
});

test('an image and a named file reach the reply as it runs, as text does', async ({ page }) => {
  await persistentReply(page);
  await deployed(page);
  const image = (name: string, color: string) =>
    page.evaluate(
      ([name, color]) => {
        const canvas = Object.assign(document.createElement('canvas'), { width: 320, height: 180 });
        const context = canvas.getContext('2d')!;
        context.fillStyle = color;
        context.fillRect(0, 0, 320, 180);
        return { name, data: canvas.toDataURL('image/png').split(',')[1] };
      },
      [name, color],
    );
  const attach = async (name: string, color: string) => {
    const file = await image(name, color);
    await page.getByLabel('Image files').setInputFiles({
      name: file.name,
      mimeType: 'image/png',
      buffer: Buffer.from(file.data, 'base64'),
    });
    await expect(page.locator('.composer').getByRole('img', { name })).toBeVisible();
  };
  const sentSteer = (index: number) =>
    page.evaluate((index) => (window as any).steeringSent[index].input, index);
  await attach('error-page.png', '#c04040');
  await input(page).fill('The page shows this now');
  await expect(page.getByRole('button', { name: 'Send message', exact: true })).toBeEnabled();
  await input(page).press('Enter');
  const steers = page.getByRole('group', { name: 'Steering message' });
  await expect(steers).toContainText('The page shows this now');
  await expect(steers.getByRole('img', { name: 'error-page.png' })).toBeVisible();
  await expect(page.locator('.composer').getByRole('img')).toHaveCount(0);
  await expect(input(page)).toHaveValue('');
  expect(await sentSteer(0)).toMatchObject({
    text: 'The page shows this now',
    images: [{ name: 'error-page.png', mediaType: 'image/png', hash: expect.any(String) }],
  });
  await page.waitForTimeout(300);
  await page.screenshot({ path: 'artifacts/persistent/image.png' });

  // An image alone goes by its name, which its receipt needs. While it is on its way, Enter sends
  // nothing more.
  await attach('fixed.png', '#40a060');
  await page.evaluate(() => {
    (window as any).holdSteering = true;
  });
  await input(page).press('Enter');
  await expect.poll(() => page.evaluate(() => (window as any).steeringSent.length)).toBe(2);
  await expect(page.locator('.send-button')).toBeDisabled();
  await input(page).press('Enter');
  await page.evaluate(() => (window as any).releaseSteering());
  await expect(steers).toHaveCount(2);
  expect((await sentSteer(1)).text).toBe('fixed.png');
  expect(await page.evaluate(() => (window as any).steeringSent.length)).toBe(2);

  // Nothing is sent with nothing to send.
  await expect(page.getByRole('button', { name: 'Stop response' })).toBeVisible();
  await input(page).press('Enter');
  await expect(page.getByText('Enter a message first.')).toBeVisible();
  expect(await page.evaluate(() => (window as any).steeringSent.length)).toBe(2);

  // They stay with the reply, beside receipts of the shape earlier releases read.
  const saved = await page.evaluate(() => {
    const [chat] = JSON.parse(localStorage.getItem('test-workspace')!).conversations;
    return chat.messages.at(-1);
  });
  expect(saved.images.map((image: { name: string }) => image.name)).toEqual([
    'error-page.png',
    'fixed.png',
  ]);
  expect(Object.keys(saved.steering[0]).sort()).toEqual(['id', 'runId', 'sequence', 'text']);
  await page.reload();
  await page.getByRole('tab', { name: /^History/ }).click();
  await page.locator('#conversation-panel-history .conversation-item').first().click();
  await expect(steers.first().getByRole('img', { name: 'error-page.png' })).toBeVisible();
});

test('an app named for another account waits for the reply that account gives', async ({ page }) => {
  await open(page);
  await page.getByRole('button', { name: 'Connections', exact: true }).click();
  await page.getByRole('button', { name: 'Add account', exact: true }).first().click();
  const dialog = page.getByRole('dialog', { name: 'Add account', exact: true });
  await dialog.getByRole('combobox', { name: 'Account provider' }).click();
  await page.getByRole('option', { name: 'Codex', exact: true }).click();
  await dialog.getByRole('textbox', { name: 'Account name', exact: true }).fill('Second Codex');
  await dialog.getByRole('button', { name: 'Add account', exact: true }).click();
  await expect(dialog).toHaveCount(0);
  await page.getByRole('button', { name: 'Connections', exact: true }).click();
  await chooseReasoning(page, 'Persistent');
  await input(page).fill('Deploy it and keep it healthy');
  await input(page).press('Enter');
  await page.waitForFunction(() => typeof (window as any).emitCapability === 'function');
  await deployed(page);
  const next = page.locator('.next-reply-settings');
  await picker(page, 'Agent').click();
  await page.getByRole('option', { name: /Second Codex/ }).click();
  await expect(next).toHaveText(/^Next reply: Second Codex account/);
  // The reply runs on its own account, which plain text still reaches.
  await input(page).fill('Also watch the error rate');
  await input(page).press('Enter');
  await expect(page.getByRole('group', { name: 'Steering message' })).toHaveCount(1);
  await input(page).fill('Open $demo');
  await page.getByRole('option', { name: '$demo-app', exact: true }).click();
  await input(page).press('Enter');
  await expect(page.getByRole('list', { name: 'Queued messages' })).toContainText('Open $demo-app');
  expect(await page.evaluate(() => (window as any).steeringSent.length)).toBe(1);
});

test('keeps what the agent told once the reply ends and the app starts again', async ({ page }) => {
  await persistentReply(page);
  await deployed(page);
  await emit(page, woke);
  await emit(page, { kind: 'text', text: 'Everything stayed healthy for a day.' });
  await page.evaluate(() => (window as any).finishCapabilities('complete'));
  const ended = async () => {
    await expect(sent(page)).toHaveText(/Version 2\.4 is live in production\./);
    await expect(reply(page).getByText('Everything stayed healthy for a day.')).toBeVisible();
    await expect(reply(page).locator('.message-heading')).toHaveCount(2);
    await expect(reply(page).getByText('Work history', { exact: true })).toHaveCount(2);
    await expect(reply(page).locator('.live-label')).toHaveCount(0);
  };
  await ended();
  // Each part's history opens on the work that led to its message.
  await reply(page).getByText('Work history', { exact: true }).first().click();
  await expect(reply(page).getByText('The build passes, so I deploy it now.')).toBeVisible();
  await reply(page).getByText('Work history', { exact: true }).last().click();
  await expect(reply(page).getByText('Took 1 rest')).toBeVisible();
  await page.waitForTimeout(300);
  await page.screenshot({ path: 'artifacts/persistent/ended.png' });

  // The chat stays in the mode until another level is chosen, which the next reply names.
  await expect(reasoning(page)).toHaveText('Persistent');
  await chooseReasoning(page, 'High');
  await input(page).fill('Thanks, what did you change?');
  await input(page).press('Enter');
  await expect(page.locator('.reply-switch')).toHaveText('Switched to High reasoning');
  const request = await lastRequest(page);
  expect(request.agent.persistent).toBe(false);
  expect(request.messages[0]).toMatchObject({
    role: 'user',
    interim: [expect.stringContaining('Version 2.4 is live')],
  });
  await page.evaluate(() => (window as any).finishCapabilities('complete'));
  await expect(page.getByRole('button', { name: 'Stop response' })).toHaveCount(0);

  await page.reload();
  await page.getByRole('tab', { name: /^History/ }).click();
  await page.locator('#conversation-panel-history .conversation-item').first().click();
  await expect(sent(page)).toHaveText(/Version 2\.4 is live in production\./);
  await expect(reasoning(page)).toHaveText('High');
});

test('a stopped reply ends with what it told, and Retry keeps it', async ({ page }) => {
  await persistentReply(page);
  await deployed(page);
  await page.getByRole('button', { name: 'Stop response' }).click();
  await page.evaluate(() => (window as any).finishCapabilities('cancelled'));
  await expect(page.getByRole('button', { name: 'Stop response' })).toHaveCount(0);
  await expect(reply(page).locator('.live-label')).toHaveCount(0);
  await expect(sent(page)).toHaveCount(1);
  await page.getByRole('button', { name: 'Retry' }).click();
  await expect(page.getByText(/^Continue the previous request\. Check existing/)).toBeVisible();
  await expect(sent(page)).toHaveCount(1);
});

test('Persistent is the last stop of Reasoning, for a model that offers it and for one chat', async ({
  page,
}) => {
  await open(page);
  // A level like the others, with no button of its own (requested 2026-12-16).
  await expect(page.getByRole('button', { name: /Persistent/ })).toHaveCount(0);
  await pickModel(page, /^GPT-6\.3 Astra/);
  await chooseReasoning(page, 'Low');
  await reasoning(page).click();
  const slider = reasoningSlider(page);
  const names = reasoningLevels(page);
  const chosen = (name: string) => expect(slider).toHaveAttribute('aria-valuetext', name);
  await expect(names).toHaveText([
    ...['Default', 'Low', 'Medium', 'High', 'Extra high', 'Max', 'Ultra'],
    'Persistent',
  ]);
  await expect(names.last()).toHaveAttribute('title', 'Keep working on long-running tasks');

  // A drag that overshoots the levels stays at the highest one, and so does End.
  const fling = () =>
    page.evaluate(() => {
      const area = document.querySelector('.slider-area')!;
      const thumb = document.querySelector('.slider-thumb')!.getBoundingClientRect();
      const y = thumb.y + thumb.height / 2;
      const send = (type: string, x: number) =>
        area.dispatchEvent(
          new PointerEvent(type, { pointerId: 7, clientX: x, clientY: y, button: 0, bubbles: true }),
        );
      const from = thumb.x + thumb.width / 2;
      send('pointerdown', from);
      for (let step = 1; step <= 5; step++) send('pointermove', from + step * 120);
      send('pointerup', from + 600);
    });
  await fling();
  await chosen('Ultra');
  await names.filter({ hasText: /^Low$/ }).click();
  await chosen('Low');
  await slider.press('End');
  await chosen('Ultra');
  // Resting there chooses it, as a click and one more step of the keys do.
  const thumb = (await page.locator('.slider-thumb').boundingBox())!;
  const at = { x: thumb.x + thumb.width / 2, y: thumb.y + thumb.height / 2 };
  await page.mouse.move(at.x, at.y);
  await page.mouse.down();
  await page.mouse.move(at.x + 200, at.y, { steps: 4 });
  await chosen('Persistent');
  await page.mouse.up();
  await chosen('Persistent');
  await expect(reasoning(page)).toContainText('Persistent');
  await page.waitForTimeout(300);
  await page.screenshot({ path: 'artifacts/persistent/reasoning.png' });
  await names.filter({ hasText: /^High$/ }).click();
  await chosen('High');
  await names.last().click();
  await chosen('Persistent');
  await slider.press('ArrowLeft');
  await chosen('Ultra');
  await slider.press('ArrowRight');
  await chosen('Persistent');
  await slider.press('Escape');

  // Codex refuses it for another model, which leaves it, and it is chosen again by the reader alone.
  await pickModel(page, /GPT-6\.2 Sol/);
  await expect(reasoning(page)).not.toContainText('Persistent');
  await command(page, '/persistent');
  await expect(page.getByText('This model has no Persistent reasoning.')).toBeVisible();
  await pickModel(page, /^GPT-6\.3 Astra/);
  await expect(reasoning(page)).toHaveText('Ultra');

  // `/persistent` chooses it, and what follows stays in the draft.
  await command(page, '/persistent Watch the build');
  await expect(reasoning(page)).toHaveText('Persistent');
  await expect(input(page)).toHaveValue('Watch the build');
  await input(page).press('Enter');
  await page.waitForFunction(() => typeof (window as any).emitCapability === 'function');
  expect((await lastRequest(page)).agent).toMatchObject({ persistent: true, reasoning: 'ultra' });
  // New chats start at the level before it, as in the ChatGPT app.
  await page.getByRole('button', { name: 'New conversation', exact: true }).click();
  await expect(reasoning(page)).toHaveText('Ultra');
});

test('a phone’s slider holds every stop, and its button tells Persistent by its sign @webkit', async ({
  page,
}) => {
  await open(page);
  await page.setViewportSize({ width: 390, height: 844 });
  const marks = reasoning(page).locator('.marks i');
  const sign = reasoning(page).locator('svg.lucide-infinity');
  await reasoning(page).click();
  const names = reasoningLevels(page);
  await names.filter({ hasText: /^Ultra$/ }).click();
  // Its levels alone are marked, each lit.
  await expect(marks).toHaveCount(6);
  await expect(marks.and(page.locator('.lit'))).toHaveCount(6);
  await expect(sign).toHaveCount(0);
  const boxes = await names.evaluateAll((all) =>
    all.map((name) => {
      const { left, right, top, bottom } = name.getBoundingClientRect();
      return { left, right, top, bottom };
    }),
  );
  expect(boxes).toHaveLength(8);
  for (const [i, box] of boxes.entries()) {
    expect(box.left).toBeGreaterThanOrEqual(0);
    expect(box.right).toBeLessThanOrEqual(390);
    for (const other of boxes.slice(i + 1))
      expect(
        other.left >= box.right ||
          box.left >= other.right ||
          other.top >= box.bottom ||
          box.top >= other.bottom,
      ).toBe(true);
  }
  await names.last().click();
  await expect(sign).toHaveCount(1);
  await expect(marks).toHaveCount(0);
  await expect(reasoning(page)).toHaveAttribute('title', 'Reasoning · Persistent');
  await page.waitForTimeout(300);
  await page.screenshot({ path: 'artifacts/persistent/phone-reasoning.png' });
});

test('its row rests with a moon, and marks what the agent told while you were elsewhere', async ({
  page,
}) => {
  await persistentReply(page);
  await deployed(page);
  const row = page.locator('.conversation-item', { hasText: 'Deploy it and keep it healthy' });
  await expect(row.locator('.conversation-resting')).toBeVisible();
  await expect(row).toHaveAttribute('title', /Resting until .*\d/);
  // Read on screen, so nothing marks it.
  await expect(row.locator('.conversation-finished')).toHaveCount(0);
  await page.getByRole('button', { name: 'New conversation', exact: true }).click();
  await emit(page, woke);
  await expect(row.locator('.conversation-running')).toBeVisible();
  await tell(page, 'm2', 'One check failed, so I rolled back to 2.3.');
  await expect(row.locator('.conversation-finished')).toBeVisible();
  await expect(row).toHaveAttribute('title', /New message/);
  await emit(page, restEvent('rest2', 400_000, 60, 'I’ll try the release again.'));
  await expect(row.locator('.conversation-resting')).toBeVisible();
  await page.waitForTimeout(300);
  await page.screenshot({ path: 'artifacts/persistent/elsewhere.png' });
  await row.click();
  await expect(row.locator('.conversation-finished')).toHaveCount(0);
  await expect(sent(page)).toHaveCount(2);
});
