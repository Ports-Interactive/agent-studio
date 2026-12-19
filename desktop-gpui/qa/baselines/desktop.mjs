import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { setTimeout as pause } from 'node:timers/promises';
import fs from 'node:fs';
import { join, basename } from 'node:path';
import { hiddenDesktop } from '../../../scripts/hidden-desktop.mjs';
import { environment, profile, root, out, marker, title } from './isolation.mjs';
import { stageData } from './workload.mjs';

const appRoot = join(root, 'desktop-gpui');
const json = (path) => JSON.parse(fs.readFileSync(path, 'utf8'));
const active = (pid) => {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
};
export async function until(read, why, limit = 35000) {
  const end = Date.now() + limit;
  do {
    const value = await read();
    if (value) return value;
    await pause(12);
  } while (Date.now() < end);
  throw Error(why);
}

export function binaries(folder, reference, prepared) {
  assert(
    /^tauri-build-[a-zA-Z0-9]{6}$/.test(reference),
    'Use the fixture name printed by build-reference.mjs',
  );
  const ref = join(out, reference);
  assert.equal(fs.realpathSync.native(ref), ref);
  assert.equal(fs.readFileSync(join(ref, '.studio-reference'), 'utf8'), marker);
  const config = json(join(ref, 'fixture.json'));
  assert(/^com\.agentstudio\.benchmark\.s[a-f0-9]{16}$/.test(config.identifier));
  assert.equal(config.title, title);
  assert.equal(config.exe, 'desktop-qa.exe');
  if (prepared) {
    assert(/^native-pair-[a-zA-Z0-9]{6}$/.test(prepared));
    const stage = join(out, prepared);
    assert.equal(fs.realpathSync.native(stage), stage);
    assert.equal(fs.readFileSync(join(stage, '.studio-reference'), 'utf8'), marker);
    assert.equal(fs.readFileSync(join(stage, '.prepared'), 'utf8'), reference);
    const cli = join(stage, 'fixtures', 'cli', 'claude.exe'),
      gpui = join(stage, 'studio-gpui.exe');
    for (const f of [cli, gpui]) assert.equal(fs.realpathSync.native(f), f);
    return { gpui, tauri: join(ref, config.exe), identifier: config.identifier, cli };
  }
  const cargo = JSON.parse(
    execFileSync('cargo', ['metadata', '--format-version', '1', '--locked', '--no-deps'], {
      cwd: appRoot,
      windowsHide: true,
      encoding: 'utf8',
    }),
  );
  const release = join(cargo.target_directory, 'release', 'studio-gpui.exe');
  const fixture = join(folder, 'fixtures');
  execFileSync(process.execPath, ['host/fixture.mjs', fixture], {
    cwd: appRoot,
    windowsHide: true,
    stdio: ['ignore', 'pipe', 'inherit'],
  });
  const gpui = join(folder, 'studio-gpui.exe');
  fs.copyFileSync(release, gpui, fs.constants.COPYFILE_EXCL);
  fs.writeFileSync(join(folder, '.prepared'), reference, { flag: 'wx' });
  return {
    gpui,
    tauri: join(ref, config.exe),
    identifier: config.identifier,
    cli: join(fixture, 'cli', 'claude.exe'),
  };
}

// Both sides use the same single, synthetic Claude binary. No executable
// resolution through the caller's PATH and no inherited provider settings.
export function createNative(kind, programs, work) {
  const dir = profile(kind);
  const data = kind === 'gpui' ? dir : join(dir, 'local', programs.identifier);
  fs.writeFileSync(join(dir, '.studio-gpui'), 'agent-studio/2', { flag: 'wx' });
  fs.writeFileSync(join(dir, '.studio-qa'), '1', { flag: 'wx' });
  const cli = join(dir, 'commands');
  fs.copyFileSync(programs.cli, join(cli, 'claude.exe'), fs.constants.COPYFILE_EXCL);
  stageData(data, work);
  const env = environment(dir);
  if (kind === 'gpui') {
    delete env.STUDIO_REFERENCE_ROOT;
    delete env.WEBVIEW2_USER_DATA_FOLDER;
    Object.assign(env, {
      STUDIO_GPUI_PROFILE: dir,
      STUDIO_GPUI_TEST_CLI_DIR: cli,
      STUDIO_PREVIEW_LOG: join(dir, 'tmp', 'panic.txt'),
    });
  }
  return { kind, dir, data, env, program: programs[kind], work };
}

export async function launchNative(lab, run) {
  const { kind, env, dir, data, program, work } = lab;
  const desktop = hiddenDesktop(env);
  let pid,
    window,
    scale,
    failed = false;
  function point(x, y) {
    return [
      Math.round(window.x + window.width / 2 + (x - 600) * scale),
      Math.round(window.y + y * scale),
    ];
  }
  async function click(x, y) {
    const location = point(x, y);
    const chain = await desktop.hit(...location);
    assert(
      chain.some((hit) => hit.window === window.window),
      'Window does not own point',
    );
    const target = await desktop.click(...location);
    assert.equal(target.window, chain[0].window, 'Unexpected window received the click');
  }
  async function shot(path) {
    assert(active(pid), 'App exited');
    assert(await desktop.picture(window.window, path));
    assert(fs.statSync(path).size > 0);
  }
  try {
    await desktop.windows(process.pid);
    const start = performance.now();
    pid = await desktop.start(program, dir);
    assert(Number.isSafeInteger(pid) && pid > 0);
    window = await until(
      async () => {
        assert(active(pid), 'Isolated app exited');
        return (await desktop.windows(pid)).find(
          (w) => w.visible && w.width > 500 && w.height > 450,
        );
      },
      'Find ' + kind + ' desktop',
    );
    const shown = performance.now();
    await desktop.activate(window.window);
    // Calibrate from the actual opening size (including resize borders).
    // A different display layout must be calibrated before comparing.
    const [width, height] = kind === 'gpui' ? [1380, 900] : [1200, 760];
    scale = Math.round((window.width / width) * 8) / 8;
    const horizontal = window.width - width * scale;
    const vertical = window.height - height * scale;
    assert(
      horizontal >= 0 && horizontal < 23 * scale && vertical >= 0 && vertical < 16 * scale,
      'Unexpected initial dimensions ' + window.width + ' by ' + window.height,
    );
    if (kind === 'gpui') {
      const w = Math.round(1200 * scale + horizontal),
        h = Math.round(760 * scale + vertical);
      assert(await desktop.place(window.window, 0, 0, w, h));
      window = await until(
        async () =>
          (await desktop.windows(pid)).find(
            (item) => item.window === window.window && item.width === w && item.height === h,
          ),
        'Apply content bounds',
      );
    }
    return await run({
      kind,
      desktop,
      window,
      pid,
      start,
      shown,
      data,
      dir,
      point,
      click,
      shot,
      work,
      scale,
    });
  } catch (error) {
    failed = true;
    if (window && active(pid)) await shot(join(dir, 'error.png')).catch(() => {});
    console.error('Fixture', basename(dir));
    throw error;
  } finally {
    try {
      if (window && active(pid)) {
        await click(1176, 22);
        await until(() => !active(pid), 'Close ' + kind, 12000);
      }
    } catch (error) {
      if (!failed) throw error;
    } finally {
      // Only a child launched by this test and still owning the exact
      // window on the private desktop. No process-name fallback.
      if (
        window &&
        active(pid) &&
        (await desktop.windows(pid)).some((w) => w.window === window.window)
      )
        process.kill(pid);
      desktop.close();
    }
  }
}
