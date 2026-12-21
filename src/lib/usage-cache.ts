// Each account's latest usage readings, kept on this device so that the next start of the app has
// what the bars last showed while it reads the accounts again (requested 2026-12-03, when the bars
// below the composer waited gray as Checking… at each start, and the overall usage in Connections
// and Settings moved with each reading that came in). Kept by usage key as they were read: limits,
// credits and the model's context capacity, never the live account details (sign-in mode, plan,
// Claude's refusal), which stay in session memory, and never a reading made of live updates
// alone, which does not list the account's limits. Never synced, and forgotten for connections the
// workspace no longer holds. The desktop keeps them with this device's other settings
// (src/lib/device-storage.ts); a Viewer under its workspace's key, cleared with that workspace's
// copy.
import { z } from 'zod';
import { deviceStorage } from './device-storage';
import { providerIds } from './domain';
import type { UsageSnapshot } from './usage';

/** Where a scope's readings are kept: the desktop's own, or a Viewer workspace's. */
export const usageCacheKey = (scope: string) =>
  scope === 'desktop' ? 'agent-studio.usage-readings' : `${scope}:usage`;

const amount = z.number().nullable();
const readingSchema = z.object({
  provider: z.enum(providerIds),
  connectionId: z.string().min(1),
  checkedAt: z.number(),
  creditsCheckedAt: z.number().optional(),
  windows: z.array(
    z.object({
      id: z.string(),
      label: z.string(),
      usedPercent: amount,
      resetsAt: z.union([z.string(), z.number(), z.null()]),
      windowMinutes: amount,
      model: z.string().nullable(),
      bucket: z.string(),
      checkedAt: z.number().optional(),
    }),
  ),
  context: z.object({ model: z.string(), tokens: z.number(), source: z.string() }).nullable(),
  credits: z
    .discriminatedUnion('kind', [
      z.object({
        kind: z.literal('codex'),
        balance: amount,
        hasCredits: z.boolean().nullable(),
        unlimited: z.boolean().nullable(),
        resetCredits: amount,
      }),
      z.object({
        kind: z.literal('claude'),
        enabled: z.boolean().nullable(),
        used: amount,
        limit: amount,
        currency: z.string().nullable(),
        usedPercent: amount,
      }),
    ])
    .nullable()
    .optional(),
  detail: z.string(),
});

// A usage key names its reading's provider first and its connection last, with the model it was
// read for between them.
const keyOf = (key: string, reading: Pick<UsageSnapshot, 'provider' | 'connectionId'>) =>
  !!reading.connectionId &&
  key.startsWith(`${reading.provider}:`) &&
  key.endsWith(`:${reading.connectionId}`);

type Storage = Pick<globalThis.Storage, 'getItem' | 'setItem' | 'removeItem'>;

export function usageCache(
  storage: () => Storage | undefined = deviceStorage,
) {
  return {
    /**
     * The readings a scope kept, of the connections the workspace holds (`known`), each marked
     * `kept` until a newer reading replaces it.
     */
    load(scope: string | null, known: ReadonlySet<string>): Record<string, UsageSnapshot> {
      const readings: Record<string, UsageSnapshot> = {};
      if (!scope) return readings;
      try {
        const saved: unknown = JSON.parse(storage()?.getItem(usageCacheKey(scope)) ?? 'null');
        if (!saved || typeof saved !== 'object' || !('version' in saved) || saved.version !== 1)
          return readings;
        const entries = 'readings' in saved ? saved.readings : undefined;
        if (!entries || typeof entries !== 'object') return readings;
        for (const [key, value] of Object.entries(entries)) {
          const parsed = readingSchema.safeParse(value);
          if (parsed.success && known.has(parsed.data.connectionId) && keyOf(key, parsed.data))
            readings[key] = { ...parsed.data, kept: true };
        }
      } catch {
        // Storage can be unavailable, as in a private window: the accounts are then read as they
        // always were.
      }
      return readings;
    },
    /** Keeps a scope's readings, as the page holds them, of the connections it knows. */
    save(
      scope: string | null,
      snapshots: Readonly<Record<string, UsageSnapshot>>,
      known: ReadonlySet<string>,
    ) {
      if (!scope) return;
      const readings: Record<string, UsageSnapshot> = {};
      for (const [key, snapshot] of Object.entries(snapshots)) {
        if (snapshot.partial || !known.has(snapshot.connectionId ?? '') || !keyOf(key, snapshot))
          continue;
        const reading = { ...snapshot };
        delete reading.live;
        delete reading.kept;
        readings[key] = reading;
      }
      try {
        if (Object.keys(readings).length)
          storage()?.setItem(usageCacheKey(scope), JSON.stringify({ version: 1, readings }));
        else storage()?.removeItem(usageCacheKey(scope));
      } catch {
        // They stay for this session; the next start reads the accounts first.
      }
    },
  };
}

const device = usageCache();
export const loadUsageReadings = device.load;
export const saveUsageReadings = device.save;
