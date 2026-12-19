// Same production pages and private relay as the regular paired journey.
// Exercise the viewer's own remote dispatch. This test device responds to
// real jobs with deterministic cumulative events, without provider access.
import assert from 'node:assert/strict';
import { setTimeout as pause } from 'node:timers/promises';
import { measure } from './sample.mjs';

async function eventually(condition, why) {
  const end = Date.now() + 35000;
  do {
    const result = await condition();
    if (result) return result;
    await pause(85);
  } while (Date.now() < end);
  throw Error(why);
}

function executor(device, connectionId) {
  const { call, environment: environmentId } = device;
  const runs = [],
    running = new Set();
  let failure,
    stopped = false;
  const update = async (id, patch) => call('v1/jobs/' + id, patch, 'PUT');
  const pulse = async () =>
    call('v1/heartbeat', {
      environmentId,
      running: [...running],
      connections: [
        {
          connectionId,
          installed: true,
          auth: 'ready',
          version: '1.2.3',
          detail: 'Synthetic executor',
        },
      ],
    });
  const worker = (async () => {
    try {
      let next = 0;
      while (!stopped) {
        if (Date.now() >= next) {
          await pulse();
          next = Date.now() + 3000;
        }
        const claims = await call('v1/jobs');
        for (const job of claims) {
          assert.equal(job.target, environmentId);
          if (job.method === 'run') {
            assert.equal(job.args.connectionId, connectionId);
            assert(!running.has(job.id));
            running.add(job.id);
            runs.push(job);
            assert(runs.length <= 2, 'Duplicate remote run');
            next = 0;
          } else {
            assert(
              ['usage', 'models', 'title', 'folderIcon'].includes(job.method),
              'Additional job ' + job.method,
            );
            const result =
              job.method === 'models'
                ? { claude: [], codex: [], gemini: [] }
                : job.method === 'title'
                  ? { title: 'Paired delivery', provider: 'claude', model: 'fixture' }
                  : job.method === 'folderIcon'
                    ? null
                    : {
                        provider: 'claude',
                        checkedAt: Math.floor(Date.now() / 1000),
                        windows: [],
                        context: null,
                        detail: 'Synthetic executor',
                      };
            await update(job.id, { status: 'complete', events: [], result });
          }
        }
        await pause(180);
      }
    } catch (error) {
      failure = error;
    }
  })();
  function check() {
    if (failure) throw failure;
  }
  return {
    check,
    async job(index, chat) {
      const job = await eventually(() => {
        check();
        return runs[index];
      }, 'Claim run ' + index);
      assert.equal(job.args.request.location.path, chat.location.path);
      return job.id;
    },
    async reply(id, text, complete = false) {
      check();
      assert(running.has(id));
      const message = {
        status: complete ? 'complete' : 'running',
        events: [{ kind: 'text', text }],
      };
      if (complete) message.result = 'complete';
      const receipt = await update(id, message);
      assert(!receipt.cancel);
      if (complete) running.delete(id);
    },
    async close() {
      stopped = true;
      await worker;
      check();
    },
    finished() {
      return runs.length === 2 && !running.size;
    },
  };
}

async function visible(page, gpui, marker, ms) {
  await page.waitForFunction(
    ({ gpui, marker }) => {
      const feed = document.querySelector(gpui ? '[role=log]' : '.chat-scroll');
      if (!feed) return false;
      // Svelte keeps offscreen messages mounted. GPUI exposes painted
      // rows with their clipped rectangles through the accessibility tree.
      const box = feed.getBoundingClientRect();
      const rows = gpui ? null : feed.querySelectorAll('[data-message-id]');
      const nodes = gpui
        ? feed.querySelectorAll('*')
        : (rows[rows.length - 1]?.querySelectorAll('.prose p') ?? []);
      return Array.from(nodes).some((node) => {
        if (!node.textContent.includes(marker)) return false;
        const bounds = node.getBoundingClientRect();
        return bounds.width > 0 && bounds.bottom > box.top && bounds.top < box.bottom;
      });
    },
    { gpui, marker },
    { timeout: 25000 },
  );
  await page.evaluate(
    () =>
      new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))),
  );
  if (measure) return performance.now() - ms;
}

async function clock(page) {
  const label = 'Current reply elapsed time';
  const timer = page.getByRole('timer', { name: label, exact: true });
  await timer.waitFor({ timeout: 12000 });
  assert.equal(await timer.getAttribute('aria-live'), 'off');
  const value = () =>
    timer.evaluate((n) => n.getAttribute('aria-description') || n.textContent.trim());
  const before = await value();
  assert.match(before, /\d+s elapsed$/);
  await eventually(async () => (await value()) !== before, 'Elapsed time did not advance');
  assert.match(await value(), /\d+s elapsed$/);
}

function fragment(tag, n) {
  return (
    '\n\nRead **item ' +
    n +
    '** in project ' +
    tag +
    '. It remains available.\n\n' +
    '```rust\nlet value = ' +
    n +
    ';\n```'
  );
}
function turn(tag, chat, prompt) {
  return { tag, chat, prompt, text: 'Reading project ' + tag + '.', end: 'Verified ' + tag + '.' };
}

