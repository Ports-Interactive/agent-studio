import { describe, expect, it } from 'vitest';
import {
  asLastBranch,
  askedBranch,
  listedBranches,
  lostWork,
  movedMentions,
  repositoryRequestSchema,
  startingBranch,
  worktreeAt,
  worktreeName,
  type Repository,
} from './chat-worktrees';
import {
  conversationSchema,
  initialWorkspace,
  settingsFor,
  type Conversation,
  type Message,
} from './domain';
import {
  readSavedDrafts,
  restoredDraft,
  savedDraft,
  savedDraftsFile,
  savedScratch,
} from './drafts';
import { registerInstallation } from './fleet';
import { forkConversation } from './forks';
import {
  ensureLocationConnections,
  groupConversations,
  knownLocations,
  projectLocation,
} from './locations';
import type { Mention } from './mentions';
import { emptyShared, mergeShared, replaceFields } from './sync';

const id = () => crypto.randomUUID();

describe('what a window asks about a repository', () => {
  it('takes only what each request holds', () => {
    const worktree = id();
    for (const request of [
      { op: 'branches', path: 'C:\\code\\app' },
      { op: 'switch', path: '/home/me/app', branch: 'main' },
      { op: 'switch', path: '/home/me/app', branch: 'feature/login', changes: 'stash' },
      { op: 'create', id: worktree, path: '/home/me/app', branch: 'main', name: 'fix-2' },
      { op: 'create', id: worktree, path: '/home/me/app', name: 'fix' },
      { op: 'branch', path: '/home/me/app', name: 'night colors' },
      { op: 'inspect', id: worktree },
      { op: 'own', id: worktree },
      { op: 'keep', id: worktree, kept: false },
      { op: 'remove', id: worktree, discard: true, forget: false },
      { op: 'remove', id: worktree, discard: true, forget: true, told: '1a-2b' },
    ])
      expect(repositoryRequestSchema.safeParse(request).success).toBe(true);
    for (const request of [
      { op: 'branches', path: '' },
      { op: 'branches', path: '/home/me/app', root: '/' },
      { op: 'switch', path: '/home/me/app', branch: '' },
      { op: 'switch', path: '/home/me/app', branch: 'main', changes: 'keep' },
      { op: 'create', id: worktree, path: '/home/me/app', name: '-fix' },
      { op: 'create', id: worktree, path: '/home/me/app', name: 'Fix' },
      { op: 'create', id: worktree, path: '/home/me/app', name: 'a/b' },
      { op: 'create', id: 'mine', path: '/home/me/app', name: 'fix' },
      { op: 'branch', path: '/home/me/app' },
      { op: 'inspect', path: '/home/me/app' },
      { op: 'own', path: '/home/me/app' },
      { op: 'keep', id: worktree },
      { op: 'remove', id: worktree },
      { op: 'prune' },
    ])
      expect(repositoryRequestSchema.safeParse(request).success).toBe(false);
  });
});

describe('what a worktree is called', () => {
  it('is named by its message’s first words, which every path takes', () => {
    expect(worktreeName('Add support for branches in the toolbar, please')).toBe(
      'add-support-for-branches-in',
    );
    expect(worktreeName('/review pull request #42')).toBe('review-pull-request-42');
    expect(worktreeName('Corrigir a tradução — “Ação”')).toBe('corrigir-a-traducao-acao');
    expect(worktreeName('  ')).toBe('chat');
    expect(worktreeName('日本語のメッセージ')).toBe('chat');
    expect(worktreeName(`${'x'.repeat(80)} then more`)).toBe('x'.repeat(30));
    for (const text of ['--- start', 'a'.repeat(29) + ' b', 'C:\\path\\to file'])
      expect(
        repositoryRequestSchema.safeParse({
          op: 'create',
          id: id(),
          path: '/app',
          name: worktreeName(text),
        }).success,
      ).toBe(true);
  });
});

describe('where a worktree goes', () => {
  // The same example as `named` has in the core's worktrees/chats.rs.
  const id = '3F2A9C1E-5b7d-4e21-9a40-c1d2e3f4a5b6';
  it('is known before it is made, for the top of a repository and a folder in it', () => {
    expect(worktreeAt({ before: '/home/me/trees/app/', after: '' }, id, 'Fix the login')).toEqual({
      path: '/home/me/trees/app/fix-the-login-3f2a9c',
      branch: 'agent-studio/fix-the-login-3f2a9c',
    });
    const within = { before: 'C:\\trees\\app\\', after: '\\src' };
    expect(worktreeAt(within, id, '').path).toBe('C:\\trees\\app\\chat-3f2a9c\\src');
  });
});

