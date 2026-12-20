import { SvelteSet } from 'svelte/reactivity';
import type { HostBackgroundWork } from './background-work';
import { MonitorReports } from './monitored-chats';
import type { Presence } from './sync';

// Chats as one text, so that what reads them follows their changes alone.
const named = (chats: Iterable<string>) => [...new Set(chats)].sort().join();
const fromNames = (names: string) => (names ? names.split(',') : []);

/**
 * The chats Monitors keep at work (src/lib/monitored-chats.ts) as a window knows them: this
 * computer's, as its app lists them, and other computers', as their heartbeats last said. A chat
 * whose reply ended while chats its agent started still work for it has not finished either, and
 * goes on by itself once they bring something (src/lib/chat-calls.ts).
 */
export class MonitorWatch {
  #work: () => Record<string, HostBackgroundWork>;
  #awaiting: () => Iterable<string>;
  #reports = new MonitorReports();
  #elsewhere = $state('');
  // Chats whose reply another computer completed, until its heartbeat, which a device reads after
  // the chats of the same poll, says whether a Monitor goes on there.
  #completed = new SvelteSet<string>();
  #here = $derived.by(() => {
    const work = this.#work();
    return named([...Object.keys(work).filter((id) => work[id].monitored), ...this.#awaiting()]);
  });
  /** All of them, as one text that changes when they do. */
  readonly names = $derived(
    named([...fromNames(this.#here), ...fromNames(this.#elsewhere), ...this.#completed]),
  );
  readonly chats: ReadonlySet<string> = $derived(new Set(fromNames(this.names)));
  /** Those another computer's Monitors keep at work. */
  readonly elsewhere: ReadonlySet<string> = $derived(new Set(fromNames(this.#elsewhere)));

  /**
   * `work` is what the app lists of this computer's chats, and `awaiting` its chats that go on once
   * chats they started have ended.
   */
  constructor(
    work: () => Record<string, HostBackgroundWork>,
    awaiting: () => Iterable<string> = () => [],
  ) {
    this.#work = work;
    this.#awaiting = awaiting;
  }
  /** Whether they keep the chat at work, or nothing while another computer has yet to say. */
  keeps = (id: string) => (this.#completed.has(id) ? undefined : this.chats.has(id));
  /** Those this computer's Monitors keep at work, which its heartbeat names. */
  here = () => fromNames(this.#here);
  /** Takes in what the other computers say, as a poll brought it to the device `self`. */
  hear(peers: readonly Presence[], self?: string) {
    for (const peer of peers)
      if (peer.environmentId !== self)
        this.#reports.hear(peer.environmentId, peer.monitoring, peer.seenAt);
    // The relay's time, at which it took this device's own heartbeat.
    const now = peers.find((p) => p.environmentId === self)?.seenAt ?? Date.now();
    this.#elsewhere = named(this.#reports.chats(now));
    this.#completed.clear();
  }
  /** A reply another computer ran completed: the poll under way, or the next, tells the rest. */
  completes(id: string) {
    this.#completed.add(id);
    // No poll that stays unanswered keeps a chat from finishing.
    setTimeout(() => this.#completed.delete(id), 15_000);
  }
  /** A poll failed: the computers' last word stands. */
  unheard() {
    this.#completed.clear();
  }
  /** Another workspace, or none: what computers said no longer counts. */
  forget() {
    this.#reports = new MonitorReports();
    this.#elsewhere = '';
    this.#completed.clear();
  }
}
