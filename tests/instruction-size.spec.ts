import { expect, test, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';

// Large instruction files badge Model context until dismissed, and a file an agent cuts keeps a
// red badge until it fits (src/lib/instruction-size.ts).
type Fixture = {
  files: Record<string, unknown>[];
  instructionLimit?: number;
};
async function mockInstructions(page: Page, fixture: Fixture) {
  await mockDesktop(page);
  await page.addInitScript((fixture: Fixture) => {
    const native = (window as any).__TAURI_INTERNALS__,
      original = native.invoke;
    const files = (folder: string) =>
      fixture.files.map((file) => ({ ...file, path: `${folder}\\${file.name}` }));
    native.invoke = async (command: string, args: any) => {
      const folder = args?.location?.path ?? 'C:\\Runtime';
      if (command === 'read_instruction_files') {
        (window as any).instructionReads = ((window as any).instructionReads ?? 0) + 1;
        return {
          provider: args.provider,
          model: args.model,
          checkedAt: Date.now(),
          execution: 'Windows',
          folder,
          profile: 'C:\\Profiles\\fixture',
          entries: files(folder),
          notes: [],
          truncated: false,
          ...(fixture.instructionLimit === undefined
            ? {}
            : { instructionLimit: fixture.instructionLimit }),
        };
      }
      const result = await original(command, args);
      if (command === 'read_context') {
        result.entries = [
          ...result.entries.filter((e: any) => e.kind !== 'instructions'),
          ...files(folder),
        ];
        if (fixture.instructionLimit !== undefined)
          result.instructionLimit = fixture.instructionLimit;
      }
      return result;
    };
  }, fixture);
}
const instruction = (name: string, bytes: number, extra: Record<string, unknown> = {}) => ({
  name,
  kind: 'instructions',
  scope: 'Project',
  status: 'reported',
  detail: '',
  bytes,
  chars: bytes,
  ...extra,
});

for (const mobile of [false, true]) {
  test(`a large instruction file badges Model context until dismissed ${mobile ? 'mobile' : 'desktop'}`, async ({
    page,
  }) => {
    if (mobile) await page.setViewportSize({ width: 390, height: 844 });
    await mockInstructions(page, {
      files: [
        instruction('CLAUDE.md', 400_978, { chars: 400_875 }),
        instruction('CLAUDE.local.md', 900, { status: 'discovered' }),
      ],
    });
    await page.goto('/');
    const composer = page.getByRole('textbox', { name: 'Message', exact: true });
    await composer.fill('Keep this draft');
    const context = page.getByRole('button', { name: 'Model context', exact: true });
    const actions = page.getByRole('button', { name: 'Conversation actions', exact: true });
    // The files are measured once the new chat's computer is known, as Model context opens.
    if (!mobile) await expect(context).toBeEnabled({ timeout: 15_000 });
    if (mobile) {
      await expect(actions.locator('.actions-badge')).toBeVisible({ timeout: 15_000 });
      await expect(actions.locator('.actions-badge.cut')).toHaveCount(0);
      await actions.click();
    }
    await expect(context.locator('.context-badge')).toBeVisible();
    await expect(context.locator('.context-badge.cut')).toHaveCount(0);
    await expect(context).toHaveAttribute('title', 'Model context · Large instruction files');
    await expect(context).toHaveAccessibleDescription('Large instruction files');
    await context.click();
    const dialog = page.getByRole('dialog', { name: 'Model context' });
    const warning = dialog.getByRole('region', { name: 'Large instruction files' });
    await expect(warning.getByRole('listitem')).toHaveCount(1);
    await expect(warning.getByRole('listitem')).toContainText('CLAUDE.md');
    await expect(warning.getByRole('listitem')).toContainText(/392 KB · ≈100(\.\d)?K\s+tokens/);
    await expect(dialog.locator('.context-entry', { hasText: 'CLAUDE.local.md' })).toContainText(
      '900 B',
    );
    await page.screenshot({
      path: `artifacts/instruction-size/warning-${mobile ? 'mobile' : 'desktop'}.png`,
    });
    await warning.getByRole('button', { name: 'Dismiss', exact: true }).click();
    await expect(warning).toHaveCount(0);
    await page.keyboard.press('Escape');
    await expect(composer).toHaveValue('Keep this draft');
    await expect(context.locator('.context-badge')).toHaveCount(0);
    await expect(actions.locator('.actions-badge')).toHaveCount(0);
    // The dismissal stays on this device.
    await page.reload();
    await expect
      .poll(() => page.evaluate(() => (window as any).instructionReads ?? 0))
      .toBeGreaterThan(0);
    await expect(context.locator('.context-badge')).toHaveCount(0);
    expect(
      await page.evaluate(() => localStorage.getItem('agent-studio.instruction-warnings')),
    ).toContain('CLAUDE.md');
  });
}

for (const mobile of [false, true]) {
  test(`a file the agent cuts keeps a red badge that Dismiss does not hide ${mobile ? 'mobile' : 'desktop'}`, async ({
    page,
  }) => {
    if (mobile) await page.setViewportSize({ width: 390, height: 844 });
    // The new chat's agent is Codex, which reads 32 KB of the project's files here.
    await mockInstructions(page, {
      instructionLimit: 32_768,
      files: [
        instruction('AGENTS.md', 50_000, { scope: 'User' }),
        instruction('CLAUDE.md', 400_978, { chars: 400_875 }),
      ],
    });
    await page.goto('/');
    const context = page.getByRole('button', { name: 'Model context', exact: true });
    const actions = page.getByRole('button', { name: 'Conversation actions', exact: true });
    // The files are measured once the new chat's computer is known, as Model context opens.
    if (!mobile) await expect(context).toBeEnabled({ timeout: 15_000 });
    if (mobile) {
      await expect(actions.locator('.actions-badge.cut')).toBeVisible({ timeout: 15_000 });
      await actions.click();
    }
    await expect(context.locator('.context-badge.cut')).toBeVisible();
    await expect(context).toHaveAttribute('title', 'Model context · Instruction files cut');
    await expect(context).toHaveAccessibleDescription('Instruction files cut');
    await context.click();
    const dialog = page.getByRole('dialog', { name: 'Model context' });
    const warning = dialog.getByRole('region', { name: 'Instruction files cut' });
    const rows = warning.getByRole('listitem');
    await expect(rows).toHaveCount(2);
    await expect(rows.filter({ hasText: 'CLAUDE.md' })).toContainText(
      'Codex reads the first 32 KB',
    );
    await expect(rows.filter({ hasText: 'AGENTS.md' })).not.toContainText('reads the first');
    await expect(warning).toContainText('What is past a limit never reaches the model.');
    await page.screenshot({
      path: `artifacts/instruction-size/cut-${mobile ? 'mobile' : 'desktop'}.png`,
    });
    // Dismiss takes the large file away; the cut one stays, and so does the red badge.
    await warning.getByRole('button', { name: 'Dismiss', exact: true }).click();
    await expect(rows).toHaveCount(1);
    await expect(rows).toContainText('CLAUDE.md');
    await expect(warning.getByRole('button', { name: 'Dismiss', exact: true })).toHaveCount(0);
    await page.keyboard.press('Escape');
    if (mobile) await expect(actions.locator('.actions-badge.cut')).toBeVisible();
    else await expect(context.locator('.context-badge.cut')).toBeVisible();
    await page.reload();
    await expect
      .poll(() => page.evaluate(() => (window as any).instructionReads ?? 0))
      .toBeGreaterThan(0);
    if (mobile) await expect(actions.locator('.actions-badge.cut')).toBeVisible();
    else await expect(context.locator('.context-badge.cut')).toBeVisible();
    const dismissed = await page.evaluate(() =>
      localStorage.getItem('agent-studio.instruction-warnings'),
    );
    expect(dismissed).toContain('AGENTS.md');
    expect(dismissed).not.toContain('CLAUDE.md');
  });
}