describe('the branches a new chat can start from', () => {
  const repository: Repository = {
    repository: true,
    current: 'feature',
    default: 'main',
    branches: [
      { name: 'newest', remote: 'origin' },
      { name: 'main' },
      { name: 'elsewhere', worktree: '/home/me/app-2' },
      { name: 'feature' },
    ],
  };
  it('are the folder’s own, the repository’s main one, then the most recent', () => {
    const before = structuredClone(repository);
    expect(listedBranches(repository).map((b) => b.name)).toEqual([
      'feature',
      'main',
      'newest',
      'elsewhere',
    ]);
    expect(repository).toEqual(before);
    expect(listedBranches({ ...repository, current: 'main' }).map((b) => b.name)).toEqual([
      'main',
      'newest',
      'elsewhere',
      'feature',
    ]);
    expect(
      listedBranches({ ...repository, current: undefined, default: undefined }).map((b) => b.name),
    ).toEqual(['newest', 'main', 'elsewhere', 'feature']);
  });
  it('start the chat on the chosen one while the repository has it', () => {
    expect(startingBranch(repository)).toBe('feature');
    expect(startingBranch(repository, 'main')).toBe('main');
    expect(startingBranch(repository, 'deleted-since')).toBe('feature');
    expect(
      startingBranch({ ...repository, current: undefined, commit: 'abc1234' }),
    ).toBeUndefined();
  });
});

describe('the branch last chosen in a folder', () => {
  const on = (current?: string): Repository => ({
    repository: true,
    ...(current ? { current } : {}),
    commit: 'a1b2c3d',
    default: 'main',
    branches: ['2.0', 'main', 'develop'].map((name) => ({ name })),
  });

  it('is what the next worktrees there are made from, wherever the folder is', () => {
    const last = asLastBranch(on('develop'), '2.0');
    expect(last).toEqual({ branch: '2.0', on: 'develop' });
    for (const folder of [on('develop'), on('main'), on(), undefined])
      expect(askedBranch(folder, true, undefined, last)).toBe('2.0');
    // One chosen for a chat comes first, and a folder nobody chose one in is taken as it is.
    for (const apart of [true, false]) {
      expect(askedBranch(on('develop'), apart, 'main', last)).toBe('main');
      expect(askedBranch(on('develop'), apart)).toBeUndefined();
    }
    // It stands by its name, the folder's own branch too.
    const own = asLastBranch(on('develop'), 'develop');
    expect(askedBranch(on('main'), true, undefined, own)).toBe('develop');
  });

  it('is where a chat without a worktree puts the folder, but not from elsewhere', () => {
    const last = asLastBranch(on('develop'), '2.0');
    expect(askedBranch(on('develop'), false, undefined, last)).toBe('2.0');
    // Somebody has put the folder where it is since, or it is there already.
    for (const folder of [on('main'), on('2.0'), on()])
      expect(askedBranch(folder, false, undefined, last)).toBeUndefined();
    // Whoever has read the repository knows where it is.
    expect(askedBranch(undefined, false, undefined, last)).toBe('2.0');
    // A chat has put it there, and it goes on from where it is.
    for (const folder of [on('develop'), on('main'), undefined])
      expect(askedBranch(folder, false, undefined, { branch: '2.0' })).toBeUndefined();
    // A folder on no branch is at its commit.
    const loose = asLastBranch(on(), '2.0');
    expect(loose).toEqual({ branch: '2.0', on: 'a1b2c3d' });
    expect(askedBranch(on(), false, undefined, loose)).toBe('2.0');
    expect(askedBranch({ ...on(), commit: 'b2c3d4e' }, false, undefined, loose)).toBeUndefined();
    // On the branch already, there is nothing to put it on.
    expect(asLastBranch(on('develop'), 'develop')).toEqual({ branch: 'develop' });
  });

  it('gives way to the folder’s own once the repository has it no more', () => {
    for (const apart of [true, false]) {
      const last = asLastBranch(on('develop'), '2.0');
      const without = { ...on('develop'), branches: [{ name: 'main' }, { name: 'develop' }] };
      expect(askedBranch(without, apart, undefined, last)).toBeUndefined();
      expect(startingBranch(without, askedBranch(without, apart, undefined, last))).toBe('develop');
      // It is kept, for the branch may come back.
      expect(askedBranch(on('develop'), apart, undefined, last)).toBe('2.0');
    }
  });
});