export async function stream({
  page,
  gpui,
  device,
  sample,
  tap,
  role,
  shot,
  edit,
  open,
  controller,
  pid,
  id,
}) {
  const one = turn('one', sample.target, 'sample');
  const two = turn('two', sample.second, 'Second paired reply');
  const both = [one, two];
  const answer = {};
  const start = () => (measure ? performance.now() : 0);
  // The CDP swipe deliberately leaves the reader above the end. In 1.x
  // and GPUI sending from there preserves the reading position. Return
  // explicitly before bringing the host online, which moves the button.
  const jump = gpui
    ? role('Jump to latest').first()
    : page.locator('button[aria-label="Jump to latest"]');
  const follow = async (expected) => {
    // Svelte changes native scroll position while the conversation settles.
    // Wait for stationary geometry before the single touch on its return control.
    if (!gpui) {
      await page.waitForFunction(
        () => {
          const chat = document.querySelector('.chat-scroll');
          if (!chat) return false;
          const here = [chat.scrollTop, chat.clientHeight, chat.scrollHeight].join('/');
          const motion = (window.pairedJourney.jumpMotion ??= {});
          motion.same = motion.position === here ? motion.same + 1 : 0;
          motion.position = here;
          if (motion.same < 6) return false;
          delete window.pairedJourney.jumpMotion;
          return true;
        },
        undefined,
        { timeout: 9000 },
      );
    }
    await tap(jump);
    await jump.waitFor({ state: 'hidden', timeout: 9000 });
    await edit('Message');
    await page.waitForFunction((prompt) => document.activeElement?.value === prompt, expected, {
      timeout: 9000,
    });
  };
  if (id.startsWith('chromium-')) {
    await jump.waitFor({ timeout: 9000 });
    await pause(900);
    await follow(one.prompt);
  }
  const host = executor(device, one.chat.settings.connectionId);
  const send = async (task, index) => {
    if (index) {
      await open(task.chat, 'during');
      await edit('Message', task.prompt);
    }
    const button = gpui
      ? role('Send message').first()
      : page.locator('button[aria-label="Send message"]');
    await eventually(async () => {
      host.check();
      return (await button.count()) && (await button.isEnabled());
    }, 'Available connected send');
    // The offline banner disappears and moves the composer when the
    // computer comes online. Tap the settled control on the phone.
    await pause(460);
    assert(await button.isEnabled());
    // On WebKit the second chat may restore an earlier reading position
    // when the compact composer expands. Capture this before deliberately
    // going to the end. Never correct a missed follow after sending.
    if (await jump.isVisible()) {
      console.log(id, 'above the end before sending', task.tag);
      answer[task.tag + 'RestoredAboveEnd'] = true;
      await shot('before-jump-' + task.tag);
      await follow(task.prompt);
      assert(await button.isEnabled());
    }
    assert.equal(
      await page.locator('[aria-label="Jump to latest"]').count(),
      0,
      'Held before sending ' + task.tag,
    );
    if (!gpui) {
      const gap = await page
        .locator('.chat-scroll')
        .evaluate((s) => s.scrollHeight - s.clientHeight - s.scrollTop);
      assert(gap < 2, 'Before sending ' + task.tag + ', remaining pixels ' + gap);
    }
    if (gpui) await tap(button);
    else await button.tap({ timeout: 8000 });
    task.run = await host.job(index, task.chat);
    const ms = start();
    await host.reply(task.run, task.text);
    answer[task.tag + 'FirstMs'] = await visible(page, gpui, task.text, ms);
    await clock(page);
    await shot('stream-' + task.tag);
    console.log(id, task.tag, 'partial reply and ticking clock');
  };
  const revisit = async (task) => {
    await tap(role('Open conversations'));
    const row = gpui
      ? role(new RegExp('^' + task.chat.title + '(,|$)'))
      : page.locator('.conversation-item', { hasText: task.chat.title });
    await row.first().waitFor({ timeout: 12000 });
    const ms = start();
    await tap(row);
    return visible(page, gpui, task.end, ms);
  };
  const saved = async (task) => {
    const ids = [task.chat.id];
    const { chats } = await device.call('v1/state/chats', { ids, full: ids });
    assert.equal(chats.length, 1);
    const messages = chats[0].messages;
    if (messages.length === task.chat.messages.length) return false;
    assert.equal(messages.length, task.chat.messages.length + 2);
    const [prompt, reply] = messages.slice(-2);
    assert.equal(prompt.blocks[0].text, task.prompt);
    assert.equal(reply.runId, task.run);
    if (reply.status === 'running') return false;
    assert.equal(reply.status, 'complete');
    const text = reply.blocks
      .filter((b) => b.type === 'markdown')
      .map((b) => b.text)
      .join('');
    assert.equal(text, task.text);
    return true;
  };
  try {
    await send(one, 0);
    await send(two, 1);
    assert.notEqual(one.run, two.run);
    const burst = async () => {
      for (let n = 1; n <= 72; n += 3) {
        await Promise.all(
          both.map(async (task) => {
            task.text +=
              fragment(task.tag, n) + fragment(task.tag, n + 1) + fragment(task.tag, n + 2);
            await host.reply(task.run, task.text);
          }),
        );
        await pause(130);
      }
    };
    if (measure) answer.streaming = await controller.observe(pid, burst);
    else await burst();
    for (const task of both) task.text += '\n\n' + task.end;
    await host.reply(one.run, one.text);
    const ms = start();
    await host.reply(two.run, two.text);
    answer.twoTailMs = await visible(page, gpui, two.end, ms);
    await clock(page);
    await shot('stream-two-tail');
    answer.returnMs = await revisit(one);
    await clock(page);
    await shot('stream-one-tail');
    for (const task of both) await host.reply(task.run, task.text, true);
    await page
      .getByRole('timer', { name: 'Current reply elapsed time' })
      .waitFor({ state: 'detached', timeout: 15000 });
    for (const task of both)
      await eventually(() => saved(task), 'Authoritative ' + task.tag + ' response');
    await shot('stream-complete');
    await revisit(two);
    assert.equal(await page.getByRole('timer', { name: 'Current reply elapsed time' }).count(), 0);
    await shot('stream-second-complete');
    assert(host.finished());
    console.log(id, 'saved both full replies with 72 ordered samples each');
    return answer;
  } finally {
    await host.close();
  }
}
