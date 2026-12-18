// Real native screen actions and the v1 relay on two disposable computers.
// Neither process inherits provider, shell, proxy or browser account settings.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdir, mkdtemp, realpath, rm, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import { environment } from '../../host/tests/qa.mjs';
import { fixture } from '../../relay-client/tests/fixture.mjs';

export const cwd = dirname(dirname(fileURLToPath(import.meta.url)));
const dir = join(cwd, 'target');
await mkdir(dir, { recursive: true });
const scratch = await realpath(dir);
const manifest = 'tests/journey/Cargo.toml';
const buildEnv = {
  ...process.env,
  TEMP: scratch,
  TMP: scratch,
  TMPDIR: scratch,
  CARGO_NET_OFFLINE: 'true',
};

export function cargo(args, read = false) {
  return execFileSync('cargo', args, {
    cwd,
    env: buildEnv,
    stdio: ['ignore', read ? 'pipe' : 'inherit', 'inherit'],
    encoding: 'utf8',
    windowsHide: true,
  });
}

function binary() {
  cargo(['build', '--locked', '--manifest-path', manifest]);
  const { target_directory } = JSON.parse(
    cargo(
      ['metadata', '--format-version', '1', '--no-deps', '--locked', '--manifest-path', manifest],
      true,
    ),
  );
  const suffix = process.platform === 'win32' ? '.exe' : '';
  return join(target_directory, 'debug', 'studio-screens-journey' + suffix);
}

export async function exercise({ native = false, serve, check } = {}) {
  const helper = binary();
  const root = await mkdtemp(join(scratch, 'qa-screens-'));
  try {
    const env = environment(root);
    await Promise.all([env.APPDATA, env.LOCALAPPDATA, env.HOME].map((d) => mkdir(d)));
    await writeFile(join(root, '.synthetic-screens'), '1', { flag: 'wx' });
    const relay = await fixture({ serve });
    try {
      const host = spawn(helper, ['--pipe'], {
        cwd: root,
        env: { ...env, STUDIO_SCREEN_FIXTURE: root },
        stdio: ['pipe', 'pipe', 'inherit'],
        windowsHide: true,
      });
      const exit = once(host, 'close');
      const lines = createInterface({ input: host.stdout });
      try {
        host.stdin.write(JSON.stringify({ origin: relay.origin, key: relay.key, native }) + '\n');
        const [line] = await Promise.race([
          once(lines, 'line'),
          exit.then(() => {
            throw new Error('Native screen fixture exited before becoming ready.');
          }),
        ]);
        const metadata = JSON.parse(line);
        assert.equal(metadata.ready, true);
        await check?.({ relay, ...metadata });
      } finally {
        host.stdin.end('close\n');
        lines.close();
        const [code, signal] = await exit;
        assert.equal(signal, null);
        assert.equal(code, 0, 'Native screen fixture failed.');
      }
    } finally {
      await relay.close();
    }
  } finally {
    assert.equal(dirname(root), scratch);
    await rm(root, { recursive: true, force: true, maxRetries: 5 });
  }
}