function worktreeChat() {
  const workspace = initialWorkspace();
  const installation = {
    id: id(),
    computerId: id(),
    name: 'Desktop',
    platform: 'windows' as const,
  };
  registerInstallation(workspace.fleet, installation);
  const folder = {
    computerId: installation.computerId,
    environmentId: installation.id,
    path: 'C:\\code\\app',
  };
  ensureLocationConnections(workspace.fleet, folder);
  const chat = (over: Partial<Conversation> = {}): Conversation => ({
    id: id(),
    settings: settingsFor(workspace.preferences),
    location: folder,
    title: 'Chat',
    createdAt: '2026-12-06T10:00:00.000Z',
    updatedAt: '2026-12-06T10:00:00.000Z',
    messages: [],
    ...over,
  });
  const working = chat({
    location: { ...folder, path: 'C:\\data\\worktrees\\app\\fix-the-login-1a2b3c' },
    worktree: {
      id: id(),
      folder: folder.path,
      branch: 'agent-studio/fix-the-login-1a2b3c',
      base: 'main',
    },
  });
  return { workspace, installation, folder, chat, working };
}

describe('a chat in a worktree', () => {
  it('belongs to the folder it was started in and works in its own', () => {
    const { workspace, installation, folder, chat, working } = worktreeChat();
    expect(conversationSchema.parse(working)).toEqual(working);
    expect(projectLocation(working)).toEqual(folder);
    expect(projectLocation(chat())).toEqual(folder);
    expect(projectLocation(chat({ location: undefined }))).toBeUndefined();
    const beside = chat();
    workspace.conversations = [working, beside];
    const [active] = groupConversations(workspace.conversations, workspace.fleet, installation);
    const folders = active.sections.flatMap((section) => section.folders);
    expect(folders).toHaveLength(1);
    // A new chat from its folder's heading starts in that folder, never in a chat's worktree.
    expect(folders[0]).toMatchObject({ name: 'app', location: folder });
    expect(folders[0].conversations.map((c) => c.id)).toEqual([working.id, beside.id]);
    // The folder it works in is no folder to choose for another chat.
    expect(knownLocations(workspace, installation.computerId).map((l) => l.path)).toEqual([
      folder.path,
    ]);
  });

  it('is copied with its worktree, which both chats go on in', () => {
    const { working } = worktreeChat();
    working.messages = [
      { role: 'user', text: 'Fix it' },
      { role: 'assistant', text: 'Fixed' },
    ].map(({ role, text }): Message => ({
      id: id(),
      role: role as Message['role'],
      status: 'complete',
      createdAt: '2026-12-06T10:00:00.000Z',
      blocks: [{ type: 'markdown', text }],
    }));
    const fork = forkConversation(working);
    expect(fork.worktree).toEqual(working.worktree);
    expect(fork.worktree).not.toBe(working.worktree);
    expect(fork.location).toEqual(working.location);
  });

  it('keeps its worktree through a relay or an app that does not know of worktrees', () => {
    const { working } = worktreeChat();
    const { worktree, ...plain } = working;
    const shared = (...conversations: Conversation[]) => ({ ...emptyShared(), conversations });
    // The relay dropped it, and nothing else changed anywhere.
    expect(mergeShared(shared(plain), shared(working), shared(plain)).conversations).toEqual([
      working,
    ]);
    // Moved to History on another device.
    const archived = { ...plain, archived: true };
    expect(mergeShared(shared(plain), shared(working), shared(archived)).conversations).toEqual([
      { ...working, archived: true },
    ]);
    // Renamed here meanwhile, and rewound there: the later history stands, without a copy.
    const rewound = { ...plain, historyRevision: 1 };
    expect(mergeShared(shared(plain), shared(working), shared(rewound)).conversations).toEqual([
      { ...working, historyRevision: 1 },
    ]);
    // Deleted on another device.
    expect(mergeShared(shared(plain), shared(working), shared()).conversations).toEqual([]);
    // A device that only follows the chat.
    expect(
      mergeShared(shared(), shared(working), shared(archived), { received: () => true })
        .conversations,
    ).toEqual([{ ...working, archived: true }]);
    // And one that takes the chat in for the first time.
    const merged = mergeShared(shared(), shared(), shared(working)).conversations[0];
    expect(merged.worktree).toEqual(worktree);
    expect(replaceFields({ ...plain } as Conversation, merged).worktree).toEqual(worktree);
  });
});

