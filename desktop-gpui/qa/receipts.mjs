// Matching 1.x tests/chat-spend.spec.ts. The ordinary disk and relay readers
// see historical wire receipts, never direct mutations of product state.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { reportFixture } from '../src/reports/fixture.mjs';
import { stageHistory } from './reports.mjs';
import { scroller } from './scroll.mjs';

export function addReceipts(profile) {
  const now = Date.now();
  const { workspace } = reportFixture(now);
  const samples = workspace.conversations;
  workspace.conversations = [];
  function make(title, provider, turns) {
    const settings = samples.find((c) => c.settings.provider === provider).settings;
    const messages = [];
    const replies = [];
    turns.forEach(([hours, usage], i) => {
      const createdAt = new Date(now - hours * 3_600_000).toISOString();
      const shared = { status: 'complete', createdAt };
      const answer = {
        ...shared,
        id: randomUUID(),
        runId: randomUUID(),
        role: 'assistant',
        settings,
        durationMs: 60_000,
        blocks: [{ type: 'markdown', text: 'Answer ' + (i + 1) }],
        usage,
      };
      const question = {
        ...shared,
        id: randomUUID(),
        role: 'user',
        blocks: [{ type: 'markdown', text: 'Question ' + (i + 1) }],
      };
      replies.push(answer.id);
      messages.push(question, answer);
    });
    const id = randomUUID();
    workspace.conversations.push({
      id,
      title,
      archived: true,
      titleStatus: 'generated',
      createdAt: messages[0].createdAt,
      updatedAt: messages.at(-1).createdAt,
      settings,
      messages,
    });
    return { id, provider, replies };
  }
  const codex = make('Thread totals after rewind', 'codex', [
    [3, { input: 40_000, cachedInput: 30_000, output: 1_200, scope: 'reply' }],
    [2, { input: 100_000, cachedInput: 85_000, output: 2_000, scope: 'reply' }],
    [
      1,
      {
        input: 30_000,
        cachedInput: 25_000,
        output: 600,
        reasoningOutput: 200,
        scope: 'reply',
        own: { input: 30_000, cachedInput: 25_000, output: 600, reasoningOutput: 200 },
        replyCredits: 2.125,
        sessionCredits: 16.333333,
        sessionCostUsd: 0.653333,
      },
    ],
  ]);
  const last = workspace.conversations[0].messages.at(-1);
  const start = Math.floor(Date.parse(last.createdAt) / 1000);
  const point = (checkedAt, five, weekly) => ({
    checkedAt,
    windows: [
      { id: '5-hour', label: '5-hour', usedPercent: five, resetsAt: start + 7200 },
      { id: 'Weekly', label: 'Weekly', usedPercent: weekly, resetsAt: start + 7200 },
    ],
    balance: null,
    extraUsed: null,
    currency: null,
  });
  last.accountUsage = {
    version: 1,
    revision: 2,
    runId: last.runId,
    before: point(start, 8, 25),
    after: point(start + 60, 12, 31),
  };
  const resumed = make(
    'Resumed session',
    'claude',
    [
      [50, { input: 50_000, output: 5_000, costUsd: 0.5 }],
      [26, { input: 75_000, output: 5_000, costUsd: 1.2 }],
      [1, { input: 25_000, output: 5_000, costUsd: 0.3, costFrom: 1.2 }],
    ].map(([time, usage], i) => [
      time,
      {
        ...usage,
        model: 'claude-opus-5-5',
        scope: 'reply',
        contextInput: 160000 + i * 5000,
        compactWindow: 200000,
        compactAt: 185000,
      },
    ]),
  );
  const old = make('Saved running total', 'claude', [
    [3, { input: 100, output: 10, costUsd: 0.4 }],
    [1, { input: 50, output: 5, costUsd: 0.05, scope: 'reply' }],
  ]);
  stageHistory(profile, workspace);
  return { receipts: true, codex, resumed, old };
}

