// node scripts/release/follow.mjs beta <full sha> <version> <stable version> [check]
// node scripts/release/follow.mjs main <full sha> <version> [check]
//
// Follows the Desktop builds run of a commit pushed to `beta` or `main` through GitHub's public API, then checks what it
// published: a stable release reaches every copy, a beta of 2.0 the Windows and Mac copies on the Beta channel and the
// VPS alone. With "check", only checks. Ends with 1 when something is not as it should be.
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const repo = 'Ports-Interactive/agent-studio';
// Copies up to 1.4.8 ask here, which GitHub sends on to `repo`.
const before = 'simpx-tech/agent-studio';
const [branch, head, version, ...more] = process.argv.slice(2);
const beta = branch === 'beta';
const stable = beta ? more.shift() : version;
const only = more.shift();
const numbered = (text) => /^\d+\.\d+\.\d+$/.test(text ?? '');
if (
  !['beta', 'main'].includes(branch) ||
  !/^[0-9a-f]{40}$/.test(head ?? '') ||
  !numbered(version) ||
  !numbered(stable)
)
  throw new Error(
    'Pass the branch, the full sha, the version and, for a beta, the stable version.',
  );
const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const { verifySignature } = await import(pathToFileURL(join(root, 'scripts', 'release.ts')).href);

const wait = (seconds) => new Promise((resolve) => setTimeout(resolve, seconds * 1000));
const say = (text) => console.log(`${new Date().toISOString().slice(11, 19)}Z ${text}`);
const headers = { 'User-Agent': 'release-watch' };
const from = `https://github.com/${repo}/releases`;
const api = async (path) => {
  try {
    const response = await fetch(`https://api.github.com/repos/${repo}/${path}`, {
      headers: { ...headers, Accept: 'application/vnd.github+json' },
    });
    if (response.ok) return await response.json();
    if (response.status !== 404) say(`GitHub answered ${response.status} to ${path}`);
  } catch (error) {
    say(`GitHub did not answer: ${error.message}`);
  }
  return null;
};

async function follow() {
  let run;
  for (let tries = 0; !run; tries++) {
    const runs = await api(`actions/runs?head_sha=${head}&per_page=10`);
    run = runs?.workflow_runs?.find((r) => r.head_sha === head && r.head_branch === branch);
    if (!run) {
      if (tries > 10) throw new Error(`No run of this commit on ${branch}.`);
      await wait(20);
    }
  }
  say(`run ${run.id} ${run.name}: ${run.status} ${run.html_url}`);
  const seen = new Set();
  for (;;) {
    const jobs = (await api(`actions/runs/${run.id}/jobs?per_page=30`))?.jobs ?? [];
    for (const job of jobs) {
      const key = `${job.id}:${job.status}`;
      if (seen.has(key)) continue;
      seen.add(key);
      if (job.status !== 'completed') {
        say(`${job.name}: ${job.status}`);
        continue;
      }
      say(`${job.name}: ${job.conclusion}`);
      if (['success', 'skipped'].includes(job.conclusion)) continue;
      const step = job.steps?.find((s) => s.conclusion === 'failure');
      if (step) say(`  failed at: ${step.name}`);
      for (const note of (await api(`check-runs/${job.id}/annotations`)) ?? [])
        say(`  ${note.annotation_level}: ${note.message}`);
    }
    // A job that needs others is listed only once they ended, so the run says when it is over.
    if (jobs.length && jobs.every((job) => job.status === 'completed')) {
      const now = await api(`actions/runs/${run.id}`);
      if (now?.status === 'completed') {
        say(`run completed: ${now.conclusion}`);
        return now.conclusion === 'success';
      }
    }
    // GitHub answers 60 requests an hour without a token.
    await wait(90);
  }
}

