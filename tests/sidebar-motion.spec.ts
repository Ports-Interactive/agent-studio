import { test, expect, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';

// Requested 2026-12-06: "add some animations to the side menu while the agents are working ...
// when an agent sends a message to another agent, or a animation/icon for when the chat is
// compacting" (src/lib/sidebar-motion.ts, MessageFlights.svelte, CompactingMark.svelte).
const heldRuns = (page: Page) =>
  page.evaluate(() =>
    Object.entries((window as any).capabilityRuns ?? {}).map(([runId, run]: [string, any]) => ({
      runId,
      conversationId: run.conversationId as string,
    })),
  );
const emit = (page: Page, runId: string, event: unknown) =>
  page.evaluate(({ runId, event }) => (window as any).capabilityRuns[runId].emit(event), {
    runId,
    event,
  });
// This computer's reservations, with the messages chats sent each other and have not read.
const messages = (page: Page, list: object[]) =>
  page.evaluate(
    (messages) => (window as any).emitTauriEvent('studio-pc', { reservations: [], messages }),
    list,
  );
const row = (page: Page, title: string) =>
  page.locator('.conversation-item').filter({ hasText: title });

// Two chats replying side by side: the benchmark first, then the UI fix, listed above it.
async function twoChats(page: Page) {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  const composer = page.getByRole('textbox', { name: 'Message', exact: true });
  const send = page.getByRole('button', { name: 'Send message', exact: true });
  await chooseTestFolder(page);
  await composer.fill('Chunk benchmark');
  await send.click();
  await expect.poll(() => heldRuns(page).then((runs) => runs.length)).toBe(1);
  await page.getByRole('button', { name: 'New conversation', exact: true }).click();
  await chooseTestFolder(page);
  await composer.fill('Fix inventory UI');
  await send.click();
  await expect.poll(() => heldRuns(page).then((runs) => runs.length)).toBe(2);
  const [bench, ui] = await heldRuns(page);
  await expect(row(page, 'Chunk benchmark')).toBeVisible();
  await expect(row(page, 'Fix inventory UI')).toBeVisible();
  return { bench, ui };
}

test('a message between chats flies from its sender to its reader, whose envelope waits until it is read @webkit', async ({
  page,
}) => {
  const { bench, ui } = await twoChats(page);
  const reader = row(page, 'Fix inventory UI');
  const envelope = reader.locator('.conversation-mail');
  const flying = page.locator('.message-flights .flight-mail');
  await expect(envelope).toHaveCount(0);

  await messages(page, [
    { id: 7, from: bench.conversationId, to: ui.conversationId, sentAt: Date.now() },
  ]);
  await expect(flying).toHaveCount(1);
  // Its envelope waits, hidden, for the flight to land on it.
  await expect(envelope).toHaveClass(/arriving/);
  // It leaves from the end of its sender's title, clear of the marks and time after it, bends
  // over the titles and lands on its reader's envelope, upright and at full size.
  const path = await page.evaluate(
    ({ from, to }) => {
      const flight = document.querySelector('.message-flights .flight-mail')!;
      const [animation] = flight.getAnimations();
      const centre = () => {
        const r = flight.getBoundingClientRect();
        return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
      };
      const duration = Number(animation.effect!.getTiming().duration);
      // The ring it lands with is not there before it lands.
      const ripple = getComputedStyle(document.querySelector('.message-flights .flight-ripple')!)
        .opacity;
      animation.pause();
      animation.currentTime = 0;
      const start = centre();
      animation.currentTime = duration / 2;
      const middle = centre();
      animation.currentTime = duration;
      const end = { ...centre(), transform: getComputedStyle(flight).transform };
      animation.play();
      const box = (selector: string) => {
        const r = document.querySelector(selector)!.getBoundingClientRect();
        return { left: r.left, right: r.right, top: r.top, bottom: r.bottom };
      };
      return {
        ripple,
        start,
        middle,
        end,
        sender: box(`.conversation-item[data-conversation="${from}"]`),
        title: box(`.conversation-item[data-conversation="${from}"] > span`),
        reader: box(`.conversation-item[data-conversation="${to}"]`),
        mark: box(`.conversation-item[data-conversation="${to}"] .conversation-mail`),
      };
    },
    { from: bench.conversationId, to: ui.conversationId },
  );
  expect(path.ripple).toBe('0');
  expect(path.start.y).toBeGreaterThan(path.sender.top);
  expect(path.start.y).toBeLessThan(path.sender.bottom);
  expect(path.start.x).toBeLessThan(path.title.right);
  expect(path.start.x).toBeGreaterThan(path.title.right - 12);
  expect(Math.abs(path.end.x - (path.mark.left + path.mark.right) / 2)).toBeLessThan(1);
  expect(Math.abs(path.end.y - (path.mark.top + path.mark.bottom) / 2)).toBeLessThan(1);
  // Upright, full size: only the translation is left.
  expect(path.end.transform).toMatch(/^matrix\(1, 0, 0, 1, /);
  // On its way it bends left of both ends, over the titles, between the two rows.
  expect(path.middle.x).toBeLessThan(Math.min(path.start.x, path.end.x));
  expect(path.middle.y).toBeGreaterThan(Math.min(path.reader.top, path.sender.top));
  expect(path.middle.y).toBeLessThan(Math.max(path.reader.bottom, path.sender.bottom));
  await expect(flying).toHaveCount(0);
  await expect(envelope).not.toHaveClass(/arriving/);
  await expect(envelope).toBeVisible();
  await expect(reader).toHaveAttribute('title', /Message from Chunk benchmark/);
  await expect(reader).toHaveAttribute('aria-label', /message from chunk benchmark/);

  // Its agent read it with its next tool call: the envelope goes.
  await messages(page, []);
  await expect(envelope).toHaveCount(0);
  await expect(reader).not.toHaveAttribute('title', /Message from/);

  // A message sent before this window heard of it shows its envelope without flying.
  await messages(page, [
    { id: 8, from: bench.conversationId, to: ui.conversationId, sentAt: Date.now() - 60_000 },
  ]);
  await expect(envelope).toBeVisible();
  await expect(envelope).not.toHaveClass(/arriving/);
  await expect(flying).toHaveCount(0);
});

test('with motion reduced a message shows its envelope at once, and the compaction mark stands still', async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  const { bench, ui } = await twoChats(page);
  const reader = row(page, 'Fix inventory UI');
  await messages(page, [
    { id: 9, from: bench.conversationId, to: ui.conversationId, sentAt: Date.now() },
  ]);
  await expect(reader.locator('.conversation-mail')).toBeVisible();
  await expect(reader.locator('.conversation-mail')).not.toHaveClass(/arriving/);
  await expect(page.locator('.message-flights .flight-mail')).toHaveCount(0);

  await emit(page, bench.runId, {
    kind: 'compaction',
    compaction: { id: 'c1', revision: 1, status: 'running', trigger: 'auto' },
  });
  const mark = row(page, 'Chunk benchmark').locator('.conversation-compacting');
  await expect(mark).toBeVisible();
  expect(await mark.evaluate((el) => el.querySelectorAll('svg')[0].getAnimations().length)).toBe(
    0,
  );
});

test('a chat compacting its context presses a line flat in its row until the compaction ends @webkit', async ({
  page,
}) => {
  const { ui } = await twoChats(page);
  const reader = row(page, 'Fix inventory UI');
  const mark = reader.locator('.conversation-compacting');
  await expect(mark).toHaveCount(0);
  await emit(page, ui.runId, {
    kind: 'compaction',
    compaction: { id: 'c1', revision: 1, status: 'running', trigger: 'auto' },
  });
  await expect(mark).toBeVisible();
  await expect(reader).toHaveAttribute('title', /Compacting context/);
  await expect(reader).toHaveAttribute('aria-label', /compacting context/);
  // It moves only transforms: each of its three parts presses on its own.
  const moving = await mark.evaluate((el) =>
    [...el.querySelectorAll('svg')].map((svg) =>
      svg
        .getAnimations()
        .map((a) =>
          ((a.effect as KeyframeEffect).getKeyframes() as Keyframe[]).every(
            (k) => Object.keys(k).filter((p) => !['offset', 'easing', 'composite', 'computedOffset'].includes(p)).join() === 'transform',
          ),
        ),
    ),
  );
  expect(moving).toEqual([[true], [true], [true]]);
  // It adds no text to the row, whose text stays its title.
  expect((await reader.textContent())?.trim()).toMatch(/^Fix inventory UI/);

  await emit(page, ui.runId, {
    kind: 'compaction',
    compaction: {
      id: 'c1',
      revision: 2,
      status: 'complete',
      trigger: 'auto',
      preTokens: 90000,
      postTokens: 6000,
    },
  });
  await expect(mark).toHaveCount(0);
  await expect(reader).not.toHaveAttribute('title', /Compacting/);
});
