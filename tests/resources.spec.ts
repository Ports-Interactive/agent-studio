import { test, expect, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';
import { initialWorkspace } from '../src/lib/domain';

// This computer's CPU, memory and GPU at the foot of the sidebar (src-tauri/core/src/resources.rs,
// src/lib/resource-usage.ts): Agent Studio's part of each apart from everything else, and who uses
// what in its details.
const GB = 2 ** 30;
const MB = 2 ** 20;

function reading(art: string, at = Date.now()) {
  const program = (name: string, cpu: number, memory: number, processes = 1, gpu = 0) => ({
    name,
    processes,
    cpu,
    memory,
    gpu,
    gpuMemory: 0,
  });
  return {
    at,
    cores: 32,
    cpu: { total: 23.4, studio: 9.1 },
    memory: { total: 64 * GB, used: 26 * GB, studio: 4.2 * GB },
    gpu: { total: 12, studio: 3 },
    history: [
      [at - 4_000, 20, 8, 25 * GB, 4 * GB, 10, 2],
      [at - 2_000, 30, 9, 26 * GB, 4.1 * GB, 11, 3],
      [at, 23.4, 9.1, 26 * GB, 4.2 * GB, 12, 3],
    ],
    details: {
      owners: [
        {
          owner: 'app',
          studio: true,
          processes: 9,
          cpu: 1.1,
          memory: 1.2 * GB,
          gpu: 0.5,
          gpuMemory: 300 * MB,
          ended: 0,
          programs: [
            program('msedgewebview2.exe', 0.8, 900 * MB, 8, 0.5),
            program('agent-studio.exe', 0.3, 300 * MB),
          ],
        },
        {
          owner: { chat: art },
          studio: true,
          processes: 3,
          cpu: 8,
          memory: 3 * GB,
          gpu: 2.5,
          gpuMemory: 1.5 * GB,
          ended: 1.2,
          programs: [
            { ...program('UnrealEditor.exe', 6, 2.5 * GB, 1, 2.5), gpuMemory: 1.5 * GB },
            program('claude.exe', 0.8, 500 * MB, 2),
            { ...program('Ubuntu', 0.4, 100 * MB, 12), distribution: 'Ubuntu' },
          ],
        },
        {
          owner: 'user',
          studio: false,
          processes: 120,
          cpu: 12,
          memory: 18 * GB,
          gpu: 9,
          gpuMemory: 3 * GB,
          ended: 0,
          programs: Array.from({ length: 10 }, (_, i) =>
            program(`program-${i}.exe`, 10 - i, (i + 1) * GB, 1 + i),
          ),
        },
        {
          owner: 'system',
          studio: false,
          processes: 150,
          cpu: 3,
          memory: 2 * GB,
          gpu: 0,
          gpuMemory: 0,
          ended: 0,
          programs: [program('svchost.exe', 2, 1 * GB, 80), program('System', 1, 12 * MB)],
        },
        {
          owner: { session: 'codex' },
          studio: false,
          processes: 6,
          cpu: 0.2,
          memory: 25 * GB,
          gpu: 0,
          gpuMemory: 0,
          ended: 0,
          programs: [program('codex.exe', 0.2, 25 * GB, 6)],
        },
      ],
      adapters: [
        {
          name: 'NVIDIA GeForce RTX 5080',
          utilization: 12,
          studio: 3,
          engines: [
            { kind: '3D', utilization: 12 },
            { kind: 'VideoDecode', utilization: 1.5 },
            { kind: 'Copy', utilization: 0 },
          ],
          memoryUsed: 6 * GB,
          memoryTotal: 16 * GB,
          studioMemory: 1.8 * GB,
        },
      ],
    },
  };
}

/** Opens the app on a reading, its meters in `style` where one is given, else as they show unless told otherwise. */
async function open(
  page: Page,
  resources: ((art: string) => unknown) | null,
  style?: 'bars' | 'compact' | 'button' | 'off',
) {
  const workspace = initialWorkspace();
  const art = crypto.randomUUID();
  const at = '2026-12-16T10:00:00.000Z';
  workspace.conversations.push({
    id: art,
    title: 'Level art',
    archived: true,
    createdAt: at,
    updatedAt: at,
    settings: { provider: 'claude', model: '', reasoning: '', instructions: '' },
    messages: [],
  });
  await mockDesktop(page);
  await page.addInitScript(
    ({ w, r, style }) => {
      localStorage.setItem('test-workspace', JSON.stringify(w));
      if (!sessionStorage.getItem('resources-seeded')) {
        sessionStorage.setItem('resources-seeded', '1');
        localStorage.setItem('test-resources', JSON.stringify(r));
        if (style)
          localStorage.setItem(
            'agent-studio.appearance',
            JSON.stringify({ version: 1, resourceMeters: style }),
          );
      }
    },
    { w: workspace, r: resources ? resources(art) : null, style },
  );
  await page.goto('/');
  return art;
}

test('the sidebar shows the CPU, memory and GPU with Agent Studio’s part, and opens who uses what @webkit', async ({
  page,
}) => {
  await open(page, (art: string) => reading(art), 'bars');
  const tracker = page.locator('.resource-tracker');
  await expect(tracker).toBeVisible({ timeout: 15_000 });
  await expect(tracker).toHaveAccessibleName(
    'Resources: CPU 23% · Agent Studio 9.1%; Memory 26.0 GB of 64.0 GB · Agent Studio 4.2 GB; GPU 12% · Agent Studio 3.0%',
  );
  await expect(tracker.locator('.meter-head')).toHaveText(['CPU 23%', 'RAM 41%', 'GPU 12%']);
  // Agent Studio's part of each bar, and the whole.
  const cpu = tracker.locator('[data-kind="cpu"]');
  await expect(cpu.locator('.studio')).toHaveAttribute('style', /scaleX\(0\.091\)/);
  await expect(cpu.locator('.rest')).toHaveAttribute('style', /scaleX\(0\.234\)/);

  await tracker.click();
  const dialog = page.getByRole('dialog', { name: 'Resources' });
  await expect(dialog).toBeVisible();
  // Each resource with its last minutes, Agent Studio's part and everything else's.
  const tiles = dialog.locator('.tile');
  await expect(tiles.locator('.tile-head')).toHaveText([
    'CPU 23%',
    'Memory 26.0 GB of 64.0 GB',
    'GPU 12%',
  ]);
  await expect(tiles.first().locator('.parts')).toHaveText(
    /Agent Studio\s*9\.1%\s*Everything else\s*14%/,
  );
  await expect(tiles.first().getByRole('img')).toHaveAccessibleName(
    'CPU, last 10 minutes: at most 30%',
  );
  await expect(tiles.first().locator('.area.studio')).toHaveAttribute('d', /^M/);

  // Who uses what: Agent Studio's chats and the app, then everything else, by CPU.
  const names = dialog.locator('.owner-row .owner-name');
  await expect(names).toHaveText([
    'Level art',
    'App',
    'Your programs',
    'System',
    'Codex outside Agent Studio',
  ]);
  await expect(dialog.locator('.group-row')).toHaveText(['Agent Studio', 'Everything else']);
  const chat = dialog.locator('.owner-row').filter({ hasText: 'Level art' });
  await expect(chat.locator('td')).toHaveText(['8.0%', '3.0 GB', '2.5%', '1.5 GB']);
  // A chat's programs, those in WSL marked, and what processes that ended used.
  await chat.getByRole('button', { name: 'Programs of Level art' }).click();
  await expect(dialog.locator('.program-row th')).toHaveText([
    'UnrealEditor.exe',
    'claude.exe ×2',
    'Ubuntu WSL ×12',
    'Ended processes',
  ]);
  await expect(dialog.locator('.program-row.ended td').first()).toHaveText('1.2%');
  await chat.getByRole('button', { name: 'Programs of Level art' }).click();
  await expect(dialog.locator('.program-row')).toHaveCount(0);

  // By another column.
  await dialog.getByRole('button', { name: 'Memory', exact: true }).click();
  await expect(dialog.locator('th[aria-sort="descending"]')).toHaveText('Memory');
  await expect(names).toHaveText([
    'Level art',
    'App',
    'Codex outside Agent Studio',
    'Your programs',
    'System',
  ]);
  // A long list of programs shows its first ones, and all on asking.
  const yours = dialog.locator('.owner-row').filter({ hasText: 'Your programs' });
  await yours.getByRole('button', { name: 'Programs of Your programs' }).click();
  await expect(dialog.locator('.program-row .program-name')).toHaveCount(8);
  await expect(dialog.locator('.program-row .program-name').first()).toHaveText('program-9.exe');
  await dialog.getByRole('button', { name: 'Show all 10' }).click();
  await expect(dialog.locator('.program-row .program-name')).toHaveCount(10);

  // The GPUs, with their engines at work and their memory.
  const gpu = dialog.locator('.gpu');
  await expect(gpu.locator('.gpu-head')).toHaveText('NVIDIA GeForce RTX 5080 12%');
  await expect(gpu.locator('.facts')).toHaveText(
    /Agent Studio\s*3\.0%\s*Memory\s*6\.0 GB of 16\.0 GB\s*Agent Studio's memory\s*1\.8 GB\s*3D\s*12%\s*Video decode\s*1\.5%/,
  );
  await expect(gpu.locator('.facts')).not.toContainText('Copy');

  // A chat opens from there.
  await chat.hover();
  await chat.getByRole('button', { name: 'Open Level art' }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.locator('.topbar .page-title')).toHaveText('Level art');
  // Its backdrop closes it as Escape does, and it opens again.
  await tracker.click();
  await expect(dialog).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(dialog).toHaveCount(0);
  await tracker.click();
  await expect(dialog).toBeVisible();
  await page.mouse.click(5, 5);
  await expect(dialog).toHaveCount(0);
  await tracker.click();
  await expect(dialog).toBeVisible();
});

test('the tracker asks only while the window shows, details only while they are open, and shows nothing it cannot read', async ({
  page,
}) => {
  await open(page, null, 'bars');
  const asks = () => page.evaluate(() => ((window as any).resourceAsks ?? []) as unknown[]);
  // Asked, but nothing was read: no meters.
  await expect.poll(async () => (await asks()).length, { timeout: 15_000 }).toBeGreaterThan(0);
  await expect(page.locator('.resource-tracker')).toHaveCount(0);
  // The first ask after a reading asks for the kept totals.
  expect((await asks())[0]).toEqual({ history: true, details: false });

  // A computer whose GPU cannot be read shows its CPU and memory.
  await page.evaluate((r) => {
    const { gpu, ...rest } = r;
    void gpu;
    localStorage.setItem('test-resources', JSON.stringify(rest));
  }, reading('none'));
  const tracker = page.locator('.resource-tracker');
  await expect(tracker.locator('.meter-name')).toHaveText(['CPU', 'RAM'], { timeout: 10_000 });

  // Hidden, it asks nothing.
  await page.evaluate(() => {
    Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => 'hidden' });
    document.dispatchEvent(new Event('visibilitychange'));
  });
  const hidden = (await asks()).length;
  await page.waitForTimeout(4_500);
  expect((await asks()).length).toBe(hidden);
  // Shown again, it asks at once.
  await page.evaluate(() => {
    Object.defineProperty(document, 'visibilityState', {
      configurable: true,
      get: () => 'visible',
    });
    document.dispatchEvent(new Event('visibilitychange'));
  });
  await expect.poll(async () => (await asks()).length).toBeGreaterThan(hidden);
  expect((await asks()).at(-1)).toEqual({ history: false, details: false });

  // Who uses what only while the details are open.
  await tracker.click();
  await expect(page.getByRole('dialog', { name: 'Resources' })).toBeVisible();
  await expect.poll(async () => (await asks()).at(-1)).toEqual({ history: false, details: true });
  await expect(page.getByRole('dialog', { name: 'Resources' }).locator('.owner-row')).toHaveCount(
    5,
  );
});

