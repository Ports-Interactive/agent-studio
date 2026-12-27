import { test, expect, type Page } from '@playwright/test';
import { mockDesktop } from './desktop-helper';

// A 2×1 PNG: one red and one blue pixel.
const png =
  'iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAAD0lEQVR4nGP4z8DAwPAfAAcAAf9+CLHQAAAAAElFTkSuQmCC';

type Tool = Record<string, unknown> & { id: string };
const tool = (fields: Tool) => ({
  category: 'tool',
  revision: 1,
  status: 'running',
  facts: [],
  sources: [],
  agents: [],
  ...fields,
});
const calls: Tool[] = [
  {
    id: 'claude:git-status',
    name: 'Run command',
    operation: 'command',
    commandRun: true,
    command: 'git status --short',
    shell: 'bash',
    detail: 'Show working tree status',
  },
  {
    id: 'claude:git-diff',
    name: 'Run command',
    operation: 'command',
    commandRun: true,
    command: 'git diff --stat',
    shell: 'bash',
  },
  {
    id: 'claude:tests',
    name: 'Run command',
    operation: 'command',
    commandRun: true,
    command: 'npm test -- --run',
    shell: 'powershell',
  },
  { id: 'claude:read', name: 'Read', operation: 'read', path: 'C:\\Projects\\studio\\src\\app.ts' },
  { id: 'claude:shot', name: 'View image', operation: 'viewImage', path: 'C:\\tmp\\shot.png' },
  {
    id: 'claude:docs',
    name: 'mcp__docs__search',
    input: '{\n  "query": "layout"\n}',
  },
  {
    id: 'claude:quiet',
    name: 'Run command',
    operation: 'command',
    commandRun: true,
    command: 'true',
  },
  {
    id: 'claude:build',
    name: 'Run command',
    operation: 'command',
    commandRun: true,
    command: 'npm run build',
  },
  {
    id: 'claude:heredoc',
    name: 'Run command',
    operation: 'command',
    commandRun: true,
    command: "cat <<'EOF' > notes.md",
    commandTruncated: true,
  },
];
const buildLog = Array.from({ length: 3000 }, (_, i) => `module ${i} built\n`).join('');
const outputs = {
  'claude:git-status': { stdout: ' M src/app.ts\n?? notes.md\n', exitCode: 0 },
  'claude:git-diff': { stdout: ' src/app.ts | 2 +-\n', exitCode: 0 },
  'claude:tests': {
    stdout: 'RUN v4\n<script>window.outputExecuted = true</script>\n',
    stderr: 'FAIL src/a.test.ts\n',
    exitCode: 1,
  },
  'claude:read': { stdout: 'const a = 1;\nexport default a;\n', startLine: 10 },
  'claude:shot': {
    images: [{ mediaType: 'image/png', data: png, bytes: 72, width: 2, height: 1 }],
  },
  'claude:docs': { stdout: 'Layout guide\n' },
  // A host before 2026-10-10 previews a long stream by its ends and returns it whole on request.
  'claude:build': {
    stdout: buildLog,
    previewStdout: 'module 0 built\n[… 51 KB not shown …]\nmodule 2999 built\n',
    exitCode: 0,
  },
  // A command the saved record shortened comes whole from the host.
  'claude:heredoc': { command: "cat <<'EOF' > notes.md\nThe complete note body\nEOF" },
};
const summaries: Record<string, object> = {
  'claude:git-status': { lines: 2, bytes: 26, exitCode: 0 },
  'claude:git-diff': { lines: 1, bytes: 19, exitCode: 0 },
  'claude:tests': { lines: 3, bytes: 64, stderr: true, exitCode: 1 },
  'claude:read': { lines: 2, bytes: 31 },
  'claude:shot': { lines: 0, bytes: 0, images: 1 },
  'claude:docs': { lines: 1, bytes: 13 },
  'claude:quiet': { lines: 0, bytes: 0, exitCode: 0 },
  'claude:build': { lines: 3000, bytes: buildLog.length, exitCode: 0 },
  'claude:heredoc': { lines: 0, bytes: 0, exitCode: 0 },
};

async function startReply(page: Page) {
  await mockDesktop(page, 'capabilities');
  await page.goto('/');
  await page.getByLabel('Message', { exact: true }).fill('Check the project');
  await page.getByRole('button', { name: 'Send message', exact: true }).click();
  await page.waitForFunction(() => typeof (window as any).emitCapability === 'function');
  await page.evaluate((outputs) => ((window as any).toolOutputs = outputs), outputs);
}
const emit = (page: Page, event: unknown) =>
  page.evaluate((event) => (window as any).emitCapability(event), event);
