import { z } from 'zod';
import type { Mention } from './mentions.ts';

/**
 * Where a new chat in a git repository starts (docs/decisions/a-chat-before-its-worktree.md): on
 * the branch its folder has or is put on, or in a git worktree of its own made from a branch. The
 * computer that has the folder reads and changes its repository (src-tauri/core/src/worktrees);
 * other devices ask it through the relay.
 */
const uuid = z.string().uuid();
const name = z.string().min(1);

/** What becomes of a folder's uncommitted changes before it is put on another branch. */
export const changesHandling = z.enum(['stash', 'commit', 'discard']);
export type ChangesHandling = z.infer<typeof changesHandling>;

/**
 * What a window asks the computer that has a folder. The relay checks it strictly before routing
 * it, and that computer checks it again. A worktree is named by its id, never by a path.
 */
export const repositoryRequestSchema = z.discriminatedUnion('op', [
  z.object({ op: z.literal('branches'), path: name }).strict(),
  z
    .object({
      op: z.literal('switch'),
      path: name,
      branch: name,
      changes: changesHandling.optional(),
    })
    .strict(),
  z.object({ op: z.literal('branch'), path: name, name }).strict(),
  z
    .object({
      op: z.literal('create'),
      id: uuid,
      path: name,
      branch: name.optional(),
      name: z.string().regex(/^[a-z0-9]+(-[a-z0-9]+)*$/),
    })
    .strict(),
  z.object({ op: z.literal('inspect'), id: uuid }).strict(),
  // Whether a chat keeps its worktree once it is finished (docs/promises/worktrees.md), and that it does.
  z.object({ op: z.literal('own'), id: uuid }).strict(),
  z.object({ op: z.literal('keep'), id: uuid, kept: z.boolean() }).strict(),
  z
    .object({
      op: z.literal('remove'),
      id: uuid,
      discard: z.boolean(),
      forget: z.boolean(),
      // The mark of what its user agreed to lose (`heldSchema`).
      told: z.string().optional(),
    })
    .strict(),
]);
export type RepositoryRequest = z.infer<typeof repositoryRequestSchema>;

export const branchSchema = z.object({
  name,
  /** The remote that has it, when the repository has no branch of its own by that name. */
  remote: z.string().optional(),
  /** The folder in the other worktree that has it checked out. */
  worktree: z.string().optional(),
});
export type Branch = z.infer<typeof branchSchema>;

/** A folder's repository, its branches the most recently committed first. */
export const repositorySchema = z.object({
  /** Whether a chat can start from a branch or a worktree here. */
  repository: z.boolean(),
  /** The branch the folder is on, or the commit when it is on none. */
  current: z.string().optional(),
  commit: z.string().optional(),
  /** The repository's main branch. */
  default: z.string().optional(),
  branches: z.array(branchSchema),
  /**
   * Where a chat's worktree of the folder goes: what that is called stands between the two
   * (`worktreeAt`). A computer of before 2.0.5 says so only of one it has made.
   */
  apart: z.object({ before: z.string(), after: z.string() }).optional(),
});
export type Repository = z.infer<typeof repositorySchema>;

const count = z.number().int().nonnegative();
export const switchedSchema = z.discriminatedUnion('result', [
  z.object({ result: z.literal('done') }),
  z.object({ result: z.literal('changes'), files: count, additions: count, deletions: count }),
  // Another worktree has the branch: `id` when Agent Studio made that worktree for a chat, or is
  // to, from the branch `base`.
  z.object({
    result: z.literal('elsewhere'),
    path: name,
    id: uuid.optional(),
    base: name.optional(),
  }),
]);
export type Switched = z.infer<typeof switchedSchema>;
export const madeWorktreeSchema = z.object({ path: name, branch: name, base: name.optional() });
export type MadeWorktree = z.infer<typeof madeWorktreeSchema>;
/**
 * What removing a worktree would lose, and whether its branch stays for the commits it has. `mark` tells just
 * that from whatever comes there later. A computer with an earlier app tells none, and takes none.
 */
export const heldSchema = z.object({
  files: count,
  commits: count,
  kept: z.boolean(),
  mark: z.string().optional(),
});
export type HeldWork = z.infer<typeof heldSchema>;

/**
 * The git worktree a chat works in. Its location is the worktree's own copy of the folder it was
 * started in, which this keeps: the sidebar lists the chat there, and a new chat started from it
 * starts there. Set when the chat starts and never changed.
 */
export const chatWorktreeSchema = z.object({
  /** The worktree its computer made, unless it works in one the user made. */
  id: uuid.optional(),
  /** The project folder the chat was started in. */
  folder: name,
  branch: name,
  /** The branch the worktree was made from. */
  base: name.optional(),
});
export type ChatWorktree = z.infer<typeof chatWorktreeSchema>;

/**
 * The branch last chosen for a new chat in a folder, which the next ones there start from, in a
 * worktree or not (requested 2026-12-26: "Save/keep the latest branch I selected when creating a
 * new chat/session" and "I would like to change the branch even with worktree off").
 */