async function check() {
  const problems = [];
  const expect = (what, holds, found = '') => {
    say(`${holds ? 'ok     ' : 'PROBLEM'} ${what}${found === '' ? '' : `: ${found}`}`);
    if (!holds) problems.push(what);
  };
  const manifest = async (url) => {
    const response = await fetch(url, { headers });
    return response.ok ? JSON.parse(await response.text()) : undefined;
  };

  // What the copies on Stable go by.
  const latest = await api('releases/latest');
  expect(`the latest release is ${stable}`, latest?.tag_name === `v${stable}`, latest?.tag_name);
  const old = await manifest(`${from}/latest/download/latest.json`);
  expect('the Stable feed announces it', old?.version === stable, old?.version);
  expect('with its 8 targets', Object.keys(old?.platforms ?? {}).length === 8);
  if (!beta) {
    const moved = await manifest(
      `https://github.com/${before}/releases/latest/download/latest.json`,
    );
    expect(
      'copies up to 1.4.8 reach it through the old address',
      moved?.version === stable,
      moved?.version,
    );
  }

  const release = await api(`releases/tags/v${version}`);
  expect(
    beta ? 'the beta is a pre-release' : 'it is neither a draft nor a pre-release',
    release?.prerelease === beta && release?.draft === false,
  );
  say(
    `        published at ${release?.published_at}, "${release?.name}", ${release?.body?.length} characters of notes`,
  );
  const tag = await api(`commits/v${version}`);
  expect('its tag is the pushed commit', tag?.sha === head, tag?.sha);
  const names = (release?.assets ?? []).map((asset) => asset.name).sort();
  // GitHub builds the Mac's package once a beta is out, and adds it an hour or more later.
  const mac = !beta || names.some((name) => name.endsWith('_universal.app.tar.gz'));
  if (!mac && only === 'check') say('        the Mac’s package is yet to come, which GitHub adds');
  else if (!mac) expect('it has the Mac’s package', false);
  const signed = [
    'x64-setup.exe',
    'x64_en-US.msi',
    ...(mac ? ['universal.app.tar.gz'] : []),
    ...(beta ? [] : ['amd64.AppImage']),
  ];
  const wanted = [
    ...signed.flatMap((name) => [name, `${name}.sig`]),
    ...(mac ? ['universal.dmg'] : []),
    ...(beta ? [] : ['amd64.deb']),
  ];
  const server = `Agent-Studio-Server_${version}_amd64`;
  const files = [
    ...wanted.map((name) => `Agent-Studio_${version}_${name}`),
    'latest.json',
    server,
    `${server}.sig`,
  ];
  expect(
    `it has its ${files.length} files`,
    JSON.stringify(names) === JSON.stringify(files.sort()),
    names.join(', '),
  );
  for (const asset of release?.assets ?? [])
    if (!/\.sig$|\.json$/.test(asset.name))
      say(`        ${asset.name} ${(asset.size / 1e6).toFixed(1)} MB`);

  const channel = await api('releases/tags/beta-channel');
  expect(
    'the beta feed is a pre-release',
    channel?.prerelease === true && channel?.draft === false,
  );
  const feed = await manifest(`${from}/download/beta-channel/latest.json`);
  // Once 2.0 has a beta out, a stable 1.x is older and leaves that feed as it is.
  if (beta) expect('the Beta feed announces the beta', feed?.version === version, feed?.version);
  else say(`        the Beta feed announces ${feed?.version}`);
  const targets = Object.entries((beta ? feed : old)?.platforms ?? {});
  if (beta) {
    const [setup, app] = ['x64-setup.exe', 'universal.app.tar.gz'].map(
      (name) => `Agent-Studio_${version}_${name}`,
    );
    const all = {
      ...(mac && {
        'darwin-aarch64': app,
        'darwin-aarch64-app': app,
        'darwin-x86_64': app,
        'darwin-x86_64-app': app,
      }),
      'windows-x86_64': setup,
      'windows-x86_64-msi': `Agent-Studio_${version}_x64_en-US.msi`,
      'windows-x86_64-nsis': setup,
    };
    const found = targets.map(([target, { url }]) => [target, url.split('/').at(-1)]).sort();
    expect(
      `for ${mac ? 'Windows and macOS' : 'Windows'} alone, each target with its own package`,
      JSON.stringify(found) === JSON.stringify(Object.entries(all)),
      found.map(([target]) => target).join(', '),
    );
  }
  expect(
    'from its own release',
    targets.every(([, entry]) => entry.url.startsWith(`${from}/download/v${version}/`)),
  );

  // What an installed copy checks before it offers the update, and the VPS before it runs the server.
  const { pubkey } = JSON.parse(readFileSync(join(root, 'src-tauri', 'tauri.conf.json'), 'utf8'))
    .plugins.updater;
  const get = async (url) => {
    const response = await fetch(url, { headers });
    if (!response.ok) throw new Error(`GitHub answered ${response.status}`);
    return Buffer.from(await response.arrayBuffer());
  };
  const packages = targets.map(([target, { url, signature }]) => ({
    target,
    url,
    signature: async () => signature,
  }));
  packages.push({
    target: 'server',
    url: `${from}/download/v${version}/${server}`,
    signature: async () =>
      (await get(`${from}/download/v${version}/${server}.sig`)).toString('utf8'),
  });
  // Two targets have one installer, which is loaded once.
  const loaded = new Map();
  for (const { target, url, signature } of packages) {
    try {
      if (!loaded.has(url)) loaded.set(url, await get(url));
      const found = verifySignature(loaded.get(url), await signature(), pubkey);
      expect(
        `the ${target} package is signed for this version by the app's key`,
        found.version === version,
        found.version,
      );
    } catch (error) {
      expect(`the ${target} package verifies`, false, error.message);
    }
  }
  say(problems.length ? `${problems.length} PROBLEMS` : 'everything is as it should be');
  return !problems.length;
}

const built = only === 'check' || (await follow());
const good = built && (await check());
process.exitCode = good ? 0 : 1;
