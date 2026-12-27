import { test, expect, type Locator, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { chooseTestFolder } from './folder-helper';

// As a reply ends its live work gives way to its answer, which the chat shows from where that begins
// (requested 2026-12-27: "instead of scrolling to the bottom of the agent reply, scroll it to the top
// (since I'll read top to bottom)"). Whoever reads elsewhere by then stays there.

const scroller = (page: Page) => page.locator('.chat-scroll');
const fromEnd = (page: Page) =>
  scroller(page).evaluate((el) => el.scrollHeight - el.clientHeight - el.scrollTop);
const paragraphs = (label: string, count: number) =>
  Array.from({ length: count }, (_, i) => `${label} paragraph ${i + 1}.`).join('\n\n');
// How far below the top of the view the paragraph begins that is shown last under this text.
const below = (page: Page, text: string) =>
  page
    .getByText(text, { exact: true })
    .last()
    .evaluate(
      (el) =>
        el.getBoundingClientRect().top -
        document.querySelector('.chat-scroll')!.getBoundingClientRect().top,
    );
// The answer that begins with this paragraph shows from there.
const showsFrom = (page: Page, text: string) =>
  expect
    .poll(async () => {
      const top = await below(page, text);
      return top > 20 && top < 40 ? 'at the top' : top;
    })
    .toBe('at the top');
// How far below the top of the view this begins.
const stands = (read: Locator) =>
  read.evaluate(
    (el) =>
      el.getBoundingClientRect().top -
      document.querySelector('.chat-scroll')!.getBoundingClientRect().top,
  );
// Scrolls until this begins so far below the top of the view, and tells where it stands: a frame in which
// something below gets higher, as a visual does, takes a chat that follows its end back there.
async function scrollsTo(read: Locator, top: number) {
  let place = 0;
  await expect(async () => {
    await read.evaluate((el, top) => {
      const scroll = document.querySelector('.chat-scroll')!;
      scroll.scrollTop += el.getBoundingClientRect().top - scroll.getBoundingClientRect().top - top;
    }, top);
    await read.page().waitForTimeout(100);
    place = await stands(read);
    expect(Math.abs(place - top)).toBeLessThan(9);
  }).toPass();
  return place;
}
const runs = (page: Page) => page.evaluate(() => Object.keys((window as any).capabilityRuns ?? {}));
// Sends a message, whose reply does some steps.
async function works(page: Page, text: string) {
  const known = await runs(page);
  await page.getByRole('textbox', { name: 'Message', exact: true }).fill(text);
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await expect.poll(async () => (await runs(page)).length).toBe(known.length + 1);
  const run = (await runs(page)).find((run) => !known.includes(run))!;
  await reports(
    page,
    run,
    Array.from({ length: 6 }, (_, at) => ({
      kind: 'tool',
      tool: {
        id: `${text}-${at}`,
        revision: 1,
        category: 'tool',
        name: 'Read',
        operation: 'read',
        path: `src/part-${at}.ts`,
        status: 'complete',
        facts: [],
        sources: [],
        agents: [],
      },
    })),
  );
  return run;
}
// What the reply reports, all of it before the page draws again, and its end where that comes with it.
const reports = (page: Page, run: string, events: unknown[], ends = false) =>
  page.evaluate(
    ({ run, events, ends }) => {
      const reply = (window as any).capabilityRuns[run];
      for (const event of events) reply.emit(event);
      if (ends) reply.finish('complete');
    },
    { run, events, ends },
  );
// Claude and Codex tell what they write as a comment, and as the answer once their turn is over.
const comment = (text: string, revision = 1) => ({ kind: 'progress', id: 'last', revision, text });
const answer = (text: string) => ({ kind: 'text', text });
async function begins(page: Page) {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await chooseTestFolder(page);
}

for (const phone of [false, true])
  test(`a reply that ends shows its answer from where it begins${phone ? ' on a phone' : ''} @webkit`, async ({
    page,
  }) => {
    if (phone) await page.setViewportSize({ width: 390, height: 844 });
    await begins(page);
    const jump = page.getByRole('button', { name: 'Jump to latest', exact: true });
    for (const seen of [true, false]) {
      const label = seen ? 'Seen' : 'Unseen';
      const run = await works(page, `${label} task`);
      const text = paragraphs(label, 60);
      if (seen) {
        await reports(page, run, [comment(text)]);
        // The chat follows what is written.
        await expect(page.getByText(`${label} paragraph 60.`, { exact: true })).toBeInViewport();
      }
      await reports(page, run, [comment(text, 2), answer(text)], true);
      await expect(page.locator(`[data-message-id]`).last()).toHaveAttribute(
        'data-status',
        'complete',
      );
      await showsFrom(page, `${label} paragraph 1.`);
      expect(await fromEnd(page)).toBeGreaterThan(600);
      await expect(jump).toBeVisible();
      // It stays there.
      await page.waitForTimeout(300);
      expect(await below(page, `${label} paragraph 1.`)).toBeLessThan(40);
    }
  });

test('what is sent from the beginning of an answer comes into view @webkit', async ({ page }) => {
  await begins(page);
  await reports(page, await works(page, 'Long task'), [answer(paragraphs('Long', 60))], true);
  await expect(page.getByText('Long paragraph 1.', { exact: true })).toBeInViewport();
  await expect.poll(() => fromEnd(page)).toBeGreaterThan(600);
  const run = await works(page, 'Short task');
  await expect(page.getByText('Short task', { exact: true })).toBeInViewport();
  await expect.poll(() => fromEnd(page)).toBeLessThan(2);
  // An answer that shows whole does so at the end of the chat, which is followed from there.
  await reports(page, run, [comment('Done.'), answer('Done.')], true);
  await expect(page.getByText('Done.', { exact: true })).toBeInViewport();
  await expect.poll(() => fromEnd(page)).toBeLessThan(2);
  await expect(page.getByRole('button', { name: 'Jump to latest', exact: true })).toHaveCount(0);
});

// What the agent told its user while it worked is no answer, though nothing was done between the two.
test('an answer shows below what its reply told on the way @webkit', async ({ page }) => {
  await begins(page);
  const run = await works(page, 'Long task');
  const interim = '2026-12-27T10:00:00.000Z';
  const told = { ...comment(paragraphs('Told', 60)), id: 'way', interim };
  await reports(page, run, [told]);
  await expect(page.getByText('Told paragraph 60.', { exact: true })).toBeInViewport();
  await reports(page, run, [answer(paragraphs('Long', 60))], true);
  await showsFrom(page, 'Long paragraph 1.');
  // One that ends with what it told shows that.
  const last = await works(page, 'Next task');
  await reports(page, last, [{ ...told, text: paragraphs('Said', 60) }], true);
  await showsFrom(page, 'Said paragraph 1.');
  // A plan it proposes is what it came to as well.
  const plans = await works(page, 'Plan task');
  await reports(page, plans, [{ ...told, text: paragraphs('Way', 60) }]);
  await expect(page.getByText('Way paragraph 60.', { exact: true })).toBeInViewport();
  const plan = { id: 'plan', revision: 1, complete: true, truncated: false };
  await reports(
    page,
    plans,
    [{ kind: 'proposedplan', proposedPlan: { ...plan, text: paragraphs('Plan', 60) } }],
    true,
  );
  await expect(page.getByText('Plan paragraph 1.', { exact: true })).toBeInViewport();
  await expect(page.getByText('Way paragraph 58.', { exact: true })).not.toBeInViewport();
});

// The end their chat had until then lies above where the answer begins, after a few steps.
test('a small step down right after an answer shows goes no further @webkit', async ({ page }) => {
  await begins(page);
  const run = await works(page, 'Long task');
  const moved = await page.evaluate(
    async ({ run, event }) => {
      const reply = (window as any).capabilityRuns[run];
      const scroll = document.querySelector('.chat-scroll')!;
      const frame = () => new Promise(requestAnimationFrame);
      reply.emit(event);
      reply.finish('complete');
      while (!scroll.scrollTop) await frame();
      const from = scroll.scrollTop;
      scroll.dispatchEvent(new WheelEvent('wheel', { deltaY: 40, bubbles: true }));
      scroll.scrollTop += 40;
      for (let at = 0; at < 6; at++) await frame();
      return scroll.scrollTop - from;
    },
    { run, event: answer(paragraphs('Long', 60)) },
  );
  // WebKit scrolls by a wheel that a page turns as well.
  expect(moved).toBeGreaterThan(0);
  expect(moved).toBeLessThan(90);
  expect(await fromEnd(page)).toBeGreaterThan(600);
});

test('an answer that turns out longer than the view shows from where it begins @webkit', async ({
  page,
}) => {
  await begins(page);
  const visual = (id: string) => ({
    kind: 'visualization',
    visualization: {
      id,
      title: id,
      revision: 1,
      source: '<div style="height: 900px; background: var(--viz-series-1)">Tall visual</div>',
    },
  });
  // A visual takes its room once it is drawn.
  const text = (label: string) => answer(`${paragraphs(label, 3)}\n\n<!-- visualize:${label} -->`);
  const frame = (label: string) => page.locator(`iframe[title="${label} visualization"]`);
  const drawn = (label: string) =>
    expect
      .poll(() => frame(label).evaluate((el) => el.getBoundingClientRect().height))
      .toBeGreaterThan(800);
  await reports(page, await works(page, 'First task'), [visual('First'), text('First')], true);
  await drawn('First');
  await showsFrom(page, 'First paragraph 1.');
  await expect(page.getByRole('button', { name: 'Jump to latest', exact: true })).toBeVisible();
});

test('whoever reads in an answer as it is written reads on there @webkit', async ({ page }) => {
  await begins(page);
  const chat = (title: string) => page.locator('.conversation-item', { hasText: title });
  const other = await works(page, 'Other task');
  await reports(page, other, [answer('Done.')], true);
  await page.getByRole('button', { name: 'New conversation', exact: true }).first().click();
  await chooseTestFolder(page);
  const jump = page.getByRole('button', { name: 'Jump to latest', exact: true });
  for (const leaves of [false, true]) {
    if (leaves) await jump.click();
    const label = leaves ? 'Left' : 'Read';
    const run = await works(page, `${label} task`);
    const text = paragraphs(label, 60);
    await reports(page, run, [comment(text)]);
    const read = `${label} paragraph 30.`;
    await expect(page.getByText(`${label} paragraph 60.`, { exact: true })).toBeInViewport();
    const place = await scrollsTo(page.getByText(read, { exact: true }).last(), -7);
    if (leaves) await chat('Other task').click();
    await reports(page, run, [comment(text, 2), answer(text)], true);
    if (leaves) await chat('Read task').click();
    else
      await expect(page.locator('[data-message-id]').last()).toHaveAttribute(
        'data-status',
        'complete',
      );
    await expect.poll(async () => Math.abs((await below(page, read)) - place)).toBeLessThan(2);
    await page.waitForTimeout(300);
    expect(Math.abs((await below(page, read)) - place)).toBeLessThan(2);
    expect(await fromEnd(page)).toBeGreaterThan(300);
  }
});

// Gemini tells its answer as such from its first word, and a comment can have a visual in it: each block of the
// words is where it was, whatever folds above it.
test('the words a reader is at stay in place however they are told @webkit', async ({ page }) => {
  await begins(page);
  const jump = page.getByRole('button', { name: 'Jump to latest', exact: true });
  const text = (label: string) =>
    `${paragraphs(`${label} before`, 20)}\n\n<!-- visualize:${label} -->\n\n${paragraphs(label, 40)}`;
  // A heading can come again in what is told last.
  const twice = `${paragraphs('Twice', 40)}\n\n## Tests\n\n${paragraphs('Twice after', 20)}`;
  for (const [label, first, last] of [
    ['Told', answer(paragraphs('Told', 60)), undefined],
    ['Drawn', comment(text('Drawn')), answer(text('Drawn'))],
    ['Twice', comment(twice), answer(`${twice}\n\n## Tests\n\n${paragraphs('Twice more', 20)}`)],
  ] as const) {
    if (await jump.isVisible()) await jump.click();
    const run = await works(page, `${label} task`);
    const source = '<div style="height: 200px">A visual</div>';
    const visualization = { id: label, title: label, revision: 1, source };
    await reports(page, run, [{ kind: 'visualization', visualization }, first]);
    await expect(page.getByText(`${label} paragraph 40.`, { exact: true })).toBeAttached();
    if (label === 'Drawn') {
      // It comes to its height once it was in sight.
      const visual = page.locator('iframe[title="Drawn visualization"]');
      await visual.evaluate((el) => el.scrollIntoView({ block: 'center' }));
      await expect
        .poll(() => visual.evaluate((el) => el.getBoundingClientRect().height))
        .toBeGreaterThan(190);
    }
    const read = page
      .getByText(label === 'Twice' ? 'Tests' : `${label} paragraph 20.`, { exact: true })
      .first();
    const place = await scrollsTo(read, -7);
    await reports(page, run, last ? [last] : [], true);
    await expect(page.locator('[data-message-id]').last()).toHaveAttribute(
      'data-status',
      'complete',
    );
    await page.waitForTimeout(300);
    expect(Math.abs((await stands(read)) - place), label).toBeLessThan(2);
  }
});

// Two headings can say the same, with nothing in view around either but a visual.
test('whoever is at a heading that comes again stays at that one @webkit', async ({ page }) => {
  await begins(page);
  const chat = (title: string) => page.locator('.conversation-item', { hasText: title });
  await reports(page, await works(page, 'Other task'), [answer('Done.')], true);
  await page.getByRole('button', { name: 'New conversation', exact: true }).first().click();
  await chooseTestFolder(page);
  const jump = page.getByRole('button', { name: 'Jump to latest', exact: true });
  for (const leaves of [false, true]) {
    if (leaves) await jump.click();
    const label = leaves ? 'Left' : 'Read';
    const run = await works(page, `${label} task`);
    const visuals = ['one', 'two'].map((name) => `${label}-${name}`);
    const source = '<div style="height: 1200px">A visual</div>';
    const text = [
      paragraphs(`${label} before`, 10),
      ...visuals.map((name) => `## ${label} results\n\n<!-- visualize:${name} -->`),
      paragraphs(`${label} after`, 10),
    ].join('\n\n');
    await reports(page, run, [
      ...visuals.map((name) => ({
        kind: 'visualization',
        visualization: { id: name, title: name, revision: 1, source },
      })),
      comment(text),
    ]);
    for (const name of visuals) {
      // Each comes to its height once it was in sight.
      const visual = page.locator(`iframe[title="${name} visualization"]`);
      await visual.evaluate((el) => el.scrollIntoView({ block: 'center' }));
      await expect
        .poll(() => visual.evaluate((el) => el.getBoundingClientRect().height))
        .toBeGreaterThan(1100);
    }
    const heading = page.getByRole('heading', { name: `${label} results`, exact: true }).first();
    const place = await scrollsTo(heading, 9);
    if (leaves) await chat('Other task').click();
    await reports(page, run, [comment(text, 2), answer(text)], true);
    if (leaves) await chat('Read task').click();
    else
      await expect(page.locator('[data-message-id]').last()).toHaveAttribute(
        'data-status',
        'complete',
      );
    await page.waitForTimeout(400);
    expect(Math.abs((await stands(heading)) - place), label).toBeLessThan(2);
  }
});

// A finger has moved the chat a frame before the page hears of it.
test('a scroll the page has yet to hear of counts as a reply ends @webkit', async ({ page }) => {
  await begins(page);
  for (const back of [false, true]) {
    const label = back ? 'Back' : 'Away';
    const run = await works(page, `${label} task`);
    await reports(page, run, [comment(paragraphs(`${label} work`, 60))]);
    await expect(page.getByText(`${label} work paragraph 60.`, { exact: true })).toBeInViewport();
    if (back) {
      await scroller(page).evaluate((el) => (el.scrollTop -= 400));
      await expect.poll(() => fromEnd(page)).toBeGreaterThan(300);
      await page.waitForTimeout(100);
    }
    const place = await page.evaluate(
      ({ run, event, back }) => {
        const scroll = document.querySelector('.chat-scroll')!;
        const reply = (window as any).capabilityRuns[run];
        scroll.scrollTop = back ? scroll.scrollHeight : scroll.scrollTop - 250;
        reply.emit(event);
        reply.finish('complete');
        return scroll.scrollTop;
      },
      { run, event: answer(paragraphs(label, 60)), back },
    );
    await expect(page.locator('[data-message-id]').last()).toHaveAttribute(
      'data-status',
      'complete',
    );
    if (back) await showsFrom(page, 'Back paragraph 1.');
    else {
      // What folds above them may take them along, but not to the answer or to its end.
      await page.waitForTimeout(300);
      expect(await fromEnd(page)).toBeGreaterThan(100);
      const top = await below(page, 'Away paragraph 1.');
      expect(top < 20 || top > 40, `from ${place} to ${top}`).toBe(true);
      await page.getByRole('button', { name: 'Jump to latest', exact: true }).click();
    }
  }
});

for (const taken of [false, true])
  test(`an answer waits while the chat is held on its way to a message${taken ? ', which its reader takes over' : ''}`, async ({
    page,
  }) => {
    await begins(page);
    await reports(page, await works(page, 'First task'), [answer(paragraphs('First', 60))], true);
    await showsFrom(page, 'First paragraph 1.');
    const known = await runs(page);
    await page.getByRole('textbox', { name: 'Message', exact: true }).fill('Second task');
    const [held, highest] = await page.evaluate(
      async ({ known, event, taken }) => {
        const w = window as any;
        const scroll = document.querySelector('.chat-scroll')!;
        const frame = () => new Promise(requestAnimationFrame);
        const press = (type: string) =>
          (type === 'pointerdown' ? scroll.querySelector('.message')! : window).dispatchEvent(
            new PointerEvent(type, {
              bubbles: true,
              pointerType: taken ? 'touch' : 'mouse',
              buttons: 1,
            }),
          );
        const from = scroll.scrollTop;
        document.querySelector<HTMLElement>('button[aria-label="Send message"]')!.click();
        while (scroll.scrollTop < from + 40) await frame();
        press('pointerdown');
        while (Object.keys(w.capabilityRuns).length === known.length) await frame();
        const run = Object.keys(w.capabilityRuns).find((id) => !known.includes(id))!;
        await frame();
        const at = scroll.scrollTop;
        w.capabilityRuns[run].emit(event);
        w.capabilityRuns[run].finish('complete');
        for (let count = 0; count < 12; count++) await frame();
        const moved = scroll.scrollTop - at;
        // A finger that scrolls takes the chat from the page.
        press(taken ? 'pointercancel' : 'pointerup');
        let highest = Infinity;
        for (let count = 0; count < 60; count++) {
          await frame();
          const first = Array.from(scroll.querySelectorAll('.prose > p')).find(
            (own) => own.textContent === 'Second paragraph 1.',
          )!;
          const top = first.getBoundingClientRect().top - scroll.getBoundingClientRect().top;
          highest = Math.min(highest, top);
        }
        return [moved, highest];
      },
      { known, event: answer(paragraphs('Second', 60)), taken },
    );
    expect(Math.abs(held)).toBeLessThan(2);
    if (!taken) {
      // It goes there from where it was, and never past it.
      expect(highest).toBeGreaterThan(20);
      return showsFrom(page, 'Second paragraph 1.');
    }
    // They go on from there, and to the end if they ask for that.
    await page.getByRole('button', { name: 'Jump to latest', exact: true }).click();
    await expect.poll(() => fromEnd(page)).toBeLessThan(2);
    await page.waitForTimeout(300);
    expect(await fromEnd(page)).toBeLessThan(2);
  });

test('taking a rewind back shows the end of the chat', async ({ page }) => {
  await begins(page);
  for (const label of ['First', 'Second', 'Third'])
    await reports(page, await works(page, `${label} task`), [answer(paragraphs(label, 60))], true);
  await showsFrom(page, 'Third paragraph 1.');
  await page.getByRole('button', { name: 'Rewind here' }).nth(1).click();
  await expect(page.locator('.message')).toHaveCount(2);
  await expect.poll(() => fromEnd(page)).toBeLessThan(2);
  await page.getByRole('button', { name: 'Undo rewind', exact: true }).click();
  await expect(page.locator('.message')).toHaveCount(6);
  await expect(page.getByText('Third paragraph 60.', { exact: true })).toBeInViewport();
  await page.waitForTimeout(300);
  expect(await fromEnd(page)).toBeLessThan(2);
});

test('whoever comes back to the end right before a reply ends is there @webkit', async ({
  page,
}) => {
  await begins(page);
  await reports(page, await works(page, 'First task'), [answer(paragraphs('First', 40))], true);
  const run = await works(page, 'Second task');
  await expect.poll(() => fromEnd(page)).toBeLessThan(2);
  // Up, while it says one thing more, and back to the end, after which nothing comes but its answer.
  await scroller(page).hover();
  await page.mouse.wheel(0, -300);
  await expect.poll(() => fromEnd(page)).toBeGreaterThan(200);
  await reports(page, run, [comment('One more thing.')]);
  await expect(page.getByText('One more thing.', { exact: true })).toBeAttached();
  await page.mouse.wheel(0, 900);
  await expect.poll(() => fromEnd(page)).toBeLessThan(2);
  await reports(page, run, [answer(paragraphs('Second', 60))], true);
  await showsFrom(page, 'Second paragraph 1.');
});

test('what is sent shows from an answer, and leaves whoever is far above it @webkit', async ({
  page,
}) => {
  await begins(page);
  const chat = (title: string) => page.locator('.conversation-item', { hasText: title });
  await reports(page, await works(page, 'First task'), [answer(paragraphs('First', 60))], true);
  await expect(page.getByText('First paragraph 1.', { exact: true })).toBeInViewport();
  await page.getByRole('button', { name: 'New conversation', exact: true }).first().click();
  await chooseTestFolder(page);
  await reports(page, await works(page, 'Other task'), [answer('Done.')], true);
  // Come back to, it is an answer they are in still.
  await chat('First task').click();
  await expect(page.getByText('First paragraph 1.', { exact: true })).toBeInViewport();
  expect(await fromEnd(page)).toBeGreaterThan(600);
  const run = await works(page, 'Second task');
  await expect(page.getByText('Second task', { exact: true })).toBeInViewport();
  await expect.poll(() => fromEnd(page)).toBeLessThan(2);
  await reports(page, run, [answer(paragraphs('Second', 60))], true);
  await expect(page.getByText('Second paragraph 1.', { exact: true })).toBeInViewport();
  // Up in the one before, they read that.
  const read = 'First paragraph 30.';
  await page.getByText(read, { exact: true }).evaluate((el) => el.scrollIntoView());
  await expect.poll(() => below(page, 'Second paragraph 1.')).toBeGreaterThan(900);
  const place = await below(page, read);
  await works(page, 'Third task');
  await page.waitForTimeout(800);
  expect(Math.abs((await below(page, read)) - place)).toBeLessThan(2);
});

// Blank space below the chat holds what one reads as something closes (`src/lib/virtual-space.ts`).
test('blank space below a chat is none of its answer', async ({ page }) => {
  await begins(page);
  const places = await page.evaluate(async () => {
    const { answerPlace } = await import('/src/lib/answer-top.ts' as string);
    const scroll = document.createElement('div');
    scroll.style.cssText = 'position:fixed;top:0;left:0;width:400px;height:500px;overflow:auto';
    const reply = (id: string, high: number) =>
      `<div data-message-id="${id}"><div class="message-content"><div class="message-heading"
        style="height:20px"></div><div class="prose" style="height:${high}px"></div></div></div>`;
    const at = (high: number, blank: number, top: number, last = true, kept = false) => {
      const below = last ? '' : reply('next', 900);
      scroll.innerHTML = `<div>${reply('a', 900)}${reply('b', high)}${below}</div><div
        style="height:${blank}px"></div>`;
      document.body.append(scroll);
      scroll.scrollTop = top;
      const place = answerPlace(scroll, scroll.firstElementChild, 'b', {
        last,
        kept,
        space: blank,
      });
      return typeof place === 'object' ? 'begins' : `${place}`;
    };
    // The answer begins 940 below the beginning of the chat.
    return {
      short: at(200, 0, 2000),
      blank: at(200, 400, 930),
      long: at(900, 0, 2000),
      passed: at(200, 0, 640, false),
      first: at(900, 0, 2000, false),
      grew: at(900, 0, 700, true, true),
      gone: at(900, 0, 1000, true, true),
    };
  });
  // Its work alone is no part of it to send something from, and what came after it does not matter.
  const shows = await page.evaluate(async () => {
    const { showsAnswer } = await import('/src/lib/answer-top.ts' as string);
    const scroll = document.createElement('div');
    scroll.style.cssText = 'position:fixed;top:0;left:0;width:400px;height:500px;overflow:auto';
    scroll.innerHTML = `<div><div data-message-id="a"><div class="message-content">
      <div class="tool-activity" style="height:900px"></div><div class="prose" style="height:900px">
      </div></div></div><div data-message-id="b" style="height:900px"></div></div>`;
    document.body.append(scroll);
    return [0, 300, 450, 1700, 1900].map((top) => {
      scroll.scrollTop = top;
      return showsAnswer(scroll, scroll.firstElementChild, 'a');
    });
  });
  expect(shows).toEqual([false, false, true, true, false]);
  expect(places).toEqual({
    short: 'whole',
    blank: 'whole',
    long: 'begins',
    passed: 'undefined',
    first: 'begins',
    grew: 'begins',
    gone: 'undefined',
  });
});

test('whoever reads elsewhere as a reply ends stays there @webkit', async ({ page }) => {
  await begins(page);
  await reports(page, await works(page, 'First task'), [answer(paragraphs('First', 40))], true);
  await expect(page.getByText('First paragraph 1.', { exact: true })).toBeInViewport();
  const run = await works(page, 'Second task');
  await reports(page, run, [comment(paragraphs('Second', 60))]);
  await expect(page.getByText('Second paragraph 60.', { exact: true })).toBeInViewport();
  // Up in the answer before it.
  const read = 'First paragraph 30.';
  await page.getByText(read, { exact: true }).evaluate((el) => el.scrollIntoView());
  await expect.poll(() => fromEnd(page)).toBeGreaterThan(600);
  const place = await below(page, read);
  await reports(page, run, [answer(paragraphs('Second', 60))], true);
  await expect(page.locator(`[data-message-id]`).last()).toHaveAttribute('data-status', 'complete');
  await page.waitForTimeout(300);
  expect(Math.abs((await below(page, read)) - place)).toBeLessThan(2);
  // Back at the end it is the chat's, and nothing takes them from there.
  await page.getByRole('button', { name: 'Jump to latest', exact: true }).click();
  await expect(page.getByText('Second paragraph 60.', { exact: true })).toBeInViewport();
  await page.waitForTimeout(300);
  expect(await fromEnd(page)).toBeLessThan(2);
});

test('a chat one comes back to shows what its reply came to since @webkit', async ({ page }) => {
  await begins(page);
  const chat = (title: string) => page.locator('.conversation-item', { hasText: title });
  const first = await works(page, 'First task');
  await page.getByRole('button', { name: 'New conversation', exact: true }).first().click();
  await chooseTestFolder(page);
  const second = await works(page, 'Second task');
  await reports(page, first, [answer(paragraphs('First', 60))], true);
  await chat('First task').click();
  await showsFrom(page, 'First paragraph 1.');
  // Read on, it comes back as it was left.
  await scroller(page).hover();
  await page.mouse.wheel(0, 400);
  await expect.poll(() => below(page, 'First paragraph 1.')).toBeLessThan(-300);
  const place = await below(page, 'First paragraph 1.');
  await chat('Second task').click();
  await expect.poll(() => fromEnd(page)).toBeLessThan(2);
  await chat('First task').click();
  await expect
    .poll(async () => Math.abs((await below(page, 'First paragraph 1.')) - place))
    .toBeLessThan(2);
  // So does one whose place another view took.
  await chat('Second task').click();
  const settings = page.getByRole('button', { name: 'Settings', exact: true });
  await settings.click();
  await expect(scroller(page)).toHaveCount(0);
  await reports(page, second, [answer(paragraphs('Second', 60))], true);
  await settings.click();
  await showsFrom(page, 'Second paragraph 1.');
});
