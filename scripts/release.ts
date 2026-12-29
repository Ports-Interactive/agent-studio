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
//   node scripts/release.ts newest --repo <owner/name>
//                                                   Print the newest published version, betas
//                                                   included: what the beta feed serves (uses gh).
import { execFileSync } from 'node:child_process';
import { createHash, createPublicKey, verify } from 'node:crypto';
import {
  appendFileSync,
  copyFileSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  writeFileSync,
} from 'node:fs';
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
/** Which desktops a release has packages for. Each has the server the VPS runs. */
export type Systems = 'all' | 'windows';
/**
 * Which desktops the releases of this tree have packages for: the workflow builds these, and a
 * release holds nothing else. 2.0's native window was only used on Windows so far, so its releases
 * are betas for Windows, none of which becomes the stable release (docs/standards/releases.md).
 */
export const systems: Systems = 'windows';
const forWindows = new Set<Kind>(['nsis', 'msi', 'server']);
// Built package names and the updater manifest keys each one serves. A package with targets, or
// marked signed, is published with its signature for its version.
const kinds: {
  kind: Kind;
  pattern: RegExp;
  asset: (v: string) => string;
  targets: string[];
  signed?: boolean;
}[] = [
  {
    kind: 'nsis',
    pattern: /_x64-setup\.exe$/,
    asset: (v) => `Agent-Studio_${v}_x64-setup.exe`,
    targets: ['windows-x86_64', 'windows-x86_64-nsis'],
  },
  {
    kind: 'msi',
    pattern: /_x64_en-US\.msi$/,
    asset: (v) => `Agent-Studio_${v}_x64_en-US.msi`,
    targets: ['windows-x86_64-msi'],
  },
  {
    // Distribution packages cannot replace themselves, so only the AppImage updates on Linux.
    kind: 'appimage',
    pattern: /_amd64\.AppImage$/,
    asset: (v) => `Agent-Studio_${v}_amd64.AppImage`,
    targets: ['linux-x86_64-appimage'],
  },
  {
    kind: 'deb',
    pattern: /_amd64\.deb$/,
    asset: (v) => `Agent-Studio_${v}_amd64.deb`,
    targets: [],
  },
  {
    kind: 'dmg',
    pattern: /_universal\.dmg$/,
    asset: (v) => `Agent-Studio_${v}_universal.dmg`,
    targets: [],
  },
  {
    // The universal archive serves both Mac architectures.
    kind: 'app',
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
 * version, and copies the release assets and latest.json into `output`. `systems` says which
 * packages have to be there: all of them, unless it names fewer. A job that built some of them
 * checks its own with `only`.
 */
export function stageAssets(options: {
  input: string;
  output: string;
  repo: string;
  version: string;
  publicKey: string;
  notes: string;
  date?: Date;
  systems?: Systems;
  only?: string[];
}): Manifest {
  const { input, output, repo, version, publicKey, systems = 'all', only } = options;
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
  const held = kinds.filter(({ kind }) => systems === 'all' || forWindows.has(kind));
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
  return { ...(manifest as Manifest), notes: manifestNotes(options.notes) };
}

/** A GitHub release as the release workflow reads it. */
export type PublishedRelease = { tag: string; prerelease: boolean; draft: boolean };

/** What a push to a release branch publishes. See releasePlan. */
export type ReleasePlan =
  | { action: 'publish'; channel: 'beta' | 'stable'; since?: string }
  | { action: 'promote'; since: string }
  | { action: 'try' }
  | { action: 'none'; reason: string };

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
 * pre-release, which only the Beta channel installs. Main publishes a new stable release or,
 * when `version` is already a beta and `sameFiles` says this commit holds its files, makes that
 * beta the stable release as it is, without building again. Versions only go up: a beta must be
 * newer than every release, and a stable release newer than the last stable one. A version whose
 * `systems` are not all is never the stable release, which updates every copy. Run by hand
 * (`manual`) on another branch, its packages are built and checked, and nothing is published.
 */
export function releasePlan(facts: {
  branch: string;
  version: string;
  releases: PublishedRelease[];
  sameFiles?: boolean;
  systems?: Systems;
  manual?: boolean;
}): ReleasePlan {
  const { branch, version, releases, systems = 'all' } = facts;
  const tag = `v${version}`;
  const existing = releases.find((release) => release.tag === tag);
  const stable = newestStable(releases);
  const since = stable && compareVersions(stable, version) < 0 ? stable : undefined;
  if (branch !== 'beta' && branch !== 'main')
    return facts.manual
      ? { action: 'try' }
      : { action: 'none', reason: 'Only main and beta publish releases.' };
  if (branch === 'main' && systems !== 'all')
    return {
      action: 'none',
      reason: `${version} has no packages for macOS and Linux desktops, so it can only be a beta: a stable release updates every copy. Push it to beta.`,
    };
  if (existing?.draft)
    return { action: 'none', reason: `${tag} is a draft on GitHub. Publish or delete it first.` };
  if (branch === 'beta') {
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

/** Every release of `repo` on GitHub, drafts only for a token that can push. */
function publishedReleases(root: string, repo: string): PublishedRelease[] {
  checkRepo(repo);
  const lines = run(
    root,
    'gh',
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
    const releases = publishedReleases(root, values.repo);
    const existing = releases.find((release) => release.tag === `v${version}`);
    // A beta becomes the stable release only from the very files it was built from.
    const betaFiles = () =>
      run(
        root,
        'gh',
        'api',
        `repos/${values.repo}/commits/v${version}`,
        '--jq',
        '.commit.tree.sha',
      );
    const sameFiles =
      !!existing?.prerelease &&
      !existing.draft &&
      betaFiles() === run(root, 'git', 'rev-parse', 'HEAD^{tree}');
    const { branch, manual } = values;
    const plan = releasePlan({ branch, version, releases, sameFiles, systems, manual });
    const outputs = {
      action: plan.action,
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
    if (plan.action === 'none') return console.log(`::warning::${plan.reason}`);
    if (plan.action === 'try')
      return console.log(`Build and check the packages of ${version}. Nothing is published.`);
    return console.log(
      plan.action === 'promote'
        ? `Make the ${version} beta the stable release.`
        : `Publish ${version} as a ${plan.channel} release.`,
    );
  }
  if (command === 'newest') {
    const { values } = parseArgs({ args: rest, options: { repo: { type: 'string' } } });
    if (!values.repo) throw new Error('Pass --repo.');
    const newest = newestRelease(publishedReleases(root, values.repo));
    if (!newest) throw new Error('No release is published yet.');
    return console.log(newest);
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
    'Usage: node scripts/release.ts version [x.y.z|patch|minor|major] | notes | assets | plan | promote | newest …',
  );
}

if (process.argv[1] && resolve(process.argv[1]) === resolve(import.meta.filename)) {
  main(process.argv.slice(2)).catch((error: unknown) => {
    console.error(error instanceof Error ? error.message : error);
    process.exitCode = 1;
  });
}
