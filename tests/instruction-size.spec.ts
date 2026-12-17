import { expect, test } from '@playwright/test';
import { mockDesktop } from './desktop-helper';

// A large CLAUDE.md badges Model context until its warning is dismissed (src/lib/instruction-size.ts).
for (const mobile of [false, true]) {
  test(`a large instruction file badges Model context until dismissed ${mobile ? 'mobile' : 'desktop'}`, async ({
    page,
  }) => {
    if (mobile) await page.setViewportSize({ width: 390, height: 844 });
    await mockDesktop(page);
    await page.addInitScript(() => {
      const native = (window as any).__TAURI_INTERNALS__,
        original = native.invoke;
      const files = (folder: string) => [
        {
          name: 'CLAUDE.md',
          path: `${folder}\\CLAUDE.md`,
          kind: 'instructions',
          scope: 'Project',
          status: 'reported',
          detail: '',
          bytes: 400_978,
          chars: 400_875,
        },
        {
          name: 'CLAUDE.local.md',
          path: `${folder}\\CLAUDE.local.md`,
          kind: 'instructions',
          scope: 'Project',
          status: 'discovered',
          detail: '',
          bytes: 900,
          chars: 900,
        },
      ];
      native.invoke = async (command: string, args: any) => {
        if (command === 'read_instruction_files') {
          (window as any).instructionReads = ((window as any).instructionReads ?? 0) + 1;
          return {
            provider: args.provider,
            model: args.model,
            checkedAt: Date.now(),
            execution: 'Windows',
            folder: args.location?.path ?? 'C:\\Runtime',
            profile: 'C:\\Profiles\\fixture',
            entries: files(args.location?.path ?? 'C:\\Runtime'),
            notes: [],
            truncated: false,
          };
        }
        const result = await original(command, args);
        if (command === 'read_context')
          result.entries = [
            ...result.entries.filter((e: any) => e.kind !== 'instructions'),
            ...files(args.location?.path ?? 'C:\\Runtime'),
          ];
        return result;
      };
    });
    await page.goto('/');
    const composer = page.getByRole('textbox', { name: 'Message', exact: true });
    await composer.fill('Keep this draft');
    const context = page.getByRole('button', { name: 'Model context', exact: true });
    const actions = page.getByRole('button', { name: 'Conversation actions', exact: true });
    if (mobile) {
      await expect(actions.locator('.actions-badge')).toBeVisible();
      await actions.click();
    }
    await expect(context.locator('.context-badge')).toBeVisible();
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
