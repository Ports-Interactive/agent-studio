/**
 * What a command prints while it runs, followed for as long as its reader has it open (asked for on
 * 2026-12-26; the core's live_output.rs reads it where the CLI keeps it). It is never saved, synced
 * or exported, and once the command ended its result stands in its place (`readToolOutput`).
 */
import { z } from 'zod';

const position = z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER);
/** Where a reader is in it, as the answer before told. */
export const livePlaceSchema = z.object({ from: position, seen: position, known: z.boolean() });
export type LivePlace = z.infer<typeof livePlaceSchema>;
/** What a command printed since: the lines that ended, and the one it is at, which comes again. */
export const livePartSchema = livePlaceSchema.extend({
  lines: z.string(),
  line: z.string(),
  over: z.boolean(),
});
export type LivePart = z.infer<typeof livePartSchema>;

/** A piece of its lines is drawn by itself, so that more of them draws only the last anew. */
const PIECE = 16_000;

/** All a command printed so far. */
export interface LiveText {
  /** The lines that ended, without the end of each piece's last. */
  pieces: string[];
  /** The line it is at. */
  line: string;
  /** Where its reader is. Without one its computer has yet to say, or cannot. */
  at?: LivePlace;
  over: boolean;
}
export const noText: LiveText = { pieces: [], line: '', over: false };

export function grown(text: LiveText, part: LivePart): LiveText {
  const pieces = [...text.pieces];
  if (part.lines) {
    const lines = part.lines.replace(/\n$/, '');
    const last = pieces.at(-1);
    if (last !== undefined && last.length + lines.length < PIECE)
      pieces[pieces.length - 1] = `${last}\n${lines}`;
    else pieces.push(lines);
  }
  const { from, seen, known } = part;
  return { pieces, line: part.line, at: { from, seen, known }, over: part.over };
}

export const hasLines = (text?: LiveText) => !!text && (text.pieces.length > 0 || !!text.line);
export const wholeText = (text: LiveText) =>
  [...text.pieces, ...(text.line ? [text.line] : [])].join('\n');

/** Resolves once the page shows: nobody reads along in one that does not. */
function shown(): Promise<void> {
  if (typeof document === 'undefined' || document.visibilityState !== 'hidden')
    return Promise.resolve();
  return new Promise((resolve) => {
    const look = () => {
      if (document.visibilityState === 'hidden') return;
      document.removeEventListener('visibilitychange', look);
      resolve();
    };
    document.addEventListener('visibilitychange', look);
  });
}

/**
 * Reads what a command prints from where `text` ends, and tells it as it comes, until it is over, its
 * computer cannot say or what this returns is called. One that runs beside its reply `waits` for nothing
 * where it is not known what it prints.
 */
export function followOutput({
  read,
  text = noText,
  waits,
  rest,
  tells,
}: {
  read: (after?: LivePlace) => Promise<LivePart>;
  text?: LiveText;
  waits: boolean;
  /** How long it is before more is asked for, in milliseconds. */
  rest: number;
  tells: (text: LiveText) => void;
}): () => void {
  let stopped = false;
  void (async () => {
    while (!stopped) {
      await shown();
      if (stopped) return;
      let part: LivePart;
      try {
        part = await read(text.at);
      } catch {
        // A computer of an earlier release, or one that cannot be reached: its result still comes.
        if (!stopped && !text.at) tells({ ...text, at: { from: 0, seen: 0, known: false } });
        return;
      }
      if (stopped) return;
      text = grown(text, part);
      tells(text);
      if (part.over || !(part.known || waits)) return;
      await new Promise((resolve) => setTimeout(resolve, rest));
    }
  })();
  return () => {
    stopped = true;
  };
}