async function emitCalls(page: Page) {
  for (const [index, call] of calls.entries()) {
    await emit(page, { kind: 'tool', tool: tool(call) });
    if (index === 1)
      await emit(page, {
        kind: 'progress',
        id: 'between',
        revision: 1,
        text: 'Now the tests.',
      });
  }
  for (const call of calls)
    await emit(page, {
      kind: 'tool',
      tool: tool({ ...call, revision: 2, status: 'complete', output: summaries[call.id] }),
    });
  // Moving on folds the latest call into its group with the others.
  await emit(page, { kind: 'progress', id: 'after', revision: 1, text: 'Reading the results.' });
}
const card = (page: Page, text: string) =>
  page.locator('.tool-card').filter({ has: page.locator('summary', { hasText: text }) });
// A running reply's call that has not folded into its group yet.
const row = (page: Page, text: string) =>
  page.locator('.live-row').filter({ has: page.locator('summary', { hasText: text }) });
const outputCalls = (page: Page) =>
  page.evaluate(() => ((window as any).toolOutputCalls ?? []).map((c: any) => c.toolId));

for (const mobile of [false, true]) {
  test(`tool calls show commands, icons and their outputs ${mobile ? 'mobile' : 'desktop'}`, async ({
    page,
  }) => {
    if (mobile) await page.setViewportSize({ width: 390, height: 844 });
    await startReply(page);
    await emitCalls(page);
    const groups = page.locator('.activity-group');
    await expect(groups).toHaveCount(2);
    // What asks Git shares its icon; commands of mixed kinds fall back to theirs.
    await expect(groups.nth(0).locator(':scope > summary [data-icon]')).toHaveAttribute(
      'data-icon',
      'git',
    );
    await expect(groups.nth(0).locator(':scope > summary')).toContainText('Ran 2 Git checks');
    await expect(groups.nth(1).locator(':scope > summary [data-icon]')).toHaveAttribute(
      'data-icon',
      'terminal',
    );
    await expect(groups.nth(1).locator(':scope > summary')).toContainText('viewed 1 image');
    await groups.nth(0).locator(':scope > summary').click();
    const status = card(page, 'Show working tree status');
    await expect(status.locator('summary [data-icon]')).toHaveAttribute('data-icon', 'git');
    await expect(status.locator('.query-preview')).toHaveText('git status');
    await expect(card(page, 'Check Git').locator('.query-preview')).toHaveText('git diff');
    // Results are read only when a call is opened.
    expect(await outputCalls(page)).toEqual([]);
    await status.locator('summary').click();
    const result = status.getByTestId('tool-result');
    await expect(result.getByRole('region', { name: 'Command text', exact: true })).toHaveText(
      /\$\s*git status --short/,
    );
    await expect(result.getByRole('region', { name: 'Output text', exact: true })).toContainText(
      'M src/app.ts',
    );
    await expect(result.locator('.exit-code')).toHaveText('Exit code 0');
    expect(await outputCalls(page)).toEqual(['claude:git-status']);
    const runId = await page.evaluate(
      () =>
        JSON.parse(localStorage.getItem('test-workspace')!).conversations[0].messages.at(-1).runId,
    );
    expect(await page.evaluate(() => (window as any).toolOutputCalls[0].runId)).toBe(runId);

    await groups.nth(1).locator(':scope > summary').click();
    const tests = card(page, 'npm test -- --run');
    await expect(tests.locator('summary [data-icon]')).toHaveAttribute('data-icon', 'test');
    await tests.locator('summary').click();
    await expect(tests.locator('.result-title').first()).toHaveText('PowerShell');
    await expect(tests.locator('.prompt')).toHaveText('PS>');
    await expect(tests.getByRole('region', { name: 'Output text', exact: true })).toContainText(
      '<script>window.outputExecuted = true</script>',
    );
    await expect(
      tests.getByRole('region', { name: 'Error output text', exact: true }),
    ).toContainText('FAIL src/a.test.ts');
    await expect(tests.locator('.exit-code.failed')).toHaveText('Exit code 1');
    await expect(tests.locator('.stream-label.failed')).toHaveText('Standard error');
    expect(await page.evaluate(() => (window as any).outputExecuted)).toBeUndefined();

    const read = card(page, 'src/app.ts');
    await expect(read.locator('summary [data-icon]')).toHaveAttribute('data-icon', 'code');
    await read.locator('summary').click();
    await expect(read.locator('.result-title')).toHaveText('File content');
    await expect(read.locator('.gutter')).toHaveText('10\n11');
    await expect(read.locator('.hljs-keyword').first()).toHaveText('const');

    const shot = card(page, 'View image');
    await expect(shot.locator('summary [data-icon]')).toHaveAttribute('data-icon', 'image');
    await shot.locator('summary').click();
    const image = shot.locator('.result-image img');
    await expect(image).toBeVisible();
    expect(await image.evaluate((img: HTMLImageElement) => img.naturalWidth)).toBe(2);
    await shot.getByRole('button', { name: /Open image 1/ }).click();
    const preview = page.getByRole('dialog', { name: 'Image preview' });
    await expect(preview).toBeVisible();
    await expect(preview).toContainText('2 × 1');
    await preview.getByRole('button', { name: 'Close image preview' }).click();
    await expect(preview).toBeHidden();

    // A failed read explains itself and can be retried.
    await page.evaluate(() => ((window as any).failToolOutput = 'The computer is offline.'));
    const docs = card(page, 'search');
    await expect(docs.locator('summary [data-icon]')).toHaveAttribute('data-icon', 'plug');
    await docs.locator('summary').click();
    await expect(docs.getByRole('region', { name: 'Input text', exact: true })).toContainText(
      '"layout"',
    );
    await expect(docs.getByRole('alert')).toContainText('The computer is offline.');
    await page.evaluate(() => delete (window as any).failToolOutput);
    await docs.getByRole('button', { name: 'Retry' }).click();
    await expect(docs.getByRole('region', { name: 'Output text', exact: true })).toContainText(
      'Layout guide',
    );

    // An empty result needs no request.
    const quiet = card(page, 'true');
    await quiet.locator('summary').click();
    await expect(quiet.locator('.result-meta')).toHaveText('No output');
    expect(await outputCalls(page)).not.toContain('claude:quiet');

    // A long result from such a host shows its ends until the whole of it is asked for.
    const build = card(page, 'npm run build');
    await expect(build.locator('.tool-label.code')).toHaveText('npm run build');
    await build.locator('summary').click();
    const log = build.getByRole('region', { name: 'Output text', exact: true });
    await expect(log).toContainText('module 2999 built');
    await expect(log).not.toContainText('module 1500 built');
    await build.getByRole('button', { name: 'Show full output' }).click();
    await expect(log).toContainText('module 1500 built');
    await expect(build.getByRole('button', { name: 'Show full output' })).toHaveCount(0);
    expect(
      await page.evaluate(() =>
        (window as any).toolOutputCalls
          .filter((call: any) => call.toolId === 'claude:build')
          .map((call: any) => !!call.full),
      ),
    ).toEqual([false, true]);

    // A command the saved record shortened is shown whole.
    const heredoc = card(page, "cat <<'EOF' > notes.md");
    await heredoc.locator('summary').click();
    await expect(heredoc.getByRole('region', { name: 'Command text', exact: true })).toContainText(
      'The complete note body',
    );
    await expect(heredoc.locator('.result-meta', { hasText: 'Shortened' })).toHaveCount(0);

    expect(
      await page.locator('.tool-activity').evaluate((el) => el.scrollWidth <= el.clientWidth),
    ).toBe(true);
    await page.screenshot({
      path: `artifacts/tool-output/live-${mobile ? 'mobile' : 'desktop'}.png`,
      fullPage: true,
    });

    await emit(page, { kind: 'text', text: 'Checked.' });
    await page.evaluate(() => (window as any).finishCapabilities('complete'));
    // Commands and sizes are saved with the reply; outputs stay on the computer that ran it.
    await expect
      .poll(() =>
        page.evaluate(
          () =>
            JSON.parse(localStorage.getItem('test-workspace')!).conversations[0].messages.at(-1)
              .status,
        ),
      )
      .toBe('complete');
    const saved = await page.evaluate(() => localStorage.getItem('test-workspace')!);
    expect(saved).toContain('git status --short');
    expect(saved).not.toContain('M src/app.ts');
    expect(saved).not.toContain('FAIL src/a.test.ts');

    await page.reload();
    await page.evaluate((outputs) => ((window as any).toolOutputs = outputs), outputs);
    if (mobile) await page.getByRole('button', { name: 'Open conversations', exact: true }).click();
    await page.getByRole('tab', { name: /^History/ }).click();
    await page.locator('.conversation-item').first().click();
    await page.getByLabel('Work history', { exact: true }).click();
    await page.locator('.activity-group').nth(0).locator(':scope > summary').click();
    const restored = card(page, 'Show working tree status');
    await restored.locator('summary').click();
    await expect(restored.getByRole('region', { name: 'Output text', exact: true })).toContainText(
      'M src/app.ts',
    );
    await page.screenshot({
      path: `artifacts/tool-output/history-${mobile ? 'mobile' : 'desktop'}.png`,
    });
  });
}

