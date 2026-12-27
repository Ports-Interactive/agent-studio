import { describe, expect, it } from 'vitest';
import type { ToolActivity } from './activity';
import {
  commandKind,
  connectedTool,
  fileLanguage,
  fileTypeIcon,
  namedCommand,
  primaryCommand,
  toolVisual,
  type ToolIconKey,
} from './tool-presentation';

const tool = (fields: Partial<ToolActivity>): ToolActivity => ({
  id: 'claude:t',
  revision: 1,
  category: 'tool',
  name: 'Run command',
  status: 'complete',
  sources: [],
  agents: [],
  ...fields,
});

describe('tool presentation', () => {
  it('names a command by its first line after lines a CLI hook added', () => {
    expect(primaryCommand('git status')).toEqual({ line: 'git status', more: false });
    expect(
      primaryCommand(
        'node "C:/Users/me/.codex/hooks/claude-context/context-hook.cjs" --record-cwd 3f\nGet-Content notes.txt',
      ),
    ).toEqual({ line: 'Get-Content notes.txt', more: false });
    expect(primaryCommand("\ncat <<'EOF' > a.txt\nhello\nEOF")).toEqual({
      line: "cat <<'EOF' > a.txt",
      more: true,
    });
    expect(primaryCommand('   ')).toEqual({ line: '', more: false });
  });

  it('names a command by what it does past the folder it goes into', () => {
    const cases: [string, string, boolean?][] = [
      ['cd /e/work/one && npm test', 'npm test'],
      ['cd "/c/My work; all" && A=1 npm test | tail -5', 'A=1 npm test | tail -5'],
      ['set -euo pipefail; export A=1; cargo build', 'cargo build'],
      ['cd /e/work/one\ncargo build\ncargo test', 'cargo build', true],
      ['cd /e/work/one && \\\n  cargo build', 'cargo build'],
      ['$env:A = "1"; Set-Location C:\\work; npx vitest', 'npx vitest'],
      // Going there is all this does, and what this one goes on with is told by its first part.
      ['cd /e/work/one', 'cd /e/work/one'],
      ['cd /e/work/one || exit 1', 'cd /e/work/one || exit 1'],
      ['A=1 B=2', 'A=1 B=2'],
      ['echo one && cd two && ls', 'echo one && cd two && ls'],
      ['', ''],
    ];
    for (const [command, line, more = false] of cases)
      expect(namedCommand(command), command).toEqual({ line, more });
    expect(commandKind('cd /e/work/one\ncargo test')).toBe('test');
  });

  it('shows a command that only looks by what it looked at', () => {
    const folder = 'E:\\work\\one';
    const command = "cd /e/work/one && sed -n '95,330p' native/src/chat/story/items.rs";
    const ran = { command, commandRun: true, operation: 'command', shell: 'bash' as const };
    const looked = {
      icon: 'code',
      detail: '…/story/items.rs 95–330',
      hint: 'native/src/chat/story/items.rs 95–330',
    };
    expect(toolVisual(tool(ran), { folder })).toEqual({ ...looked, title: 'Read' });
    expect(toolVisual(tool({ ...ran, detail: 'Read how rows are made' }), { folder })).toEqual({
      ...looked,
      title: 'Read how rows are made',
    });
    // Codex names one file of several that it read, and calls a build a read for what it prints last.
    const named = { ...ran, name: 'Read file', operation: 'read', path: 'E:\\work\\one\\a.md' };
    expect(toolVisual(tool({ ...named, command: 'cat a.md b.md' }), { folder })).toEqual({
      icon: 'file',
      title: 'Read',
      detail: 'a.md, b.md',
      hint: 'a.md\nb.md',
    });
    expect(
      toolVisual(tool({ ...named, command: 'npm run build; cat a.md' }), { folder }),
    ).toMatchObject({ icon: 'build', title: 'npm run build; cat a.md', code: true });
    const of = (command: string) => {
      const { icon, title, detail } = toolVisual(tool({ command, commandRun: true }), { folder });
      return [icon, title, detail];
    };
    expect(of('rg -n foo src')).toEqual(['grep', 'Search', '"foo" in src']);
    expect(of('ls native/src/chat/story')).toEqual(['list', 'List', '…/chat/story']);
    expect(of('git status --short')).toEqual(['git', 'Check Git', 'git status']);
    // Nothing of what this one read is named, so it shows itself.
    expect(of('cat $FILE')).toEqual(['read', 'cat $FILE', undefined]);
    // What one waits for in the background is its work.
    const watch = { ...ran, command: 'tail -f out.log', background: true };
    expect(toolVisual(tool(watch), { folder })).toMatchObject({ title: 'tail -f out.log' });
  });

  it('classifies commands by the program they run, past setup and wrappers', () => {
    const cases: [string, ReturnType<typeof commandKind>][] = [
      ['git status --short', 'git'],
      ['cd /repo && git log --oneline -5', 'git'],
      ['& "C:\\Program Files\\Git\\bin\\git.exe" diff', 'git'],
      ['git grep applyRunEvent', 'search'],
      ['gh pr view 12', 'pullRequest'],
      ['npm test -- --run', 'test'],
      ['npm run test:unit', 'test'],
      ['FOO=1 npm run build', 'build'],
      ['npm run verify', 'build'],
      ['npm ci', 'package'],
      ['pnpm lint', 'lint'],
      ['yarn dev', 'server'],
      ['npx vitest run src/lib', 'test'],
      ['npx --yes prettier --check .', 'lint'],
      ['npx playwright test tests/a.spec.ts', 'test'],
      ['cargo test --manifest-path src-tauri/Cargo.toml', 'test'],
      ['cargo clippy -- -D warnings', 'lint'],
      ['cargo build', 'build'],
      ['python -m pytest -q', 'test'],
      ['pip install requests', 'package'],
      ['node scripts/probe.mjs', 'script'],
      ['docker compose up -d', 'container'],
      ['curl -s https://example.com', 'network'],
      ['ssh agent-studio-vps uptime', 'remote'],
      ['Get-ChildItem -Recurse src | Select-Object -First 5', 'list'],
      ['ls -la', 'list'],
      ['Get-Content -Raw README.md', 'read'],
      ['sed -n 1,80p src/app.ts', 'read'],
      ["sed -i 's/a/b/' src/app.ts", 'write'],
      ['rg -n "tool-card" tests', 'search'],
      ['Remove-Item -Recurse build', 'delete'],
      ['mkdir -p out', 'create'],
      ['Copy-Item a b', 'move'],
      ['Get-Process agent-studio', 'process'],
      ['Start-Sleep -Seconds 5', 'wait'],
      ['timeout 60 npm test', 'test'],
      ['sudo apt-get install jq', 'package'],
      ['claude -p "hello"', 'agentCli'],
      ['$env:NODE_ENV = "test"; npx vitest', 'test'],
      ['echo "---" && git status', 'git'],
      ['echo hello', 'terminal'],
      ['./configure', 'terminal'],
    ];
    for (const [command, kind] of cases) expect(commandKind(command), command).toBe(kind);
  });

  it('shows commands with their description, or the command itself as code', () => {
    expect(
      toolVisual(tool({ command: 'git fetch', shell: 'bash', detail: 'Fetch what is new' })),
    ).toMatchObject({ icon: 'git', title: 'Fetch what is new', detail: 'git fetch' });
    expect(
      toolVisual(tool({ command: 'npm test\nnpm run build', commandRun: true })),
    ).toMatchObject({
      icon: 'test',
      title: 'npm test …',
      code: true,
      hint: 'npm test\nnpm run build',
    });
    // Older calls recorded no command.
    expect(toolVisual(tool({ commandRun: true, detail: 'Run unit tests' }))).toEqual({
      icon: 'terminal',
      title: 'Run unit tests',
    });
  });

  it('gives files, searches, images, edits and connected tools their own icons', () => {
    const folder = 'C:\\Projects\\studio';
    expect(
      toolVisual(
        tool({ name: 'Read', operation: 'read', path: 'C:\\Projects\\studio\\src\\app.ts' }),
        {
          folder,
        },
      ),
    ).toMatchObject({
      icon: 'code',
      detail: 'src/app.ts',
      hint: 'C:\\Projects\\studio\\src\\app.ts',
    });
    expect(toolVisual(tool({ name: 'Read', operation: 'read', path: '/notes.txt' }))).toMatchObject(
      {
        icon: 'file',
      },
    );
    expect(
      toolVisual(tool({ name: 'View image', operation: 'viewImage', path: '/tmp/shot.png' })),
    ).toMatchObject({ icon: 'image', detail: '/tmp/shot.png' });
    expect(toolVisual(tool({ name: 'Edit', operation: 'edit', path: '/a.ts' }))).toMatchObject({
      icon: 'edit',
    });
    expect(
      toolVisual(tool({ name: 'Edit', operation: 'edit', path: '/a.ts' }), { newFile: true }),
    ).toMatchObject({ icon: 'newFile' });
    expect(
      toolVisual(
        tool({
          name: 'Edit files',
          operation: 'edit',
          facts: [{ label: 'Files', value: '/r/a.ts\n/r/b.ts' }],
        }),
        { folder: '/r' },
      ),
    ).toMatchObject({ detail: 'a.ts and 1 more' });
    expect(
      toolVisual(tool({ name: 'Search file contents', operation: 'grep', query: 'applyRunEvent' })),
    ).toMatchObject({ icon: 'grep', detail: 'applyRunEvent' });
    expect(
      toolVisual(tool({ name: 'Find files', operation: 'glob', query: '**/*.ts' })),
    ).toMatchObject({ icon: 'findFiles' });
    expect(
      toolVisual(tool({ category: 'search', name: 'Web search', query: 'svelte runes' })),
    ).toMatchObject({ icon: 'web', detail: 'svelte runes' });
    expect(toolVisual(tool({ name: 'mcp__chrome-devtools__take_screenshot' }))).toMatchObject({
      icon: 'screenshot',
      title: 'take_screenshot',
      detail: 'chrome-devtools',
    });
    expect(toolVisual(tool({ name: 'mcp__Claude_Browser__navigate' }))).toMatchObject({
      icon: 'browser',
    });
    expect(
      toolVisual(
        tool({ name: 'Connected tool: search', facts: [{ label: 'Connection', value: 'docs' }] }),
      ),
    ).toMatchObject({ icon: 'plug', title: 'search', detail: 'docs' });
    expect(toolVisual(tool({ category: 'agent', name: 'Sub-agents' })).icon).toBe('agent');
    expect(toolVisual(tool({ category: 'hook', name: 'PreToolUse hook' })).icon).toBe('hook');
    expect(toolVisual(tool({ name: 'Wait for background tasks' })).icon).toBe('waitTasks');
    // Agent Studio's own file tools, from Claude's server or as Codex dynamic tools.
    for (const name of ['mcp__agent_studio__send_files', 'send_files'])
      expect(toolVisual(tool({ name }))).toEqual({ icon: 'image', title: 'Send files' });
    for (const name of ['mcp__agent_studio__compare_files', 'compare_files'])
      expect(toolVisual(tool({ name }))).toEqual({ icon: 'compare', title: 'Compare files' });
    expect(toolVisual(tool({ name: 'Legacy tool' })).icon).toBe('tool');
    expect(connectedTool(tool({ name: 'Bash' }))).toBeUndefined();
  });

  it('gives each edited file the icon of its type', () => {
    const cases: [string, ToolIconKey][] = [
      ['src/lib/theme.css', 'style'],
      ['src/lib/styles.scss', 'style'],
      ['src/app.html', 'markup'],
      ['static/page.xml', 'markup'],
      ['src/lib/components/FileChanges.svelte', 'component'],
      ['web/App.tsx', 'component'],
      ['src/lib/tool-presentation.ts', 'code'],
      ['src-tauri/src/lib.rs', 'code'],
      ['scripts/brand-icons.mjs', 'code'],
      ['src/lib/file-changes.test.ts', 'test'],
      ['tests/file-changes.spec.ts', 'test'],
      ['runner_test.go', 'test'],
      ['package.json', 'data'],
      ['package-lock.json', 'lock'],
      ['pnpm-lock.yaml', 'lock'],
      ['src-tauri/Cargo.lock', 'lock'],
      ['src-tauri/Cargo.toml', 'config'],
      ['.github/workflows/release.yml', 'config'],
      ['.env.production', 'config'],
      ['.prettierrc', 'config'],
      ['scripts/vps/install.sh', 'shell'],
      ['scripts/start-windows.ps1', 'shell'],
      ['relay/Dockerfile', 'container'],
      ['compose.yaml', 'container'],
      ['.gitattributes', 'git'],
      ['Makefile', 'build'],
      ['docs/CAPABILITIES.md', 'file'],
      ['LICENSE', 'file'],
      ['notes.unknown', 'file'],
      ['static/favicon.svg', 'image'],
      ['artifacts/file-changes.png', 'image'],
      ['analysis.ipynb', 'notebook'],
      ['db/schema.sql', 'database'],
      ['data/report.csv', 'spreadsheet'],
      ['static/fonts/Geist.woff2', 'font'],
      ['release/installer.zip', 'archive'],
      ['docs/demo.mp4', 'media'],
      ['target/debug/studio.exe', 'binary'],
    ];
    for (const [path, icon] of cases) expect([path, fileTypeIcon(path)]).toEqual([path, icon]);
    expect(fileTypeIcon('C:\\Projects\\studio\\src\\lib\\Theme.CSS')).toBe('style');
    expect(fileTypeIcon('unlock.ts')).toBe('code');
  });

  it('highlights file content by its extension', () => {
    expect(fileLanguage('src/lib/activity.ts')).toBe('typescript');
    expect(fileLanguage('src-tauri/src/lib.rs')).toBe('rust');
    expect(fileLanguage('C:\\x\\Component.svelte')).toBe('xml');
    expect(fileLanguage('Makefile')).toBe('makefile');
    expect(fileLanguage('notes.unknown')).toBeUndefined();
    expect(fileLanguage()).toBeUndefined();
  });
});
