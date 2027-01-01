import { afterEach, describe, expect, it } from 'vitest';
import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto';
import {
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import {
  currentVersion,
  joinedManifest,
  macIsDue,
  newestRelease,
  newestStable,
  nextVersion,
  promotedManifest,
  readVersions,
  releasePlan,
  setVersion,
  stageAssets,
  systems,
  validVersion,
  verifySignature,
} from '../../scripts/release.ts';

const temporary: string[] = [];
afterEach(() => {
  for (const path of temporary.splice(0)) rmSync(path, { recursive: true, force: true });
});
function directory() {
  const path = mkdtempSync(join(tmpdir(), 'studio-release-'));
  temporary.push(path);
  return path;
}

// Produced by `tauri signer sign --app-version 1.2.3` with a throwaway key.
const cliKey =
  'dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEZCN0FEMTRCODQ2MzRENQpSV1RWTkVhNEZLMjNEOHdNMkpsTmpsTW5tamhaTmxoT2FBZk5oWkRQemNuSm15Mmpqenk4VHBhOQo=';
const cliSignature =
  'dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUVk5FYTRGSzIzRC9ia2JRTWZjekV3SXRGcWdVUzlvanVQaUpLRHYwUmhWWS84Z2QyWmNSakNhdVlFK0xGenNnS240V25IUDVhZHptUTVjcThQNTNHeFVIeFNlTWt6alE4PQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzkwMTIwOTE3CWZpbGU6cGF5bG9hZC50eHQJdmVyc2lvbjoxLjIuMwpuTWQ4ZjB6TCtROUNYYnlsVjI0QkdmOWsyOCtqZjVTVDV4a0J6ZnhvQ2tKRjk1VEdjUy80TUlFclo2MVh4L0dkVkUra3BFRnc5UVJOTmxzaUR5dFpDZz09Cg==';
const cliPayload = Buffer.from('Agent Studio updater fixture\n');

// A minisign signer matching the Tauri CLI's prehashed format, for synthetic packages.
function signer() {
  const { publicKey, privateKey } = generateKeyPairSync('ed25519');
  const id = randomBytes(8);
  const raw = publicKey.export({ format: 'der', type: 'spki' }).subarray(-32);
  const key = Buffer.from(
    `untrusted comment: minisign public key\n${Buffer.concat([Buffer.from('Ed'), id, raw]).toString('base64')}\n`,
  ).toString('base64');
  const signData = (data: Buffer, comment: string) => {
    const bytes = sign(null, createHash('blake2b512').update(data).digest(), privateKey);
    const global = sign(null, Buffer.concat([bytes, Buffer.from(comment)]), privateKey);
    const box = Buffer.concat([Buffer.from('ED'), id, bytes]).toString('base64');
    return Buffer.from(
      `untrusted comment: signature\n${box}\ntrusted comment: ${comment}\n${global.toString('base64')}\n`,
    ).toString('base64');
  };
  return { key, signData };
}
function recode(signature: string, change: (text: string) => string) {
  return Buffer.from(change(Buffer.from(signature, 'base64').toString('utf8'))).toString('base64');
}

describe('release versions', () => {
  it('accepts only MSI-compatible increasing versions', () => {
    expect(validVersion('0.2.0')).toBe(true);
    for (const version of ['1.2', '01.2.3', '1.2.3-beta', '256.0.0', '1.2.65536', 'v1.2.3'])
      expect(validVersion(version)).toBe(false);
    expect(nextVersion('0.2.9', 'patch')).toBe('0.2.10');
    expect(nextVersion('0.2.9', 'minor')).toBe('0.3.0');
    expect(nextVersion('0.2.9', 'major')).toBe('1.0.0');
    expect(nextVersion('0.2.9', '0.10.0')).toBe('0.10.0');
    expect(() => nextVersion('0.2.9', '0.2.9')).toThrow(/greater/);
    expect(() => nextVersion('0.2.9', '0.2.1')).toThrow(/greater/);
    expect(() => nextVersion('0.2.9', 'beta')).toThrow(/x\.y\.z/);
  });

  it('bumps every manifest together and changes nothing else', () => {
    const root = directory();
    const paths = [
      'package.json',
      'package-lock.json',
      'src-tauri/tauri.conf.json',
      'src-tauri/Cargo.toml',
      'src-tauri/Cargo.lock',
      'native/Cargo.toml',
      'native/Cargo.lock',
    ];
    const places: Record<string, number> = {
      'package-lock.json': 2,
      'src-tauri/Cargo.lock': 3,
      'native/Cargo.lock': 2,
    };
    for (const [index, path] of paths.entries()) {
      mkdirSync(dirname(join(root, path)), { recursive: true });
      let text = readFileSync(path, 'utf8').replace(/\r\n/g, '\n');
      // Working copies may use either line ending; both must survive.
      if (index % 2) text = text.replace(/\n/g, '\r\n');
      writeFileSync(join(root, path), text);
    }
    const before = currentVersion(root);
    const original = paths.map((path) => readFileSync(join(root, path), 'utf8'));
    const next = nextVersion(before, 'minor');
    setVersion(root, next);
    expect(currentVersion(root)).toBe(next);
    expect(Object.values(readVersions(root)).flat()).toHaveLength(11);
    for (const [index, path] of paths.entries()) {
      const text = readFileSync(join(root, path), 'utf8');
      const lines = text.split('\n');
      const previous = original[index].split('\n');
      expect(lines).toHaveLength(previous.length);
      const changed = lines.filter((line, number) => line !== previous[number]);
      expect(changed.length).toBe(places[path] ?? 1);
      for (const line of changed) expect(line).toContain(next);
      expect(text.includes('\r\n')).toBe(index % 2 === 1);
    }
    // Every package of the Rust workspaces, whose versions a locked build checks against them.
    for (const [workspace, names] of [
      ['src-tauri', ['agent-studio', 'agent-studio-core', 'agent-studio-server']],
      ['native', ['agent-studio-core', 'agent-studio-native']],
    ] as const) {
      const members = [
        ...readFileSync(join(root, workspace, 'Cargo.lock'), 'utf8').matchAll(
          /\[\[package\]\]\r?\nname = "(agent-studio[^"]*)"\r?\nversion = "([^"]+)"/g,
        ),
      ];
      // The engine that draws the window by its stylesheets has no version.
      const released = members.filter(([, , version]) => version !== '0.0.0');
      expect(released.map(([, name]) => name).sort()).toEqual(names);
      for (const [, , version] of released) expect(version).toBe(next);
    }
    // A partial bump is reported instead of guessed.
    writeFileSync(
      join(root, 'package.json'),
      readFileSync(join(root, 'package.json'), 'utf8').replace(next, '9.9.9'),
    );
    expect(() => currentVersion(root)).toThrow(/disagree/);
  });
});

describe('updater signatures', () => {
  it('verifies Tauri CLI signatures and their signed version', () => {
    expect(verifySignature(cliPayload, cliSignature, cliKey)).toMatchObject({
      file: 'payload.txt',
      version: '1.2.3',
    });
    expect(() => verifySignature(Buffer.from('tampered'), cliSignature, cliKey)).toThrow(
      /does not match/,
    );
    const promoted = recode(cliSignature, (text) => text.replace('version:1.2.3', 'version:9.9.9'));
    expect(() => verifySignature(cliPayload, promoted, cliKey)).toThrow(/trusted comment/);
    expect(() => verifySignature(cliPayload, cliSignature, signer().key)).toThrow(/different key/);
    expect(() => verifySignature(cliPayload, 'bm90IGEgc2lnbmF0dXJl', cliKey)).toThrow(/minisign/);
  });

  it('stages every platform package with a manifest the app can verify', () => {
    const input = directory();
    const output = directory();
    const { key, signData } = signer();
    const packages = {
      'windows/nsis/Agent Studio_0.3.0_x64-setup.exe': true,
      'windows/msi/Agent Studio_0.3.0_x64_en-US.msi': true,
      'linux/appimage/Agent Studio_0.3.0_amd64.AppImage': true,
      'linux/deb/Agent Studio_0.3.0_amd64.deb': false,
      'mac/dmg/Agent Studio_0.3.0_universal.dmg': false,
      'mac/macos/Agent Studio.app.tar.gz': true,
      // The server the VPS runs, signed for its version though no app updates from it.
      'linux/agent-studio-server': true,
    };
    for (const [path, signed] of Object.entries(packages)) {
      const data = Buffer.from(`package ${path}`);
      mkdirSync(dirname(join(input, path)), { recursive: true });
      writeFileSync(join(input, path), data);
      if (signed)
        writeFileSync(
          join(input, `${path}.sig`),
          signData(data, `timestamp:1\tfile:${path}\tversion:0.3.0`),
        );
    }
    const manifest = stageAssets({
      input,
      output,
      repo: 'Ports-Interactive/agent-studio',
      version: '0.3.0',
      publicKey: key,
      notes: '- Automatic updates\n',
      date: new Date('2026-09-22T12:00:00.123Z'),
    });
    expect(manifest.version).toBe('0.3.0');
    expect(manifest.notes).toBe('- Automatic updates');
    expect(manifest.pub_date).toBe('2026-09-22T12:00:00Z');
    expect(Object.keys(manifest.platforms).sort()).toEqual([
      'darwin-aarch64',
      'darwin-aarch64-app',
      'darwin-x86_64',
      'darwin-x86_64-app',
      'linux-x86_64-appimage',
      'windows-x86_64',
      'windows-x86_64-msi',
      'windows-x86_64-nsis',
    ]);
    const base = 'https://github.com/Ports-Interactive/agent-studio/releases/download/v0.3.0/';
    expect(manifest.platforms['windows-x86_64'].url).toBe(
      `${base}Agent-Studio_0.3.0_x64-setup.exe`,
    );
    expect(manifest.platforms['darwin-aarch64'].url).toBe(
      `${base}Agent-Studio_0.3.0_universal.app.tar.gz`,
    );
    for (const { signature, url } of Object.values(manifest.platforms)) {
      const data = readFileSync(join(output, url.slice(base.length)));
      expect(verifySignature(data, signature, key).version).toBe('0.3.0');
    }
    expect(readdirSync(output).sort()).toEqual([
      'Agent-Studio-Server_0.3.0_amd64',
      'Agent-Studio-Server_0.3.0_amd64.sig',
      'Agent-Studio_0.3.0_amd64.AppImage',
      'Agent-Studio_0.3.0_amd64.AppImage.sig',
      'Agent-Studio_0.3.0_amd64.deb',
      'Agent-Studio_0.3.0_universal.app.tar.gz',
      'Agent-Studio_0.3.0_universal.app.tar.gz.sig',
      'Agent-Studio_0.3.0_universal.dmg',
      'Agent-Studio_0.3.0_x64-setup.exe',
      'Agent-Studio_0.3.0_x64-setup.exe.sig',
      'Agent-Studio_0.3.0_x64_en-US.msi',
      'Agent-Studio_0.3.0_x64_en-US.msi.sig',
      'latest.json',
    ]);
    expect(JSON.parse(readFileSync(join(output, 'latest.json'), 'utf8'))).toEqual(manifest);
    // The server is published with its signature, for the VPS alone: no app updates from it.
    expect(
      verifySignature(
        readFileSync(join(output, 'Agent-Studio-Server_0.3.0_amd64')),
        readFileSync(join(output, 'Agent-Studio-Server_0.3.0_amd64.sig'), 'utf8'),
        key,
      ).version,
    ).toBe('0.3.0');
    expect(JSON.stringify(manifest)).not.toContain('Server');

    // A package signed for another version would be rejected by every client.
    const stale = 'windows/msi/Agent Studio_0.3.0_x64_en-US.msi';
    writeFileSync(
      join(input, `${stale}.sig`),
      signData(readFileSync(join(input, stale)), 'timestamp:1\tfile:x\tversion:0.2.0'),
    );
    const retry = directory();
    rmSync(retry, { recursive: true });
    const stage = () =>
      stageAssets({
        input,
        output: retry,
        repo: 'Ports-Interactive/agent-studio',
        version: '0.3.0',
        publicKey: key,
        notes: '',
      });
    expect(stage).toThrow(/msi package was signed for 0\.2\.0/);
    expect(existsSync(retry)).toBe(false);
    writeFileSync(
      join(input, `${stale}.sig`),
      signData(readFileSync(join(input, stale)), 'timestamp:1\tfile:x\tversion:0.3.0'),
    );
    // So would a server the VPS cannot authenticate for this version.
    const server = 'linux/agent-studio-server';
    writeFileSync(
      join(input, `${server}.sig`),
      signData(readFileSync(join(input, server)), 'timestamp:1\tfile:x\tversion:0.2.0'),
    );
    expect(stage).toThrow(/server package was signed for 0\.2\.0/);
    rmSync(join(input, `${server}.sig`));
    expect(stage).toThrow(/agent-studio-server\.sig/);
    expect(existsSync(retry)).toBe(false);
    writeFileSync(
      join(input, `${server}.sig`),
      signData(readFileSync(join(input, server)), 'timestamp:1\tfile:x\tversion:0.3.0'),
    );
    cpSync(join(input, 'windows'), join(input, 'windows-copy'), { recursive: true });
    expect(stage).toThrow(/Expected one nsis package, found 2/);
  });

  it('stages the packages of Windows and macOS alone for a version of 2.0', () => {
    const [input, output] = [directory(), directory()];
    const { key, signData } = signer();
    const signed = [
      'Agent Studio_2.0.0_x64-setup.exe',
      'Agent Studio_2.0.0_x64_en-US.msi',
      'Agent Studio.app.tar.gz',
      'agent-studio-server',
    ];
    for (const name of signed) {
      const data = Buffer.from(`package ${name}`);
      writeFileSync(join(input, name), data);
      writeFileSync(
        join(input, `${name}.sig`),
        signData(data, `timestamp:1\tfile:${name}\tversion:2.0.0`),
      );
    }
    writeFileSync(join(input, 'Agent Studio_2.0.0_universal.dmg'), 'a disk image');
    const options = {
      ...{ input, output, version: '2.0.0', publicKey: key, notes: 'A native window' },
      repo: 'Ports-Interactive/agent-studio',
    };
    expect(() => stageAssets(options)).toThrow(/Expected one appimage package, found 0/);
    const beta = { ...options, systems };
    const manifest = stageAssets(beta);
    // Both kinds of Mac take the same package.
    expect(Object.keys(manifest.platforms).sort()).toEqual([
      'darwin-aarch64',
      'darwin-aarch64-app',
      'darwin-x86_64',
      'darwin-x86_64-app',
      'windows-x86_64',
      'windows-x86_64-msi',
      'windows-x86_64-nsis',
    ]);
    const macos = [
      'Agent-Studio_2.0.0_universal.app.tar.gz',
      'Agent-Studio_2.0.0_universal.app.tar.gz.sig',
      'Agent-Studio_2.0.0_universal.dmg',
    ];
    const windows = [
      'Agent-Studio_2.0.0_x64-setup.exe',
      'Agent-Studio_2.0.0_x64-setup.exe.sig',
      'Agent-Studio_2.0.0_x64_en-US.msi',
      'Agent-Studio_2.0.0_x64_en-US.msi.sig',
    ];
    const vps = ['Agent-Studio-Server_2.0.0_amd64', 'Agent-Studio-Server_2.0.0_amd64.sig'];
    expect(readdirSync(output).sort()).toEqual([...vps, ...macos, ...windows, 'latest.json']);

    // A job checks what it built, and a release needs all of it.
    rmSync(join(input, 'agent-studio-server'));
    for (const [only, files] of [
      [['nsis', 'msi'], windows],
      [['app', 'dmg'], macos],
    ]) {
      rmSync(output, { recursive: true });
      stageAssets({ ...beta, only });
      expect(readdirSync(output).sort()).toEqual([...files, 'latest.json']);
    }
    expect(() => stageAssets(beta)).toThrow(/Expected one server package, found 0/);
    expect(() => stageAssets({ ...beta, only: ['server'] })).toThrow(/Expected one server package/);
    for (const only of [['deb'], ['nsis', 'windows'], []])
      expect(() => stageAssets({ ...beta, only })).toThrow(
        /holds nsis, msi, dmg, app, server, not/,
      );
  });
});

describe('beta and stable releases', () => {
  const release = (tag: string, prerelease = false, draft = false) => ({ tag, prerelease, draft });
  // The stable 1.5.6, two betas since, and the beta feed's own release.
  const releases = [
    release('v1.5.6'),
    release('v1.6.0', true),
    release('v1.6.1', true),
    release('beta-channel', true),
  ];

  it('finds the newest release, betas included, and the newest stable one', () => {
    expect(newestRelease(releases)).toBe('1.6.1');
    expect(newestStable(releases)).toBe('1.5.6');
    expect(newestRelease([...releases, release('v1.7.0', true, true)])).toBe('1.6.1');
    expect(newestRelease([release('v1.10.0'), release('v1.9.9')])).toBe('1.10.0');
    expect(newestRelease([])).toBeUndefined();
    expect(newestStable([release('v1.0.0', true)])).toBeUndefined();
  });

  it('publishes each new version pushed to beta as a pre-release', () => {
    expect(releasePlan({ branch: 'beta', version: '1.6.2', releases })).toEqual({
      action: 'publish',
      channel: 'beta',
    });
    expect(releasePlan({ branch: 'beta', version: '1.6.1', releases })).toMatchObject({
      action: 'none',
      reason: expect.stringContaining('v1.6.1 is already published'),
    });
    // One published from a computer is out before its branch is pushed, and is no reason to warn.
    const out = { branch: 'beta', version: '1.6.1', releases, sameFiles: true };
    expect(releasePlan(out)).toMatchObject({ action: 'none', done: true });
    expect(releasePlan({ ...out, version: '1.5.6' })).not.toHaveProperty('done');
    // Updates never go back, so a beta older than a release would reach nobody.
    expect(
      releasePlan({ branch: 'beta', version: '1.6.0', releases: [release('v1.6.1')] }),
    ).toMatchObject({ action: 'none', reason: expect.stringContaining('not newer than 1.6.1') });
  });

  it('makes a beta of the same files the stable release, with notes since the last stable one', () => {
    expect(releasePlan({ branch: 'main', version: '1.6.1', releases, sameFiles: true })).toEqual({
      action: 'promote',
      since: '1.5.6',
    });
    // An older beta can be promoted too, skipping the betas after it.
    expect(releasePlan({ branch: 'main', version: '1.6.0', releases, sameFiles: true })).toEqual({
      action: 'promote',
      since: '1.5.6',
    });
    expect(
      releasePlan({ branch: 'main', version: '1.6.1', releases, sameFiles: false }),
    ).toMatchObject({ action: 'none', reason: expect.stringContaining('built from other files') });
    // A stable release published after the beta leaves it a beta.
    expect(
      releasePlan({
        branch: 'main',
        version: '1.6.0',
        releases: [...releases, release('v1.6.5')],
        sameFiles: true,
      }),
    ).toMatchObject({ action: 'none', reason: expect.stringContaining('the stable 1.6.5') });
  });

  it('publishes a new version pushed to main as the stable release', () => {
    expect(releasePlan({ branch: 'main', version: '1.6.2', releases })).toEqual({
      action: 'publish',
      channel: 'stable',
      since: '1.5.6',
    });
    expect(releasePlan({ branch: 'main', version: '0.1.0', releases: [] })).toEqual({
      action: 'publish',
      channel: 'stable',
    });
    expect(releasePlan({ branch: 'main', version: '1.5.6', releases })).toMatchObject({
      action: 'none',
      reason: expect.stringContaining('v1.5.6 is already released'),
    });
    expect(releasePlan({ branch: 'main', version: '1.5.5', releases })).toMatchObject({
      action: 'none',
      reason: expect.stringContaining('not newer than the stable 1.5.6'),
    });
  });

  it('adds packages to a beta that is out, and replaces none', () => {
    const version = '2.0.5';
    const repo = 'Ports-Interactive/agent-studio';
    const base = `https://github.com/${repo}/releases/download/v${version}/`;
    const of = (version: string, ...targets: string[]) => ({
      ...{ version, notes: 'What is new', pub_date: '2026-12-31T12:00:00Z' },
      platforms: Object.fromEntries(
        targets.map((target) => [target, { signature: `of ${target}`, url: `${base}${target}` }]),
      ),
    });
    const out = of(version, 'windows-x86_64');
    const joined = joinedManifest(out, of(version, 'darwin-aarch64', 'darwin-x86_64'), {
      ...{ version, repo },
    });
    expect(joined).toEqual(of(version, 'windows-x86_64', 'darwin-aarch64', 'darwin-x86_64'));
    const join = (added: unknown) => () => joinedManifest(out, added, { version, repo });
    const another = of(version, 'darwin-aarch64', 'windows-x86_64');
    another.platforms['windows-x86_64'].signature = 'of another build';
    expect(join(another)).toThrow(/serves windows-x86_64 already/);
    expect(join(of('2.0.6', 'darwin-aarch64'))).toThrow(/announces 2\.0\.6/);
    expect(join({ ...of(version), platforms: {} })).toThrow(/does not serve/);
    // Begun again after it broke off, the very same comes a second time, and nothing but that.
    const mac = of(version, 'darwin-aarch64', 'darwin-x86_64');
    expect(joinedManifest(joined, mac, { version, repo })).toEqual(joined);
    mac.platforms['darwin-aarch64'].signature = 'of another build';
    expect(() => joinedManifest(joined, mac, { version, repo })).toThrow(/already/);
  });

  it('builds the Mac’s package with a beta, and for one of its commit that came out without', () => {
    const out = { prerelease: true, draft: false, sameCommit: true, serves: ['windows-x86_64'] };
    const none = { action: 'none', reason: 'v2.0.5 is already published.' } as const;
    const facts = { branch: 'beta', systems, plan: none, published: out };
    expect(macIsDue(facts)).toBe(true);
    // What cannot be read of it counts as missing: to add the same once more changes nothing.
    expect(macIsDue({ ...facts, published: { ...out, serves: [] } })).toBe(true);
    for (const published of [
      undefined,
      { ...out, serves: ['windows-x86_64', 'darwin-aarch64'] },
      { ...out, sameCommit: false },
      { ...out, prerelease: false },
      { ...out, draft: true },
    ])
      expect(macIsDue({ ...facts, published })).toBe(false);
    expect(macIsDue({ ...facts, branch: 'main' })).toBe(false);
    for (const [plan, due] of [
      [{ action: 'publish', channel: 'beta' }, true],
      [{ action: 'try' }, true],
      [{ action: 'promote', since: '1.5.11' }, false],
    ] as const)
      expect(macIsDue({ ...facts, plan, published: undefined })).toBe(due);
    expect(macIsDue({ ...facts, systems: ['windows'] })).toBe(false);
  });

  it('publishes betas of 2.0 beside stable releases of 1.x', () => {
    const both = [release('v1.5.10'), release('v2.0.0', true), release('beta-channel', true)];
    const next = { version: '2.0.1', releases: both, systems };
    expect(releasePlan({ ...next, branch: 'beta' })).toEqual({
      action: 'publish',
      channel: 'beta',
    });
    // 1.x goes on for everyone else, and the Beta channel stays with 2.0.
    const patch = [...both, release('v1.5.11')];
    expect(releasePlan({ branch: 'main', version: '1.5.11', releases: both })).toEqual({
      action: 'publish',
      channel: 'stable',
      since: '1.5.10',
    });
    expect(newestRelease(patch)).toBe('2.0.0');
    expect(newestStable(patch)).toBe('1.5.11');
    expect(releasePlan({ branch: 'beta', version: '1.5.12', releases: patch })).toMatchObject({
      action: 'none',
      reason: expect.stringContaining('not newer than 2.0.0'),
    });
    // A version without packages for every desktop never becomes the stable release, which the
    // copies on those install too: neither built for it nor as the beta it is.
    for (const facts of [next, { ...next, version: '2.0.0', sameFiles: true }])
      expect(releasePlan({ ...facts, branch: 'main' })).toMatchObject({
        action: 'none',
        reason: expect.stringContaining('no packages for Linux desktops'),
      });
    expect(releasePlan({ ...next, branch: 'main', systems: ['windows'] })).toMatchObject({
      action: 'none',
      reason: expect.stringContaining('no packages for macOS and Linux desktops'),
    });
  });

  it('builds a branch by hand without publishing it', () => {
    const facts = { version: '1.6.2', releases, manual: true };
    expect(releasePlan({ ...facts, branch: '2.0' })).toEqual({ action: 'try' });
    // By hand on a branch that publishes, it is what the push was.
    expect(releasePlan({ ...facts, branch: 'beta' })).toEqual({
      action: 'publish',
      channel: 'beta',
    });
  });

  // What the workflow builds is what a release has to hold.
  it('has the workflow build what this tree releases', () => {
    const workflow = readFileSync('.github/workflows/desktop-build.yml', 'utf8');
    const given = (name: string) =>
      [...workflow.matchAll(new RegExp(`^ +${name}: (.*)$`, 'gm'))].map(([, value]) => value);
    expect(systems).toEqual(['windows', 'macos']);
    expect(given('runs-on')).toEqual([
      'ubuntu-latest',
      'windows-latest',
      'macos-latest',
      'macos-latest',
      'ubuntu-22.04',
      'ubuntu-latest',
      'ubuntu-latest',
    ]);
    // Both kinds of Mac, whose copies take the same package.
    expect(given('target')).toEqual(['aarch64-apple-darwin', 'x86_64-apple-darwin']);
    for (const packed of [
      'nsis,msi',
      'app,dmg --target universal-apple-darwin --programs programs',
    ])
      expect(workflow).toContain(`node scripts/native-package.mjs --bundles ${packed}`);
    expect(workflow).not.toContain('tauri -- build');
    // The server the VPS runs, without which its host would stay on the release before.
    expect(workflow).toContain('--release --locked -p agent-studio-server');
    // Windows and the server wait for no Mac, whose package joins the release that is out. All of
    // them together are what this tree releases.
    expect(workflow).toContain('needs: [plan, build, server]');
    expect(workflow).toContain('needs: [plan, release, mac]');
    // Nor does one that is out and lacks it need the job that publishes, or a feed that broke off held it up.
    expect(workflow).toContain("|| needs.plan.outputs.action == 'none') && needs.mac.result");
    const added = readFileSync('scripts/release/add-mac.sh', 'utf8');
    const staged = [...(workflow + added).matchAll(/assets --only (\S+) --input packages/g)];
    expect(staged.map(([, only]) => only)).toEqual(['nsis,msi,server', 'app,dmg']);
  });

  it('publishes nothing over a draft or from another branch', () => {
    const draft = [...releases, release('v1.6.2', false, true)];
    for (const branch of ['main', 'beta'])
      expect(releasePlan({ branch, version: '1.6.2', releases: draft })).toMatchObject({
        action: 'none',
        reason: expect.stringContaining('v1.6.2 is a draft'),
      });
    expect(releasePlan({ branch: 'development', version: '1.6.2', releases })).toMatchObject({
      action: 'none',
    });
  });

  it('gives a beta’s latest.json its stable notes and keeps its packages', () => {
    const repo = 'Ports-Interactive/agent-studio';
    const url = `https://github.com/${repo}/releases/download/v1.6.1/Agent-Studio_1.6.1_x64-setup.exe`;
    const beta = {
      version: '1.6.1',
      notes: 'Fixed\n- A fix',
      pub_date: '2026-12-07T10:00:00Z',
      platforms: { 'windows-x86_64': { signature: 'c2lnbmF0dXJl', url } },
    };
    const notes = ' Version 1.6.1\n\nFixed\n- A fix\n';
    expect(promotedManifest(beta, { version: '1.6.1', repo, notes })).toEqual({
      ...beta,
      notes: 'Version 1.6.1\n\nFixed\n- A fix',
    });
    const long = promotedManifest(beta, { version: '1.6.1', repo, notes: 'x'.repeat(5000) });
    expect(long.notes).toHaveLength(4000);
    expect(() => promotedManifest(beta, { version: '1.6.2', repo, notes })).toThrow(
      'announces 1.6.1, not 1.6.2',
    );
    expect(() => promotedManifest(null, { version: '1.6.1', repo, notes })).toThrow('announces');
    for (const platforms of [
      {},
      { 'windows-x86_64': { signature: 'c2ln', url: 'https://example.com/setup.exe' } },
      { 'windows-x86_64': { signature: '', url } },
    ])
      expect(() =>
        promotedManifest({ ...beta, platforms }, { version: '1.6.1', repo, notes }),
      ).toThrow('does not serve the packages of v1.6.1');
  });
});
