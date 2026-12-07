import { test, expect, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';

// Requested 2026-12-06: "add some animations to the side menu while the agents are working ...
// when an agent sends a message to another agent, or a animation/icon for when the chat is
// compacting" (src/lib/sidebar-motion.ts, MessageFlights.svelte, CompactingMark.svelte), then a
// wire, chosen from three less childish ways for a message to travel, whose rail stays clear of
// the open chat's bar, drawn as one smooth line, and animations for the other marks.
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

// Two chats replying side by side: the benchmark first, then the UI fix, listed above it and open.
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

// Where a wire's leading point is at its start and as it arrives, where its windows lie then and
// how far they have slid, when its animations started, and the rows it joins, with the marks they
// start with and the bar of the open chat's row.
const course = (page: Page, from: string, to: string) =>
  page.evaluate(
    async ({ from, to }) => {
      const layer = document.querySelector('.message-flights')!;
      const head = layer.querySelector('.wire-head')!;
      const timer = layer.querySelector('.flight-timer')!;
      const arrives = Number(timer.getAnimations()[0].effect!.getTiming().duration);
      const animations = layer.getAnimations({ subtree: true });
      await Promise.all(animations.map((a) => a.ready));
      const started = [...new Set(animations.map((a) => Number(a.startTime)))];
      const box = (r: { left: number; right: number; top: number; bottom: number }) => ({
        left: r.left,
        right: r.right,
        top: r.top,
        bottom: r.bottom,
        x: (r.left + r.right) / 2,
        y: (r.top + r.bottom) / 2,
      });
      const at = (ms: number) => {
        for (const a of animations) {
          a.pause();
          a.currentTime = ms;
        }
        return {
          ...box(head.getBoundingClientRect()),
          opacity: Number(getComputedStyle(head).opacity),
        };
      };
      const start = at(0);
      const end = at(arrives);
      // Once in, what each window holds sits where the window does.
      const windows = [...layer.querySelectorAll('.wire-window')].map((window) => {
        const r = window.getBoundingClientRect();
        const held = window.querySelector('.wire-piece')!.getBoundingClientRect();
        return { ...box(r), slid: Math.abs(held.left - r.left) + Math.abs(held.top - r.top) };
      });
      // The stroke itself, in the layer's coordinates: its leftmost point is on the rail.
      const wire = layer.querySelector('.wire-piece path') as SVGPathElement;
      const shape = wire.getBBox();
      const stroke = {
        rail: layer.getBoundingClientRect().left + shape.x,
        line: Number(wire.getAttribute('stroke-width')),
      };
      for (const a of animations) a.play();
      const rowOf = (id: string) =>
        document.querySelector(`.conversation-item[data-conversation="${id}"]`)!;
      // The accent bar the open chat's row starts with: 3px wide, centred down its left edge.
      const bar = (row: Element) => {
        const before = getComputedStyle(row, '::before');
        if (before.content === 'none') return undefined;
        const r = row.getBoundingClientRect();
        const width = parseFloat(before.width);
        const height = parseFloat(before.height);
        const left = r.left + parseFloat(before.left);
        const top = r.top + r.height / 2 - height / 2;
        return box({ left, right: left + width, top, bottom: top + height });
      };
      return {
        start,
        end,
        windows,
        stroke,
        started,
        sender: box(rowOf(from).getBoundingClientRect()),
        senderMark: box(rowOf(from).querySelector(':scope > .chat-uses')!.getBoundingClientRect()),
        senderBar: bar(rowOf(from)),
        reader: box(rowOf(to).getBoundingClientRect()),
        readerMark: box(rowOf(to).querySelector(':scope > .chat-uses')!.getBoundingClientRect()),
        readerBar: bar(rowOf(to)),
      };
    },
    { from, to },
  );
type Course = Awaited<ReturnType<typeof course>>;

const near = (a: number, b: number, within = 1) => expect(Math.abs(a - b)).toBeLessThan(within);
// The wire is one stroke shown whole once in: its windows tile it, each meeting or reaching into
// the next, and hold it where it was drawn, as everything that draws it started together. Its rail
// runs in the gap left of the rows, clear of the bar of the open chat's row.
function oneStroke(path: Course) {
  // In one frame: the compositor hands back a start time a microsecond off the page's own.
  expect(Math.max(...path.started) - Math.min(...path.started)).toBeLessThan(1);
  expect(path.windows).toHaveLength(3);
  const windows = [...path.windows].sort((a, b) => a.top - b.top);
  for (const window of windows) expect(window.slid).toBeLessThan(0.01);
  for (const [i, window] of windows.slice(1).entries())
    expect(window.top).toBeLessThanOrEqual(windows[i].bottom + 0.01);
  const rows = Math.min(path.sender.left, path.reader.left);
  expect(path.stroke.rail + path.stroke.line / 2).toBeLessThan(rows - 3);
}

test('a message between chats travels as a wire from its sender to its reader, whose envelope waits until it is read @webkit', async ({
  page,
}) => {
  const { bench, ui } = await twoChats(page);
  const sender = row(page, 'Chunk benchmark');
  const reader = row(page, 'Fix inventory UI');
  const envelope = reader.locator('.conversation-mail');
  const travelling = page.locator('.message-flights .flight-timer');
  await expect(envelope).toHaveCount(0);
  // The UI fix is the open chat, whose row starts with the bar the wire keeps clear of.
  await expect(reader).toHaveClass(/current/);

  await messages(page, [
    { id: 7, from: bench.conversationId, to: ui.conversationId, sentAt: Date.now() },
  ]);
  await expect(travelling).toHaveCount(1);
  // Its envelope waits, hidden, for the message to reach it.
  await expect(envelope).toHaveClass(/arriving/);
  const path = await course(page, bench.conversationId, ui.conversationId);
  // From its sender's mark, the model and account its row starts with, into the bar that marks
  // its reader, the open chat.
  near(path.start.y, path.senderMark.y);
  near(path.start.x, path.senderMark.left);
  expect(path.senderBar).toBeUndefined();
  near(path.end.y, path.reader.y);
  near(path.end.x, path.readerBar!.left);
  expect(path.end.x).toBeLessThanOrEqual(path.readerBar!.left + 0.5);
  expect(path.end.opacity).toBeGreaterThan(0.9);
  oneStroke(path);
  await expect(travelling).toHaveCount(0);
  await expect(envelope).not.toHaveClass(/arriving/);
  await expect(envelope).toBeVisible();
  await expect(page.locator('.message-flights > *')).toHaveCount(0);
  await expect(reader).toHaveAttribute('title', /Message from Chunk benchmark/);
  await expect(reader).toHaveAttribute('aria-label', /message from chunk benchmark/);

  // Its agent read it with its next tool call: the envelope goes.
  await messages(page, []);
  await expect(envelope).toHaveCount(0);
  await expect(reader).not.toHaveAttribute('title', /Message from/);

  // From the open chat, it leaves its bar and plugs into its reader's mark.
  await messages(page, [
    { id: 8, from: ui.conversationId, to: bench.conversationId, sentAt: Date.now() },
  ]);
  await expect(travelling).toHaveCount(1);
  const back = await course(page, ui.conversationId, bench.conversationId);
  near(back.start.y, back.sender.y);
  near(back.start.x, back.senderBar!.left);
  expect(back.start.x).toBeLessThanOrEqual(back.senderBar!.left + 0.5);
  near(back.end.y, back.readerMark.y);
  near(back.end.x, back.readerMark.left);
  oneStroke(back);
  await expect(sender.locator('.conversation-mail')).toBeVisible();
  await messages(page, []);
  await expect(sender.locator('.conversation-mail')).toHaveCount(0);

  // A message sent before this window heard of it shows its envelope without travelling.
  await messages(page, [
    { id: 9, from: bench.conversationId, to: ui.conversationId, sentAt: Date.now() - 60_000 },
  ]);
  await expect(envelope).toBeVisible();
  await expect(envelope).not.toHaveClass(/arriving/);
  await expect(travelling).toHaveCount(0);
});

test('at a larger text size the wire still joins mark and bar, and the marks grow with the icons beside them @webkit', async ({
  page,
}) => {
  // Settings → Appearance at a 20px interface text, where controls and icons grow by `grown`.
  await page.addInitScript(() => {
    if (top === window)
      localStorage.setItem(
        'agent-studio.appearance',
        JSON.stringify({ version: 1, sizes: { interface: 20 } }),
      );
  });
  const grown = 0.4 + (0.6 * 20) / 13;
  const { bench, ui } = await twoChats(page);
  const benchRow = row(page, 'Chunk benchmark');
  const uiRow = row(page, 'Fix inventory UI');
  const width = async (locator: ReturnType<Page['locator']>) =>
    (await locator.boundingBox())?.width ?? 0;

  await messages(page, [
    { id: 7, from: bench.conversationId, to: ui.conversationId, sentAt: Date.now() },
  ]);
  await expect(page.locator('.message-flights .flight-timer')).toHaveCount(1);
  const path = await course(page, bench.conversationId, ui.conversationId);
  near(path.start.y, path.senderMark.y);
  near(path.start.x, path.senderMark.left);
  near(path.end.y, path.reader.y);
  near(path.end.x, path.readerBar!.left);
  expect(path.end.x).toBeLessThanOrEqual(path.readerBar!.left + 0.5);
  oneStroke(path);
  const envelope = uiRow.locator('.conversation-mail svg');
  await expect.poll(() => width(envelope)).toBeCloseTo(14 * grown, 0);

  // The marks of its own are as large as the icons beside them, here and in the footer.
  await emit(page, bench.runId, {
    kind: 'compaction',
    compaction: { id: 'c1', revision: 1, status: 'running', trigger: 'auto' },
  });
  const compacting = benchRow.locator('.conversation-compacting');
  await expect(compacting).toBeVisible();
  expect(await width(compacting)).toBeCloseTo(14 * grown, 0);
  await page.evaluate(
    ({ bench, ui }) =>
      (window as any).emitTauriEvent('studio-pc', {
        reservations: [
          {
            id: 'pc-1',
            conversationId: bench,
            purpose: 'Frame timing',
            phase: 'open',
            askedAt: Date.now(),
            openedAt: Date.now(),
            waitingFor: [],
            held: 1,
          },
        ],
        waiting: [ui],
        waits: [{ conversationId: ui, since: Date.now(), label: 'Run `npm test`' }],
      }),
    { bench: bench.conversationId, ui: ui.conversationId },
  );
  const gauge = benchRow.locator('.conversation-reserving');
  const held = uiRow.locator('.conversation-held');
  await expect(gauge).toBeVisible();
  await expect(held).toBeVisible();
  expect(await width(gauge)).toBeCloseTo(14 * grown, 0);
  expect(await width(held)).toBeCloseTo(14 * grown, 0);
  expect(await width(page.locator('.pc-button .gauge'))).toBeCloseTo(17 * grown, 0);
});

test('with motion reduced a message shows its envelope at once, and the marks stand still', async ({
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
  await expect(page.locator('.message-flights > *')).toHaveCount(0);

  await emit(page, bench.runId, {
    kind: 'compaction',
    compaction: { id: 'c1', revision: 1, status: 'running', trigger: 'auto' },
  });
  const mark = row(page, 'Chunk benchmark').locator('.conversation-compacting');
  await expect(mark).toBeVisible();
  expect(await mark.evaluate((el) => el.getAnimations({ subtree: true }).length)).toBe(0);

  // The computer's marks stand still too: the hourglass half run, the gauge low.
  await page.evaluate(
    ({ bench, ui }) =>
      (window as any).emitTauriEvent('studio-pc', {
        reservations: [
          {
            id: 'pc-1',
            conversationId: bench,
            purpose: 'Frame timing',
            phase: 'draining',
            askedAt: Date.now(),
            waitingFor: [],
            held: 1,
          },
        ],
        waiting: [ui],
        waits: [{ conversationId: ui, since: Date.now(), label: 'Run the tests `npm test`' }],
      }),
    { bench: bench.conversationId, ui: ui.conversationId },
  );
  const held = reader.locator('.conversation-held');
  const gauge = row(page, 'Chunk benchmark').locator('.conversation-reserving');
  await expect(held).toBeVisible();
  await expect(gauge).toBeVisible();
  expect(await held.evaluate((el) => el.getAnimations({ subtree: true }).length)).toBe(0);
  expect(await gauge.evaluate((el) => el.getAnimations({ subtree: true }).length)).toBe(0);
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
  expect(await onlyMoves(mark)).toEqual(['transform', 'transform', 'transform']);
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

// What each running animation within an element moves, every property its keyframes set.
const onlyMoves = (element: ReturnType<Page['locator']>) =>
  element.evaluate((el) =>
    el
      .getAnimations({ subtree: true })
      .map((a) =>
        [
          ...new Set(
            ((a.effect as KeyframeEffect).getKeyframes() as Keyframe[]).flatMap((k) =>
              Object.keys(k).filter(
                (p) => !['offset', 'easing', 'composite', 'computedOffset'].includes(p),
              ),
            ),
          ),
        ]
          .sort()
          .join(),
      ),
  );

test('the computer marks move while their state lasts: the hourglass turns and the gauge reads @webkit', async ({
  page,
}) => {
  const { bench, ui } = await twoChats(page);
  const benchRow = row(page, 'Chunk benchmark');
  const uiRow = row(page, 'Fix inventory UI');
  const pc = (snapshot: object) =>
    page.evaluate((snapshot) => (window as any).emitTauriEvent('studio-pc', snapshot), snapshot);
  const reservation = (phase: string) => ({
    id: 'pc-1',
    conversationId: bench.conversationId,
    purpose: 'Frame timing',
    phase,
    askedAt: Date.now(),
    ...(phase === 'open' ? { openedAt: Date.now() } : {}),
    waitingFor: [],
    held: 1,
  });
  const footer = page.locator('.pc-button .gauge');

  // The benchmark reserves the computer while the UI fix waits for it.
  await pc({
    reservations: [reservation('draining')],
    waiting: [ui.conversationId],
    waits: [{ conversationId: ui.conversationId, since: Date.now(), label: 'Run `npm test`' }],
  });
  const gauge = benchRow.locator('.conversation-reserving');
  const held = uiRow.locator('.conversation-held');
  await expect(gauge).toBeVisible();
  await expect(gauge).not.toHaveClass(/measuring/);
  await expect(held).toBeVisible();
  // The needle sways low and the hourglass turns, its sand running: transforms and opacity alone.
  expect(await onlyMoves(gauge)).toEqual(['transform']);
  expect((await onlyMoves(held)).sort()).toEqual([
    'opacity',
    'transform',
    'transform',
    'transform',
  ]);
  // The footer's gauge stays still until the measurement runs.
  await expect(footer).toBeVisible();
  expect(await onlyMoves(footer)).toEqual([]);

  // Its window opens: the needle swings up and reads, here and in the footer.
  await pc({ reservations: [reservation('open')] });
  await expect(gauge).toHaveClass(/measuring/);
  await expect(held).toHaveCount(0);
  expect(await onlyMoves(gauge)).toEqual(['transform', 'transform']);
  expect(await onlyMoves(footer)).toEqual(['transform', 'transform']);
  await pc({ reservations: [] });
  await expect(gauge).toHaveCount(0);
  expect(await onlyMoves(footer)).toEqual([]);
});

// Requested 2026-12-07: "make the icon sit on the left of the todo list (2/5)", of an hourglass
// that stood between the count and the running time.
test("a row's marks come before its plan's count, which stays beside its time @webkit", async ({
  page,
}) => {
  const { bench, ui } = await twoChats(page);
  const uiRow = row(page, 'Fix inventory UI');
  // What the row shows after its title, as it is drawn from left to right.
  const shown = () =>
    uiRow.evaluate((el) =>
      ['mail', 'held', 'reserving', 'turn', 'compacting', 'plan', 'running']
        .flatMap((mark) => {
          const found = el.querySelector(`:scope > .conversation-${mark}`);
          return found ? [{ mark, left: found.getBoundingClientRect().left }] : [];
        })
        .sort((a, b) => a.left - b.left)
        .map(({ mark }) => mark),
    );
  const pc = (snapshot: object) =>
    page.evaluate((snapshot) => (window as any).emitTauriEvent('studio-pc', snapshot), {
      reservations: [],
      ...snapshot,
    });
  const reservation = (conversationId: string) => ({
    id: 'pc-1',
    conversationId,
    purpose: 'Frame timing',
    phase: 'open',
    askedAt: Date.now(),
    openedAt: Date.now(),
    waitingFor: [],
    held: 1,
  });

  await emit(page, ui.runId, {
    kind: 'plan',
    plan: {
      revision: 1,
      steps: [
        { id: 'a', title: 'Find the grid', status: 'complete' },
        { id: 'b', title: 'Fix its slots', status: 'running' },
        { id: 'c', title: 'Run the checks', status: 'pending' },
      ],
    },
  });
  await expect(uiRow.locator('.conversation-plan')).toHaveText('2/3');
  await expect.poll(shown).toEqual(['plan', 'running']);

  // It waits for the computer another chat measures on.
  await pc({
    reservations: [reservation(bench.conversationId)],
    waiting: [ui.conversationId],
    waits: [{ conversationId: ui.conversationId, since: Date.now(), label: 'Run `npm test`' }],
  });
  await expect.poll(shown).toEqual(['held', 'plan', 'running']);
  // It holds its repository's landing turn.
  await pc({
    turns: [
      {
        id: 'turn-1',
        name: 'agent-studio',
        landing: true,
        conversationId: ui.conversationId,
        purpose: 'Push the fix',
        askedAt: Date.now(),
        grantedAt: Date.now(),
      },
    ],
  });
  await expect.poll(shown).toEqual(['turn', 'plan', 'running']);
  // It measures, compacts its context and has a message from another chat, all at once.
  await emit(page, ui.runId, {
    kind: 'compaction',
    compaction: { id: 'c1', revision: 1, status: 'running', trigger: 'auto' },
  });
  await pc({
    reservations: [reservation(ui.conversationId)],
    messages: [
      {
        id: 7,
        from: bench.conversationId,
        to: ui.conversationId,
        sentAt: Date.now() - 60_000,
      },
    ],
  });
  await expect.poll(shown).toEqual(['mail', 'reserving', 'compacting', 'plan', 'running']);
});
