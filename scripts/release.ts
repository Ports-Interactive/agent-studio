// Release tooling for signed desktop updates. See docs/standards/releases.md.
//
//   node scripts/release.ts version                 Print the app version; fail if files disagree.
//   node scripts/release.ts version <x.y.z|patch|minor|major>
//                                                   Set the version in every manifest and add its
//                                                   CHANGELOG.md section from the commit subjects
//                                                   since the previous release tag.
//   node scripts/release.ts notes [--since <x.y.z>] Print the current version's release notes
//                                                   from CHANGELOG.md, and every version's after
//                                                   <x.y.z>, the stable release before it.
//   node scripts/release.ts assets --input <dir> --output <dir> --repo <owner/name> [--notes <file>]
//                                  [--only <kind,…>]
//                                                   Verify built packages and stage release assets
//                                                   with the updater's latest.json: all of them, or
//                                                   those one job built.
//   node scripts/release.ts plan --repo <owner/name> --branch <main|beta> [--manual]
//                                                   Decide what a push publishes: a beta, a stable
//                                                   release or a promoted beta (uses gh). Run by
//                                                   hand on another branch, nothing is published.
//   node scripts/release.ts promote --manifest <file> --repo <owner/name> --notes <file>
//                                                   Give a beta's latest.json its stable notes.
//   node scripts/release.ts join --manifest <file> --with <file> --repo <owner/name>
//                                                   Add the packages of another latest.json to that
//                                                   of a beta that is out.
//   node scripts/release.ts feed --repo <owner/name> --target <commit>
//                                                   Have the beta feed serve the newest published
//                                                   version, betas included (uses gh).
import { execFileSync } from 'node:child_process';
import { createHash, createPublicKey, verify } from 'node:crypto';
import {
  appendFileSync,
  copyFileSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join, resolve } from 'node:path';
import { parseArgs } from 'node:util';

type VersionFile = {
  path: string;
  // Each pattern captures the text before and after the version it replaces.
  patterns: RegExp[];
};

