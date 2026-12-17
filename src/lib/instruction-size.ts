// Large instruction files (requested 2026-12-17: "add a warning of big CLAUDE.md/AGENTS.md on the
// Model context modal and a small badge that appears there until I dismiss the warning"). An
// agent sends its instruction files with every request, so a large one fills the model's context
// before any work, and Codex reads only `project_doc_max_bytes` of a project's files (32 KB
// unless its configuration says otherwise). The host reports each file's size and Codex's limit
// (context.rs), never the text; the window decides what to warn about, and remembers on this
// device which warnings the reader dismissed (instruction-dismissals.svelte.ts).
import type { ContextSnapshot } from './context';

/** Claude Code warns about an instruction file from this many characters (200K context window). */
export const LARGE_INSTRUCTION_CHARS = 40_000;

export type InstructionWarning = {
  /** What a dismissal names: the place, the file and why it is listed. */
  key: string;
  name: string;
  path: string;
  /** Its characters, or its bytes where the host did not count them. */
  chars: number;
  bytes: number;
  /** The bytes Codex reads of it, when its project instructions go past Codex's limit. */
  read?: number;
};

const LOADED = new Set(['discovered', 'reported']);

/**
 * The instruction files of a snapshot that the agent loads and that are large, or that Codex cuts.
 * `place` names where they are (instructionPlace), so the same path elsewhere is apart.
 */
export function instructionWarnings(
  snapshot: ContextSnapshot | undefined,
  place: string,
): InstructionWarning[] {
  if (!snapshot) return [];
  const files = snapshot.entries.filter(
    (e) => e.kind === 'instructions' && LOADED.has(e.status) && e.bytes !== undefined,
  );
  // Codex reads its project files from the repository's root down, within one budget, and leaves
  // out what goes past it; a limit of 0 turns project files off.
  const read = new Map<string, number>();
  const limit = snapshot.provider === 'codex' ? snapshot.instructionLimit : undefined;
  if (limit) {
    let left = limit;
    for (const entry of files.filter((e) => e.scope === 'Project')) {
      const bytes = entry.bytes ?? 0;
      if (bytes > left) read.set(entry.path, left);
      left = Math.max(0, left - bytes);
    }
  }
  return files.flatMap((entry) => {
    const chars = entry.chars ?? entry.bytes ?? 0;
    const cut = read.get(entry.path);
    if (cut === undefined && chars < LARGE_INSTRUCTION_CHARS) return [];
    return [
      {
        key: JSON.stringify([place, entry.path, cut === undefined ? 'large' : 'cut']),
        name: entry.name,
        path: entry.path,
        chars,
        bytes: entry.bytes ?? 0,
        ...(cut === undefined ? {} : { read: cut }),
      },
    ];
  });
}

/** Where a chat's instruction files are: the environment it runs in, else its account's. */
export function instructionPlace(
  connectionId: string | undefined,
  location?: { environmentId?: string; executionEnvironmentId?: string },
): string {
  return location?.executionEnvironmentId ?? location?.environmentId ?? connectionId ?? '';
}

/** About how many tokens a text of so many characters takes. */
export function instructionTokens(chars: number): number {
  return Math.round(chars / 4);
}

const storageKey = 'agent-studio.instruction-warnings';
type Store = Pick<Storage, 'getItem' | 'setItem'> | undefined;
const deviceStore = (): Store => (typeof localStorage === 'undefined' ? undefined : localStorage);

/** The keys of the warnings this device's reader dismissed: never synced or exported. */
export function storedDismissals(storage: Store = deviceStore()): string[] {
  try {
    const saved: unknown = JSON.parse(storage?.getItem(storageKey) ?? '[]');
    return Array.isArray(saved)
      ? saved.filter((key): key is string => typeof key === 'string')
      : [];
  } catch {
    // Storage can be unavailable, as in a private window: nothing was dismissed there.
    return [];
  }
}

export function storeDismissals(keys: string[], storage: Store = deviceStore()) {
  try {
    storage?.setItem(storageKey, JSON.stringify(keys));
  } catch {
    // A dismissal that cannot be stored lasts until the window reloads.
  }
}