describe('the files a message names', () => {
  it('are the ones of the worktree its chat works in', () => {
    const file = (path: string): Mention => ({ kind: 'file', name: 'a', path, token: '@a' });
    const app: Mention = { kind: 'app', name: 'Demo', path: 'app://demo', token: '$demo' };
    const moved = (paths: string[], from: string, to: string) =>
      movedMentions(paths.map(file), from, to).map((mention) => mention.path);
    expect(
      moved(
        [
          'C:\\code\\app\\src\\a.ts',
          'c:/code/APP/src/b.ts',
          'C:\\code\\app-2\\a.ts',
          'D:\\a.ts',
        ],
        'C:\\code\\app\\',
        'C:\\data\\fix',
      ),
    ).toEqual([
      'C:\\data\\fix\\src\\a.ts',
      'C:\\data\\fix/src/b.ts',
      'C:\\code\\app-2\\a.ts',
      'D:\\a.ts',
    ]);
    // Linux paths differ by their case.
    expect(
      moved(['/home/me/app/a.ts', '/home/me/App/a.ts'], '/home/me/app', '/home/me/fix/'),
    ).toEqual(['/home/me/fix/a.ts', '/home/me/App/a.ts']);
    expect(movedMentions([app], 'C:\\code', 'C:\\fix')).toEqual([app]);
  });
});

describe('what goes with a worktree', () => {
  it('is named when anything does', () => {
    const lost = (files: number, commits: number) => lostWork({ files, commits, kept: true });
    expect(lost(0, 0)).toBe('');
    expect(lost(1, 0)).toBe('1 uncommitted file');
    expect(lost(3, 1)).toBe('3 uncommitted files and 1 commit on no branch');
    expect(lost(0, 2)).toBe('2 commits on no branch');
  });
});

describe('a new chat not sent yet', () => {
  it('keeps the branch and the worktree chosen for it with its draft', () => {
    const scratch = {
      computerId: id(),
      location: { computerId: id(), environmentId: id(), path: '/home/me/app' },
      createdAt: 1,
      branch: 'release/2.0',
      worktree: true,
    };
    const key = `scratch:${id()}`;
    const draft = {
      text: 'Ship it',
      images: [],
      mentions: [],
      staleMentions: [],
      mentionScope: '',
    };
    const saved = savedDraft(key, { ...draft, updatedAt: 2 }, scratch)!;
    const read = readSavedDrafts(JSON.parse(JSON.stringify(savedDraftsFile([saved]))));
    expect(savedScratch(read.get(key)!)).toMatchObject({ branch: 'release/2.0', worktree: true });
    expect(restoredDraft(read.get(key)!).text).toBe('Ship it');
  });

  it('keeps the branch it began with, which is no choice of its own', () => {
    const place = { computerId: id(), createdAt: 1, worktree: true };
    const read = (scratch: unknown) => {
      const key = `scratch:${id()}`;
      const file = { version: 1, drafts: [{ key, text: 'Ship it', scratch, updatedAt: 2 }] };
      return savedScratch(readSavedDrafts(file).get(key)!)!;
    };
    for (const lastBranch of [{ branch: '2.0' }, { branch: '2.0', on: 'develop' }]) {
      const scratch = read({ ...place, lastBranch });
      expect(scratch).toMatchObject({ ...place, lastBranch });
      expect(scratch.branch).toBeUndefined();
    }
    // One that cannot be read takes nothing else of the draft with it.
    for (const lastBranch of ['2.0', { branch: '' }, { branch: '2.0', on: '' }, { later: 1 }])
      expect(read({ ...place, lastBranch })).toMatchObject(place);
  });
});
