// The GPUI fork of the native app (docs/MIGRATION-2.0.md, ticket 1; native/FORK.md).
//
// native/vendor is the tree of a history of its own, kept inside this repository's: its first
// commit holds the crates as crates.io publishes them, and each commit after it one change Agent
// Studio makes to them. Moving to a new GPUI is therefore a rebase of those commits onto the new
// release's crates. native/gpui-fork.json names the release, that first commit and the last one,
// and each commit here that takes a new state of the fork has the fork's as a second parent, so a
// clone holds the whole history.
//
//   node scripts/gpui-fork.mjs log               List the changes, a commit each.
//   node scripts/gpui-fork.mjs check             Fail unless native/vendor is the fork's last commit.
//   node scripts/gpui-fork.mjs commit -m <text>  What was edited in native/vendor becomes the fork's
//                                                next change, committed on this branch.
//   node scripts/gpui-fork.mjs open <folder>     A worktree of the fork, to rework its commits.
//   node scripts/gpui-fork.mjs take <commit>     native/vendor becomes that commit's crates.
//   node scripts/gpui-fork.mjs update <version> [--from <folder>] [--in <folder>]
//                                                Rebase the changes onto that release's crates, or
//                                                onto those a folder holds, in a worktree of its own.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { gunzipSync } from 'node:zlib';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const vendor = 'native/vendor';
const record = 'native/gpui-fork.json';

/** The crates the fork holds: GPUI itself, and what draws and hosts it on each system. */
export const crates = [
  'gpui',
  'gpui_platform_apple',
  'gpui_platform_macos',
  'gpui_platform_windows',
  'gpui_renderer_d3d11',
  'gpui_renderer_wgpu',
];

/** What a published crate holds that nothing here builds. */
const left = new Set([
  '.cargo-ok',
  '.cargo_vcs_info.json',
  'Cargo.lock',
  'Cargo.toml.orig',
  'benches',
  'docs',
  'examples',
  'test_fonts',
  'tests',
]);

/** A manifest without the targets whose files were left out. */
export function manifest(text) {
  return text
    .split(/^(?=\[)/m)
    .filter((table) => !/^\[\[(?:bench|example|test)\]\]/.test(table))
    .join('');
}

function git(args, { input, env, cwd = root, inherit = false } = {}) {
  const output = execFileSync('git', args, {
    cwd,
    input,
    env: { ...process.env, ...env },
    encoding: 'utf8',
    maxBuffer: 1 << 30,
    stdio: inherit ? 'inherit' : ['pipe', 'pipe', 'inherit'],
  });
  return inherit ? '' : output.trim();
}

const read = () => JSON.parse(readFileSync(join(root, record), 'utf8'));
const written = (state) => `${JSON.stringify(state, null, 2)}\n`;

/** The tree of a folder's files as they are, whatever line endings this checkout converts. */
function treeOf(folder) {
  const index = join(mkdtempSync(join(tmpdir(), 'gpui-fork-')), 'index');
  const env = { GIT_INDEX_FILE: index, GIT_WORK_TREE: folder, GIT_DIR: gitDir() };
  try {
    git(['-c', 'core.autocrlf=false', '-c', 'core.safecrlf=false', 'add', '-Af', '.'], {
      env,
      cwd: folder,
    });
    return git(['write-tree'], { env, cwd: folder });
  } finally {
    rmSync(dirname(index), { recursive: true, force: true });
  }
}
const gitDir = () => resolve(root, git(['rev-parse', '--git-dir']));

/** The files of a tar archive, by path. Crates hold plain files alone. */
export function untar(bytes) {
  const files = new Map();
  const text = (from, length) =>
    bytes
      .subarray(from, from + length)
      .toString('utf8')
      .replace(/\0.*$/s, '');
  let long;
  for (let at = 0; at + 512 <= bytes.length && bytes[at];) {
    const size = parseInt(text(at + 124, 12).trim() || '0', 8);
    const kind = String.fromCharCode(bytes[at + 156]);
    const prefix = text(at + 345, 155);
    const name = long ?? (prefix ? `${prefix}/${text(at, 100)}` : text(at, 100));
    const body = bytes.subarray(at + 512, at + 512 + size);
    long = undefined;
    if (kind === 'L') long = body.toString('utf8').replace(/\0.*$/s, '');
    else if (kind === '0' || kind === '\0') files.set(name, body);
    else if (kind !== '5' && kind !== 'x' && kind !== 'g')
      throw new Error(`${name} is no plain file (${kind}).`);
    at += 512 + Math.ceil(size / 512) * 512;
  }
  return files;
}

/** Writes one crate of a release as the fork holds it, checked against the registry's digest. */
async function fetchCrate(name, version, into) {
  const headers = { 'user-agent': 'cargo-vendor' };
  const index = await fetch(
    `https://index.crates.io/${name.slice(0, 2)}/${name.slice(2, 4)}/${name}`,
    { headers },
  );
  if (!index.ok) throw new Error(`The registry has no ${name}: ${index.status}.`);
  const entry = (await index.text())
    .split('\n')
    .filter(Boolean)
    .map((line) => JSON.parse(line))
    .find((line) => line.vers === version);
  if (!entry) throw new Error(`The registry has no ${name} ${version}.`);
  const answer = await fetch(`https://static.crates.io/crates/${name}/${name}-${version}.crate`, {
    headers,
  });
  if (!answer.ok) throw new Error(`Could not download ${name} ${version}: ${answer.status}.`);
  const bytes = Buffer.from(await answer.arrayBuffer());
  if (createHash('sha256').update(bytes).digest('hex') !== entry.cksum)
    throw new Error(`${name} ${version} is not what the registry lists.`);
  for (const [path, body] of untar(gunzipSync(bytes))) {
    const [, ...rest] = path.split('/');
    write(into, name, rest, body);
  }
}

function write(into, name, path, body) {
  if (!path.length || left.has(path[0])) return;
  if (path.includes('..')) throw new Error(`${path.join('/')} leaves its crate.`);
  const file = join(into, name, ...path);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, path.join('/') === 'Cargo.toml' ? manifest(body.toString('utf8')) : body);
}