export const lastBranchSchema = z.object({
  branch: name,
  /**
   * What the folder was on then. A chat without a worktree puts the folder on the branch while it
   * is still there; without this it has been on the branch since, and goes on from where it is.
   */
  on: name.optional(),
});
export type LastBranch = z.infer<typeof lastBranchSchema>;

/**
 * What a chat's worktree and branch are called after: its message's first words, as plain
 * letters and digits. Short, since the folder's path counts against what Windows allows.
 */
export function worktreeName(text: string): string {
  const words = text
    .normalize('NFKD')
    .replace(/\p{M}+/gu, '')
    .toLowerCase()
    .match(/[a-z0-9]+/g);
  let called = '';
  for (const word of words ?? []) {
    if (!called) called = word.slice(0, 30);
    else if (called.length + 1 + word.length <= 30) called += `-${word}`;
    else break;
  }
  return called || 'chat';
}

/**
 * Where the worktree `id` of a chat goes, called after its first message `text`, and its branch, where
 * the computer that has the folder says so (`named` in src-tauri/core/src/worktrees/chats.rs, change
 * both together): the chat shows there at once, and its first reply has that computer make it.
 */
export function worktreeAt(
  apart: NonNullable<Repository['apart']>,
  id: string,
  text: string,
): MadeWorktree {
  const digits = id.replaceAll('-', '').slice(0, 6).toLowerCase();
  const called = `${worktreeName(text)}-${digits}`;
  return { path: apart.before + called + apart.after, branch: `agent-studio/${called}` };
}

/**
 * The branches a new chat can start from, as its picker lists them: the one the folder is on,
 * the repository's main one, then the rest as its computer gave them.
 */
export function listedBranches(repository: Repository): Branch[] {
  const first = [repository.current, repository.default].filter(Boolean);
  const rank = (branch: Branch) => {
    const at = first.indexOf(branch.name);
    return at < 0 ? first.length : at;
  };
  return [...repository.branches].sort((a, b) => rank(a) - rank(b));
}

const has = (repository: Repository, name: string) =>
  repository.branches.some((branch) => branch.name === name);

/** The branch a new chat starts from: the chosen one while the repository has it. */
export const startingBranch = (repository: Repository, chosen?: string) =>
  chosen && has(repository, chosen) ? chosen : repository.current;

/** What a folder is on: its branch, or its commit when it is on none. */
const standsOn = (repository: Repository) => repository.current ?? repository.commit;

/** What the next new chats in a folder start from, once `branch` was chosen for one there. */
export function asLastBranch(repository: Repository, branch: string): LastBranch {
  // A folder that is on the branch already has nothing to be put on.
  const on = branch === repository.current ? undefined : standsOn(repository);
  return { branch, ...(on ? { on } : {}) };
}

/**
 * The branch a new chat asks for: the one chosen for it, else the one last chosen in its folder,
 * else none, for the folder as it is. A worktree is made from the one last chosen wherever the
 * folder is. Without one the folder itself is put on it, while it stays where it was as that was
 * chosen: never from where its reader, or an agent, has put it since. Without `repository`, which
 * is yet to be read, it may hold.
 */
export function askedBranch(
  repository: Repository | undefined,
  apart: boolean,
  chosen?: string,
  last?: LastBranch,
): string | undefined {
  if (chosen || !last) return chosen;
  if (!repository) return apart || last.on ? last.branch : undefined;
  const holds = apart || (!!last.on && last.on === standsOn(repository));
  return holds && has(repository, last.branch) ? last.branch : undefined;
}

/**
 * A message's file mentions as its chat's worktree has them. They were chosen in the folder the
 * chat was started in, and name the same files of the worktree's copy of it.
 */
export function movedMentions(mentions: Mention[], from: string, to: string): Mention[] {
  // Windows paths compare without case or separator differences.
  const windows = /^([A-Za-z]:|\\\\)/.test(from);
  const plain = (path: string) => (windows ? path.replaceAll('\\', '/').toLowerCase() : path);
  const folder = from.replace(/[\\/]+$/, '');
  return mentions.map((mention) =>
    mention.kind === 'file' && plain(mention.path).startsWith(`${plain(folder)}/`)
      ? { ...mention, path: to.replace(/[\\/]+$/, '') + mention.path.slice(folder.length) }
      : mention,
  );
}

/** Whether two looks at a worktree found the same, by its mark where its computer tells one. */
export const sameWork = (one: HeldWork, other: HeldWork): boolean =>
  one.files === other.files && one.commits === other.commits && one.mark === other.mark;

/** What goes with a worktree that is removed, if anything does. */
export function lostWork(held: HeldWork): string {
  return [
    ...(held.files ? [`${held.files} uncommitted file${held.files === 1 ? '' : 's'}`] : []),
    ...(held.commits
      ? [`${held.commits} commit${held.commits === 1 ? '' : 's'} on no branch`]
      : []),
  ].join(' and ');
}