test('they show among the footer’s buttons unless Settings → Appearance gives them a row of their own, a button alone or nothing @webkit', async ({
  page,
}) => {
  await open(page, (art: string) => reading(art));
  const bars = page.locator('.resource-tracker');
  const compact = page.locator('.resource-compact');
  const saved = () =>
    page.evaluate(() => JSON.parse(localStorage.getItem('agent-studio.appearance') ?? '{}'));
  const settings = page.getByRole('button', { name: 'Settings', exact: true });
  const style = page.getByRole('radiogroup', { name: 'Resources', exact: true });
  const choose = async (name: string) => {
    if (!(await style.isVisible())) await settings.click();
    await style.getByRole('radio', { name, exact: true }).click();
    await expect(style.getByRole('radio', { name, exact: true })).toBeChecked();
  };
  const top = async (selector: string) => (await page.locator(selector).boundingBox())!.y;
  const dialog = page.getByRole('dialog', { name: 'Resources' });

  // At first three level meters, on the row of the footer's buttons (requested 2026-12-16: "Show
  // the compacted version by default").
  await expect(compact).toBeVisible({ timeout: 15_000 });
  await expect(bars).toHaveCount(0);
  await expect(compact).toHaveAccessibleName(/^Resources: CPU 23% · Agent Studio 9\.1%; Memory/);
  await expect(compact.locator('.meter-track')).toHaveCount(3);
  await expect(compact.locator('.meter-head')).toHaveCount(0);
  expect(Math.abs((await top('.resource-compact')) - (await top('.settings-button')))).toBeLessThan(
    1,
  );
  // Level meters, filling upwards.
  await expect(compact.locator('[data-kind="cpu"] .studio')).toHaveAttribute(
    'style',
    /scaleY\(0\.091\)/,
  );
  await compact.click();
  await expect(dialog).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(dialog).toHaveCount(0);
  expect(await saved()).not.toHaveProperty('resourceMeters');

  // A row of their own, with their names and values.
  await choose('Full');
  await expect(bars).toBeVisible();
  await expect(bars.locator('.meter-head')).toHaveText(['CPU 23%', 'RAM 41%', 'GPU 12%']);
  await expect(compact).toHaveCount(0);

  // A button alone, which still tells the numbers on hover.
  await choose('Button');
  const button = page.locator('.resource-button');
  await expect(button).toHaveAccessibleName('Resources');
  await expect(button).toHaveAttribute('title', /^CPU 23% · Agent Studio 9\.1%\nMemory/);
  await expect(bars).toHaveCount(0);
  expect(Math.abs((await top('.resource-button')) - (await top('.settings-button')))).toBeLessThan(
    1,
  );
  await button.click();
  await expect(dialog).toBeVisible();
  await page.keyboard.press('Escape');

  // Off: nothing shows and nothing is read.
  await choose('Off');
  await expect(page.locator('.resource-tracker, .resource-compact, .resource-button')).toHaveCount(
    0,
  );
  const asked = await page.evaluate(() => (window as any).resourceAsks.length);
  await page.waitForTimeout(4_500);
  expect(await page.evaluate(() => (window as any).resourceAsks.length)).toBe(asked);
  // Kept on this device, and read again after a reload.
  await expect.poll(saved).toMatchObject({ resourceMeters: 'off' });
  await page.reload();
  await settings.click();
  await expect(style.getByRole('radio', { name: 'Off', exact: true })).toBeChecked();
  await expect(page.locator('.resource-tracker, .resource-compact, .resource-button')).toHaveCount(
    0,
  );
  // Back as they show unless told otherwise, which leaves nothing saved.
  await choose('Compact');
  await expect(compact).toBeVisible();
  // Saved a moment after the choice.
  await expect.poll(saved).not.toHaveProperty('resourceMeters');
});
