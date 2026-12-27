/** What a chat in use, or a run beside it, does and holds for its user, as its row tells it. */
export type RowState = {
  /** It works by itself, or goes on by itself once what it waits for is there. */
  works?: boolean;
  /** It waits for its user's answer. */
  asks?: boolean;
  /** Its reply ended and its user has not seen that yet. */
  ended?: boolean;
  /** That reply failed. */
  failed?: boolean;
  /** Its row is among those in use, where one that does nothing is its user's turn. */
  listed?: boolean;
};

/**
 * How a row stands among the others, as the classes its look goes by (styles.css; the native
 * window's rows have the same, native/src/sidebar/rows). What works by itself steps back, grey, and
 * what is its user's turn stands out in white, in the colour of its mark until they saw it
 * (requested 2026-12-27: "simply the running chats becoming gray while the finished ones turn white
 * (text)", and of a coloured row that it "also applies to questions"). History has none of it: its
 * rows look as they always did.
 */
export function rowStands({ works, asks, ended, failed, listed }: RowState): string {
  if (asks) return 'yours is-needs';
  if (works) return 'at-work';
  if (ended) return failed ? 'yours is-bad' : 'yours is-done';
  return listed ? 'yours' : '';
}
