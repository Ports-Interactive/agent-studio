/**
 * Works out the limit estimate (src/lib/limit-use.ts) on a thread of its own.
 *
 * It weighs every reply there is, and it is worked out again every few seconds while any reply
 * runs. On the window's own thread that was what made 1.5.0 stutter (2026-12-07): with 4,092
 * replies it held the window for 64 ms about every five seconds, so that it froze for more than
 * 50 ms 9.1 times a minute where 1.4.8 did 2.4 times, and for longer the more replies there are
 * (docs/standards/performance.md). The window now only reads the replies that changed
 * (src/lib/limit-replies.ts) and takes what changed of the estimate.
 */
import type { ChatReplies } from './limit-replies';
import {
  changedLimitUse,
  createLimitEstimate,
  noLimitUse,
  type LimitChange,
  type LimitChanges,
  type LimitUseEstimate,
  type ReplyRecord,
} from './limit-use';

/** What an estimate is worked out from. */
export type LimitInput = Pick<LimitChange, 'accounts' | 'live' | 'now'> & {
  chats: readonly ChatReplies[];
};

export function createLimitThread(onEstimate: (estimate: LimitUseEstimate) => void) {
  // The thread, or the estimate worked out here where none runs.
  let thread: Worker | undefined;
  let here: ReturnType<typeof createLimitEstimate> | undefined;
  // The replies it holds, by chat.
  let held = new Map<string, readonly ReplyRecord[]>();
  let latest: LimitInput | undefined;
  let estimate = noLimitUse;

  function take(changes: LimitChanges) {
    if (!changes.runs.length && !changes.chats.length) return;
    estimate = changedLimitUse(estimate, changes);
    onEstimate(estimate);
  }
  function start() {
    try {
      thread = new Worker(new URL('./limit-use.worker.ts', import.meta.url), { type: 'module' });
      thread.onmessage = ({ data }: MessageEvent<LimitChanges>) => take(data);
      thread.onmessageerror = withoutThread;
      thread.onerror = (event) => {
        event.preventDefault();
        withoutThread();
      };
    } catch {
      here = createLimitEstimate();
    }
  }
  function stop() {
    if (thread) {
      thread.onmessage = thread.onmessageerror = thread.onerror = null;
      thread.terminate();
    }
    thread = here = undefined;
    held = new Map();
  }
  // A thread whose file is gone, as in a Viewer left open while its relay was updated: the window
  // works the estimate out itself.
  function withoutThread() {
    stop();
    here = createLimitEstimate();
    if (latest) send(latest);
  }
  function send({ chats, accounts, live, now }: LimitInput) {
    const changed: LimitChange['changed'] = [];
    const next: typeof held = new Map();
    for (const { id, records } of chats) {
      next.set(id, records);
      if (held.get(id) !== records) changed.push([id, records]);
    }
    for (const id of held.keys()) if (!next.has(id)) changed.push([id, null]);
    held = next;
    const change: LimitChange = { changed, order: [...next.keys()], accounts, live, now };
    if (here) take(here(change));
    else thread?.postMessage(change);
  }

  return {
    /** Has the estimate worked out again, and tells what it came to where that changed. */
    update(input: LimitInput) {
      latest = input;
      if (!thread && !here) start();
      send(input);
    },
    /** Forgets every reply, as when another workspace takes the place of theirs. */
    clear() {
      stop();
      latest = undefined;
      estimate = noLimitUse;
      onEstimate(estimate);
    },
  };
}
