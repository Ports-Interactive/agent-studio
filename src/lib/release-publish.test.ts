import { execFileSync } from 'node:child_process';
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
import { basename, dirname, join, resolve } from 'node:path';
import { afterAll, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { currentVersion, serveNewest, verifySignature } from '../../scripts/release.ts';
import { alone, forget, record, taken } from '../../scripts/release/built.ts';
import { publish } from '../../scripts/release/publish.ts';

const own = resolve(import.meta.dirname, '../..');
const version = currentVersion(own);
const tag = `v${version}`;
const run = (cwd: string, command: string, ...args: string[]) =>
  execFileSync(command, args, { cwd, encoding: 'utf8', stdio: 'pipe' }).trim();
const made = mkdtempSync(join(tmpdir(), 'release-publish-'));
afterAll(() => rmSync(made, { recursive: true, force: true }));

type Release = { tag: string; prerelease: boolean; draft: boolean; latest?: string };

/** GitHub as `gh` answers for it. `fails` names the command it breaks off, before or after it was done. */
class GitHub {
  releases: Release[] = [
    { tag: 'v1.0.0', prerelease: false, draft: false, latest: 'latest of 1.0.0' },
    { tag: 'beta-channel', prerelease: true, draft: false, latest: 'latest of 1.0.0' },
  ];
  did: string[] = [];
  files: string[] = [];
  fails?: { what: string; done: boolean };
  /** What another does as the feed is written. */
  meanwhile?: () => void;
  path = (file: string) => file;
  of = (name: string) => this.releases.find((one) => one.tag === name);
  run = (...args: string[]) => {
    if (args[1]?.endsWith('/tags/beta-channel'))
      return this.of('beta-channel')?.latest === undefined ? '' : 'latest.json';
    if (args[0] === 'api')
      return this.releases.map((one) => [one.tag, one.prerelease, one.draft].join('\t')).join('\n');
    const what = args.slice(0, 2).join(' ');
    const breaks = this.fails?.what === what ? this.fails : undefined;
    if (breaks && !breaks.done) throw new Error(`${what} failed`);
    const files = args.filter((arg) => existsSync(arg));
    const manifest = files.find((file) => file.endsWith('latest.json'));
    if (what === 'release download') {
      const { latest } = this.of(args[2]) ?? {};
      if (!latest) throw new Error('no assets match');
      writeFileSync(join(args[args.indexOf('--dir') + 1], 'latest.json'), latest);
      return '';
    }
    this.did.push(`${what} ${args[2]}`);
    if (what === 'release create') {
      this.files = files.filter((file) => !file.endsWith('notes.md'));
      const latest = manifest && readFileSync(manifest, 'utf8');
      const prerelease = args.includes('--prerelease');
      this.releases.push({ tag: args[2], prerelease, draft: false, latest });
    }
    if (what === 'release upload') {
      const { meanwhile } = this;
      this.meanwhile = undefined;
      meanwhile?.();
      this.of(args[2])!.latest = readFileSync(manifest!, 'utf8');
    }
    if (breaks) throw new Error(`${what} failed`);
    return '';
  };
}

describe('the beta feed', () => {
  const beta = (name: string) => ({ tag: name, prerelease: true, draft: false });

  it('serves the newest release’s own latest.json, and only where it did not', () => {
    const gh = new GitHub();
    gh.releases.push({ ...beta('v2.0.0'), latest: 'latest of 2.0.0' });
    expect(serveNewest(gh, 'owner/repo', 'abc')).toBe('2.0.0');
    expect(gh.of('beta-channel')?.latest).toBe('latest of 2.0.0');
    expect(gh.did).toEqual(['release upload beta-channel']);
    serveNewest(gh, 'owner/repo', 'abc');
    expect(gh.did).toHaveLength(1);
  });

  it('ends at the newest, whoever writes it at the same moment', () => {
    const gh = new GitHub();
    gh.releases.push({ ...beta('v2.7.4'), latest: 'latest of 2.7.4' });
    gh.meanwhile = () => {
      gh.releases.push({ ...beta('v2.7.5'), latest: 'latest of 2.7.5' });
      gh.of('beta-channel')!.latest = 'latest of 2.7.5';
    };
    expect(serveNewest(gh, 'owner/repo', 'abc')).toBe('2.7.5');
    expect(gh.of('beta-channel')?.latest).toBe('latest of 2.7.5');
  });

  it('ends at a beta with its Mac’s package, whoever adds that at the same moment', () => {
    const gh = new GitHub();
    gh.releases.push({ ...beta('v2.7.4'), latest: 'for Windows' });
    gh.meanwhile = () => {
      gh.of('v2.7.4')!.latest = gh.of('beta-channel')!.latest = 'for Windows and macOS';
    };
    expect(serveNewest(gh, 'owner/repo', 'abc')).toBe('2.7.4');
    expect(gh.of('beta-channel')?.latest).toBe('for Windows and macOS');
  });

  it('is left as it is where GitHub does not say what it serves', () => {
    const gh = new GitHub();
    gh.releases.push({ ...beta('v2.0.0'), latest: 'latest of 2.0.0' });
    const { run } = gh;
    gh.run = (...args) => {
      if (args[1] === 'download' && args[2] === 'beta-channel') throw new Error('no connection');
      return run(...args);
    };
    expect(() => serveNewest(gh, 'owner/repo', 'abc')).toThrow('no connection');
    expect(gh.did).toEqual([]);
  });

  it('is made where there is none, and gets its file where it has none', () => {
    const gh = new GitHub();
    gh.releases.pop();
    serveNewest(gh, 'owner/repo', 'abc');
    expect(gh.did).toEqual(['release create beta-channel', 'release upload beta-channel']);
    gh.of('beta-channel')!.latest = undefined;
    serveNewest(gh, 'owner/repo', 'abc');
    expect(gh.of('beta-channel')?.latest).toBe('latest of 1.0.0');
  });
});

describe('what a build leaves', () => {
  let folder: string;
  beforeEach(() => {
    folder = mkdtempSync(join(made, 'built-'));
    writeFileSync(join(folder, 'agent-studio-server'), 'a program');
    record(folder, 'abc', ['agent-studio-server']);
  });
  const server = () => taken(folder, 'server', 'abc').map(({ name }) => name);

  it('is taken as it was built', () => {
    expect(server()).toEqual(['agent-studio-server']);
    // As sha256sum writes it in linux-server.sh.
    expect(readFileSync(join(folder, 'built'), 'utf8')).toBe(
      'abc\nd69ea8cda2433733c1ce02de65da8f48e6a3dbba6bb18876a2062908e54ef7cb  agent-studio-server\n',
    );
  });

  it.each([
    ['of another commit', /of commit abd/, () => record(folder, 'abd', ['agent-studio-server'])],
    ['cut off on its way', /no server package/, () => forget(folder)],
    [
      'changed since',
      /not as it was/,
      () => writeFileSync(join(folder, 'agent-studio-server'), ''),
    ],
    ['with more beside it', /holds/, () => writeFileSync(join(folder, 'x_x64-setup.exe'), 'other')],
    ['gone', /holds nothing/, () => rmSync(join(folder, 'agent-studio-server'))],
  ])('is not taken %s', (_, reason, change) => {
    change();
    expect(server).toThrow(reason);
  });
});

// Betas are published from Windows alone (scripts/release/publish.ts), and the server that runs these tests before it takes a
// release needs no Git. They start many programs, which takes a full computer its time.
const programs = { timeout: 120_000 };
describe.skipIf(process.platform !== 'win32')('a beta published here', programs, () => {
  let root: string;
  let packages: string;
  let origin: string;
  let first: string;
  let commit: string;
  let gh: GitHub;
  const git = (...args: string[]) => run(root, 'git', ...args);
  const signing = { key: join(made, 'key'), password: join(made, 'password') };
  const goes = (more: { live?: boolean; signing?: typeof signing } = {}) =>
    publish({ root, packages, signing, gh, live: true, say: () => {}, ...more });
  const remote = () => run(origin, 'git', 'for-each-ref', '--format=%(refname) %(objectname)');
  const done = () => {
    expect(remote()).toContain(`refs/tags/${tag} ${commit}`);
    expect(remote()).toContain(`refs/heads/beta ${commit}`);
    expect(gh.of(tag)).toMatchObject({ prerelease: true, draft: false });
    expect(gh.of('beta-channel')?.latest).toBe(gh.of(tag)?.latest);
  };

  beforeAll(() => {
    writeFileSync(join(made, 'password'), 'only for this test\n');
    const tauri = join(own, 'node_modules/@tauri-apps/cli/tauri.js');
    const generate = ['signer', 'generate', '--ci', '-p', 'only for this test', '-w'];
    for (const key of ['key', 'other']) run(made, 'node', tauri, ...generate, key);
    // A checkout with all that names the version, whose apps trust the key of this test.
    const start = join(made, 'start/root');
    for (const file of [
      ...['package.json', 'package-lock.json', 'CHANGELOG.md', 'src-tauri/tauri.conf.json'],
      ...['src-tauri', 'native'].flatMap((name) => [`${name}/Cargo.toml`, `${name}/Cargo.lock`]),
    ]) {
      mkdirSync(dirname(join(start, file)), { recursive: true });
      cpSync(join(own, file), join(start, file));
    }
    const config = JSON.parse(readFileSync(join(start, 'src-tauri/tauri.conf.json'), 'utf8'));
    config.plugins.updater.pubkey = readFileSync(join(made, 'key.pub'), 'utf8').trim();
    writeFileSync(join(start, 'src-tauri/tauri.conf.json'), JSON.stringify(config, null, 2));
    root = start;
    run(made, 'git', 'init', '-q', '--bare', join(made, 'start/origin'));
    git('init', '-q', '-b', '2.0');
    git('config', 'user.name', 'A tester');
    git('config', 'user.email', 'tester@example.com');
    git('config', 'core.autocrlf', 'false');
    git('add', '-A');
    git('commit', '-q', '-m', 'the last beta');
    first = git('rev-parse', 'HEAD');
    git('commit', '-q', '--allow-empty', '-m', 'this one');
    commit = git('rev-parse', 'HEAD');
    git('remote', 'add', 'origin', '../origin');
    git('push', '-q', 'origin', `${first}:refs/heads/beta`);
  }, programs.timeout);

  beforeEach(() => {
    const folder = mkdtempSync(join(made, 'run-'));
    [root, origin, packages] = ['root', 'origin', 'packages'].map((name) => join(folder, name));
    cpSync(join(made, 'start'), folder, { recursive: true });
    for (const [part, names] of [
      [
        'windows',
        ['x64-setup.exe', 'x64_en-US.msi'].map((end) => `Agent Studio_${version}_${end}`),
      ],
      ['server', ['agent-studio-server']],
    ] as [string, string[]][]) {
      mkdirSync(join(packages, part), { recursive: true });
      for (const name of names) writeFileSync(join(packages, part, name), `the bytes of ${name}`);
      record(join(packages, part), commit, names);
    }
    gh = new GitHub();
  });

  it('signs it, publishes it as a pre-release, has the feed name it and only then moves beta', () => {
    expect(goes()).toEqual({ commit, version, stable: '1.0.0' });
    expect(gh.did).toEqual([`release create ${tag}`, 'release upload beta-channel']);
    expect(gh.files.map((file) => basename(file)).sort()).toEqual(
      [
        ...[`Agent-Studio_${version}_x64-setup.exe`, `Agent-Studio_${version}_x64_en-US.msi`],
        `Agent-Studio-Server_${version}_amd64`,
      ]
        .flatMap((name) => [name, `${name}.sig`])
        .concat('latest.json')
        .sort(),
    );
    const key = readFileSync(join(made, 'key.pub'), 'utf8').trim();
    for (const file of gh.files.filter((file) => !/\.(sig|json)$/.test(file)))
      expect(
        verifySignature(readFileSync(file), readFileSync(`${file}.sig`, 'utf8'), key).version,
      ).toBe(version);
    done();
  });

  it('has its folder alone', async () => {
    await alone(packages);
    await expect(alone(packages)).rejects.toThrow(/Something else/);
    await alone(root);
  });

  it('puts nothing out unless it is told to', () => {
    const refs = remote();
    goes({ live: false });
    expect(readdirSync(join(packages, 'release'))).toHaveLength(7);
    expect([gh.did, remote()]).toEqual([[], refs]);
  });

  it.each([
    [
      'of another commit',
      /server package is of/,
      () => record(join(packages, 'server'), first, []),
    ],
    ['that no commit has', /in no commit/, () => writeFileSync(join(root, 'CHANGELOG.md'), '')],
    [
      'whose version is out from elsewhere',
      /another commit/,
      () => {
        git('push', '-q', 'origin', `${first}:refs/tags/${tag}`);
        gh.releases.push({ tag, prerelease: true, draft: false });
      },
    ],
    [
      'with a draft of it on GitHub',
      /is a draft/,
      () => void gh.releases.push({ tag, prerelease: true, draft: true }),
    ],
    [
      'older than the newest',
      /not newer than/,
      () => void gh.releases.push({ tag: 'v200.0.0', prerelease: true, draft: false }),
    ],
    [
      'signed with a key the apps do not trust',
      /different key/,
      () => ({ signing: { ...signing, key: join(made, 'other') } }),
    ],
    [
      'without commits that beta has',
      /never pushed with force/,
      () => {
        git('checkout', '-q', '-b', 'aside', first);
        git('commit', '-q', '--allow-empty', '-m', 'somebody else');
        git('push', '-q', 'origin', 'aside:refs/heads/beta');
        git('checkout', '-q', '2.0');
      },
    ],
  ] as [string, RegExp, () => { signing: typeof signing } | void][])(
    'publishes nothing %s',
    (_, reason, change) => {
      const more = change() ?? {};
      const refs = remote();
      expect(() => goes(more)).toThrow(reason);
      expect([gh.did, remote()]).toEqual([[], refs]);
      // Nor is anything signed of what may not go out.
      if (!('signing' in more)) expect(existsSync(join(packages, 'signed'))).toBe(false);
    },
  );

  it.each([
    ['GitHub does not take the release', 'release create', false],
    ['GitHub has published it and its answer is lost', 'release create', true],
    ['the feed is not told', 'release upload', false],
  ])('deletes nothing where %s, and goes on from there as it is run again', (_, what, late) => {
    gh.fails = { what, done: late };
    expect(() => goes()).toThrow(/failed/);
    expect(gh.did.join()).not.toContain('delete');
    expect(remote()).toContain(`refs/heads/beta ${first}`);
    gh.fails = undefined;
    goes();
    expect(gh.releases.filter((one) => one.tag === tag)).toHaveLength(1);
    done();
  });
});