/** A file as it is published, whose lines a checkout on Windows may have ended its own way. */
function asPublished(bytes) {
  return bytes.includes(0) ? bytes : bytes.toString('utf8').replaceAll('\r\n', '\n');
}

/** Copies the crates a folder holds, such as a checkout of GPUI's `crates`. */
function copyCrates(from, into) {
  for (const name of crates) {
    const source = join(from, name);
    if (!existsSync(source)) {
      console.warn(`${from} has no ${name}, which stays out.`);
      continue;
    }
    for (const entry of readdirSync(source, { withFileTypes: true, recursive: true })) {
      const file = join(entry.parentPath, entry.name);
      if (entry.isFile())
        write(into, name, relative(source, file).split(sep), asPublished(readFileSync(file)));
    }
  }
}

/** Commits the crates of a release, on nothing: the first commit of the fork's history. */
async function publishedCommit(version, from) {
  const folder = mkdtempSync(join(tmpdir(), 'gpui-crates-'));
  try {
    if (from) copyCrates(resolve(from), folder);
    else await Promise.all(crates.map((name) => fetchCrate(name, version, folder)));
    // Bytes as they are published, on checkouts that convert line endings too.
    writeFileSync(join(folder, '.gitattributes'), '* -text\n');
    return git(['commit-tree', treeOf(folder)], {
      input:
        `GPUI ${version}, as published\n\n` +
        'The crates as crates.io has them, without their tests, benches, examples and docs.\n',
    });
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

/** Commits, on this branch, the fork as `tip` has it, whatever else is staged or edited. */
function take(tip, state, subject) {
  const next = { ...state, tip: git(['rev-parse', `${tip}^{commit}`]) };
  next.published = git(['rev-list', '--max-parents=0', next.tip]).split('\n').at(-1);
  const head = git(['rev-parse', 'HEAD']);
  const index = join(mkdtempSync(join(tmpdir(), 'gpui-fork-')), 'index');
  const env = { GIT_INDEX_FILE: index };
  let commit;
  try {
    git(['read-tree', 'HEAD'], { env });
    git(['rm', '-rq', '--cached', '--ignore-unmatch', '--', vendor], { env });
    git(['read-tree', `--prefix=${vendor}/`, next.tip], { env });
    const blob = git(['hash-object', '-w', '--stdin'], { input: written(next) });
    git(['update-index', '--add', '--cacheinfo', `100644,${blob},${record}`], { env });
    commit = git(['commit-tree', git(['write-tree'], { env }), '-p', head, '-p', next.tip], {
      input: `${subject}\n`,
    });
  } finally {
    rmSync(dirname(index), { recursive: true, force: true });
  }
  git(['update-ref', '-m', 'gpui fork', 'HEAD', commit, head]);
  // The files here follow, those of the fork alone.
  git(['reset', '-q', '--', vendor, record]);
  rmSync(join(root, vendor), { recursive: true, force: true });
  git(['checkout', '-q', '--', vendor, record]);
  console.log(`${commit.slice(0, 8)} ${subject}`);
}

function changes({ published, tip }) {
  return git(['log', '--reverse', '--format=%h %s', '--shortstat', `${published}..${tip}`]);
}

function check() {
  const state = read();
  const expected = git(['rev-parse', `${state.tip}^{tree}`]);
  const found = treeOf(join(root, vendor));
  if (found === expected) return true;
  console.error(git(['diff', '--stat', expected, found]));
  console.error(`${vendor} differs from the fork's last commit, ${state.tip.slice(0, 8)}.`);
  return false;
}

const option = (args, name) => {
  const at = args.indexOf(name);
  return at < 0 ? undefined : args[at + 1];
};

async function main([action, ...args]) {
  if (action === 'log') return console.log(changes(read()));
  if (action === 'check') {
    if (!check()) process.exitCode = 1;
    return;
  }
  if (action === 'commit') {
    const message = option(args, '-m');
    if (!message) throw new Error('Say what the change does: -m "<text>".');
    const state = read();
    const tree = treeOf(join(root, vendor));
    if (tree === git(['rev-parse', `${state.tip}^{tree}`]))
      throw new Error(`Nothing changed in ${vendor}.`);
    const tip = git(['commit-tree', tree, '-p', state.tip], { input: `${message}\n` });
    return take(tip, state, `native: the GPUI fork takes "${message.split('\n')[0]}"`);
  }
  if (action === 'open') {
    if (!args[0]) throw new Error('Name the folder to open the fork in.');
    git(['worktree', 'add', '--detach', resolve(args[0]), read().tip], { inherit: true });
    return;
  }
  if (action === 'take') {
    if (!args[0]) throw new Error('Name the commit to take.');
    const state = existsSync(join(root, record)) ? read() : { version: option(args, '--version') };
    if (!state.version) throw new Error('Name the release it stands on: --version <x.y.z>.');
    const version = option(args, '--version') ?? state.version;
    return take(
      args[0],
      { ...state, version },
      `native: the GPUI fork as of ${args[0].slice(0, 8)}`,
    );
  }
  if (action === 'publish') {
    // The first commit alone, for a fork that has none yet.
    return console.log(await publishedCommit(args[0], option(args, '--from')));
  }
  if (action === 'update') {
    const version = args[0];
    if (!version) throw new Error('Name the release to move to.');
    const state = read();
    const onto = await publishedCommit(version, option(args, '--from'));
    const folder = resolve(
      option(args, '--in') ?? join(root, '..', `agent-studio-gpui-${version}`),
    );
    git(['worktree', 'add', '--detach', folder, state.tip], { inherit: true });
    try {
      git(['rebase', '--onto', onto, state.published], { cwd: folder, inherit: true });
    } catch {
      console.log(
        `\nResolve what stopped in ${folder}, go on with "git rebase --continue" there, then run\n` +
          `node scripts/gpui-fork.mjs take $(git -C "${folder}" rev-parse HEAD) --version ${version}`,
      );
      process.exitCode = 1;
      return;
    }
    const tip = git(['rev-parse', 'HEAD'], { cwd: folder });
    console.log(
      `Every change applies to ${version}. Build it, then run\n` +
        `node scripts/gpui-fork.mjs take ${tip} --version ${version}`,
    );
    return;
  }
  throw new Error('Use log, check, commit, open, take or update.');
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href)
  main(process.argv.slice(2)).catch((error) => {
    console.error(error instanceof Error ? error.message : String(error));
    process.exitCode = 1;
  });
