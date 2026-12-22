/**
 * Chats that Claude Monitors keep at work (requested 2026-12-08: "not consider a chat as finished
 * while it has a monitor running"). A reply can end while a Monitor it armed goes on watching, and
 * each event, exit and expiry of that Monitor begins a turn of the CLI's own, whose agent acts on
 * it and often arms the next one. Until that is over the chat has not finished, though its reply
 * completed: no alert, chime, phone push or green dot, and no place in the pending counts. Then it
 * finishes as any chat does, told once.
 *
 * Only the computer that runs a chat knows its Monitors (src-tauri/core/src/background_work.rs). Its
 * window hears of them from the app, and its heartbeat names those chats to the relay and, through
 * it, to the other devices. Nothing of this is saved.
 */

/**
 * How long a computer's last word on its Monitors stands once it falls silent, so that a lost
 * connection or a restarted relay finishes nothing, and a computer turned off with a Monitor
 * running does not keep its chats from finishing for good.
 */
export const monitorSilence = 5 * 60_000;

const none: ReadonlySet<string> = new Set();

type ChatPlace = { archived?: boolean; updatedAt?: string };
/**
 * Whether the user moved the chat to History between two looks at it, which ends its Monitors as it
 * ends its CLI. A start of the app moves every chat there too, those another computer's Monitors
 * keep at work included, and leaves the time of their last use as it was.
 */
export const putAway = (before: ChatPlace, after: ChatPlace) =>
  !!after.archived && !before.archived && after.updatedAt !== before.updatedAt;

type Report = { chats: ReadonlySet<string>; at: number; start?: string };
/** What each computer last said of the chats its Monitors keep at work, in the relay's time. */
export class MonitorReports {
  #computers = new Map<string, Report>();
  #since: number;
  /** `since` is when listening began: what a computer said before is unknown. */
  constructor(since = 0) {
    this.#since = since;
  }
  /**
   * A computer that names none, as one of an earlier release does, keeps none. `start` names the
   * start of its app that speaks.
   */
  hear(computer: string, chats: readonly string[] | undefined, at: number, start?: string) {
    const last = this.#computers.get(computer);
    if (last && last.at > at) return;
    this.#computers.set(computer, { chats: chats?.length ? new Set(chats) : none, at, start });
  }
  /** The start of the computer's app that spoke last. */
  start(computer: string): string | undefined {
    return this.#computers.get(computer)?.start;
  }
  /** The computer whose Monitors keep the chat at work. */
  keeper(chat: string, now: number): string | undefined {
    for (const [computer, { chats, at }] of this.#computers)
      if (now - at < monitorSilence && chats.has(chat)) return computer;
    return undefined;
  }
  /** Every chat some computer's Monitors keep at work. */
  chats(now: number): Set<string> {
    const kept = new Set<string>();
    for (const { chats, at } of this.#computers.values())
      if (now - at < monitorSilence) for (const chat of chats) kept.add(chat);
    return kept;
  }
  /**
   * What a computer's word is worth on Monitors the app had that began with `start`: what it `said`
   * lately, nothing once it has been `silent` too long, or still `awaited`, as after this listener
   * started again. An app that started `anew` knows nothing of those, which ended with the one
   * before it.
   */
  word(computer: string, now: number, start?: string): 'said' | 'silent' | 'awaited' | 'anew' {
    const last = this.#computers.get(computer);
    if (!last) return now - this.#since < monitorSilence ? 'awaited' : 'silent';
    if (now - last.at >= monitorSilence) return 'silent';
    return start && last.start && last.start !== start ? 'anew' : 'said';
  }
}
