import { describe, expect, it } from 'vitest';
import { usageCache, usageCacheKey } from './usage-cache';
import type { UsageSnapshot } from './usage';

const first = '00000000-0000-4000-8000-000000000001';
const second = '00000000-0000-4000-8000-000000000002';
const viewer = 'agent-studio.private-workspace.v1:https://relay.example.com:owner:original';

const reading = (
  connectionId: string,
  usedPercent: number,
  rest: Partial<UsageSnapshot> = {},
): UsageSnapshot => ({
  provider: 'claude',
  connectionId,
  checkedAt: 1_800_000_000,
  windows: [
    {
      id: 'five-hour',
      label: '5-hour',
      usedPercent,
      resetsAt: 1_800_010_000,
      windowMinutes: 300,
      model: null,
      bucket: 'claude',
    },
  ],
  context: null,
  credits: {
    kind: 'claude',
    enabled: true,
    used: 12.5,
    limit: 100,
    currency: 'USD',
    usedPercent: 12.5,
  },
  detail: 'Fixture',
  ...rest,
});

function memory() {
  const data = new Map<string, string>();
  return {
    data,
    getItem: (key: string) => data.get(key) ?? null,
    setItem: (key: string, value: string) => void data.set(key, value),
    removeItem: (key: string) => void data.delete(key),
  };
}

describe('usage readings kept on this device', () => {
  it('keeps the readings of the accounts the workspace holds and brings them back marked kept', () => {
    const storage = memory();
    const cache = usageCache(() => storage);
    const known = new Set([first, second]);
    cache.save(
      'desktop',
      {
        [`claude::${first}`]: reading(first, 40, {
          live: {
            accountChanged: '',
            authMode: 'oauth-fixture',
            planType: 'max',
            limitStatus: null,
          },
        }),
        [`claude:opus:${first}`]: reading(first, 40, {
          context: { model: 'claude-opus-5', tokens: 1_000_000, source: 'Fixture' },
        }),
        // Made of live updates alone, it does not say which limits the account has.
        [`claude::${second}`]: reading(second, 70, { partial: true }),
        // Of a connection the workspace no longer holds, or kept under another account's key.
        'claude::gone': reading('gone', 10),
        [`codex::${first}`]: reading(first, 10),
      },
      known,
    );
    expect([...storage.data.keys()]).toEqual([usageCacheKey('desktop')]);
    // The live account details stay in session memory.
    expect(storage.data.get(usageCacheKey('desktop'))).not.toContain('oauth-fixture');
    const loaded = cache.load('desktop', known);
    expect(Object.keys(loaded)).toEqual([`claude::${first}`, `claude:opus:${first}`]);
    expect(loaded[`claude::${first}`]).toEqual({ ...reading(first, 40), kept: true });
    expect(loaded[`claude:opus:${first}`].context?.tokens).toBe(1_000_000);
    // Kept again as they are, they lose the mark, which only a start of the app gives them.
    cache.save('desktop', loaded, known);
    expect(storage.data.get(usageCacheKey('desktop'))).not.toContain('kept');
    expect(cache.load('desktop', known)).toEqual(loaded);
  });

  it('forgets readings of connections the workspace no longer holds, and any it cannot read', () => {
    const storage = memory();
    const cache = usageCache(() => storage);
    cache.save('desktop', { [`claude::${first}`]: reading(first, 40) }, new Set([first]));
    expect(cache.load('desktop', new Set([second]))).toEqual({});
    const saved = (value: unknown) =>
      storage.data.set(usageCacheKey('desktop'), JSON.stringify(value));
    saved({ version: 2, readings: { [`claude::${first}`]: reading(first, 40) } });
    expect(cache.load('desktop', new Set([first]))).toEqual({});
    saved({
      version: 1,
      readings: {
        [`claude::${first}`]: { ...reading(first, 40), windows: 'none' },
        [`claude::${second}`]: reading(first, 40),
        [`claude:sonnet:${first}`]: reading(first, 55),
      },
    });
    expect(Object.keys(cache.load('desktop', new Set([first, second])))).toEqual([
      `claude:sonnet:${first}`,
    ]);
    storage.data.set(usageCacheKey('desktop'), '{damaged');
    expect(cache.load('desktop', new Set([first]))).toEqual({});
  });

  it('keeps a Viewer workspace’s readings under its own key, and none without a workspace', () => {
    const storage = memory();
    const cache = usageCache(() => storage);
    const known = new Set([first]);
    cache.save(viewer, { [`claude::${first}`]: reading(first, 40) }, known);
    expect([...storage.data.keys()]).toEqual([`${viewer}:usage`]);
    expect(Object.keys(cache.load(viewer, known))).toEqual([`claude::${first}`]);
    expect(cache.load('desktop', known)).toEqual({});
    cache.save(null, { [`claude::${first}`]: reading(first, 40) }, known);
    expect(cache.load(null, known)).toEqual({});
    expect(storage.data.size).toBe(1);
    // Nothing left to keep removes the entry.
    cache.save(viewer, {}, known);
    expect(storage.data.size).toBe(0);
  });

  it('reads the accounts as before when storage is unavailable', () => {
    const failing = {
      getItem: () => {
        throw new Error('Blocked');
      },
      setItem: () => {
        throw new Error('Blocked');
      },
      removeItem: () => {
        throw new Error('Blocked');
      },
    };
    const known = new Set([first]);
    for (const cache of [usageCache(() => failing), usageCache(() => undefined)]) {
      expect(() =>
        cache.save('desktop', { [`claude::${first}`]: reading(first, 40) }, known),
      ).not.toThrow();
      expect(cache.load('desktop', known)).toEqual({});
    }
  });
});