test('a result is loaded once, waits while the host reads it, and missing results explain why', async ({
  page,
}) => {
  await startReply(page);
  const slow = { ...calls[0], status: 'running', elapsedMs: 12_000 };
  await emit(page, { kind: 'tool', tool: tool(slow) });
  const status = row(page, 'git status');
  await expect(status.locator('.live-line')).toHaveText(/^\s*Checking\s*git status\s*$/);
  await status.locator('summary').click();
  // While the command runs there is nothing to read yet, where nobody said after a while what it prints.
  await expect(status.getByTestId('tool-result')).toContainText(
    'The output appears when the command finishes.',
  );
  await page.evaluate(() => ((window as any).holdToolOutput = true));
  await emit(page, {
    kind: 'tool',
    tool: tool({ ...calls[0], revision: 2, status: 'complete', output: summaries[calls[0].id] }),
  });
  await expect(status.getByRole('status')).toHaveText('Loading output…');
  await page.evaluate(() => {
    (window as any).holdToolOutput = false;
    (window as any).releaseToolOutput();
  });
  await expect(status.getByRole('region', { name: 'Output text', exact: true })).toContainText(
    'M src/app.ts',
  );
  // Collapsing and reopening, or a later revision, uses the loaded result.
  await status.locator('summary').click();
  await status.locator('summary').click();
  await emit(page, {
    kind: 'tool',
    tool: tool({ ...calls[0], revision: 3, status: 'complete', output: summaries[calls[0].id] }),
  });
  await expect(status.getByRole('region', { name: 'Output text', exact: true })).toContainText(
    'M src/app.ts',
  );
  expect(await outputCalls(page)).toEqual(['claude:git-status']);
  await emit(page, {
    kind: 'tool',
    tool: tool({
      ...calls[1],
      status: 'complete',
      output: { lines: 1, bytes: 10 },
      id: 'claude:pruned',
    }),
  });
  // The opened call stays in its row; the new one has a row of its own.
  await expect(page.locator('.live-row')).toHaveCount(2);
  const pruned = row(page, 'git diff');
  await pruned.locator('summary').click();
  await expect(pruned.getByRole('alert')).toContainText('was not kept on the computer that ran it');
});

