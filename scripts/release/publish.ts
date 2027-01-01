// node scripts/release/publish.ts [--publish]
//
// Publishes the beta this checkout is at, from the packages that checks.sh built of that very commit on this computer (`package` and
// `linux_server`): signs and checks them, makes the release on GitHub, has the Beta feed name it, and pushes the commit to `beta`,
// where the workflow finds the version published and builds the Mac's package alone, which joins it later. Installed apps fetch what
// this makes, and nothing takes it back from them. Without --publish it ends once all of it stands in
// artifacts/release/packages/release, and nothing goes out.
//
// It deletes nothing on GitHub: whether what stands there is its own is not always to be known. Where it was cut off, it goes on as
// it is run again. A push of the commit to `beta` alone has GitHub build and publish it instead. See docs/standards/releases.md.
import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import { join, resolve } from 'node:path';
import { parseArgs } from 'node:util';
import { parseChangelog, updateNotes } from '../../src/lib/changelog.ts';
import {
  currentVersion,
  github,
  manifestNotesLimit,
  newestStable,
  publishedReleases,
  releasePlan,
  serveNewest,
  stageAssets,
  systems,
  type GitHub,
} from '../release.ts';
import { alone, parts, taken } from './built.ts';

const own = resolve(import.meta.dirname, '../..');

/** The files that hold the key and its password. */
export type Signing = { key: string; password: string };

/** Signs `file` for `version`. The key and its password reach the signing program alone. */
function sign(file: string, version: string, { key, password }: Signing) {
  const tauri = join(own, 'node_modules/@tauri-apps/cli/tauri.js');
  execFileSync(process.execPath, [tauri, 'signer', 'sign', '--app-version', version, file], {
    stdio: ['ignore', 'ignore', 'inherit'],
    windowsHide: true,
    env: {
      ...process.env,
      TAURI_SIGNING_PRIVATE_KEY_PATH: key,
      TAURI_SIGNING_PRIVATE_KEY_PASSWORD: readFileSync(password, 'utf8').trimEnd(),
    },
  });
}

/**
 * Publishes the beta that the checkout `root` is at from `packages`, where `live` says so, and answers its commit, its version and
 * the stable release beside it.
 */
export function publish(options: {
  root: string;
  packages: string;
  signing: Signing;
  gh: GitHub;
  live: boolean;
  say?: (text: string) => void;
}) {
  const { root, packages, signing, gh, live, say = console.log } = options;
  const git = (...args: string[]) =>
    execFileSync('git', args, { cwd: root, encoding: 'utf8', windowsHide: true }).trim();
  const config = JSON.parse(readFileSync(join(root, 'src-tauri/tauri.conf.json'), 'utf8'));
  const { endpoints, pubkey } = config.plugins.updater as { endpoints: string[]; pubkey: string };
  const repo = /^https:\/\/github\.com\/([^/]+\/[^/]+)\//.exec(endpoints[0])?.[1];
  if (!repo) throw new Error(`The apps ask ${endpoints[0]} for updates, which is not on GitHub.`);
  const version = currentVersion(root);
  const tag = `v${version}`;
  const commit = git('rev-parse', 'HEAD');

  if (git('status', '--porcelain')) throw new Error('Something here is in no commit yet.');
  git('fetch', '-q', 'origin', '+refs/heads/beta:refs/remotes/origin/beta');
  const before = git('rev-parse', 'refs/remotes/origin/beta');
  if (git('merge-base', before, commit) !== before)
    throw new Error('beta has commits that are not in this one, and is never pushed with force.');
  const tagged = git('ls-remote', 'origin', `refs/tags/${tag}`).split('\t')[0];
  if (tagged && tagged !== commit)
    throw new Error(`${tag} stands at ${tagged} on GitHub, another commit than this one.`);

  let releases = publishedReleases(gh, repo);
  const stable = newestStable(releases) ?? '';
  const out = releases.some((one) => one.tag === tag && one.prerelease && !one.draft);
  if (out && tagged) say(`${tag} is out already, from this commit.`);
  else {
    /** Stops where it may not go out, as the workflow decides it. */
    const planned = () => {
      const plan = releasePlan({ branch: 'beta', version, releases, systems });
      if (plan.action !== 'publish')
        throw new Error('reason' in plan ? plan.reason : `Not a release: ${plan.action}.`);
    };
    planned();
    // All of them are looked at before any is signed.
    const programs = (Object.keys(parts) as (keyof typeof parts)[]).flatMap((part) =>
      taken(join(packages, part), part, commit),
    );
    const signed = join(packages, 'signed');
    const release = join(packages, 'release');
    for (const folder of [signed, release]) {
      rmSync(folder, { recursive: true, force: true });
      mkdirSync(folder, { recursive: true });
    }
    for (const { name, bytes } of programs) {
      writeFileSync(join(signed, name), bytes);
      sign(join(signed, name), version, signing);
    }
    const changelog = parseChangelog(readFileSync(join(root, 'CHANGELOG.md'), 'utf8'));
    const notes = updateNotes(changelog, version, undefined, manifestNotesLimit);
    // Each signature is checked here by the key that installed apps have.
    const packed = { input: signed, output: release, repo, version, publicKey: pubkey };
    stageAssets({ ...packed, notes, systems, only: ['nsis', 'msi', 'server'] });
    const written = join(packages, 'notes.md');
    writeFileSync(written, notes);
    const files = readdirSync(release).map((name) => join(release, name));
    say(`${version} of ${commit} is signed: ${files.length} files in ${release}`);
    if (!live) return { commit, version, stable };

    // Signing took a while, in which another may have published.
    releases = publishedReleases(gh, repo);
    planned();
    // The tag brings the commit to GitHub, and no workflow goes by a tag.
    git('push', '-q', 'origin', `${commit}:refs/tags/${tag}`);
    try {
      // Published only once every file is there.
      const about = ['--title', `Agent Studio ${version}`, '--notes-file', gh.path(written)];
      const kind = ['--verify-tag', '--prerelease', '--latest=false', '--repo', repo];
      gh.run('release', 'create', tag, ...files.map(gh.path), ...about, ...kind);
    } catch (error) {
      throw new Error(
        `GitHub did not say that ${tag} is published, though it may be. Run this again: it goes on from what stands there. ${String(error)}`,
      );
    }
    say(`${tag} is published.`);
  }
  if (!live) return { commit, version, stable };
  say(`The Beta feed serves ${serveNewest(gh, repo, commit)}.`);
  git('push', '-q', 'origin', `${commit}:refs/heads/beta`);
  say('beta is at this commit.');
  return { commit, version, stable };
}

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) {
  const { values } = parseArgs({ options: { publish: { type: 'boolean', default: false } } });
  const keys = join(os.homedir(), '.tauri');
  const packages = join(own, 'artifacts/release/packages');
  await alone(packages);
  const { commit, version, stable } = publish({
    root: own,
    packages,
    signing: {
      key: join(keys, 'agent-studio-updater.key'),
      password: join(keys, 'agent-studio-updater.password.txt'),
    },
    gh: github(own),
    live: values.publish,
  });
  const follow = join(own, 'scripts/release/follow.mjs');
  if (values.publish)
    execFileSync(process.execPath, [follow, 'beta', commit, version, stable, 'check'], {
      stdio: 'inherit',
    });
  else console.log('Nothing went out. With --publish it does.');
}