// Replace only the application's own entries, keeping each file's formatting.
const versionFiles: VersionFile[] = [
  { path: 'package.json', patterns: [/^(  "version": ")[^"]+(")/m] },
  {
    path: 'package-lock.json',
    patterns: [
      /^(  "version": ")[^"]+(")/m,
      /("packages": \{\s*"": \{\s*"name": "agent-studio",\s*"version": ")[^"]+(")/,
    ],
  },
  { path: 'src-tauri/tauri.conf.json', patterns: [/^(  "version": ")[^"]+(")/m] },
  // The window's crate, the core (src-tauri/core) and the server (src-tauri/server) share the
  // workspace's version, and a lock file that names another version fails `cargo build --locked`.
  {
    path: 'src-tauri/Cargo.toml',
    patterns: [/^(\[workspace\.package\]\r?\n(?:.*\r?\n)*?version = ")[^"]+(")/m],
  },
  {
    path: 'src-tauri/Cargo.lock',
    patterns: [
      /(\[\[package\]\]\r?\nname = "agent-studio"\r?\nversion = ")[^"]+(")/,
      /(\[\[package\]\]\r?\nname = "agent-studio-core"\r?\nversion = ")[^"]+(")/,
      /(\[\[package\]\]\r?\nname = "agent-studio-server"\r?\nversion = ")[^"]+(")/,
    ],
  },
  // The native window (docs/decisions/native-window.md) is a workspace of its own over the same
  // core.
  {
    path: 'native/Cargo.toml',
    patterns: [/^(\[package\]\r?\nname = "agent-studio-native"\r?\nversion = ")[^"]+(")/m],
  },
  {
    path: 'native/Cargo.lock',
    patterns: [
      /(\[\[package\]\]\r?\nname = "agent-studio-core"\r?\nversion = ")[^"]+(")/,
      /(\[\[package\]\]\r?\nname = "agent-studio-native"\r?\nversion = ")[^"]+(")/,
    ],
  },
];

/** MSI packages accept only numeric versions within these bounds. */
export function validVersion(version: string): boolean {
  const match = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.exec(version);
  return !!match && +match[1] <= 255 && +match[2] <= 255 && +match[3] <= 65535;
}

export function nextVersion(current: string, request: string): string {
  if (!validVersion(current)) throw new Error(`The current version ${current} is not x.y.z.`);
  const [major, minor, patch] = current.split('.').map(Number);
  const next =
    request === 'major'
      ? `${major + 1}.0.0`
      : request === 'minor'
        ? `${major}.${minor + 1}.0`
        : request === 'patch'
          ? `${major}.${minor}.${patch + 1}`
          : request;
  if (!validVersion(next))
    throw new Error(`Use x.y.z (at most 255.255.65535), patch, minor, or major, not ${request}.`);
  if (compareVersions(next, current) <= 0)
    throw new Error(`The new version ${next} must be greater than ${current}.`);
  return next;
}

export function compareVersions(a: string, b: string): number {
  const left = a.split('.').map(Number);
  const right = b.split('.').map(Number);
  for (let index = 0; index < 3; index++)
    if (left[index] !== right[index]) return left[index] - right[index];
  return 0;
}

/** Every manifest's application version; a mismatch means a partial bump. */
export function readVersions(root: string): Record<string, string[]> {
  return Object.fromEntries(
    versionFiles.map(({ path, patterns }) => {
      const text = readFileSync(join(root, path), 'utf8');
      return [
        path,
        patterns.map((pattern) => {
          const match = pattern.exec(text);
          if (!match) throw new Error(`Cannot find the app version in ${path}.`);
          return match[0].slice(match[1].length, match[0].length - match[2].length);
        }),
      ];
    }),
  );
}

export function currentVersion(root: string): string {
  const versions = [...new Set(Object.values(readVersions(root)).flat())];
  if (versions.length !== 1)
    throw new Error(
      `App versions disagree: ${JSON.stringify(readVersions(root))}. Run npm run release:version -- <x.y.z>.`,
    );
  return versions[0];
}

export function setVersion(root: string, version: string): void {
  if (!validVersion(version)) throw new Error(`Invalid version ${version}.`);
  // Read everything first so a missing entry changes nothing.
  const updated = versionFiles.map(({ path, patterns }) => {
    let text = readFileSync(join(root, path), 'utf8');
    for (const pattern of patterns) {
      if (!pattern.test(text)) throw new Error(`Cannot find the app version in ${path}.`);
      text = text.replace(pattern, (_, before: string, after: string) => before + version + after);
    }
    return [path, text] as const;
  });
  for (const [path, text] of updated) writeFileSync(join(root, path), text);
}

const ed25519Prefix = Buffer.from('302a300506032b6570032100', 'hex');

/**
 * Verifies a Tauri updater signature (minisign, as produced by `tauri build`) against the
 * configured public key, including the trusted comment, and returns its signed fields.
 */
export function verifySignature(
  data: Buffer,
  signature: string,
  publicKey: string,
): Record<string, string> {
  const keyLines = Buffer.from(publicKey, 'base64').toString('utf8').trim().split(/\r?\n/);
  const key = Buffer.from(keyLines[1] ?? '', 'base64');
  const lines = Buffer.from(signature.trim(), 'base64').toString('utf8').trim().split(/\r?\n/);
  const box = Buffer.from(lines[1] ?? '', 'base64');
  const comment = lines[2]?.startsWith('trusted comment: ')
    ? lines[2].slice('trusted comment: '.length)
    : undefined;
  const global = Buffer.from(lines[3] ?? '', 'base64');
  if (key.length !== 42 || key.subarray(0, 2).toString() !== 'Ed')
    throw new Error('The updater public key is not a minisign Ed25519 key.');
  if (box.length !== 74 || comment === undefined || global.length !== 64)
    throw new Error('The signature is not a minisign signature.');
  const algorithm = box.subarray(0, 2).toString();
  if (algorithm !== 'Ed' && algorithm !== 'ED')
    throw new Error('The signature uses an unknown algorithm.');
  if (!box.subarray(2, 10).equals(key.subarray(2, 10)))
    throw new Error('The package was signed with a different key than the app trusts.');
  const publicKeyObject = createPublicKey({
    key: Buffer.concat([ed25519Prefix, key.subarray(10)]),
    format: 'der',
    type: 'spki',
  });
  const message = algorithm === 'ED' ? createHash('blake2b512').update(data).digest() : data;
  const bytes = box.subarray(10);
  if (!verify(null, message, publicKeyObject, bytes))
    throw new Error('The package signature does not match its contents.');
  if (!verify(null, Buffer.concat([bytes, Buffer.from(comment)]), publicKeyObject, global))
    throw new Error('The signature’s trusted comment was modified.');
  return Object.fromEntries(
    comment.split('\t').map((field) => {
      const separator = field.indexOf(':');
      return [field.slice(0, separator), field.slice(separator + 1)];
    }),
  );
}

/** The Linux x86-64 server's release asset: a program on its own, with nothing to unpack. */
export const serverAsset = (version: string) => `Agent-Studio-Server_${version}_amd64`;

type Kind = 'nsis' | 'msi' | 'appimage' | 'deb' | 'dmg' | 'app' | 'server';
/** A desktop with packages of its own, and how a message names it. */
const desktops = { windows: 'Windows', macos: 'macOS', linux: 'Linux' };
export type System = keyof typeof desktops;
const everyDesktop = Object.keys(desktops) as System[];
/**
 * Which desktops the releases of this tree have packages for: the workflow builds these, and a
 * release holds nothing else but the server the VPS runs. 2.0's native window has never run on
 * Linux, so none of its releases becomes the stable one (docs/standards/releases.md).
 */
export const systems: System[] = ['windows', 'macos'];
// Built package names and the updater manifest keys each one serves. A package with targets, or
// marked signed, is published with its signature for its version.
const kinds: {
  kind: Kind;
  /** Whose it is. None for the server, which every release holds. */
  system?: System;
  pattern: RegExp;
  asset: (v: string) => string;
  targets: string[];
  signed?: boolean;
}[] = [
  {
    kind: 'nsis',
    system: 'windows',
    pattern: /_x64-setup\.exe$/,
    asset: (v) => `Agent-Studio_${v}_x64-setup.exe`,
    targets: ['windows-x86_64', 'windows-x86_64-nsis'],
  },
  {
    kind: 'msi',
    system: 'windows',
    pattern: /_x64_en-US\.msi$/,
    asset: (v) => `Agent-Studio_${v}_x64_en-US.msi`,
    targets: ['windows-x86_64-msi'],
  },
  {
    // Distribution packages cannot replace themselves, so only the AppImage updates on Linux.
    kind: 'appimage',
    system: 'linux',
    pattern: /_amd64\.AppImage$/,
    asset: (v) => `Agent-Studio_${v}_amd64.AppImage`,
    targets: ['linux-x86_64-appimage'],
  },
  {
    kind: 'deb',
    system: 'linux',
    pattern: /_amd64\.deb$/,
    asset: (v) => `Agent-Studio_${v}_amd64.deb`,
    targets: [],
  },
  {
    kind: 'dmg',
    system: 'macos',
    pattern: /_universal\.dmg$/,
    asset: (v) => `Agent-Studio_${v}_universal.dmg`,
    targets: [],
  },
  {
    // The universal archive serves both Mac architectures.
    kind: 'app',
    system: 'macos',
    pattern: /\.app\.tar\.gz$/,
    asset: (v) => `Agent-Studio_${v}_universal.app.tar.gz`,
    targets: ['darwin-x86_64', 'darwin-x86_64-app', 'darwin-aarch64', 'darwin-aarch64-app'],
  },
  {
    // The server built without a webview (src-tauri/server), which the VPS runs as its host
    // (docs/standards/vps.md). No installed app updates from it, but the VPS accepts it only signed
    // for its version, as it does the installer.
    kind: 'server',
    pattern: /^agent-studio-server$/,
    asset: serverAsset,
    targets: [],
    signed: true,
  },
];

function files(directory: string): string[] {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const path = join(directory, entry.name);
    return entry.isDirectory() ? files(path) : entry.isFile() ? [path] : [];
  });
}

export type Manifest = {
  version: string;
  notes: string;
  pub_date: string;
  platforms: Record<string, { signature: string; url: string }>;
};

/** The release notes latest.json carries, as many characters as the app shows. */
export const manifestNotesLimit = 4000;
const manifestNotes = (notes: string) => notes.trim().slice(0, manifestNotesLimit);

function checkRepo(repo: string): void {
  if (!/^[\w.-]+\/[\w.-]+$/.test(repo)) throw new Error(`Invalid repository ${repo}.`);
}

/**
 * Finds each platform package under `input`, verifies updater signatures and their signed
 * version, and copies the release assets and latest.json into `output`. Every package of the
 * desktops in `systems` has to be there, and those of all of them where that is left out. A job
 * that built some of them checks its own with `only`.
 */
export function stageAssets(options: {
  input: string;
  output: string;
  repo: string;
  version: string;
  publicKey: string;
  notes: string;
  date?: Date;
  systems?: System[];
  only?: string[];
}): Manifest {
  const { input, output, repo, version, publicKey, systems = everyDesktop, only } = options;
  checkRepo(repo);
  if (!validVersion(version)) throw new Error(`Invalid version ${version}.`);
  const found = files(input);
  const manifest: Manifest = {
    version,
    notes: manifestNotes(options.notes),
    pub_date: (options.date ?? new Date()).toISOString().replace(/\.\d{3}Z$/, 'Z'),
    platforms: {},
  };
  const staged: [string, string][] = [];
  const held = kinds.filter(({ system }) => !system || systems.includes(system));
  const expected = only ? held.filter(({ kind }) => only.includes(kind)) : held;
  if (only && (!only.length || expected.length !== only.length))
    throw new Error(`A release holds ${held.map(({ kind }) => kind).join(', ')}, not ${only}.`);
  for (const { kind, pattern, asset, targets, signed: required } of expected) {
    const matches = found.filter((path) => pattern.test(basename(path)));
    if (matches.length !== 1)
      throw new Error(`Expected one ${kind} package, found ${matches.length}.`);
    const [path] = matches;
    const name = asset(version);
    staged.push([path, name]);
    if (!targets.length && !required) continue;
    const signature = readFileSync(`${path}.sig`, 'utf8').trim();
    const signed = verifySignature(readFileSync(path), signature, publicKey);
    // The app requires the signed version to match the version this manifest announces.
    if (signed.version !== version)
      throw new Error(`The ${kind} package was signed for ${signed.version ?? 'no version'}.`);
    staged.push([`${path}.sig`, `${name}.sig`]);
    const url = `https://github.com/${repo}/releases/download/v${version}/${name}`;
    for (const target of targets) manifest.platforms[target] = { signature, url };
  }
  mkdirSync(output, { recursive: true });
  for (const [source, name] of staged) copyFileSync(source, join(output, name));
  writeFileSync(join(output, 'latest.json'), `${JSON.stringify(manifest, null, 2)}\n`);
  return manifest;
}

/**
 * A beta's latest.json as its stable release serves it: the same packages and signatures, with
 * the notes of what the update brings since the stable release before it.
 */
export function promotedManifest(
  value: unknown,
  options: { version: string; repo: string; notes: string },
): Manifest {
  const { version, repo } = options;
  checkRepo(repo);
  return { ...served(value, version, repo), notes: manifestNotes(options.notes) };
}

/** A latest.json that serves packages of this very version, from its own release. */
function served(value: unknown, version: string, repo: string): Manifest {
  const manifest = value as Partial<Manifest> | null;
  if (manifest?.version !== version)
    throw new Error(`The manifest announces ${String(manifest?.version)}, not ${version}.`);
  const base = `https://github.com/${repo}/releases/download/v${version}/`;
  const platforms = Object.values(manifest.platforms ?? {});
  if (
    !platforms.length ||
    platforms.some(
      (entry) =>
        typeof entry?.signature !== 'string' ||
        !entry.signature ||
        typeof entry.url !== 'string' ||
        !entry.url.startsWith(base),
    )
  )
    throw new Error(`The manifest does not serve the packages of v${version}.`);
  return manifest as Manifest;
}

/**
 * A beta's latest.json with packages that were built after it came out, as a Mac's are. What it
 * serves already stays as it is, since installed apps may have it: only the very same may come again.
 */
export function joinedManifest(
  published: unknown,
  added: unknown,
  options: { version: string; repo: string },
): Manifest {
  const { version, repo } = options;
  checkRepo(repo);
  const out = served(published, version, repo);
  const more = served(added, version, repo);
  for (const [target, { signature, url }] of Object.entries(more.platforms)) {
    const there = out.platforms[target];
    if (there && (there.signature !== signature || there.url !== url))
      throw new Error(
        `v${version} serves ${target} already, and no package that is out is replaced.`,
      );
  }
  return { ...out, platforms: { ...out.platforms, ...more.platforms } };
}

/** A GitHub release as the release workflow reads it. */
export type PublishedRelease = { tag: string; prerelease: boolean; draft: boolean };

/** What a push to a release branch publishes. See releasePlan. */
export type ReleasePlan =
  | { action: 'publish'; channel: 'beta' | 'stable'; since?: string }
  | { action: 'promote'; since: string }
  | { action: 'try' }
  /** `done`: this very commit's files are out already. */
  | { action: 'none'; reason: string; done?: boolean };

function highest(releases: PublishedRelease[]): string | undefined {
  let best: string | undefined;
  for (const { tag } of releases) {
    const version = tag.slice(1);
    if (
      tag.startsWith('v') &&
      validVersion(version) &&
      (!best || compareVersions(version, best) > 0)
    )
      best = version;
  }
  return best;
}

/** The newest version published, betas included: what the beta feed serves. */
export function newestRelease(releases: PublishedRelease[]): string | undefined {
  return highest(releases.filter((release) => !release.draft));
}

/** The newest stable version: GitHub's latest release, which the workflow always marks. */
export function newestStable(releases: PublishedRelease[]): string | undefined {
  return highest(releases.filter((release) => !release.draft && !release.prerelease));
}

const bump = 'Bump the version with npm run release:version -- patch to publish an update.';

/**
 * What a push to `branch` publishes at `version`. Beta publishes a new version as a
 * pre-release, which only the Beta channel installs, unless it is out already. Main publishes a new stable release or,
 * when `version` is already a beta and `sameFiles` says this commit holds its files, makes that
 * beta the stable release as it is, without building again. Versions only go up: a beta must be
 * newer than every release, and a stable release newer than the last stable one. A version that
 * lacks a desktop's packages (`systems`) is never the stable release, which updates every copy.
 * Run by hand (`manual`) on another branch, its packages are built and checked, and nothing is
 * published.
 */
export function releasePlan(facts: {
  branch: string;
  version: string;
  releases: PublishedRelease[];
  sameFiles?: boolean;
  systems?: System[];
  manual?: boolean;
}): ReleasePlan {
  const { branch, version, releases, systems = everyDesktop } = facts;
  const tag = `v${version}`;
  const existing = releases.find((release) => release.tag === tag);
  const stable = newestStable(releases);
  const since = stable && compareVersions(stable, version) < 0 ? stable : undefined;
  if (branch !== 'beta' && branch !== 'main')
    return facts.manual
      ? { action: 'try' }
      : { action: 'none', reason: 'Only main and beta publish releases.' };
  const without = everyDesktop.filter((system) => !systems.includes(system));
  if (branch === 'main' && without.length)
    return {
      action: 'none',
      reason: `${version} has no packages for ${without.map((system) => desktops[system]).join(' and ')} desktops, so it can only be a beta: a stable release updates every copy. Push it to beta.`,
    };
  if (existing?.draft)
    return { action: 'none', reason: `${tag} is a draft on GitHub. Publish or delete it first.` };
  if (branch === 'beta') {
    // A beta is out before its branch says so (scripts/release/publish.ts).
    if (existing?.prerelease && facts.sameFiles)
      return { action: 'none', reason: `${tag} is published, from these very files.`, done: true };
    if (existing) return { action: 'none', reason: `${tag} is already published. ${bump}` };
    const newest = newestRelease(releases);
    if (newest && compareVersions(version, newest) <= 0)
      return {
        action: 'none',
        reason: `${version} is not newer than ${newest}, so no copy would install it. ${bump}`,
      };
    return { action: 'publish', channel: 'beta' };
  }
  if (existing?.prerelease) {
    if (!since)
      return {
        action: 'none',
        reason: `The ${version} beta is not newer than the stable ${stable}. ${bump}`,
      };
    if (!facts.sameFiles)
      return {
        action: 'none',
        reason: `The ${version} beta was built from other files. Push beta to main as it is to make it stable, or bump the version with npm run release:version -- patch.`,
      };
    return { action: 'promote', since };
  }
  if (existing) return { action: 'none', reason: `${tag} is already released. ${bump}` };
  if (stable && !since)
    return { action: 'none', reason: `${version} is not newer than the stable ${stable}. ${bump}` };
  return { action: 'publish', channel: 'stable', since };
}

/**
 * Whether the Mac's package is to be built: with a version that comes out or is tried, and for a
 * beta of this very commit that is out and lacks it, as when GitHub had no Mac for days. `serves`
 * are the targets of that beta's latest.json, or none where it cannot be read.
 */
export function macIsDue(facts: {
  plan: ReleasePlan;
  branch: string;
  published?: { prerelease: boolean; draft: boolean; sameCommit: boolean; serves: string[] };
  systems: System[];
}): boolean {
  const { plan, branch, published, systems } = facts;
  if (!systems.includes('macos')) return false;
  if (plan.action !== 'none') return plan.action !== 'promote';
  return (
    branch === 'beta' &&
    !!published?.prerelease &&
    !published.draft &&
    published.sameCommit &&
    !published.serves.some((target) => target.startsWith('darwin'))
  );
}

// The VPS updater installs this file without the app's source, so only the commands that use
// the changelog load it.
const changelog = () => import('../src/lib/changelog.ts');

/** The local date, as CHANGELOG.md writes it. */
function today(): string {
  const now = new Date();
  const pad = (value: number) => String(value).padStart(2, '0');
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}

const run = (root: string, command: string, ...args: string[]) =>
  execFileSync(command, args, { cwd: root, encoding: 'utf8' }).trim();

/** GitHub's CLI, and a file of this computer as that knows it. */
export type GitHub = { run: (...args: string[]) => string; path: (file: string) => string };

/** GitHub's CLI as it is signed in here: this system's own or, where Windows has none, that of its WSL. */
export function github(root: string): GitHub {
  try {
    execFileSync('gh', ['--version'], { stdio: 'ignore' });
  } catch (error) {
    if (process.platform !== 'win32' || (error as NodeJS.ErrnoException).code !== 'ENOENT')
      throw error;
    return {
      run: (...args) =>
        run(root, 'wsl.exe', '--exec', 'bash', '-lc', 'exec gh "$@"', 'gh', ...args),
      path: (file) =>
        resolve(file)
          .replace(/^([A-Z]):/i, (_, drive: string) => `/mnt/${drive.toLowerCase()}`)
          .replaceAll('\\', '/'),
    };
  }
  return { run: (...args) => run(root, 'gh', ...args), path: (file) => file };
}

/** Every release of `repo` on GitHub, drafts only for a token that can push. */
export function publishedReleases(gh: GitHub, repo: string): PublishedRelease[] {
  checkRepo(repo);
  const lines = gh.run(
    'api',
    '--paginate',
    `repos/${repo}/releases?per_page=100`,
    '--jq',
    '.[] | [.tag_name, .prerelease, .draft] | @tsv',
  );
  return lines
    .split('\n')
    .filter(Boolean)
    .map((line) => {
      const [tag, prerelease, draft] = line.split('\t');
      return { tag, prerelease: prerelease === 'true', draft: draft === 'true' };
    });
}

/** The targets a release's latest.json names, or none where there is no such file. */
function servedTargets(gh: GitHub, repo: string, version: string): string[] {
  const args = ['--repo', repo, '--pattern', 'latest.json', '--output', '-'];
  try {
    const manifest = JSON.parse(gh.run('release', 'download', `v${version}`, ...args));
    return Object.keys((manifest as Manifest).platforms);
  } catch {
    return [];
  }
}

/**
 * Has the beta feed serve the newest release, beta or stable, and answers its version. Copies on the
 * Beta channel read that from the latest.json of one fixed pre-release, the only thing published that
 * is ever replaced, but for a beta's own one as its Mac's package joins it. Its tag is never `beta`,
 * the branch's name, or Git could not tell the two apart.
 * It takes that release's own latest.json, whoever published it. `target` is where the fixed one is
 * tagged should it not be there.
 */
export function serveNewest(gh: GitHub, repo: string, target: string): string {
  const feed = 'beta-channel';
  const here = ['--repo', repo];
  /** The latest.json of the release `tag`. */
  const manifest = (tag: string) => {
    const folder = mkdtempSync(join(tmpdir(), 'beta-feed-'));
    try {
      const into = ['--pattern', 'latest.json', '--dir', gh.path(folder)];
      gh.run('release', 'download', tag, ...into, ...here);
      return readFileSync(join(folder, 'latest.json'));
    } finally {
      rmSync(folder, { recursive: true, force: true });
    }
  };
  const newest = () => {
    const releases = publishedReleases(gh, repo);
    const version = newestRelease(releases);
    if (!version) throw new Error('No release is published yet.');
    return { version, feeds: releases.some(({ tag }) => tag === feed) };
  };
  let { version, feeds } = newest();
  if (!feeds) {
    const notes =
      'Agent Studio copies on the Beta channel read the newest release, beta or stable, from this release’s latest.json.';
    const about = ['--title', 'Beta channel', '--notes', notes, '--target', target];
    gh.run('release', 'create', feed, ...about, '--prerelease', '--latest=false', ...here);
  }
  for (;;) {
    const wanted = manifest(`v${version}`);
    const files = gh.run('api', `repos/${repo}/releases/tags/${feed}`, '--jq', '.assets[].name');
    if (!files.split('\n').includes('latest.json') || !manifest(feed).equals(wanted)) {
      const folder = mkdtempSync(join(tmpdir(), 'beta-feed-'));
      writeFileSync(join(folder, 'latest.json'), wanted);
      try {
        const file = gh.path(join(folder, 'latest.json'));
        gh.run('release', 'upload', feed, file, '--clobber', ...here);
      } finally {
        rmSync(folder, { recursive: true, force: true });
      }
    }
    // Another may have served a newer one meanwhile, or this one with its Mac's package, which this
    // took the place of.
    const now = newest().version;
    if (now === version && manifest(`v${version}`).equals(wanted)) return version;
    version = now;
  }
}

/** Commit subjects since the latest release tag, oldest last. */
function commitSubjects(root: string): string[] {
  const git = (...args: string[]) => run(root, 'git', ...args);
  let tag: string;
  try {
    tag = git('describe', '--tags', '--abbrev=0', '--match', 'v*');
  } catch {
    throw new Error(
      'Cannot find the previous release tag. Run git fetch --tags, or add the new version to CHANGELOG.md first.',
    );
  }
  return git('log', '--no-merges', '--format=%s', `${tag}..HEAD`).split('\n').filter(Boolean);
}

async function main(argv: string[]) {
  const root = resolve(import.meta.dirname, '..');
  const [command, ...rest] = argv;
  if (command === 'version') {
    const current = currentVersion(root);
    if (!rest[0]) return console.log(current);
    const next = nextVersion(current, rest[0]);
    const path = join(root, 'CHANGELOG.md');
    const text = readFileSync(path, 'utf8');
    // Prepared first, so a changelog problem leaves every file unchanged.
    const updated = (await changelog()).withRelease(text, next, today(), () =>
      commitSubjects(root),
    );
    setVersion(root, next);
    if (updated !== text) writeFileSync(path, updated);
    console.log(next);
    return console.log(
      updated === text
        ? `CHANGELOG.md already lists ${next}.`
        : `Added ${next} to CHANGELOG.md from the commits since the last release. Edit it before committing.`,
    );
  }
  if (command === 'notes') {
    const { values } = parseArgs({ args: rest, options: { since: { type: 'string' } } });
    if (values.since && !validVersion(values.since))
      throw new Error(`Invalid version ${values.since}.`);
    const { parseChangelog, updateNotes } = await changelog();
    const releases = parseChangelog(readFileSync(join(root, 'CHANGELOG.md'), 'utf8'));
    return console.log(
      updateNotes(releases, currentVersion(root), values.since || undefined, manifestNotesLimit),
    );
  }
  if (command === 'plan') {
    const { values } = parseArgs({
      args: rest,
      options: {
        repo: { type: 'string' },
        branch: { type: 'string' },
        manual: { type: 'boolean', default: false },
      },
    });
    if (!values.repo || !values.branch) throw new Error('Pass --repo and --branch.');
    const version = currentVersion(root);
    const gh = github(root);
    const releases = publishedReleases(gh, values.repo);
    const existing = releases.find((release) => release.tag === `v${version}`);
    // A beta becomes the stable release only from the very files it was built from.
    const betaFiles = () =>
      gh.run('api', `repos/${values.repo}/commits/v${version}`, '--jq', '.commit.tree.sha');
    const sameFiles =
      !!existing?.prerelease &&
      !existing.draft &&
      betaFiles() === run(root, 'git', 'rev-parse', 'HEAD^{tree}');
    const { branch, manual } = values;
    const plan = releasePlan({ branch, version, releases, sameFiles, systems, manual });
    const commit = () => gh.run('api', `repos/${values.repo}/commits/v${version}`, '--jq', '.sha');
    const published = existing && {
      ...existing,
      sameCommit: commit() === run(root, 'git', 'rev-parse', 'HEAD'),
      serves: servedTargets(gh, values.repo, version),
    };
    const mac = macIsDue({ plan, branch, published, systems });
    const outputs = {
      action: plan.action,
      mac: String(mac),
      version,
      channel: plan.action === 'publish' ? plan.channel : plan.action === 'promote' ? 'stable' : '',
      since: 'since' in plan ? (plan.since ?? '') : '',
    };
    if (process.env.GITHUB_OUTPUT)
      appendFileSync(
        process.env.GITHUB_OUTPUT,
        Object.entries(outputs)
          .map(([key, value]) => `${key}=${value}\n`)
          .join(''),
      );
    if (plan.action === 'none' && mac)
      return console.log(`Add the Mac's package to the ${version} beta, which lacks it.`);
    if (plan.action === 'none')
      return console.log(plan.done ? plan.reason : `::warning::${plan.reason}`);
    if (plan.action === 'try')
      return console.log(`Build and check the packages of ${version}. Nothing is published.`);
    return console.log(
      plan.action === 'promote'
        ? `Make the ${version} beta the stable release.`
        : `Publish ${version} as a ${plan.channel} release.`,
    );
  }
  if (command === 'feed') {
    const { values } = parseArgs({
      args: rest,
      options: { repo: { type: 'string' }, target: { type: 'string' } },
    });
    if (!values.repo || !values.target) throw new Error('Pass --repo and --target.');
    return console.log(
      `The beta feed serves ${serveNewest(github(root), values.repo, values.target)}.`,
    );
  }
  if (command === 'promote') {
    const { values } = parseArgs({
      args: rest,
      options: {
        manifest: { type: 'string' },
        repo: { type: 'string' },
        notes: { type: 'string' },
      },
    });
    if (!values.manifest || !values.repo || !values.notes)
      throw new Error('Pass --manifest, --repo, and --notes.');
    const manifest = promotedManifest(JSON.parse(readFileSync(values.manifest, 'utf8')), {
      version: currentVersion(root),
      repo: values.repo,
      notes: readFileSync(values.notes, 'utf8'),
    });
    writeFileSync(values.manifest, `${JSON.stringify(manifest, null, 2)}\n`);
    return console.log(`Gave the ${manifest.version} manifest its stable notes.`);
  }
  if (command === 'join') {
    const { values } = parseArgs({
      args: rest,
      options: {
        manifest: { type: 'string' },
        with: { type: 'string' },
        repo: { type: 'string' },
      },
    });
    if (!values.manifest || !values.with || !values.repo)
      throw new Error('Pass --manifest, --with, and --repo.');
    const [published, added] = [values.manifest, values.with].map((file) =>
      JSON.parse(readFileSync(file, 'utf8')),
    );
    const version = currentVersion(root);
    const manifest = joinedManifest(published, added, { version, repo: values.repo });
    writeFileSync(values.manifest, `${JSON.stringify(manifest, null, 2)}\n`);
    return console.log(`${version} serves ${Object.keys(manifest.platforms).join(', ')}.`);
  }
  if (command === 'assets') {
    const { values } = parseArgs({
      args: rest,
      options: {
        input: { type: 'string' },
        output: { type: 'string' },
        repo: { type: 'string' },
        notes: { type: 'string' },
        only: { type: 'string' },
      },
    });
    if (!values.input || !values.output || !values.repo)
      throw new Error('Pass --input, --output, and --repo.');
    const config = JSON.parse(readFileSync(join(root, 'src-tauri/tauri.conf.json'), 'utf8'));
    const manifest = stageAssets({
      input: values.input,
      output: values.output,
      repo: values.repo,
      version: currentVersion(root),
      publicKey: config.plugins.updater.pubkey,
      notes: values.notes ? readFileSync(values.notes, 'utf8') : '',
      systems,
      only: values.only?.split(','),
    });
    return console.log(`Staged ${Object.keys(manifest.platforms).length} updater targets.`);
  }
  throw new Error(
    'Usage: node scripts/release.ts version [x.y.z|patch|minor|major] | notes | assets | plan | promote | join | feed …',
  );
}

if (process.argv[1] && resolve(process.argv[1]) === resolve(import.meta.filename)) {
  main(process.argv.slice(2)).catch((error: unknown) => {
    console.error(error instanceof Error ? error.message : error);
    process.exitCode = 1;
  });
}
