// The events of the replies this computer runs, as this window follows them through Tauri's
// channels (src-tauri/src/reply_feed.rs). Requested 2026-12-19, after a Codex reply's window showed
// the same two running rows for 13 hours while the reply made 20,079 more calls: a channel delivers
// its messages in order, so one that never arrived (a send the window thread refused, a large one
// whose separate fetch failed, an event the window could not apply) held back every later message
// for good. Each message now names the reply's newest event the window holds once it is applied,
// and a window that finds a reply ahead of it while nothing arrives follows it again from there.
import type { RunEvent } from './domain';

/** What the app sends of a reply in one message. */
export type Delivery = { events: RunEvent[]; seq: number };

/** A channel as Tauri's: its callback's id, and what it calls with each message. */
export type FeedChannel = { id: number; onmessage: (delivery: Delivery) => void };

/** Trouble with a reply's events, for the app's diagnostics (docs/standards/diagnostics.md). */
export type FeedTrouble = {
  kind: 'followedAgain' | 'eventFailed';
  noticedAt: number;
  detail: string;
};

export type FeedHost = {
  channel: () => FeedChannel;
  /** Stops a channel the window no longer reads, so what it held back can go. */
  release: (channel: FeedChannel) => void;
  /** Follows the reply again from the number `after` through `channel` (`follow_run`). */
  follow: (runId: string, after: number, channel: FeedChannel) => Promise<unknown>;
  /** The number of each running reply's newest event (`live_runs`). */
  heads: () => Promise<Map<string, number>>;
  report: (trouble: FeedTrouble) => void;
  now?: () => number;
  repeat?: (run: () => void, ms: number) => () => void;
};

/** How often the window compares what it holds of each reply with the reply. */
export const CHECK_EVERY = 5_000;
/** How long a reply ahead of the window may send it nothing before the window follows it again. */
export const QUIET = 10_000;
/** The longest wait between two follows of a reply whose events still do not arrive. */
export const LONGEST_QUIET = 5 * 60_000;

type Followed = {
  runId: string;
  onEvent: (event: RunEvent) => void;
  /** The channel the call that follows the reply was given. */
  first: FeedChannel;
  /** The channel the window reads now. */
  channel: FeedChannel;
  /** The number of the reply's newest event the window holds. */
  seq: number;
  /** When a message last arrived, or the window began to follow the reply again. */
  heard: number;
  /** Follows again since the last that brought the window further. */
  again: number;
  /** Whether the diagnostics have heard of a follow again of this reply, which they keep once. */
  told?: boolean;
};

export function createReplyFeeds(host: FeedHost) {
  const now = host.now ?? Date.now;
  const repeat =
    host.repeat ??
    ((run: () => void, ms: number) => {
      const timer = setInterval(run, ms);
      return () => clearInterval(timer);
    });
  const followed = new Map<string, Followed>();
  const reported = new Set<string>();
  let stopChecks: (() => void) | undefined;
  let checking = false;

  function apply(entry: Followed, event: RunEvent) {
    try {
      entry.onEvent(event);
    } catch (error) {
      // An event the window cannot apply must not hold back those after it.
      console.error(error);
      const detail = `${event?.kind ?? 'event'}: ${String(error)}`.slice(0, 500);
      if (reported.has(detail)) return;
      reported.add(detail);
      host.report({ kind: 'eventFailed', noticedAt: now(), detail });
    }
  }

  function channelFor(entry: Followed): FeedChannel {
    const channel = host.channel();
    channel.onmessage = (delivery) => {
      // A channel the window followed the reply again past says nothing more.
      if (entry.channel !== channel) return;
      entry.heard = now();
      for (const event of Array.isArray(delivery?.events) ? delivery.events : [])
        apply(entry, event);
      if (Number.isSafeInteger(delivery?.seq) && delivery.seq > entry.seq) {
        entry.seq = delivery.seq;
        entry.again = 0;
      }
    };
    return channel;
  }

  // Each follow again that brings nothing waits twice as long as the one before.
  const quietFor = (entry: Followed) => Math.min(LONGEST_QUIET, QUIET * 2 ** entry.again);

  function followAgain(entry: Followed, head: number, at: number) {
    const old = entry.channel;
    entry.channel = channelFor(entry);
    host.release(old);
    // The app keeps its newest 30 reports, which a reply that stays stuck would fill.
    if (!entry.told) {
      entry.told = true;
      host.report({
        kind: 'followedAgain',
        noticedAt: at,
        detail: `Held ${entry.seq} of ${head} events after ${Math.round((at - entry.heard) / 1000)} s without one`,
      });
    }
    entry.heard = at;
    entry.again += 1;
    // It answers with the reply's end, which the call that began following answers with too.
    void host.follow(entry.runId, entry.seq, entry.channel).catch(() => {});
  }

  async function check() {
    if (checking || !followed.size) return;
    checking = true;
    try {
      const heads = await host.heads();
      const at = now();
      for (const entry of followed.values()) {
        const head = heads.get(entry.runId);
        if (head === undefined || head <= entry.seq || at - entry.heard < quietFor(entry)) continue;
        followAgain(entry, head, at);
      }
    } catch {
      // The next check asks again.
    } finally {
      checking = false;
    }
  }

  return {
    /**
     * Begins following the reply `runId`, whose events go to `onEvent`: the channel to give the
     * call that follows it (`run_agent` or `follow_run`).
     */
    open(runId: string, onEvent: (event: RunEvent) => void): FeedChannel {
      const entry = { runId, onEvent, seq: 0, heard: now(), again: 0 } as Followed;
      entry.channel = entry.first = channelFor(entry);
      followed.set(runId, entry);
      stopChecks ??= repeat(() => void check(), CHECK_EVERY);
      return entry.channel;
    },
    /**
     * The call given `channel` answered with the reply's end. The window stops checking the
     * reply, and still applies the messages on their way.
     */
    close(runId: string, channel: FeedChannel) {
      if (followed.get(runId)?.first !== channel) return;
      followed.delete(runId);
      if (followed.size) return;
      stopChecks?.();
      stopChecks = undefined;
    },
    /** The number of the newest event the window holds of each reply it follows. */
    held: () => new Map([...followed.values()].map((entry) => [entry.runId, entry.seq])),
    check,
  };
}

export type ReplyFeeds = ReturnType<typeof createReplyFeeds>;
