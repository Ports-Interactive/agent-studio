// Explicit Windows integration checks. Each runs the original Rust test
// binary in a fresh profile with only the system tools it needs. Login
// probes request a URL, intercept it and cancel without signing anyone in.
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { existsSync } from 'node:fs';
import { mkdir, mkdtemp, realpath, rm } from 'node:fs/promises';
import { basename, delimiter, dirname, isAbsolute, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { build, environment } from './qa.mjs';

const probes = new Map([
  ['--previews', 'preview_tests::revision_previews_finish_with_four_distinct_frames'],
  ['--consoles', 'console::tests::real_windows_consoles_run_the_code_in_the_folder_and_stay_open'],
  ['--icons', 'site_icons::tests::reads_the_icons_real_sites_serve'],
  ['--plugins', 'plugins::tests::real_installed_cli_plugin_lifecycle'],
  ['--login-pages', 'sign_in::tests::installed_clis_show_their_sign_in_pages_without_a_terminal'],
]);
const requested = process.argv.slice(2);
if (
  process.platform !== 'win32' ||
  !requested.length ||
  requested.some((flag) => !probes.has(flag)) ||
  new Set(requested).size !== requested.length
)
  throw Error('Choose Windows probes explicitly. ' + Array.from(probes.keys()).join(' '));

const base = fileURLToPath(new URL('../../../artifacts/gpui/', import.meta.url));
await mkdir(base, { recursive: true });
const root = await realpath(base);
const binary = (await build({ check: true })).get('studio_host');
if (!binary) throw Error('Missing host tests');

function cliDirectory(name) {
  // Resolve executables on PATH before clearing it. Never preserve the
  // actual terminal login home, account-specific variables or CLI tokens.
  const dir = process.env.PATH.split(delimiter).find(
    (d) => isAbsolute(d) && existsSync(join(d, name + '.exe')),
  );
  if (!dir) throw Error('Install ' + name + ' first.');
  return dir;
}
async function exercise(flag) {
  const test = probes.get(flag);
  const temp = await mkdtemp(join(root, 'opt-in-'));
  const env = environment(temp);
  try {
    for (const dir of [
      env.APPDATA,
      env.LOCALAPPDATA,
      env.HOME,
      env.CLAUDE_CONFIG_DIR,
      env.CODEX_HOME,
    ])
      await mkdir(dir);
    if (flag === '--plugins' || flag === '--login-pages') {
      env.PATH = [cliDirectory('claude'), cliDirectory('codex'), env.PATH].join(delimiter);
      env.BROWSER = 'agent-studio-test-no-browser';
      env.CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC = '1';
      env.DISABLE_TELEMETRY = '1';
    }
    const child = spawn(binary, ['--ignored', '--exact', test, '--test-threads=1'], {
      env,
      cwd: temp,
      windowsHide: true,
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    // Failed upstream assertions may contain one-time authorization links.
    // Report the name and source location only. Never persist the raw output.
    let output = '';
    for (const pipe of [child.stdout, child.stderr]) {
      pipe.setEncoding('utf8');
      pipe.on('data', (part) => {
        output += part;
      });
    }
    const [code] = await once(child, 'close');
    const ok =
      code === 0 &&
      output.includes('test ' + test + ' ... ok') &&
      output.includes('test result: ok. 1 passed; 0 failed; 0 ignored;');
    if (ok) console.log('passed', test);
    else {
      const at = output.match(/[\w_-]+\.rs:\d+:\d+/)?.[0] ?? 'no source location';
      console.error('failed', test, at);
      process.exitCode = 1;
    }
  } finally {
    const actual = await realpath(temp);
    if (
      dirname(actual) !== root ||
      !basename(actual).startsWith('opt-in-') ||
      actual !== resolve(temp)
    )
      throw Error('Unexpected test directory');
    await rm(actual, { recursive: true, force: true, maxRetries: 5 });
  }
}
for (const flag of requested) await exercise(flag);