/** Reported on 2026-12-26: "many chats are actually read but show as command". */
test('a command that only reads is a read that says which lines, and shows them as a file does', async ({
  page,
}) => {
  await startReply(page);
  const ran = (id: string, command: string, more = {}) => ({
    ...{ id, name: 'Bash', operation: 'command', commandRun: true, shell: 'bash', command },
    ...more,
  });
  await page.evaluate(
    (text) => ((window as any).toolOutputs = { 'claude:lines': { stdout: text, exitCode: 0 } }),
    'const a = 1;\nexport default a;\n',
  );
  const lines = ran('claude:lines', "cd /fixture && sed -n '95,96p' src/lib/chart/scale.ts", {
    detail: 'See how the heights are scaled',
  });
  await emit(page, { kind: 'tool', tool: tool({ ...lines, status: 'running' }) });
  const live = row(page, 'scale.ts');
  await expect(live.locator('.live-line')).toHaveText(
    /^\s*Reading\s*…\/chart\/scale\.ts 95–96\s*$/,
  );
  const ended = { revision: 2, status: 'complete', output: { lines: 2, bytes: 31, exitCode: 0 } };
  await emit(page, { kind: 'tool', tool: tool({ ...lines, ...ended }) });
  for (const [id, command] of [
    ['more', 'cd /fixture && cat src/lib/chart/scale.ts src/lib/tides.ts'],
    ['find', 'grep -rn "round(" src/lib | head'],
    ['build', 'cd /fixture/app && npm run build'],
  ])
    await emit(page, { kind: 'tool', tool: tool({ ...ran(`claude:${id}`, command), ...ended }) });
  await emit(page, { kind: 'progress', id: 'after', revision: 1, text: 'It rounds twice.' });
  // The file it read twice counts once.
  const group = page.locator('.activity-group > summary');
  await expect(group).toContainText('Read 2 files, ran 1 file search, and ran 1 command');
  await group.click();
  const read = card(page, 'See how the heights are scaled');
  await expect(read.locator('.query-preview')).toHaveText('…/chart/scale.ts 95–96');
  await expect(card(page, 'Search').locator('.query-preview')).toHaveText('"round(" in src/lib');
  await expect(card(page, 'npm run build').locator('.tool-label.code')).toHaveText('npm run build');
  await read.locator('summary').click();
  await expect(read.getByRole('region', { name: 'Command text', exact: true })).toContainText(
    'cd /fixture && sed',
  );
  await expect(read.locator('.result-title').last()).toHaveText('File content');
  await expect(read.locator('.gutter')).toHaveText('95\n96');
  await expect(read.locator('.code-view .hljs-keyword').first()).toHaveText('const');
  await page.screenshot({ path: 'artifacts/tool-output/reads.png' });
});

