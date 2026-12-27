import { z } from 'zod';
import { filePatchSchema } from './file-changes.ts';

const count = z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER);

/**
 * What the computer that ran a reply recorded of the memories and instructions in it
 * (src-tauri/core/src/memories.rs): the files its model was given without its agent asking, the
 * memories its commands changed, and the skills its user named. What the agent opened and edited
 * itself is told by the reply's calls and file changes, and the skills it used by its calls.
 */
export const memoryUseSchema = z.object({
  version: z.number().int().positive(),
  revision: count,
  runId: z.string().uuid(),
  given: z.array(
    z.object({
      path: z.string().min(1),
      // Whose it is, as its CLI says it: User, Project, Local, Managed, AutoMem.
      kind: z.string().optional(),
      // How much of the context it takes, by the CLI's own count.
      tokens: count.optional(),
      // The file that had it load, for one that came while the reply ran, and how far into it.
      by: z.string().optional(),
      at: count.optional(),
    }),
  ),
  wrote: z.array(
    z.object({
      // The call whose command wrote it, and how far into the reply it began.
      id: z.string().min(1),
      at: count.optional(),
      file: filePatchSchema,
    }),
  ),
  // Skills that loaded because the message named them, without a call of the agent's.
  named: z.array(z.object({ name: z.string().min(1), path: z.string().optional() })).optional(),
});
export type MemoryUse = z.infer<typeof memoryUseSchema>;

/** The later of two records of it. A running reply reports each file it was given or wrote. */
export function latestMemoryUse(left?: MemoryUse, right?: MemoryUse): MemoryUse | undefined {
  if (!left || !right) return left ?? right;
  return right.revision > left.revision ? right : left;
}
