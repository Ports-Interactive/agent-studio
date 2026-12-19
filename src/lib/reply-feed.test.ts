import { describe, expect, it, vi } from 'vitest';
import type { RunEvent } from './domain';
import {
  CHECK_EVERY,
  LONGEST_QUIET,
  QUIET,
  createReplyFeeds,
  type FeedChannel,
  type FeedTrouble,
} from './reply-feed';

const text = (value: string): RunEvent => ({ kind: 'text', text: value });

function fakeHost() {
  let time = 1_000_000;
  let nextId = 1;
  const channels: FeedChannel[] = [];
  const released: FeedChannel[] = [];
  const follows: { runId: string; after: number; channel: FeedChannel }[] = [];
  const reports: FeedTrouble[] = [];
  const heads = new Map<string, number>();
  let checks: (() => void) | undefined;
  let stopped = 0;
  const feeds = createReplyFeeds({
    channel: () => {
      const channel = { id: nextId++, onmessage: () => {} };
      channels.push(channel);
      return channel;
    },
    release: (channel) => released.push(channel),
    follow: async (runId, after, channel) => void follows.push({ runId, after, channel }),
    heads: async () => new Map(heads),
    report: (trouble) => reports.push(trouble),
    now: () => time,
    repeat: (run, ms) => {
      expect(ms).toBe(CHECK_EVERY);
      checks = run;
      return () => {
        stopped++;
        checks = undefined;
      };
    },
  });
  return {
    feeds,
    channels,
    released,
    follows,
    reports,
    heads,
    advance: (ms: number) => (time += ms),
    running: () => !!checks,
    stopped: () => stopped,
  };
}

describe('reply feeds', () => {
  it('applies each message in order and holds the number of the newest event it brings', () => {
    const host = fakeHost();
    const seen: string[] = [];
    const channel = host.feeds.open('run', (event) => seen.push(event.text ?? ''));
    channel.onmessage({ events: [text('a'), text('b')], seq: 0 });
    expect(host.feeds.held().get('run')).toBe(0);
    channel.onmessage({ events: [text('c')], seq: 12 });
    channel.onmessage({ events: [], seq: 12 });
    expect(seen).toEqual(['a', 'b', 'c']);
    expect(host.feeds.held().get('run')).toBe(12);
  });

  it('follows a reply ahead of it again from what it holds once nothing arrives', async () => {
    const host = fakeHost();
    const seen: string[] = [];
    const first = host.feeds.open('run', (event) => seen.push(event.text ?? ''));
    first.onmessage({ events: [text('one')], seq: 1 });
    host.heads.set('run', 40);
    // Still arriving, or holding everything: nothing to do.
    host.advance(QUIET - 1);
    await host.feeds.check();
    host.heads.set('run', 1);
    host.advance(QUIET);
    await host.feeds.check();
    expect(host.follows).toEqual([]);
    // The reply is ahead and nothing came for as long as `QUIET`.
    host.heads.set('run', 40);
    await host.feeds.check();
    expect(host.follows).toEqual([{ runId: 'run', after: 1, channel: host.channels[1] }]);
    expect(host.released).toEqual([first]);
    expect(host.reports).toEqual([
      {
        kind: 'followedAgain',
        noticedAt: expect.any(Number),
        detail: 'Held 1 of 40 events after 20 s without one',
      },
    ]);
    // What the old channel still brings is ignored; the new one goes on from there.
    first.onmessage({ events: [text('late')], seq: 2 });
    host.channels[1].onmessage({ events: [text('two'), text('three')], seq: 40 });
    expect(seen).toEqual(['one', 'two', 'three']);
    expect(host.feeds.held().get('run')).toBe(40);
  });

  it('waits twice as long each time following again brings nothing, until it does', async () => {
    const host = fakeHost();
    host.feeds.open('run', () => {});
    host.heads.set('run', 5);
    const waits: number[] = [];
    let waited = 0;
    while (host.follows.length < 7) {
      host.advance(1_000);
      waited += 1_000;
      const before = host.follows.length;
      await host.feeds.check();
      if (host.follows.length > before) {
        waits.push(waited);
        waited = 0;
      }
    }
    expect(waits).toEqual([
      QUIET,
      2 * QUIET,
      4 * QUIET,
      8 * QUIET,
      16 * QUIET,
      LONGEST_QUIET,
      LONGEST_QUIET,
    ]);
    // The diagnostics hear of the first only.
    expect(host.reports).toHaveLength(1);
    // A message that brings the window further makes the next wait short again.
    host.follows.at(-1)!.channel.onmessage({ events: [], seq: 5 });
    host.heads.set('run', 9);
    host.advance(QUIET);
    await host.feeds.check();
    expect(host.follows.at(-1)!.after).toBe(5);
  });

  it('applies the events after one it cannot apply, and reports each failure once', () => {
    const host = fakeHost();
    const seen: string[] = [];
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {});
    const channel = host.feeds.open('run', (event) => {
      if (event.text === 'bad') throw new Error('Cannot read the tool');
      seen.push(event.text ?? '');
    });
    channel.onmessage({ events: [text('a'), text('bad'), text('b')], seq: 3 });
    channel.onmessage({ events: [text('bad'), text('c')], seq: 5 });
    errors.mockRestore();
    expect(seen).toEqual(['a', 'b', 'c']);
    expect(host.feeds.held().get('run')).toBe(5);
    expect(host.reports).toEqual([
      {
        kind: 'eventFailed',
        noticedAt: expect.any(Number),
        detail: 'text: Error: Cannot read the tool',
      },
    ]);
  });

  it('leaves alone a reply the app no longer runs, and checks only while it follows one', async () => {
    const host = fakeHost();
    const first = host.feeds.open('a', () => {});
    const second = host.feeds.open('b', () => {});
    expect(host.running()).toBe(true);
    host.advance(10 * QUIET);
    await host.feeds.check();
    expect(host.follows).toEqual([]);
    host.feeds.close('a', first);
    expect(host.stopped()).toBe(0);
    // Messages on their way after the call answered are still applied.
    const seen: string[] = [];
    host.feeds.close('b', second);
    expect(host.stopped()).toBe(1);
    expect(host.running()).toBe(false);
    const third = host.feeds.open('c', (event) => seen.push(event.text ?? ''));
    host.feeds.close('c', third);
    third.onmessage({ events: [text('last')], seq: 1 });
    expect(seen).toEqual(['last']);
  });

  it('keeps following a reply the window began to follow again', async () => {
    const host = fakeHost();
    const first = host.feeds.open('run', () => {});
    const again = host.feeds.open('run', () => {});
    // The earlier call answering leaves the later one checked.
    host.feeds.close('run', first);
    host.heads.set('run', 3);
    host.advance(QUIET);
    await host.feeds.check();
    expect(host.follows).toHaveLength(1);
    host.feeds.close('run', again);
    expect(host.running()).toBe(false);
  });
});