test('a running command shows what it prints as it does, at its end, and its result in its place', async ({
  page,
}) => {
  await startReply(page);
  const prints = (text: string, over = false) =>
    page.evaluate(
      ([text, over]) => ((window as any).liveOutputs = { 'claude:build': { text, over } }),
      [text, over] as const,
    );
  const asks = () => page.evaluate(() => ((window as any).liveOutputCalls ?? []).length);
  const build = calls.find((call) => call.id === 'claude:build')!;
  const goesOn = (revision: number, elapsedMs: number) =>
    emit(page, {
      kind: 'tool',
      tool: tool({ ...build, status: 'running', revision, elapsedMs }),
    });
  await goesOn(1, 2000);
  const running = row(page, 'npm run build');
  await expect(running).toBeVisible();
  expect(await asks()).toBe(0);
  // Nobody knows yet where it prints, as in its first seconds, nor after a while. Then it is known, and
  // that it has printed nothing.
  await running.locator('summary').click();
  await expect.poll(asks).toBeGreaterThan(0);
  const late = running.getByText('The output appears when the command finishes.');
  await expect(late).toHaveCount(0);
  await goesOn(2, 12_000);
  await expect(late).toBeVisible();
  await prints('');
  await expect(running.getByTestId('tool-result')).toContainText('Nothing printed yet.');
  await prints('module 0 built\nmodule 1 bu');
  const output = running.getByRole('region', { name: 'Output text', exact: true });
  await expect(output).toHaveText(/module 0 built\s*module 1 bu/);
  // A long one stays at its end as more comes, until its reader scrolls up.
  const log = buildLog.slice(0, 40_000);
  await prints(log);
  const lines = log.split('\n');
  await expect(output).toContainText(lines.at(-2)!);
  const fromEnd = () => output.evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight);
  await expect.poll(fromEnd).toBeLessThan(2);
  const more = buildLog.slice(0, 42_000);
  await prints(more);
  await expect(output).toContainText(more.split('\n').at(-2)!);
  await expect.poll(fromEnd).toBeLessThan(2);
  await output.evaluate((el) => (el.scrollTop = 100));
  await prints(buildLog.slice(0, 44_000));
  await expect(output).toContainText(buildLog.slice(0, 44_000).split('\n').at(-2)!);
  expect(await output.evaluate((el) => el.scrollTop)).toBe(100);
  // Closed, nothing more is read of it.
  await running.locator('summary').click();
  await prints(buildLog.slice(0, 46_000));
  await page.waitForTimeout(300);
  const before = await asks();
  await prints(buildLog.slice(0, 48_000));
  await page.waitForTimeout(300);
  expect(await asks()).toBe(before);
  await running.locator('summary').click();
  await output.evaluate((el) => (el.scrollTop = el.scrollHeight));
  await expect(output).toContainText(buildLog.slice(0, 48_000).split('\n').at(-2)!);
  // Its lines stay until the result was read, which shows from its end on.
  await page.evaluate(() => ((window as any).holdToolOutput = true));
  await emit(page, {
    kind: 'tool',
    tool: tool({ ...build, revision: 3, status: 'complete', output: summaries[build.id] }),
  });
  await expect(running.getByText('Loading output…')).toHaveCount(0);
  await expect(output).toContainText('module 0 built');
  await page.evaluate(() => {
    (window as any).holdToolOutput = false;
    (window as any).releaseToolOutput();
  });
  await expect(running.getByText('Exit code 0')).toBeVisible();
  await expect.poll(fromEnd).toBeLessThan(2);
});
