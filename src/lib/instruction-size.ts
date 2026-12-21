// Large instruction files (requested 2026-12-17: "add a warning of big CLAUDE.md/AGENTS.md on the
// Model context modal and a small badge that appears there until I dismiss the warning"), and
// those an agent reads only part of ("keep a red badge when the file is over the limit (where
// it's effectivelly cut), does Claude also cut after certain threshold? If so, include it."). An
// agent sends its instruction files with every request, so a large one fills the model's context
// before any work. Codex reads only `project_doc_max_bytes` of a project's files (32 KB unless its
// configuration says otherwise). Claude Code skips a file over 4 MiB, reads only the start of a
// file it loads on demand past a limit set by the model's context window, and only the first
// 200 lines or 25 KB of its auto memory's MEMORY.md (code.claude.com/docs/en/memory). The host
// reports each file's size, never its text (context.rs); the window decides what to warn about,
// and remembers on this device which warnings the reader dismissed
// (instruction-dismissals.svelte.ts). A cut cannot be dismissed.
import type { ContextSnapshot } from './context';
import { deviceStorage } from './device-storage';
import { formatBytes } from './tool-output';

/** Claude Code warns about an instruction file from this many characters (200K context window). */
export const LARGE_INSTRUCTION_CHARS = 40_000;
/** Claude Code skips an instruction file over 4 MiB. */
export const CLAUDE_SKIPS_BYTES = 4 * 1024 * 1024;
/** Claude Code loads the first 200 lines or 25 KB of MEMORY.md, whichever comes first. */
export const MEMORY_INDEX_LINES = 200;
export const MEMORY_INDEX_BYTES = 25_000;

/**
 * The characters Claude Code reads of a file it loads on demand, such as a rule scoped by `paths`:
 * 40,000 with a 200K context window, 150,000 with a 1M one (200,000 for Opus and Sonnet 4.6, which
 * this leaves at 150,000). An unknown window counts as 1M, so that a cut is never claimed in error;
 * a file that large is listed as large either way.
 */
export function claudeOnDemandChars(contextWindow?: number): number {
  return contextWindow !== undefined && contextWindow < 1_000_000 ? 40_000 : 150_000;
}

/** What an agent reads of a file it leaves the rest of out: none of it when `reads` is 0. */
export type InstructionCut = {
  agent: 'Claude' | 'Codex';
  reads: number;
  unit: 'bytes' | 'characters' | 'lines';
};

export type InstructionWarning = {
  /** What a dismissal names: the place, the file and why it is listed. */
  key: string;
  name: string;
  path: string;
  /** Its characters, or its bytes where the host did not count them. */
  chars: number;
  bytes: number;
  /** What the agent reads of it, when it cuts it: a warning that cannot be dismissed. */
  cut?: InstructionCut;
};

const LOADED = new Set(['discovered', 'reported']);

/**
 * The files of a snapshot that the agent loads and that are large, or that it reads only part of.
 * `place` names where they are (instructionPlace), so the same path elsewhere is apart, and
 * `contextWindow` is the model's where the snapshot does not report it.
 */
export function instructionWarnings(
  snapshot: ContextSnapshot | undefined,
  place: string,
  contextWindow?: number,
): InstructionWarning[] {
  if (!snapshot) return [];
  const claude = snapshot.provider === 'claude';
  const files = snapshot.entries.filter(
    (e) =>
      e.bytes !== undefined &&
      LOADED.has(e.status) &&
      (e.kind === 'instructions' || (claude && e.kind === 'memories' && e.name === 'MEMORY.md')),
  );
  const cuts = new Map<string, InstructionCut>();
  // Codex reads its project files from the repository's root down, within one budget, and leaves
  // out what goes past it; a limit of 0 turns project files off.
  const limit = snapshot.provider === 'codex' ? snapshot.instructionLimit : undefined;
  if (limit) {
    let left = limit;
    for (const entry of files.filter((e) => e.scope === 'Project')) {
      const bytes = entry.bytes ?? 0;
      if (bytes > left) cuts.set(entry.path, { agent: 'Codex', reads: left, unit: 'bytes' });
      left = Math.max(0, left - bytes);
    }
  }
  if (claude) {
    const onDemand = claudeOnDemandChars(snapshot.contextWindow ?? contextWindow);
    for (const entry of files) {
      const bytes = entry.bytes ?? 0;
      const chars = entry.chars ?? bytes;
      const lines = entry.lines ?? 0;
      if (bytes > CLAUDE_SKIPS_BYTES) {
        cuts.set(entry.path, { agent: 'Claude', reads: 0, unit: 'bytes' });
      } else if (entry.kind === 'memories') {
        const overLines = lines > MEMORY_INDEX_LINES;
        const overBytes = bytes > MEMORY_INDEX_BYTES;
        // Whichever limit comes first, its first 200 lines taken at its average line's size.
        const linesFirst =
          overLines && (!overBytes || (bytes / lines) * MEMORY_INDEX_LINES <= MEMORY_INDEX_BYTES);
        if (linesFirst)
          cuts.set(entry.path, { agent: 'Claude', reads: MEMORY_INDEX_LINES, unit: 'lines' });
        else if (overBytes)
          cuts.set(entry.path, { agent: 'Claude', reads: MEMORY_INDEX_BYTES, unit: 'bytes' });
      } else if (entry.scoped && chars > onDemand) {
        cuts.set(entry.path, { agent: 'Claude', reads: onDemand, unit: 'characters' });
      }
    }
  }
  return files.flatMap((entry) => {
    const chars = entry.chars ?? entry.bytes ?? 0;
    const cut = cuts.get(entry.path);
    if (!cut && (entry.kind !== 'instructions' || chars < LARGE_INSTRUCTION_CHARS)) return [];
    return [
      {
        key: JSON.stringify([place, entry.path, cut ? 'cut' : 'large']),
        name: entry.name,
        path: entry.path,
        chars,
        bytes: entry.bytes ?? 0,
        ...(cut ? { cut } : {}),
      },
    ];
  });
}

/** The badge Model context's button wears for these warnings: red while a file is cut. */
export function instructionBadge(warnings: InstructionWarning[]): 'danger' | 'warning' | null {
  return warnings.some((w) => w.cut) ? 'danger' : warnings.length ? 'warning' : null;
}

/** What an agent reads of a file it cuts, as the warning says it. */
export function cutText(cut: InstructionCut): string {
  if (!cut.reads) return `${cut.agent} skips it`;
  const amount =
    cut.unit === 'bytes' ? formatBytes(cut.reads) : `${cut.reads.toLocaleString('en')} ${cut.unit}`;
  return `${cut.agent} reads the first ${amount}`;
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
const deviceStore = (): Store => deviceStorage();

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