export async function reports({
  sample,
  until,
  press,
  state,
  input,
  shot,
  page,
  name = 'Windows',
}) {
  const scrollChat = scroller(
    {
      state: async () => ({ controls: { chat: (await state()).reader.bounds } }),
      page,
      input,
    },
    'chat',
  );
  const scrollPanel = scroller({ state, page, input }, 'panel-scroll');
  const { codex, resumed, old } = sample;
  async function ensure(key, panel = false) {
    const end = Date.now() + 16000;
    for (;;) {
      const s = await state();
      const [, top, , span] = panel ? s.controls['panel-scroll'] : s.reader.bounds;
      const rect = s.controls[key];
      if (rect) {
        const [x, y, w, h] = rect;
        if (y >= top - 0.25 && y + h <= top + span + 0.25) {
          assert(x >= 0 && x + w <= s.width + 1, key + ' within viewport');
          return;
        }
        assert(h <= span + 1, key + ' fits viewport');
      }
      assert(Date.now() < end, 'Reveal ' + key);
      const shift = rect ? rect[1] + rect[3] / 2 - top - span / 2 : -span / 2;
      await (panel ? scrollPanel : scrollChat)(shift);
      // Native state() is the last frame sampled by the private desktop.
      // A wheel command alone does not refresh its measured geometry.
      if (!page) await until((s) => !s.error && !s.failedSave, 'Measure after scrolling ' + key);
    }
  }
  async function chat(fixture) {
    if (page && !(await state()).drawer) await press('open-nav');
    await until((s) => s.controls.History, 'Open saved chats');
    if (!(await state()).navigation.history) await press('History');
    const key = 'open-' + fixture.id;
    await until((s) => s.navigation.history && s.controls[key], 'Show saved history');
    await press(key);
    await until(
      (s) =>
        !s.drawer &&
        s.provider === fixture.provider &&
        s.controls['usage-strip'] &&
        s.controls['time-' + fixture.replies.at(-1)],
      'Read ' + fixture.provider + ' messages',
    );
  }
  async function receipt(fixture, index, labels, tag, limits = false) {
    const id = fixture.replies[index];
    const control = 'time-' + id;
    const box = 'work-Receipt-' + id;
    await ensure(control);
    if (page && limits) {
      const btn = page
        .getByRole('button', { name: 'Reply time, usage and cost', exact: true })
        .last();
      await btn.waitFor();
      await page.waitForFunction(() =>
        [...document.querySelectorAll('[aria-label="Reply time, usage and cost"]')].some((n) =>
          n.getAttribute('aria-description')?.includes('Weekly ≈ 6%'),
        ),
      );
      const totals = await btn.getAttribute('aria-description');
      assert(totals.includes('5-hour ≈ 4%') && totals.includes('Weekly ≈ 6%'), totals);
    }
    await press(control);
    await until((s) => s.controls[box], 'Read receipt ' + tag);
    await ensure(box);
    await shot('receipt-' + tag);
    if (page) {
      const card = page.getByRole('group', { name: 'Reply usage and spend' }).first();
      await card.waitFor();
      const text = await card.textContent();
      for (const label of labels) assert(text.includes(label), label + ' in ' + text);
      assert.equal(text.includes('additional charge'), tag === 'old');
    }
    await ensure(control);
    await press(control);
    await until((s) => s.controls[control] && !s.controls[box], 'Collapse ' + tag);
  }
  async function spend(tag, expected, labels) {
    await press('usage-strip');
    await until(
      (s) =>
        s.panel &&
        s.controls['chat-spend'] &&
        s.usage.chatSpend &&
        (tag !== 'codex' || s.usage.spendLimits === 2),
      'Read total ' + tag,
    );
    if (tag === 'resumed' || tag === 'old') {
      await ensure('reported-context', true);
      await shot('receipt-context-' + tag);
      if (page) {
        const group = page.getByRole('group', { name: 'Chat context' }).first();
        await group.waitFor();
        const text = await group.textContent();
        if (tag === 'resumed') {
          const bar = group.getByRole('meter', { name: 'Reported context used' });
          await bar.waitFor();
          assert.equal(await bar.getAttribute('aria-valuenow'), '85');
          assert.equal(
            await bar.getAttribute('aria-valuetext'),
            '170,000 tokens, 85% used at the last API request',
          );
          assert(
            text.includes('15K tokens until compaction') &&
              text.includes('3 similar exchanges to compaction (estimate)') &&
              text.includes('compacts this chat soon.'),
            text,
          );
        } else {
          assert.equal(await group.getByRole('meter').count(), 0);
          assert(
            text.includes('Awaiting a provider reading') && text.includes('Not measured yet'),
            text,
          );
        }
      }
    }
    await ensure('chat-spend', true);
    await shot('receipt-total-' + tag);
    const total = (await state()).usage.chatSpend;
    for (const [key, value] of Object.entries(expected)) {
      if (typeof value === 'number')
        assert(Math.abs(total[key] - value) < 1e-9, tag + ' ' + key + ' ' + total[key]);
      else assert.equal(total[key], value, tag + ' ' + key);
    }
    if (page) {
      const card = page.getByRole('group', { name: 'Chat usage and spend' }).first();
      await card.waitFor();
      const text = await card.textContent();
      for (const label of labels) assert(text.includes(label), label + ' in ' + text);
      assert.equal(text.includes('Incomplete readings'), expected.partial);
    }
    await press('close-panel');
    await until((s) => !s.panel && !s.usage.chatSpend, 'Close ' + tag);
  }

  await chat(codex);
  await spend(
    'codex',
    { input: 130000, output: 2600, credits: 16.333333, cost: 0.653333, partial: false },
    [
      '130,000',
      '2,600',
      '16.333333',
      '$0.653333',
      '5-hour limit used ≈ 4%',
      'Weekly limit used ≈ 6%',
    ],
  );
  await shot('receipt-limits');
  await receipt(
    codex,
    2,
    [
      'Input tokens 30,000',
      'Reasoning tokens 200',
      'Output tokens 600',
      'Reply credits 2.125',
      'Estimated chat credits 16.333333',
      'Estimated native chat cost (USD) $0.653333',
      '5-hour limit used ≈ 4%',
      'Weekly limit used ≈ 6%',
    ],
    'rewound',
    true,
  );
  await receipt(
    codex,
    1,
    ['Input tokens 60,000', 'Cached input tokens 55,000', 'Output tokens 800'],
    'totals',
  );
  await chat(resumed);
  await spend(
    'resumed',
    { input: 150000, output: 15000, cost: 1.5, credits: null, partial: false },
    ['$1.50'],
  );
  for (const index of [2, 1, 0])
    await receipt(
      resumed,
      index,
      ['Estimated cost (USD) ' + ['$0.50', '$0.70', '$0.30'][index]],
      'resumed-' + (index + 1),
    );
  await chat(old);
  await spend('old', { input: 150, output: 15, cost: 0.05, credits: null, partial: true }, [
    '$0.05',
  ]);
  await receipt(old, 0, ['Chat cost so far (USD) $0.40', 'additional charge'], 'old');
  await receipt(old, 1, ['Estimated cost (USD) $0.05'], 'own');
  console.log(
    name,
    'passed reply receipts, cumulative and own counts, windows, resumed Claude, partial readings',
  );
}
