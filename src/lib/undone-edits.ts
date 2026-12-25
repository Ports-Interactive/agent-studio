import { z } from 'zod';
import { jsonEqual } from './json-equal.ts';

/**
 * What of a reply's edits is undone. `undoneEdits` names the files as the reply's recorded edits
 * do, under a revision of its own, so that what was brought back since is told from what an older
 * copy still says; the computer that ran the reply writes it (src-tauri/core/src/undo.rs).
 * `filesUndone` is all that releases before it know: every file is undone, a mark their merges
 * only ever add. It counts where there is no `undoneEdits`, and stays beside one it does not agree
 * with where an older release brings it back, since those would add it again at every sync. The
 * app's own copy of these rules is src-tauri/core/src/relay_sync/undone.rs.
 */
export const undoneEditsSchema = z.object({
  revision: z.number().int().positive().max(Number.MAX_SAFE_INTEGER),
  files: z.array(z.string()),
  all: z.boolean().optional(),
});
export type UndoneEdits = z.infer<typeof undoneEditsSchema>;
type Marks = { filesUndone?: boolean; undoneEdits?: UndoneEdits };

/** Whether every edit of the reply is undone. */
export const allUndone = (message: Marks) =>
  message.undoneEdits ? !!message.undoneEdits.all : !!message.filesUndone;
/** Whether any of them is. */
export const anyUndone = (message: Marks) =>
  allUndone(message) || !!message.undoneEdits?.files.length;

/** The marks of two copies of one reply together: those of the later revision. */
export function mergeUndone(a: Marks, b: Marks): Marks {
  const [one, other] = [a.undoneEdits, b.undoneEdits];
  if (!one && !other) return a.filesUndone || b.filesUndone ? { filesUndone: true } : {};
  const rank = (edits: UndoneEdits) => [edits.revision, +!!edits.all, edits.files.length];
  const isLater = (x: UndoneEdits, y: UndoneEdits) => {
    const [mine, theirs] = [rank(x), rank(y)];
    const at = mine.findIndex((value, index) => value !== theirs[index]);
    return at >= 0 && mine[at] > theirs[at];
  };
  const later = !one || (other && isLater(other, one)) ? other! : one;
  // What an older release still says stays with what is told here.
  const lingers = (copy: Marks) =>
    !!copy.filesUndone &&
    (!copy.undoneEdits || (copy.undoneEdits.revision === later.revision && !copy.undoneEdits.all));
  return {
    undoneEdits: later,
    filesUndone: later.all || lingers(a) || lingers(b) ? true : undefined,
  };
}

/** How the computer that ran a reply marked it, as its answer to an Undo says. */
export const undoneMarksSchema = z.array(
  z.object({
    runId: z.string(),
    filesUndone: z.boolean().optional(),
    undoneEdits: undoneEditsSchema.optional(),
  }),
);
export type UndoneMark = z.infer<typeof undoneMarksSchema>[number];

/** Marks this copy of the reply the same way. Answers whether it was marked otherwise. */
export function markUndone(message: Marks, mark: Omit<UndoneMark, 'runId'>): boolean {
  const undoneEdits = mark.undoneEdits ?? message.undoneEdits;
  if (!!message.filesUndone === !!mark.filesUndone && jsonEqual(message.undoneEdits, undoneEdits))
    return false;
  if (mark.filesUndone) message.filesUndone = true;
  else delete message.filesUndone;
  if (undoneEdits) message.undoneEdits = undoneEdits;
  return true;
}

const slashed = (path: string) => path.replaceAll('\\', '/').replace(/^\.\//, '');

/** Whether the edits of the file `path` of the reply are undone. */
export function isUndone(message: Marks, path: string): boolean {
  if (allUndone(message)) return true;
  const own = slashed(path);
  return !!message.undoneEdits?.files.some((file) => {
    const name = slashed(file);
    // A checkpoint of an earlier release names a file from its folder on.
    return own === name || own.endsWith(`/${name}`);
  });
}

/** The reply without the edits that are undone. */
export function keptEdits<
  T extends Marks & { fileChanges?: { edits: { files: { path: string }[] }[] } },
>(message: T): T {
  if (!message.fileChanges || !anyUndone(message)) return message;
  const edits = message.fileChanges.edits.flatMap((edit) => {
    const files = edit.files.filter((file) => !isUndone(message, file.path));
    return files.length ? [{ ...edit, files }] : [];
  });
  return { ...message, fileChanges: { ...message.fileChanges, edits } };
}
